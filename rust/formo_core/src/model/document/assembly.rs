// SPDX-License-Identifier: GPL-3.0-or-later
//! Prepare private, undoable links to geometry before publishing a new tree.
use super::super::hierarchy::{walk, Embedded, Handoff, Mount, MountKind};
use super::{Creation, Document, HashMap, Patch, Result};

impl Document {
    pub(super) fn prepare_assemblies(&self, patch: &mut Patch) -> Result<()> {
        let links = std::mem::take(&mut patch.copy_links);
        let existing: HashMap<_, _> = links
            .values()
            .filter(|l| l.visible.is_none())
            .map(|l| (l.anchor.id.as_str(), &l.anchor))
            .collect();
        if !patch.created.iter().any(|c| c.container.is_some())
            && patch.member_edit.as_ref().is_none_or(|m| m.rows.is_empty())
        {
            return Ok(());
        }
        // A component can be created, edited, forked or resized earlier
        // in the same recipe. Mesh clones only retain immutable handles.
        let staged: HashMap<_, _> = patch
            .created
            .iter()
            .filter_map(|c| {
                c.mesh
                    .as_ref()
                    .map(|mesh| (c.object.id.clone(), mesh.clone()))
            })
            .collect();
        let mut anchors: HashMap<String, String> = HashMap::new();
        let added = patch.created.iter_mut().filter_map(|row| {
            let tree = row.container.as_mut()?;
            Some((&row.object.id, &mut tree.children, None))
        });
        let appended = patch
            .member_edit
            .iter_mut()
            .map(|m| (&m.path[0], &mut m.rows, m.path.last()));
        for (root, rows, parent) in added.chain(appended) {
            let mut before_insertion = None;
            visit(rows, &mut |leaf| {
                // A locally grouped subset already owns its independent mesh.
                if leaf.object.prototype_id.is_none() && leaf.mesh.is_some() {
                    return Ok(());
                }
                let owner = leaf.object.prototype_id.as_mut().ok_or_else(|| {
                    formo_api::Failure::new("placement", "Missing grouped geometry.")
                })?;
                if *owner == leaf.object.id {
                    // A newly imported component whose first occurrence lives
                    // inside a group has no top-level peer or prior handle.
                    let mesh = leaf
                        .mesh
                        .as_ref()
                        .ok_or_else(super::super::hierarchy::missing)?;
                    patch.mounts.push(Mount {
                        kind: MountKind::Create(None),
                        embedded: Embedded {
                            id: owner.clone(),
                            root: root.clone(),
                            original: owner.clone(),
                        },
                        mesh: mesh.clone(),
                    });
                    anchors.insert(owner.clone(), owner.clone());
                    return Ok(());
                }
                // A paste retained a temporary mesh for rebasing precision.
                // Ordinary occurrences are references, never second owners.
                leaf.mesh = None;
                if let Some(anchor) = anchors.get(owner) {
                    owner.clone_from(anchor);
                    return Ok(());
                }
                if let Some(prior) =
                    Handoff::prior_owner(&patch.forks.handoffs, owner).and_then(|previous| {
                        self.shared
                            .get(previous)
                            .or_else(|| existing.get(previous).copied())
                    })
                {
                    if let Some(parent) = parent {
                        // The FM writer needs the first embedded occurrence
                        // before any nested reference, even if a root also
                        // holds a handle. A child appends after its subtree.
                        let earlier = if root != &prior.root {
                            self.index[root] < self.index[&prior.root]
                        } else if parent == root {
                            false
                        } else {
                            let before = before_insertion.get_or_insert_with(|| {
                                let tree = &self.objects[self.index[root]];
                                let mut keys = std::collections::HashSet::new();
                                for node in walk(std::slice::from_ref(tree)) {
                                    if &node.object.id == parent {
                                        keys.extend(
                                            walk(std::slice::from_ref(node)).map(|c| &c.object.id),
                                        );
                                        break;
                                    }
                                    keys.insert(&node.object.id);
                                }
                                keys
                            });
                            !before.contains(&prior.id)
                        };
                        if earlier {
                            patch.earlier_instances.push((
                                prior.clone(),
                                Embedded {
                                    id: leaf.object.id.clone(),
                                    root: root.clone(),
                                    original: prior.original.clone(),
                                },
                            ));
                        }
                    }
                    anchors.insert(owner.clone(), prior.id.clone());
                    owner.clone_from(&prior.id);
                    return Ok(());
                }
                let source = patch.forks.sources.get(owner).unwrap_or(owner);
                let mesh = match patch
                    .definitions
                    .get(owner)
                    .or_else(|| staged.get(owner))
                    .or_else(|| patch.geometry.get(source).map(|g| &g.after))
                    .or_else(|| staged.get(source))
                {
                    Some(mesh) => mesh,
                    None => self.local_mesh(source)?,
                };
                let anchor = leaf.object.id.clone();
                patch.mounts.push(Mount {
                    kind: MountKind::Create(Some(owner.clone())),
                    embedded: Embedded {
                        id: anchor.clone(),
                        root: root.clone(),
                        original: owner.clone(),
                    },
                    mesh: mesh.clone(),
                });
                anchors.insert(owner.clone(), anchor.clone());
                leaf.mesh = Some(mesh.clone());
                *owner = anchor;
                Ok(())
            })?;
        }
        Ok(())
    }

    /// Transfer only the embedded mesh handle and its aliases. Placement
    /// IDs, parent paths, definition contents and dimension bindings stay put.
    pub(super) fn relink_earlier_instances(
        &mut self,
        links: &[(Embedded, Embedded)],
        forward: bool,
    ) {
        if links.is_empty() {
            return;
        }
        let mut remap = HashMap::new();
        for (old, new) in links {
            let (from, to) = if forward { (old, new) } else { (new, old) };
            let nested = self
                .nested
                .remove(&from.id)
                .expect("checked embedded owner");
            if let Some(owner) = nested.visible.as_ref() {
                self.shared.insert(owner.clone(), to.clone());
            }
            remap.insert(from.id.as_str(), (to.id.as_str(), nested.mesh.clone()));
            self.nested.insert(to.id.clone(), nested);
        }
        fn update(rows: &mut [Creation], remap: &HashMap<&str, (&str, super::super::Mesh)>) {
            for row in rows {
                let key = match row.container.as_mut() {
                    Some(tree) => {
                        update(&mut tree.children, remap);
                        &mut tree.source
                    }
                    None => &mut row.object.prototype_id,
                };
                if let Some((to, mesh)) = key.as_deref().and_then(|id| remap.get(id)) {
                    row.mesh = (row.object.id == *to).then(|| mesh.clone());
                    *key = Some((*to).to_owned());
                }
            }
        }
        // A root with children can own local geometry too. FM resolves
        // that handle in the embedded namespace, just like its children.
        update(&mut self.objects, &remap);
    }

    pub(super) fn publish_mount(&mut self, mount: &Mount) {
        let id = &mount.embedded.id;
        let visible = match &mount.kind {
            MountKind::Expose(owner) => {
                self.nested
                    .get_mut(id)
                    .expect("verified nested definition")
                    .visible = Some(owner.clone());
                self.shared.insert(owner.clone(), mount.embedded.clone());
                return;
            }
            MountKind::Create(owner) => owner,
        };
        if let Some(owner) = visible {
            if let Some(meta) = self.workbench.as_mut() {
                if let Some(rims) = meta.rims.get(owner).cloned() {
                    meta.rims.insert(id.clone(), rims);
                }
            }
            self.shared.insert(owner.clone(), mount.embedded.clone());
        }
        self.nested.insert(
            id.clone(),
            super::super::hierarchy::Nested {
                mesh: mount.mesh.clone(),
                visible: visible.clone(),
            },
        );
    }

    pub(super) fn retract_mount(&mut self, mount: &Mount) {
        let id = &mount.embedded.id;
        match &mount.kind {
            MountKind::Expose(owner) => {
                self.shared.remove(owner);
                self.nested
                    .get_mut(id)
                    .expect("verified nested definition")
                    .visible = None;
                return;
            }
            MountKind::Create(Some(owner)) => {
                self.shared.remove(owner);
            }
            MountKind::Create(None) => {}
        }
        self.nested.remove(id);
        if let Some(meta) = self.workbench.as_mut() {
            meta.rims.remove(id);
        }
    }
}

fn visit(nodes: &mut [Creation], f: &mut impl FnMut(&mut Creation) -> Result<()>) -> Result<()> {
    for node in nodes {
        match node.container.as_mut() {
            Some(tree) => visit(&mut tree.children, f)?,
            None => f(node)?,
        }
    }
    Ok(())
}
