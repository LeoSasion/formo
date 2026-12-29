// SPDX-License-Identifier: GPL-3.0-or-later
//! File order determines which nested occurrence carries a shared mesh.
//! Moving the first one promotes the first unedited user, including users
//! added by the same transaction. Other private edits touch only their path.
use super::super::hierarchy::{self, Embedded, Handoff, Nested};
use super::{Creation, Document, HashMap, Patch};

/// Keep only the affected roots and changes of ownership. Neither this
/// plan nor history needs a list of all placements of a large definition.
#[derive(Clone, Debug, Default)]
pub(in crate::model) struct Promotions {
    roots: Vec<usize>,
    moved: HashMap<String, Promotion>,
}

#[derive(Clone, Debug)]
struct Promotion {
    prior: Option<Embedded>,
    next: Option<Embedded>,
}

impl Promotions {
    // A fork keeps the old placement ID for its new private geometry.
    // The previous family can only continue at an unedited peer.
    pub(super) fn surviving_definition<'a>(&'a self, id: &'a str) -> Option<&'a str> {
        match self.moved.get(id) {
            Some(change) => change.next.as_ref().map(|e| e.id.as_str()),
            None => Some(id),
        }
    }
}

impl Document {
    pub(super) fn prepare_members(&self, patch: &mut Patch) {
        let forks = &patch.member_forks;
        let plan = &mut patch.promotions;
        for (id, source) in forks {
            if id == &source.embedded {
                let prior = source.visible.as_ref().map(|k| self.shared[k].clone());
                plan.moved
                    .insert(id.clone(), Promotion { prior, next: None });
            }
        }
        if plan.moved.is_empty() {
            return;
        }
        for (index, root) in self.objects.iter().chain(&patch.created).enumerate() {
            if root.container.is_none() {
                continue;
            }
            let mut affected = false;
            for node in hierarchy::walk(std::slice::from_ref(root)) {
                let Some(owner) = node.source_id() else {
                    continue;
                };
                let Some(promotion) = plan.moved.get_mut(owner) else {
                    continue;
                };
                if forks.contains_key(&node.object.id) {
                    continue;
                }
                affected = true;
                promotion.next.get_or_insert_with(|| Embedded {
                    id: node.object.id.clone(),
                    root: root.object.id.clone(),
                    original: promotion
                        .prior
                        .as_ref()
                        .map_or_else(|| node.object.id.clone(), |p| p.original.clone()),
                });
            }
            if affected {
                plan.roots.push(index);
            }
        }
    }

    pub(super) fn publish_members(&mut self, patch: &Patch, forward: bool) {
        if let Some(fork) = &patch.container_fork {
            // When the original owner splits, the next root in FM order
            // keeps the shared definition. Otherwise only the target changes.
            let source = if forward { &fork.reassigned[0] } else { &fork.before };
            for id in &fork.reassigned {
                let root = &mut self.objects[self.index[id]];
                let shell = root.container.as_mut().expect("validated component shell");
                shell.source = Some(source.clone());
            }
        }
        if patch.member_forks.is_empty() {
            return;
        }
        let plan = &patch.promotions;
        // Top-level handoffs have already run and will be reversed after
        // this method. A newly promoted peer can itself have moved on.
        let mut remap = HashMap::new();
        for (id, source) in &patch.member_forks {
            let geometry = &patch.geometry[id];
            if id == &source.embedded {
                let movement = &plan.moved[id];
                let visible = Handoff::current_owner(&patch.forks.handoffs, source.visible.clone());
                if let Some(owner) = &visible {
                    let link = if forward {
                        &movement.next
                    } else {
                        &movement.prior
                    };
                    if let Some(link) = link {
                        self.shared.insert(owner.clone(), link.clone());
                    } else {
                        self.shared.remove(owner);
                    }
                }
                if let Some(successor) = &movement.next {
                    let key = &successor.id;
                    if forward {
                        self.nested.insert(
                            key.clone(),
                            Nested {
                                mesh: geometry.before.clone(),
                                visible: visible.clone(),
                            },
                        );
                        remap.insert(id.as_str(), key.as_str());
                    } else {
                        self.nested.remove(key);
                        remap.insert(key.as_str(), id.as_str());
                    }
                }
                if !forward {
                    self.nested.insert(
                        id.clone(),
                        Nested {
                            mesh: geometry.before.clone(),
                            visible,
                        },
                    );
                }
            } else if !forward {
                self.nested.remove(id);
            }
            if forward {
                self.nested.insert(
                    id.clone(),
                    Nested {
                        mesh: geometry.after.clone(),
                        visible: None,
                    },
                );
            }
        }
        for &i in &plan.roots {
            update_links(&mut self.objects[i], &remap, patch, forward);
        }
    }
}

fn update_links(node: &mut Creation, remap: &HashMap<&str, &str>, patch: &Patch, forward: bool) {
    if !patch.member_forks.contains_key(&node.object.id) {
        if let Some((old, new)) = node.source_id().and_then(|id| remap.get_key_value(id)) {
            node.mesh =
                (forward && node.object.id == *new).then(|| patch.geometry[*old].before.clone());
            let key = match node.container.as_mut() {
                Some(tree) => &mut tree.source,
                None => &mut node.object.prototype_id,
            };
            *key = Some((*new).to_owned());
        }
    }
    if let Some(tree) = node.container.as_mut() {
        for child in &mut tree.children {
            update_links(child, remap, patch, forward);
        }
    }
}
