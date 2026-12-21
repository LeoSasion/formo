// SPDX-License-Identifier: GPL-3.0-or-later
//! Move whole independent objects between the root list and a single
//! container. A history entry retains IDs and poses, never geometry copies.
use super::super::{
    data,
    hierarchy::{self, Container, Pose},
    Mesh,
};
use super::{fail, slots::Slots, Creation, Document, Object, Result};
use formo_api::{Failure, ParentChange, MAX_GROUP_MEMBERS};
use std::collections::HashSet;

#[derive(Clone, Debug)]
pub(in crate::model) struct Regroup {
    pub root: Object,
    pub members: Vec<String>,
    pub grouping: bool,
    slots: Slots,
    // For dissolution these are the checked world poses, exchanged with
    // the local ones on each history traversal. No rounding a second time.
    lifted: Vec<Lift>,
}

#[derive(Clone, Debug)]
struct Lift {
    pose: Pose,
    // A child with the same explicit material as its parent still owns it.
    inherits: bool,
}

impl Regroup {
    pub(super) fn plan(
        doc: &Document,
        root: Object,
        ids: Option<Vec<String>>,
        mut check: impl FnMut(&Object, &Mesh) -> Result<()>,
    ) -> Result<Self> {
        let grouping = ids.is_some();
        let mut lifted = Vec::new();
        let mut members = Vec::new();
        let mut validate = |c: &Creation, parent: Option<Pose>| -> Result<()> {
            let Some(mesh) = c.mesh.as_ref().filter(|_| {
                c.container.is_none()
                    && c.object.prototype_id.is_none()
                    && !doc.shared.contains_key(&c.object.id)
            }) else {
                return fail("placement", "Use independent objects without children. Component instances cannot change scope.");
            };
            check(&c.object, mesh)?;
            if let Some(parent) = parent {
                members.push(c.object.id.clone());
                // Dissolving permanently stores the composed origin. A
                // display-only guard cannot protect a headless document.
                let local = c.pose();
                let delta = parent.orientation.apply(local.origin);
                if (0..3).any(|i| !super::display::placement_fits(parent.origin[i], delta[i])) {
                    return fail(
                        "precision",
                        "Move the group closer to the origin before dissolving it.",
                    );
                }
                lifted.push(Lift {
                    pose: parent.child(local)?,
                    inherits: root.material.is_some() && c.object.material.is_none(),
                });
            }
            Ok(())
        };
        let positions = match ids {
            Some(ids) => {
                // Batch has resolved the complete, distinct top-level ID list.
                let mut positions = Vec::with_capacity(ids.len());
                for (i, id) in ids.iter().enumerate() {
                    let at = doc.index[id];
                    validate(&doc.objects[at], None).map_err(|mut error| {
                        error.item = Some(i);
                        error
                    })?;
                    positions.push(at);
                }
                positions.sort_unstable();
                positions
            }
            None => {
                let first = doc.index[&root.id];
                let group = &doc.objects[first];
                if group.mesh.is_some()
                    || group.source_id().is_some()
                    || group.children().is_empty()
                {
                    return fail(
                        "placement",
                        "Dissolve an independent container without geometry of its own.",
                    );
                }
                if group.children().len() > MAX_GROUP_MEMBERS {
                    return fail("limit", "Dissolve at most 255 members together.");
                }
                for (i, c) in group.children().iter().enumerate() {
                    validate(c, Some(group.pose())).map_err(|mut error| {
                        error.item = Some(i);
                        error
                    })?;
                }
                (first..first + group.children().len()).collect()
            }
        };
        if grouping {
            members = positions
                .iter()
                .map(|&i| doc.objects[i].object.id.clone())
                .collect();
        }
        let selected: HashSet<_> = if grouping {
            members.iter().map(String::as_str).collect()
        } else {
            HashSet::from([root.id.as_str()])
        };
        data::check_relocation(doc, &doc.plugin_data, &selected)?;

        if grouping && hierarchy::walk(&doc.objects).any(|c| c.object.id == root.id) {
            return Err(Failure::new("duplicate_id", "Group ID already in use."));
        }
        let slots = Slots(positions);
        slots.check_rims(doc, &selected, grouping)?;
        Ok(Self {
            root,
            members,
            grouping,
            slots,
            lifted,
        })
    }

    pub fn parent_change(&self) -> ParentChange {
        ParentChange {
            before: (!self.grouping).then(|| self.root.id.clone()),
            after: self.grouping.then(|| self.root.id.clone()),
        }
    }

    fn swap_placements(&mut self, items: &mut [Creation], flatten: bool) {
        for (row, lift) in items.iter_mut().zip(&mut self.lifted) {
            let pose = row.pose();
            row.object.translation = Some(lift.pose.origin);
            lift.pose.orientation.write(&mut row.object);
            lift.pose = pose;
            if lift.inherits {
                row.object.material = if flatten {
                    self.root.material.clone()
                } else {
                    None
                };
            }
        }
    }

    pub(super) fn apply(&mut self, doc: &mut Document, forward: bool) {
        let first = self.slots.0[0];
        if forward == self.grouping {
            let mut children = self.slots.take(doc);
            self.swap_placements(&mut children, false);
            doc.objects.insert(
                first,
                Creation {
                    object: self.root.clone(),
                    mesh: None,
                    container: Some(Box::new(Container {
                        source: None,
                        children,
                    })),
                },
            );
        } else {
            let node = doc.objects.remove(first);
            doc.index.remove(&node.object.id);
            let mut children = node.container.expect("validated group").children;
            self.swap_placements(&mut children, true);
            self.slots.restore(doc, children);
        }
        self.slots.reindex(doc);
    }
}
