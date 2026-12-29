// SPDX-License-Identifier: GPL-3.0-or-later
//! Move objects between the root list and a single container.
pub(super) mod families;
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
    pub path: Vec<String>,
    pub root: Object,
    pub members: Vec<String>,
    pub grouping: bool,
    native: bool,
    pub(super) nested: bool,
    pub(super) bind_curves: bool,
    pub(super) transfers: Vec<families::Transfer>,
    // Extracted children travel with the wrapper, never with the old root slots.
    pub extracted: Vec<Creation>,
    slots: Slots,
    // While the members are lifted, retain their original empty container.
    // Text and terrain records must survive preview, rejected joins and undo.
    wrapper: Option<Box<Container>>,
    pub(super) weld: super::member_join::Weld,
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

/// Compare the numbering inputs used by fm::write when nested siblings
/// change order. Explicit workbench IDs stay reserved, authored native
/// curves have their own sequence and classic cylinders count all protos.
pub(super) fn rim_order(doc: &Document) -> Vec<(String, usize)> {
    let tree = hierarchy::FileTree::new(&doc.objects, &doc.index, &doc.shared);
    let mut sequential = 0;
    let mut order = Vec::new();
    for (i, item) in hierarchy::walk(&doc.objects)
        .filter(|c| tree.defines(c))
        .enumerate()
    {
        let Some(mesh) = item.mesh.as_ref().filter(|mesh| mesh.has_rims()) else {
            continue;
        };
        let index = if let Some(meta) = &doc.workbench {
            let used = meta.rims.get(tree.curve_source(&item.object.id));
            let n = used.map_or(2, |r| r.ids[..2].iter().filter(|&&v| v == 0).count());
            if n == 0 {
                continue;
            }
            sequential += n;
            sequential
        } else if mesh.authored_curve() {
            sequential += 1;
            sequential
        } else {
            i
        };
        order.push((item.object.id.clone(), index));
    }
    order
}

pub(super) fn measure_branch(
    doc: &Document,
    c: &Creation,
    world: Pose,
    depth: usize,
    budget: &std::cell::Cell<usize>,
    linked: &mut HashSet<String>,
    mut check: impl FnMut(&Object, &Mesh) -> Result<()>,
) -> Result<()> {
    hierarchy::measure(c, world, depth, budget, |row, pose| {
        let o = &row.object;
        if row.source_id().is_some() && row.container.is_none() {
            let mut remaining = budget.get();
            let mesh = doc.check_occurrence(row, pose, linked, &mut remaining)?;
            budget.set(remaining);
            if mesh.attributes().is_some_and(|a| {
                a.faces.iter().any(|f| f.protected || f.hidden)
                    || a.edges.iter().any(|e| e.protected)
            }) {
                return fail("locked", "Keep protected component geometry in place.");
            }
            check(o, mesh)?;
            return Ok(Some(mesh.extent()));
        }
        if row.source_id().is_some() || doc.shared.contains_key(&o.id) {
            return fail(
                "placement",
                "Keep component containers in their edit scope.",
            );
        }
        if !o.editable
            || o.hidden
            || o.locked
            || doc
                .ctx
                .blocked_layers
                .contains(o.layer.as_deref().unwrap_or(formo_api::DEFAULT_LAYER))
        {
            return fail("locked", "Keep locked or hidden group members in place.");
        }
        match (&row.container, &row.mesh) {
            (Some(branch), None)
                if branch.terrain.is_none()
                    && branch.text.is_none()
                    && !branch.children.is_empty() =>
            {
                Ok(None)
            }
            (None, Some(mesh)) => {
                check(o, mesh)?;
                Ok(Some(mesh.extent()))
            }
            _ => fail("placement", "Select ordinary independent groups."),
        }
    })?;
    Ok(())
}

pub(super) struct RegroupPick {
    guides: Box<[usize]>,
    // Rename + MakeComponent promotes a root in place. There is no created ID.
    promoted: Option<String>,
}

impl Document {
    /// Top-level workbench gesture. Guides stay outside the new wrapper.
    /// Their storage indices are meaningful only in this transaction's history.
    pub fn execute_regroup_gesture(
        &mut self,
        request: formo_api::Request,
        guides: Vec<usize>,
    ) -> formo_api::Reply {
        let promoted = match self.check_regroup_pick(&request, &guides) {
            Ok(id) => id,
            Err(error) => return self.ctx.reply().failed(error),
        };
        let reply = self.execute_gesture(request);
        if let [event] = reply.events.as_slice() {
            if self.live_history_entry(event).is_some() {
                self.undo.back_mut().expect("committed regroup").regroup_pick =
                    Some(Box::new(RegroupPick {
                        guides: guides.into_boxed_slice(),
                        promoted,
                    }));
            }
        }
        reply
    }

    fn check_regroup_pick(
        &self,
        request: &formo_api::Request,
        guides: &[usize],
    ) -> Result<Option<String>> {
        use formo_api::{Action, Step, Target, TopologyEdit::EraseElements};
        if request.action != Action::Apply || self.ctx.editing_group {
            return fail("scope", "Group a top-level workbench selection.");
        }
        // The normal dispatch gate additionally checks the exact aliases,
        // handles and detached rows before any component or group write.
        let promoted = match request.steps.as_slice() {
            [Step::GroupObjects { .. } | Step::ComponentElements { .. }] => None,
            [Step::GroupElements { .. }, rest @ ..]
                if rest.iter().all(|s| matches!(s, Step::EditTopology {
                    edit: EraseElements { keep_shared: true, .. }, ..
                })) => None,
            [Step::CopyElements { .. }, Step::Rename { .. }, Step::MakeComponent { .. },
                Step::EditTopology { edit: EraseElements { keep_shared: true, .. }, .. }] => None,
            [Step::Rename { target: Target::Id { id }, .. },
                Step::MakeComponent { target: Target::Id { id: owner } }] if id == owner => {
                Some(id.clone())
            }
            _ => return fail(
                "invalid_request",
                "Group or make a component from the current selection.",
            ),
        };
        self.check_retained_guides(guides)?;
        Ok(promoted)
    }

    pub(super) fn check_retained_guides(&self, guides: &[usize]) -> Result<()> {
        if guides.len() > self.guides.len() {
            return fail("guide", "Select current guides only once.");
        }
        let mut seen = HashSet::new();
        for &index in guides {
            let Some(guide) = self.guides.get(index).filter(|_| seen.insert(index)) else {
                return fail("guide", "Select current guides only once.");
            };
            let layer = guide.layer.as_deref().unwrap_or(formo_api::DEFAULT_LAYER);
            if self.ctx.blocked_layers.contains(layer) {
                return fail("layer", "Select guides on visible, unlocked layers.");
            }
        }
        Ok(())
    }

    /// Geometry-only callers cannot restore half of a mixed selection.
    pub fn regroup_selection(
        &self,
        event: &formo_api::Event,
        path: &[String],
    ) -> Option<super::CopiedSelection> {
        let (geometry, guides) = self.regroup_rows(event, path)?;
        guides.is_empty().then_some(geometry)
    }

    /// Selection for the live native regroup event, in its immediate parent.
    /// An unprovable weld clears selection instead of selecting the survivor.
    pub fn regroup_rows(
        &self,
        event: &formo_api::Event,
        path: &[String],
    ) -> Option<(super::CopiedSelection, Vec<usize>)> {
        let entry = self.live_history_entry(event)?;
        let undo = event.action == formo_api::Action::Undo;
        let receipt = &entry.receipt;
        let patch = &entry.patch;
        let mut selection = super::CopiedSelection::default();
        let mut guides = Vec::new();
        if let Some(pick) = &entry.regroup_pick {
            if !path.is_empty() {
                return None;
            }
            if undo {
                guides.extend_from_slice(&pick.guides);
            }
            if let Some(id) = &pick.promoted {
                selection.whole.push(id.clone());
                return Some((selection, guides));
            }
        }
        if let Some(plan) = &patch.regroup {
            if !plan.native || plan.path != path {
                return None;
            }
            if plan.grouping != undo {
                selection.whole.push(plan.root.id.clone());
                return Some((selection, guides));
            }
            let joined = patch.joined.as_ref();
            if patch.regroup_parts.is_none()
                && (joined.is_some() || !plan.weld.pairs.is_empty())
            {
                return Some(Default::default());
            }
            let absorbed: HashSet<_> = plan.weld.pairs.iter().map(|p| &p[0])
                .chain(joined.into_iter().flat_map(|j| &j.ids)).collect();
            selection.whole.extend(plan.members.iter()
                .filter(|id| !absorbed.contains(*id)
                    && !patch.regroup_parts.as_ref().is_some_and(|parts| parts.contains_key(*id)))
                .cloned());
        } else {
            // A selection made entirely of loose elements creates a new
            // root directly. There is no reparenting event in this case.
            patch.regroup_parts.as_ref()?;
            if !path.is_empty() {
                return None;
            }
            if !undo {
                let [wrapper] = receipt.forward.created.as_slice() else { return None; };
                selection.whole.push(wrapper.clone());
                return Some((selection, guides));
            }
        }
        if let Some(parts) = &patch.regroup_parts {
            selection.parts.clone_from(parts);
        }
        Some((selection, guides))
    }
}

impl Regroup {
    pub(super) fn plan(
        doc: &Document,
        path: Vec<String>,
        mut root: Object,
        ids: Option<Vec<String>>,
        allow_groups: bool,
        mut check: impl FnMut(&Object, &Mesh) -> Result<()>,
    ) -> Result<Self> {
        let grouping = ids.is_some();
        let mut outer = None;
        let rows = if let Some((id, tail)) = path.split_first() {
            let mut node = &doc.objects[*doc.index.get(id).ok_or_else(hierarchy::missing)?];
            let mut world = node.pose();
            for child in tail {
                node = node
                    .children()
                    .iter()
                    .find(|c| c.object.id == *child)
                    .ok_or_else(hierarchy::missing)?;
                world = world.child(node.pose())?;
            }
            outer = Some(world);
            if node.source_id().is_some() || node.mesh.is_some() || node.children().is_empty() {
                return fail("placement", "Open an independent group.");
            }
            node.children()
        } else {
            doc.objects.as_slice()
        };
        let position = |id: &str| -> Result<usize> {
            if path.is_empty() {
                return doc.index.get(id).copied().ok_or_else(hierarchy::missing);
            }
            let mut positions = rows
                .iter()
                .enumerate()
                .filter(|(_, row)| row.object.id == id);
            let (index, _) = positions.next().ok_or_else(hierarchy::missing)?;
            if positions.next().is_some() {
                return Err(hierarchy::ambiguous());
            }
            Ok(index)
        };
        // Nested dissolves must use the original local placement, never
        // the world frame of the viewport hit.
        if !grouping && !path.is_empty() {
            root = rows[position(&root.id)?].object.clone();
        }

        let mut nested = false;
        let mut linked = HashSet::new();
        let mut remaining = 65_536;
        let budget = std::cell::Cell::new(65_536);
        let mut lifted = Vec::new();
        let mut members = Vec::new();
        let mut validate = |c: &Creation, parent: Option<Pose>| -> Result<()> {
            let occurrence = c.container.is_none() && c.source_id().is_some();
            if allow_groups && (c.container.is_some() || occurrence) {
                nested = true;
                // An extra identity wrapper may change depth and curve order,
                // but cannot change a descendant's pose or definition.
                let pose = if let Some(parent) = parent {
                    let pose = parent.child(c.pose())?;
                    if pose.exact_origin.is_some_and(|exact| exact != pose.origin) {
                        return fail(
                            "precision",
                            "Dissolving this group would shift nested placements.",
                        );
                    }
                    pose
                } else {
                    c.pose()
                };
                let world = if let Some(outer) = outer {
                    let before = match parent {
                        Some(wrapper) => outer.child(wrapper)?.child(c.pose())?,
                        None => outer.child(c.pose())?,
                    };
                    let after = outer.child(pose)?;
                    if before.origin != after.origin
                        || before.orientation.rows() != after.orientation.rows()
                        || before.exact_origin != after.exact_origin
                    {
                        return fail(
                            "precision",
                            "Keep the nested group's original world placement.",
                        );
                    }
                    after
                } else {
                    pose
                };
                let depth = path.len() + usize::from(grouping);
                if occurrence {
                    if depth > hierarchy::MAX_DEPTH {
                        return fail("limit", "Reduce the group nesting depth.");
                    }
                    let mesh = if path.is_empty() && grouping {
                        let id = c.source_id().ok_or_else(hierarchy::missing)?;
                        if doc.nested.contains_key(id) {
                            return fail(
                                "definition_conflict",
                                "Keep existing nested links in place.",
                            );
                        }
                        let owner =
                            &doc.objects[*doc.index.get(id).ok_or_else(hierarchy::missing)?];
                        let mesh = owner.mesh.as_ref().ok_or_else(hierarchy::missing)?;
                        if owner.source_id() != Some(id) || !doc.editable_leaf(&c.object, mesh) {
                            return fail("placement", "Select editable component instances.");
                        }
                        linked.insert(id.to_owned());
                        world.placed(mesh.extent())?;
                        if mesh.radial().is_some() {
                            mesh.verify_radial(world.origin, world.orientation)?;
                        }
                        mesh
                    } else {
                        doc.check_occurrence(c, world, &mut linked, &mut remaining)?
                    };
                    if mesh.attributes().is_some_and(|a| {
                        a.faces.iter().any(|f| f.protected || f.hidden)
                            || a.edges.iter().any(|e| e.protected)
                    }) {
                        return fail("locked", "Keep protected component geometry in place.");
                    }
                    check(&c.object, mesh)?;
                } else {
                    measure_branch(doc, c, world, depth, &budget, &mut linked, &mut check)?;
                }
            } else {
                let Some(mesh) = c.mesh.as_ref().filter(|_| {
                    c.container.is_none()
                        && c.object.prototype_id.is_none()
                        && !doc.shared.contains_key(&c.object.id)
                }) else {
                    return fail("placement", "Use independent objects without children. Component instances cannot change scope.");
                };
                check(&c.object, mesh)?;
            }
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
                let pose = parent.child(local)?;
                if let Some(outer) = outer {
                    let before = outer.child(parent)?.child(local)?;
                    let after = outer.child(pose)?;
                    if let Some(mesh) = c.mesh.as_ref() {
                        after.placed(mesh.extent())?;
                    }
                    if before.origin != after.origin
                        || before.orientation.rows() != after.orientation.rows()
                    {
                        return fail(
                            "precision",
                            "Dissolving this nested group would change the stored world placement.",
                        );
                    }
                }
                lifted.push(Lift {
                    pose,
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
                    let at = position(id)?;
                    validate(&rows[at], None).map_err(|mut error| {
                        error.item = Some(i);
                        error
                    })?;
                    positions.push(at);
                }
                positions.sort_unstable();
                positions
            }
            None => {
                let first = position(&root.id)?;
                let group = &rows[first];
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
                .map(|&i| rows[i].object.id.clone())
                .collect();
        }
        let mut selected: HashSet<_> = if let Some(id) = path.first() {
            HashSet::from([id.as_str()])
        } else if grouping {
            members.iter().map(String::as_str).collect()
        } else {
            HashSet::from([root.id.as_str()])
        };
        let transfers = if path.is_empty() && !linked.is_empty() {
            families::plan(doc, &linked, grouping, &root.id, &positions, &mut selected)?
        } else if grouping && !linked.is_empty() {
            families::reorder(doc, &path[0], rows, &positions, &mut selected)?
        } else {
            Vec::new()
        };
        data::check_relocation(doc, &doc.plugin_data, &selected)?;

        if grouping && hierarchy::walk(&doc.objects).any(|c| c.object.id == root.id) {
            return Err(Failure::new("duplicate_id", "Group ID already in use."));
        }
        let slots = Slots(positions);
        let extra = root.child_count - members.len();
        // A native wrapper changes file order, not the identity of a rim.
        // For nested placements compare the actual tree during admission.
        let bind_curves = if allow_groups {
            nested || !path.is_empty()
                || transfers.iter().any(|t| t.curve_successor().is_some())
                || !slots.rims_stable(doc, &selected, grouping, extra)
        } else {
            if path.is_empty() && !nested {
                slots.check_rims(doc, &selected, grouping, extra)?;
            }
            false
        };
        Ok(Self {
            bind_curves,
            transfers,
            path,
            root,
            members,
            grouping,
            native: allow_groups,
            nested,
            extracted: Vec::new(),
            slots,
            wrapper: None,
            weld: Default::default(),
            lifted,
        })
    }

    pub(super) fn curve_successors(&self) -> impl Iterator<Item = (&str, &str)> {
        self.transfers.iter().filter_map(|t| t.curve_successor())
    }

    pub(in crate::model) fn affected_definitions(&self) -> impl Iterator<Item = &str> {
        self.transfers.iter().flat_map(families::Transfer::visible)
    }

    pub fn parent_change(&self) -> ParentChange {
        ParentChange {
            path: self.path.clone(),
            joined: self.weld.pairs.clone(),
            extracted: if self.path.is_empty() {
                vec![]
            } else {
                self.extracted.iter().map(|c| c.object.id.clone()).collect()
            },
            members: if !self.path.is_empty()
                || !self.weld.pairs.is_empty()
                || self.root.child_count > self.members.len()
            {
                self.members.clone()
            } else {
                Vec::new()
            },
            before: if self.grouping {
                self.path.last().cloned()
            } else {
                Some(self.root.id.clone())
            },
            after: if self.grouping {
                Some(self.root.id.clone())
            } else {
                self.path.last().cloned()
            },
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

    fn wrap(&mut self, mut children: Vec<Creation>) -> Creation {
        self.swap_placements(&mut children, false);
        children.append(&mut self.extracted);
        let mut wrapper = self.wrapper.take().unwrap_or_else(|| {
            Box::new(Container {
                source: None,
                terrain: None,
                text: None,
                children: Vec::new(),
            })
        });
        wrapper.children = children;
        Creation {
            object: self.root.clone(),
            mesh: None,
            container: Some(wrapper),
        }
    }

    fn lift(&mut self, group: Creation) -> Vec<Creation> {
        let mut wrapper = group.container.expect("validated group");
        let mut children = std::mem::take(&mut wrapper.children);
        self.wrapper = Some(wrapper);
        self.extracted = children.split_off(self.members.len());
        self.swap_placements(&mut children, true);
        children
    }

    pub(super) fn apply(&mut self, doc: &mut Document, forward: bool) {
        if let Some((root, tail)) = self.path.split_first() {
            let mut parent = &mut doc.objects[doc.index[root]];
            for id in tail {
                parent = parent
                    .container
                    .as_mut()
                    .expect("validated scope")
                    .children
                    .iter_mut()
                    .find(|c| c.object.id == *id)
                    .expect("validated child");
            }
            let rows = &mut parent
                .container
                .as_mut()
                .expect("validated container")
                .children;
            if !forward {
                self.weld.apply(rows, false);
            }
            if forward == self.grouping {
                let children = self.slots.take_rows(rows);
                let first = self.slots.0.first().copied().unwrap_or(rows.len());
                rows.insert(first, self.wrap(children));
            } else {
                let first = self.slots.0.first().copied().unwrap_or(rows.len() - 1);
                let mut children = self.lift(rows.remove(first));
                self.slots.restore_rows(rows, &mut children);
            }
            if forward {
                self.weld.apply(rows, true);
            }
            parent.object.child_count = rows.len();
            families::apply(doc, &self.transfers, forward);
            return;
        }
        let first = self.slots.0[0];
        if forward == self.grouping {
            let children = self.slots.take(doc);
            doc.objects.insert(first, self.wrap(children));
        } else {
            let node = doc.objects.remove(first);
            doc.index.remove(&node.object.id);
            let children = self.lift(node);
            self.slots.restore(doc, children);
        }
        self.slots.reindex(doc);
        families::apply(doc,&self.transfers,forward);
    }
}
