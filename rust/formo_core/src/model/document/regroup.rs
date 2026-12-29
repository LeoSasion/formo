// SPDX-License-Identifier: GPL-3.0-or-later
//! Move objects between the root list and a single container.
pub(super) mod families;
mod many;
#[cfg(test)]
mod mixed_many_tests;
use super::super::{
    data,
    hierarchy::{self, Container, Pose},
    Mesh,
};
use super::{fail, slots::Slots, Creation, Document, Object, Result};
use formo_api::{Failure, ParentChange, MAX_GROUP_MEMBERS};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
pub(in crate::model) struct Regroup {
    pub path: Vec<String>,
    pub root: Object,
    pub members: Vec<String>,
    pub grouping: bool,
    native: bool,
    multi: bool,
    released_definition: Option<String>,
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

pub(super) enum BranchFamilies<'a> {
    CheckNow(&'a mut HashSet<String>),
    // Validate poses now. Inspect peers and plan definition transfers once
    // against the combined file order in families::lift_many.
    MultiLift,
}

pub(super) fn measure_branch(
    doc: &Document,
    c: &Creation,
    world: Pose,
    depth: usize,
    budget: &std::cell::Cell<usize>,
    mut families: BranchFamilies<'_>,
    mut check: impl FnMut(&Object, &Mesh) -> Result<()>,
) -> Result<()> {
    hierarchy::measure(c, world, depth, budget, |row, pose| {
        let o = &row.object;
        if row.source_id().is_some() && row.container.is_none() {
            let mesh = match &mut families {
                BranchFamilies::MultiLift => {
                    let mesh = doc.check_occurrence_pose(row, pose)?;
                    if mesh.pictures().is_some() || mesh.has_hidden_elements() {
                        return fail("locked", "Keep hidden geometry and pictures in place.");
                    }
                    mesh
                }
                BranchFamilies::CheckNow(linked) => {
                    let mut remaining = budget.get();
                    let mesh = doc.check_occurrence(row, pose, linked, &mut remaining)?;
                    budget.set(remaining);
                    mesh
                }
            };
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
                if matches!(families, BranchFamilies::MultiLift)
                    && (!doc.loose(o, mesh) || Regroup::protected(mesh))
                {
                    return fail("locked", "Keep hidden, locked or protected members in place.");
                }
                check(o, mesh)?;
                Ok(Some(mesh.extent()))
            }
            _ => fail("placement", "Select ordinary independent groups."),
        }
    })?;
    Ok(())
}

// SetAttributes replaces each supplied row in full. Clone only changed
// rows to keep both face finishes, UV maps and independent edge paint.
fn layer_rows(
    mesh: &Mesh,
    elements: &[formo_api::Element],
    label: &Option<String>,
) -> Result<formo_api::MeshAttributes> {
    use formo_api::{EdgeAttributes, ElementKind, FaceAttributes, MeshAttributes};
    let old = mesh.attributes();
    let mut update = MeshAttributes::default();
    for e in elements {
        let i = e.index;
        match e.kind {
            ElementKind::Edge => {
                let previous = old.and_then(|a| {
                    a.edges
                        .binary_search_by_key(&i, |r| r.edge)
                        .ok()
                        .map(|n| &a.edges[n])
                });
                if previous.and_then(|r| r.layer.as_ref()) != label.as_ref() {
                    update.edges.push(EdgeAttributes {
                        edge: i,
                        layer: label.clone(),
                        ..previous.cloned().unwrap_or_default()
                    });
                }
            }
            ElementKind::Face => {
                let previous = old.and_then(|a| {
                    a.faces
                        .binary_search_by_key(&i, |r| r.face)
                        .ok()
                        .map(|n| &a.faces[n])
                });
                if previous.and_then(|r| r.layer.as_ref()) != label.as_ref() {
                    update.faces.push(FaceAttributes {
                        face: i,
                        layer: label.clone(),
                        ..previous.cloned().unwrap_or_default()
                    });
                }
            }
            ElementKind::Vertex => {
                return fail(
                    "selection",
                    "Select loose edges or faces to assign a layer.",
                );
            }
        }
    }
    update.edges.sort_unstable_by_key(|r| r.edge);
    update.faces.sort_unstable_by_key(|r| r.face);
    Ok(update)
}

pub(super) struct RegroupPick {
    guides: Box<[usize]>,
    dimensions: Box<[usize]>,
    labels: Box<[usize]>,
    kind: PickKind,
}

enum PickKind {
    // Rename + MakeComponent promotes a root in place. There is no created ID.
    Regroup { promoted: Option<String> },
    Ungroup(super::CopiedSelection),
    Lock { path: Box<[String]>, geometry: super::CopiedSelection },
    // Both definition commands preserve the original placement IDs.
    MakeUnique(super::CopiedSelection),
    Replace(super::CopiedSelection),
    AssignLayer {
        path: Box<[String]>,
        geometry: super::CopiedSelection,
    },
    ReferenceLayer(Box<[String]>),
}

impl RegroupPick {
    fn rows(
        &self,
        geometry: &super::CopiedSelection,
    ) -> (super::CopiedSelection, Vec<usize>, Vec<usize>, Vec<usize>) {
        (
            geometry.clone(),
            self.guides.to_vec(),
            self.dimensions.to_vec(),
            self.labels.to_vec(),
        )
    }
}

impl Document {
    /// Snapshot hint for multi-group release. Unknown dependencies block
    /// the whole gesture. The transaction rechecks the affected roots.
    pub fn protected_release_roots(&self) -> Option<HashSet<String>> {
        let mut roots = HashSet::new();
        data::visit_relocation_roots(self, &self.plugin_data, |id| {
            roots.insert(id);
            Ok(())
        })
        .ok()?;
        Some(roots)
    }

    /// Top-level workbench gesture. Guides stay outside the affected wrapper.
    /// Their storage indices are meaningful only in this transaction's history.
    pub fn execute_regroup_gesture(
        &mut self,
        request: formo_api::Request,
        guides: Vec<usize>,
    ) -> formo_api::Reply {
        self.execute_regroup_gesture_with_annotations(request, guides, Vec::new(), Vec::new())
    }

    /// Preserve companion rows when grouping, making a component or dissolving
    /// one wrapper. Only undo restores the original selection with these rows.
    pub fn execute_regroup_gesture_with_annotations(
        &mut self,
        request: formo_api::Request,
        guides: Vec<usize>,
        dimensions: Vec<usize>,
        labels: Vec<usize>,
    ) -> formo_api::Reply {
        let promoted = match self.check_regroup_pick(&request, &guides, &dimensions, &labels) {
            Ok(id) => id,
            Err(error) => return self.ctx.reply().failed(error),
        };
        let reply = self.execute_gesture(request);
        self.bind_pick(
            reply,
            PickKind::Regroup { promoted },
            guides,
            dimensions,
            labels,
        )
    }

    /// Explode ordinary root groups or one member group, retaining loose rows for undo.
    /// On apply and redo the usual release and weld receipts select the result.
    pub fn execute_ungroup_gesture(
        &mut self,
        request: formo_api::Request,
        geometry: super::CopiedSelection,
    ) -> formo_api::Reply {
        if let Err(error) = self.check_ungroup_pick(&request, &geometry) {
            return self.ctx.reply().failed(error);
        }
        let reply = self.execute_gesture(request);
        self.bind_pick(reply, PickKind::Ungroup(geometry), Vec::new(), Vec::new(), Vec::new())
    }

    fn check_ungroup_pick(
        &self,
        request: &formo_api::Request,
        geometry: &super::CopiedSelection,
    ) -> Result<()> {
        use formo_api::Step;
        if request.action != formo_api::Action::Apply
            || request.operation_id.is_some()
            || self.ctx.editing_group
            || request.base.as_deref() != Some(self.ctx.revision().as_str())
        {
            return fail(
                "conflict",
                "Select the current group and loose geometry again.",
            );
        }
        let steps = request.steps.as_slice();
        if !(1..=MAX_GROUP_MEMBERS).contains(&steps.len())
            || steps.len() != geometry.whole.len()
            || geometry.parts.is_empty()
        {
            return fail("selection", "Select groups with loose faces or edges.");
        }
        let path: &[String] = match steps {
            [Step::UngroupMember { id, path }]
                if !path.is_empty()
                    && path.len() <= hierarchy::MAX_DEPTH
                    && id == &geometry.whole[0] =>
            {
                path
            }
            _ if steps
                .iter()
                .zip(&geometry.whole)
                .all(|(step, selected)| matches!(step, Step::Ungroup { id } if id == selected)) =>
            {
                &[]
            }
            _ => return fail("selection", "Select the ordinary groups to explode again."),
        };
        let siblings = (!path.is_empty())
            .then(|| Self::sibling_index(self.pick_siblings(path)?))
            .transpose()?;
        self.check_geometry_pick(geometry, None, siblings.as_ref())?;
        if geometry
            .parts
            .values()
            .flatten()
            .any(|e| e.kind == formo_api::ElementKind::Vertex)
        {
            return fail(
                "selection",
                "Deselect individual vertices before exploding a group.",
            );
        }
        // Validate distinct owners before traversing their disjoint subtrees.
        for id in &geometry.whole {
            let group = self.pick_row(id, siblings.as_ref())?;
            if group.container.as_ref().is_none_or(|c| {
                c.source.is_some()
                    || c.text.is_some()
                    || c.terrain.is_some()
                    || c.children.is_empty()
            }) {
                return fail("selection", "Select an ordinary group.");
            }
            // Section cuts can hide a picture from the viewport. Check the
            // original leaves, including images stored in a shared definition.
            for row in hierarchy::walk(group.children()) {
                let mesh = row.mesh.as_ref().or_else(|| {
                    row.source_id()
                        .and_then(|id| self.nested.get(id))
                        .map(|record| &record.mesh)
                });
                if mesh.is_some_and(|mesh| mesh.pictures().is_some()) {
                    return fail(
                        "selection",
                        "Select the group containing pictures separately.",
                    );
                }
            }
        }
        Ok(())
    }

    /// Lock closed placements without promoting accompanying loose rows.
    /// Only this selection-bound workbench edit restores the mixed pick.
    pub fn execute_lock_gesture(
        &mut self,
        request: formo_api::Request,
        geometry: super::CopiedSelection,
    ) -> formo_api::Reply {
        let path = match self.check_lock_pick(&request, &geometry) {
            Ok(path) => path,
            Err(error) => return self.ctx.reply().failed(error),
        };
        let reply = self.execute_gesture(request);
        self.bind_pick(reply, PickKind::Lock { path, geometry }, Vec::new(), Vec::new(), Vec::new())
    }

    fn check_lock_pick(
        &self,
        request: &formo_api::Request,
        geometry: &super::CopiedSelection,
    ) -> Result<Box<[String]>> {
        use formo_api::{EditTargets, ElementKind, ObjectEdit, Step, Target};
        let invalid = || Failure::new("selection", "Select groups with loose edges or faces in one parent.");
        let [Step::EditObjects {
            targets: EditTargets::Items(items),
            edit: ObjectEdit::SetLocked { locked: true },
        }] = request.steps.as_slice() else {
            return Err(invalid());
        };
        if request.action != formo_api::Action::Apply || request.operation_id.is_some()
            || self.ctx.editing_group || request.base.as_deref() != Some(self.ctx.revision().as_str())
        {
            return fail("conflict", "Select the current groups and loose geometry again.");
        }
        if items.len() != geometry.whole.len() || geometry.parts.is_empty()
            || items.len() + geometry.parts.len() > formo_api::MAX_OBJECT_EDITS
        {
            return Err(invalid());
        }
        let route: Box<[String]> = match items.first() {
            Some(Target::Id { .. }) => Box::default(),
            Some(Target::Member { root_id, path }) if !path.is_empty()
                && path.len() <= hierarchy::MAX_DEPTH && items.len() <= formo_api::MAX_STEPS =>
            {
                std::iter::once(root_id).chain(&path[..path.len() - 1]).cloned().collect()
            }
            _ => return Err(invalid()),
        };
        let siblings = (!route.is_empty())
            .then(|| Self::sibling_index(self.pick_siblings(&route)?))
            .transpose()?;
        for (target, id) in items.iter().zip(&geometry.whole) {
            match (target, route.split_first()) {
                (Target::Id { id: selected }, None) if selected == id => {}
                (Target::Member { root_id, path }, Some((root, parent)))
                    if root_id == root && path.split_last() == Some((id, parent)) => {}
                _ => return Err(invalid()),
            }
            let row = self.pick_row(id, siblings.as_ref())?;
            // check_geometry_pick also accepts a whole loose mesh. A lock
            // from a mixed pick must never bind such a placement.
            if row.container.as_ref().map_or(row.source_id().is_none(), |group| {
                group.text.is_some() || group.terrain.is_some() || group.source.is_some()
            }) {
                return Err(invalid());
            }
        }
        self.check_geometry_pick(geometry, None, siblings.as_ref())?;
        if geometry.parts.values().flatten().any(|e| e.kind == ElementKind::Vertex) {
            return Err(invalid());
        }
        Ok(route)
    }

    fn bind_pick(
        &mut self,
        reply: formo_api::Reply,
        kind: PickKind,
        guides: Vec<usize>,
        dimensions: Vec<usize>,
        labels: Vec<usize>,
    ) -> formo_api::Reply {
        if let [event] = reply.events.as_slice() {
            if self.live_history_entry(event).is_some() {
                let entry = self.undo.back_mut().expect("committed workbench gesture");
                entry.regroup_pick = Some(Box::new(RegroupPick {
                    guides: guides.into_boxed_slice(),
                    dimensions: dimensions.into_boxed_slice(),
                    labels: labels.into_boxed_slice(),
                    kind,
                }));
            }
        }
        reply
    }

    /// Detach the selected top-level components without moving their
    /// companion rows. Only this native gesture retains the mixed pick.
    pub fn execute_make_unique_gesture(
        &mut self,
        request: formo_api::Request,
        geometry: super::CopiedSelection,
        guides: Vec<usize>,
        dimensions: Vec<usize>,
        labels: Vec<usize>,
    ) -> formo_api::Reply {
        if guides.is_empty() && dimensions.is_empty() && labels.is_empty() {
            return self.ctx.reply().failed(Failure::new(
                "selection",
                "Select a guide, dimension or leader with the components.",
            ));
        }
        if let Err(error) = self
            .check_unique_pick(&request, &geometry)
            .and_then(|_| self.check_retained_guides(&guides))
            .and_then(|_| self.check_retained_annotations(&dimensions, &labels))
        {
            return self.ctx.reply().failed(error);
        }
        let reply = self.execute_gesture(request);
        self.bind_pick(
            reply,
            PickKind::MakeUnique(geometry),
            guides,
            dimensions,
            labels,
        )
    }

    /// Give each selected direct component a private definition. Other
    /// siblings stay in the history selection and out of the edit.
    pub fn execute_make_unique_member_gesture(
        &mut self,
        request: formo_api::Request,
        geometry: super::CopiedSelection,
    ) -> formo_api::Reply {
        use crate::model::{dispatch_with, Access, GestureMode, RequestControl};
        use formo_api::{EventEntry, EventOrigin, EventSource};

        if let Err(error) = self.check_unique_member_pick(&request, &geometry) {
            return self.ctx.reply().failed(error);
        }
        let reply = if request.steps.len() == 1 {
            self.execute_gesture(request)
        } else {
            dispatch_with(
                self,
                Access::OWNER,
                request,
                EventOrigin::Model,
                &RequestControl::default(),
                &EventSource {
                    entry: EventEntry::Workbench,
                    plugin_command: None,
                },
                GestureMode::UniqueMembers,
                |_, _, _| Ok(false),
            )
            .unwrap_or_else(|error| self.ctx.reply().failed(error))
        };
        self.bind_pick(
            reply,
            PickKind::MakeUnique(geometry),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
    }

    fn check_unique_member_pick(
        &self,
        request: &formo_api::Request,
        geometry: &super::CopiedSelection,
    ) -> Result<()> {
        use formo_api::Step::MakeUniqueMember;
        let Some(MakeUniqueMember { path, .. }) = request.steps.first() else {
            return fail("selection", "Select shared components in this group.");
        };
        if request.action != formo_api::Action::Apply
            || request.operation_id.is_some()
            || request.steps.len() > formo_api::MAX_STEPS
            || self.ctx.editing_group
            || path.is_empty()
            || path.len() > hierarchy::MAX_DEPTH
        {
            return fail("scope", "Open an ordinary group.");
        }
        if request.base.as_deref() != Some(self.ctx.revision().as_str()) {
            return fail("conflict", "Select the current component instances again.");
        }
        let children = self.pick_siblings(path)?;
        let mut rows = children.iter();
        let mut targets = HashSet::with_capacity(request.steps.len());
        // Name suffixes depend on the model order. Walk the original children
        // once in that order, independently of the order of pointer clicks.
        for step in &request.steps {
            let MakeUniqueMember { path: parent, id, expected, .. } = step else {
                return fail("selection", "Select only component instances to detach.");
            };
            if parent != path || expected.path.split_last() != Some((id, path.as_slice())) {
                return fail("conflict", "Select the current component instances again.");
            }
            if !targets.insert(id) || !rows.any(|row| row.object.id == *id) {
                return fail("selection", "Select the current group members again.");
            }
        }
        self.check_geometry_pick(geometry, Some(targets), Some(&Self::sibling_index(children)?))
    }

    /// Replace only the selected component definitions. Keep companion
    /// occurrences, individual rows and annotations out of the model edit.
    #[allow(clippy::too_many_arguments)]
    pub fn replace_components_with_selection(
        &mut self,
        base: &str,
        ids: &[String],
        source: &str,
        geometry: super::CopiedSelection,
        guides: Vec<usize>,
        dimensions: Vec<usize>,
        labels: Vec<usize>,
    ) -> formo_api::Reply {
        if self.ctx.editing_group || ids.is_empty() || ids.len() > formo_api::MAX_STEPS {
            return self.ctx.reply().failed(Failure::new(
                "scope",
                "Select top-level components outside group editing.",
            ));
        }
        if base != self.ctx.revision() {
            return self.ctx.reply().failed(Failure::new(
                "conflict",
                "Select the current components again.",
            ));
        }
        let targets: HashSet<_> = ids.iter().collect();
        if targets.len() != ids.len()
            || geometry.whole.len() == ids.len()
                && geometry.parts.is_empty()
                && guides.is_empty()
                && dimensions.is_empty()
                && labels.is_empty()
        {
            return self.ctx.reply().failed(Failure::new(
                "selection",
                "Select each component once, along with its companion rows.",
            ));
        }
        if let Err(error) = self
            .check_geometry_pick(&geometry, Some(targets), None)
            .and_then(|_| self.check_retained_guides(&guides))
            .and_then(|_| self.check_retained_annotations(&dimensions, &labels))
            .and_then(|_| self.check_replacement_source(source))
        {
            return self.ctx.reply().failed(error);
        }
        let reply = self.replace_components(base, ids, source);
        self.bind_pick(
            reply,
            PickKind::Replace(geometry),
            guides,
            dimensions,
            labels,
        )
    }

    // A picture component has no selectable mesh rows. Guard live,
    // nested-only and unplaced sources before running the existing planner.
    fn check_replacement_source(&self, source: &str) -> Result<()> {
        let mesh = if let Some(&index) = self.index.get(source) {
            let owner = self.objects[index]
                .source_id()
                .ok_or_else(hierarchy::missing)?;
            self.local_mesh(owner)?
        } else if let Some(stored) = self.nested.get(source) {
            &stored.mesh
        } else {
            self.kept
                .iter()
                .find(|c| c.object.id == source)
                .and_then(|row| row.mesh.as_ref())
                .ok_or_else(hierarchy::missing)?
        };
        if mesh.pictures().is_some() {
            return fail("reference_image", "Choose a component without pictures.");
        }
        Ok(())
    }

    fn check_unique_pick(
        &self,
        request: &formo_api::Request,
        geometry: &super::CopiedSelection,
    ) -> Result<()> {
        use formo_api::{Action, EditTargets, ObjectEdit, Step, Target};
        let invalid = || {
            Failure::new(
                "selection",
                "Select the current top-level components and visible rows again.",
            )
        };
        if request.action != Action::Apply || self.ctx.editing_group {
            return fail("scope", "Make top-level components unique.");
        }
        if request.base.as_deref() != Some(self.ctx.revision().as_str()) {
            return fail("conflict", "Select the current components again.");
        }
        if request.steps.len() > formo_api::MAX_STEPS {
            return fail("limit", "Select fewer objects together.");
        }

        // The native name allocator may rename only a subset of the
        // detached occurrences. Never accept aliases or edits to siblings.
        let (steps, rename) = match request.steps.as_slice() {
            [
                steps @ ..,
                Step::EditObjects {
                    targets: EditTargets::Items(items),
                    edit: ObjectEdit::Rename { names },
                },
            ] if !items.is_empty() && items.len() == names.len() => (steps, items.as_slice()),
            steps => (steps, &[][..]),
        };
        let mut targets = HashSet::new();
        for step in steps {
            let Step::MakeUnique {
                target: Target::Id { id },
            } = step
            else {
                return Err(invalid());
            };
            if !targets.insert(id) {
                return Err(invalid());
            }
        }
        if targets.is_empty() || rename.len() > targets.len() {
            return Err(invalid());
        }
        let mut renamed = HashSet::new();
        for target in rename {
            let Target::Id { id } = target else {
                return Err(invalid());
            };
            if !targets.contains(id) || !renamed.insert(id) {
                return Err(invalid());
            }
        }
        self.check_geometry_pick(geometry, Some(targets), None)
    }

    fn pick_siblings(&self, path: &[String]) -> Result<&[Creation]> {
        let (children, family) = self.visibility_scope(path)?;
        if family {
            return fail("scope", "Open an ordinary group outside component editing.");
        }
        Ok(children)
    }

    fn sibling_index(children: &[Creation]) -> Result<HashMap<&str, &Creation>> {
        let mut rows = HashMap::with_capacity(children.len());
        for child in children {
            if rows.insert(child.object.id.as_str(), child).is_some() {
                return Err(hierarchy::ambiguous());
            }
        }
        Ok(rows)
    }

    // A missing sibling never falls back to another occurrence or a root
    // with the same local key.
    fn pick_row<'a>(
        &'a self,
        id: &str,
        siblings: Option<&HashMap<&str, &'a Creation>>,
    ) -> Result<&'a Creation> {
        match siblings {
            Some(rows) => rows.get(id).copied(),
            None => self.index.get(id).map(|&i| &self.objects[i]),
        }
        .ok_or_else(|| Failure::new("selection", "Select a current object in this editing context."))
    }

    // Resolve whole placements and original loose rows in the same revision.
    // Definition commands additionally require an exact component target set.
    pub(super) fn check_geometry_pick(
        &self,
        geometry: &super::CopiedSelection,
        mut component_targets: Option<HashSet<&String>>,
        siblings: Option<&HashMap<&str, &Creation>>,
    ) -> Result<()> {
        use formo_api::ElementKind;
        let invalid = || {
            Failure::new(
                "selection",
                "Select the current visible geometry again.",
            )
        };
        if geometry.whole.len() + geometry.parts.len() > formo_api::MAX_OBJECT_EDITS {
            return fail("limit", "Select fewer objects together.");
        }
        let member_definition = siblings.is_some() && component_targets.is_some();
        let mut whole = HashSet::new();
        for id in &geometry.whole {
            let row = self.pick_row(id, siblings)?;
            let o = &row.object;
            if !whole.insert(id)
                || !o.editable
                || o.hidden
                || o.locked
                || self
                    .ctx
                    .blocked_layers
                    .contains(o.layer.as_deref().unwrap_or(formo_api::DEFAULT_LAYER))
            {
                return Err(invalid());
            }
            if let Some(owner) = row.source_id() {
                if component_targets
                    .as_mut()
                    .is_some_and(|targets| !targets.remove(id))
                    || row.container.is_some()
                {
                    return Err(invalid());
                }
                let mesh = if siblings.is_some() {
                    &self.nested.get(owner).ok_or_else(hierarchy::missing)?.mesh
                } else {
                    self.local_mesh(owner)?
                };
                if mesh.pictures().is_some() {
                    return Err(invalid());
                }
            } else if let Some(mesh) = row.mesh.as_ref() {
                if !self.loose(o, mesh)
                    || mesh.has_hidden_elements()
                    || mesh.attributes().is_some_and(|a| {
                        a.edges.iter().any(|e| e.protected) || a.faces.iter().any(|f| f.protected)
                    })
                {
                    return Err(invalid());
                }
            } else if row.children().is_empty()
                || member_definition
                    && row
                        .container
                        .as_ref()
                        .is_some_and(|c| c.text.is_some() || c.terrain.is_some())
            {
                return Err(invalid());
            }
        }
        if component_targets.is_some_and(|targets| !targets.is_empty()) {
            return Err(invalid());
        }

        // Bound the retained selection like a topology batch.
        let mut left = 131_072usize;
        let mut seen = HashSet::new();
        for (id, elements) in &geometry.parts {
            let row = self.pick_row(id, siblings)?;
            if row.container.is_some() || row.source_id().is_some() {
                return Err(invalid());
            }
            let mesh = row
                .mesh
                .as_ref()
                .filter(|m| self.loose(&row.object, m))
                .ok_or_else(invalid)?;
            if whole.contains(id) || elements.is_empty() || elements.len() > left {
                return Err(invalid());
            }
            left -= elements.len();
            let wire = mesh.wire();
            let attrs = mesh.attributes();
            let protected_edge = |index: usize| {
                attrs.is_some_and(|a| {
                    a.edges
                        .binary_search_by_key(&index, |r| r.edge)
                        .is_ok_and(|i| a.edges[i].protected)
                })
            };
            // Endpoint picks use first-use ordinals, not wire point slots.
            // Resolve the order and eligible incident edges once per owner.
            // A face alone or a hidden/soft seam cannot supply a vertex hit.
            let mut order = Vec::new();
            let mut endpoints = Vec::new();
            if elements.iter().any(|e| e.kind == ElementKind::Vertex) {
                if member_definition {
                    return Err(invalid());
                }
                order = crate::model::profile::first_use(&wire).ok_or_else(invalid)?;
                endpoints.resize(wire.points.len(), false);
                for (i, &[a, b]) in wire.edges.iter().enumerate() {
                    if u16::try_from(i).is_ok() // viewport source_edge
                        && wire.flags(i) & 3 == 0
                        && !protected_edge(i)
                        && wire.points[a] != wire.points[b]
                    {
                        endpoints[a] = true;
                        endpoints[b] = true;
                    }
                }
            }
            seen.clear();
            for &e in elements {
                let valid = match e.kind {
                    ElementKind::Vertex => order.get(e.index).is_some_and(|&v| endpoints[v]),
                    ElementKind::Edge => {
                        e.index < wire.edges.len()
                            && wire.flags(e.index) & 2 == 0
                            && !protected_edge(e.index)
                    }
                    ElementKind::Face => {
                        e.index < wire.faces.len()
                            && !attrs.is_some_and(|a| {
                                a.faces
                                    .binary_search_by_key(&e.index, |r| r.face)
                                    .is_ok_and(|i| a.faces[i].hidden || a.faces[i].protected)
                            })
                    }
                };
                if !valid || !seen.insert(e) {
                    return Err(invalid());
                }
            }
        }
        Ok(())
    }

    // Only a fully selected loose child can omit its redundant corners
    // from a reviewed member removal. Other children keep normal point erasure.
    pub(super) fn check_member_corner_pick(
        &self,
        path: &[String],
        pick: &super::CopiedSelection,
        complete: &HashSet<&str>,
    ) -> Result<()> {
        let siblings = Self::sibling_index(self.pick_siblings(path)?)?;
        self.check_geometry_pick(pick, None, Some(&siblings))?;
        let mut matched = 0;
        for (id, elements) in &pick.parts {
            let vertices = elements.iter().filter(|e| e.kind == formo_api::ElementKind::Vertex).count();
            // The check above proved that every row is unique and in range
            // and that each vertex belongs to a pickable original edge.
            // All original edges therefore cover all these vertices.
            let row = siblings[id.as_str()];
            let local = row.mesh.as_ref().ok_or_else(hierarchy::missing)?.local();
            let projected = vertices > 0 && elements.len() - vertices == local.edges + local.faces;
            if projected != complete.contains(id.as_str()) {
                return fail("selection", "Review every complete member and its corners again.");
            }
            matched += usize::from(projected);
        }
        if matched != complete.len() {
            return fail("selection", "Review only members in the current selection.");
        }
        Ok(())
    }

    /// Assign a layer to a selection containing loose edges or faces.
    /// Whole placements keep placement semantics, even alongside loose rows.
    pub fn assign_selection_layer(
        &mut self,
        base: &str,
        geometry: super::CopiedSelection,
        layer: &str,
        create: bool,
    ) -> formo_api::Reply {
        let request = match self.selection_layer_request(base, &[], &geometry, layer, create, false) {
            Ok(request) => request,
            Err(error) => return self.ctx.reply().failed(error),
        };
        if request.steps.is_empty() {
            return self.ctx.reply();
        }
        let reply = self.execute_gesture(request);
        self.bind_pick(
            reply,
            PickKind::AssignLayer { path: Box::default(), geometry },
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
    }

    /// Assign only direct children of one ordinary open group. Whole
    /// components retain their definition, and partial edits require an
    /// independent source mesh at the observed occurrence.
    pub fn assign_member_selection_layer(
        &mut self,
        base: &str,
        path: &[String],
        geometry: super::CopiedSelection,
        layer: &str,
        create: bool,
    ) -> formo_api::Reply {
        if path.is_empty() || path.len() > hierarchy::MAX_DEPTH {
            return self.ctx.reply().failed(Failure::new("scope", "Open an ordinary group."));
        }
        let request = match self.selection_layer_request(base, path, &geometry, layer, create, false) {
            Ok(request) => request,
            Err(error) => return self.ctx.reply().failed(error),
        };
        if request.steps.is_empty() {
            return self.ctx.reply();
        }
        let reply = self.execute_member_layer_request(request, path, layer);
        self.bind_pick(
            reply,
            PickKind::AssignLayer { path: path.into(), geometry },
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
    }

    /// Assign drawing rows by their original storage indices. They may be the
    /// whole selection or accompany loose geometry and whole placements.
    pub fn assign_selection_layer_with_annotations(
        &mut self,
        base: &str,
        geometry: super::CopiedSelection,
        layer: &str,
        create: bool,
        guides: Vec<usize>,
        dimensions: Vec<usize>,
        labels: Vec<usize>,
    ) -> formo_api::Reply {
        use crate::model::{Access, GestureMode, RequestControl, batch, dimensions, leaders};
        use formo_api::{EventEntry, EventOrigin, EventSource};

        let request = match self.selection_layer_request(base, &[], &geometry, layer, create, true) {
            Ok(request) => request,
            Err(error) => return self.ctx.reply().failed(error),
        };
        if let Err(error) = self
            .check_retained_guides(&guides)
            .and_then(|_| self.check_retained_annotations(&dimensions, &labels))
        {
            return self.ctx.reply().failed(error);
        }
        if guides.is_empty() && dimensions.is_empty() && labels.is_empty()
            || [&guides, &dimensions, &labels]
                .iter()
                .any(|rows| rows.windows(2).any(|pair| pair[0] >= pair[1]))
        {
            return self.ctx.reply().failed(Failure::new(
                "selection",
                "Select guides, dimensions or labels in storage order.",
            ));
        }

        let reply = crate::model::dispatch_with(
            self,
            Access::OWNER,
            request,
            EventOrigin::Model,
            &RequestControl::default(),
            &EventSource {
                entry: EventEntry::Workbench,
                plugin_command: None,
            },
            GestureMode::DrawingLayer(layer),
            |doc, patch, _| {
                // Existing dimensions can store Layer 0 explicitly. Keep a
                // same-layer row byte-for-byte, including that representation.
                let changed = |old: &Option<String>| {
                    old.as_deref().unwrap_or(formo_api::DEFAULT_LAYER) != layer
                };
                let target = batch::layer_label(layer);
                for &i in &guides {
                    let row = &doc.guides[i];
                    if changed(&row.layer) {
                        let mut next = row.clone();
                        next.layer = target.clone();
                        patch.guide_moves.insert(i, next);
                    }
                }
                let dims: Vec<_> = dimensions
                    .iter()
                    .copied()
                    .filter(|&i| changed(&doc.dimensions[i].layer))
                    .map(|i| (i, target.clone()))
                    .collect();
                if !dims.is_empty() {
                    patch.dimension_edit = Some(dimensions::Change::Layers(dims));
                }
                let label_layers: Vec<_> = labels
                    .iter()
                    .copied()
                    .filter(|&i| changed(&doc.labels[i].layer))
                    .map(|i| (i, target.clone()))
                    .collect();
                if !label_layers.is_empty() {
                    patch.leader = Some(leaders::Change::Layers(label_layers));
                }
                patch.attribute_topics.layers = true;
                Ok(false)
            },
        )
        .unwrap_or_else(|error| self.ctx.reply().failed(error));
        self.bind_pick(
            reply,
            PickKind::AssignLayer { path: Box::default(), geometry },
            guides,
            dimensions,
            labels,
        )
    }

    /// Loose reference images are keyed by their original material names.
    /// Moving the placements between layers never edits the materials.
    pub fn assign_reference_layer(
        &mut self,
        base: &str,
        materials: Vec<String>,
        layer: &str,
        create: bool,
    ) -> formo_api::Reply {
        use crate::model::{Access, GestureMode, RequestControl};
        use formo_api::{EventEntry, EventOrigin, EventSource};

        let request = match self.drawing_layer_request(base, layer, create) {
            Ok(request) => request,
            Err(error) => return self.ctx.reply().failed(error),
        };
        let reply = crate::model::dispatch_with(
            self,
            Access::OWNER,
            request,
            EventOrigin::Model,
            &RequestControl::default(),
            &EventSource {
                entry: EventEntry::Workbench,
                plugin_command: None,
            },
            GestureMode::ReferenceLayer(layer, &materials),
            |_, _, _| Ok(false),
        )
        .unwrap_or_else(|error| self.ctx.reply().failed(error));
        if reply.events.is_empty() {
            return reply;
        }
        self.bind_pick(
            reply,
            PickKind::ReferenceLayer(materials.into_boxed_slice()),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
    }

    /// Preserve the user's selection order even when it differs from the
    /// stacking order, including selected pictures already on this layer.
    pub fn reference_layer_materials(
        &self,
        event: &formo_api::Event,
        path: &[String],
    ) -> Option<Vec<String>> {
        if !path.is_empty() {
            return None;
        }
        let pick = self.live_history_entry(event)?.regroup_pick.as_ref()?;
        let PickKind::ReferenceLayer(materials) = &pick.kind else {
            return None;
        };
        Some(materials.to_vec())
    }

    fn drawing_layer_request(
        &self,
        base: &str,
        layer: &str,
        create: bool,
    ) -> Result<formo_api::Request> {
        use formo_api::{Action, Request, Step};
        if base != self.ctx.revision() {
            return fail("conflict", "Select the current geometry again.");
        }
        if self.ctx.editing_group {
            return fail("scope", "Assign the layer at the top level.");
        }
        let name = crate::model::batch::name(layer.to_owned())?;
        match (self.layers.iter().find(|row| row.name == name), create) {
            (Some(_), true) => return fail("layer_exists", "Choose a new layer name."),
            (None, false) => return fail("missing_layer", "Choose an existing layer."),
            (Some(row), false) if !row.writable() => {
                return fail("layer", "Choose a visible, unlocked layer.");
            }
            _ => {}
        }
        let mut request = Request::new(Action::Apply);
        request.base = Some(base.to_owned());
        if create {
            request.steps.push(Step::DefineLayer { name });
        }
        Ok(request)
    }

    fn selection_layer_request(
        &self,
        base: &str,
        path: &[String],
        geometry: &super::CopiedSelection,
        layer: &str,
        create: bool,
        with_annotations: bool,
    ) -> Result<formo_api::Request> {
        use crate::model::{attributes, batch, topology};
        use formo_api::{EditTargets, ObjectEdit, Step, Target, TopologyEdit};
        let mut request = self.drawing_layer_request(base, layer, create)?;
        if !with_annotations && geometry.parts.is_empty() && (path.is_empty() || geometry.whole.is_empty()) {
            return fail("scope", "Select loose edges or faces in the current context.");
        }
        let siblings = (!path.is_empty())
            .then(|| Self::sibling_index(self.pick_siblings(path)?))
            .transpose()?;
        let siblings = siblings.as_ref();
        self.check_geometry_pick(geometry, None, siblings)?;
        let target = |id: &String| match path.split_first() {
            None => Target::Id { id: id.clone() },
            Some((root, parent)) => Target::Member {
                root_id: root.clone(),
                path: parent.iter().chain([id]).cloned().collect(),
            },
        };
        let label = batch::layer_label(layer);
        let mut items = Vec::new();
        for id in &geometry.whole {
            let row = self.pick_row(id, siblings)?;
            if row
                .container
                .as_ref()
                .is_some_and(|c| c.text.is_some() || c.terrain.is_some())
            {
                return fail("placement", "Select ordinary groups or components.");
            }
            if row.object.layer != label {
                items.push(target(id));
            }
        }

        let mut topology_left = 131_072usize;
        let mut bytes = attributes::BUDGET;
        for (id, elements) in &geometry.parts {
            let row = self.pick_row(id, siblings)?;
            let mesh = row.mesh.as_ref().ok_or_else(hierarchy::missing)?;
            let update = layer_rows(mesh, elements, &label)?;
            if update.is_empty() {
                continue;
            }
            if request.steps.len() >= formo_api::MAX_STEPS - usize::from(!items.is_empty()) {
                return fail("limit", "Assign a layer to fewer objects together.");
            }
            let snapshot = topology::Snapshot::new(mesh)?;
            topology::charge(&snapshot.graph, &mut topology_left)?;
            attributes::charge(
                &mut bytes,
                attributes::cost(
                    &update,
                    snapshot.graph.edges.len(),
                    snapshot.graph.faces.len(),
                )?,
            )?;
            let route = siblings.map(|_| path.iter().chain([id]).cloned().collect());
            let handle = topology::handle(&self.ctx.namespace, &row.object, route, snapshot.stamp());
            request.steps.push(Step::EditTopology {
                target: target(id),
                expected: Some(handle),
                scope: None,
                edit: TopologyEdit::SetAttributes { attributes: update },
            });
        }
        if !items.is_empty() {
            request.steps.push(Step::EditObjects {
                targets: EditTargets::Items(items),
                edit: ObjectEdit::AssignLayer {
                    layer: layer.to_owned(),
                },
            });
        }
        Ok(request)
    }

    /// Attribute changes preserve occurrence IDs and element ordinals.
    /// This also restores rows skipped because they already had the layer.
    pub fn selection_layer_rows(
        &self,
        event: &formo_api::Event,
        path: &[String],
    ) -> Option<super::CopiedSelection> {
        let (geometry, guides, dimensions, labels) =
            self.selection_layer_rows_with_annotations(event, path)?;
        (guides.is_empty() && dimensions.is_empty() && labels.is_empty()).then_some(geometry)
    }

    /// No drawing rows are inserted or removed by a layer change. The stored
    /// indices and geometry selection apply on both sides of the live event.
    pub fn selection_layer_rows_with_annotations(
        &self,
        event: &formo_api::Event,
        path: &[String],
    ) -> Option<(super::CopiedSelection, Vec<usize>, Vec<usize>, Vec<usize>)> {
        let pick = self.live_history_entry(event)?.regroup_pick.as_ref()?;
        let PickKind::AssignLayer { path: original, geometry } = &pick.kind else {
            return None;
        };
        (path == original.as_ref()).then(|| pick.rows(geometry))
    }

    /// Definition handoff changes ownership, never the selected occurrence
    /// IDs or the geometry of independent companions, on either history side.
    pub fn make_unique_rows_with_annotations(
        &self,
        event: &formo_api::Event,
        path: &[String],
    ) -> Option<(super::CopiedSelection, Vec<usize>, Vec<usize>, Vec<usize>)> {
        let entry = self.live_history_entry(event)?;
        if let Some(fork) = &entry.patch.container_fork {
            if !path.is_empty() {
                return None;
            }
            let mut selected = super::CopiedSelection::default();
            selected.whole.push(fork.target.clone());
            return Some((selected, Vec::new(), Vec::new(), Vec::new()));
        }
        if let Some(property) = &entry.patch.member_property {
            if property.path != path {
                return None;
            }
            let target = property.unique_id()?;
            if entry.regroup_pick.is_none() {
                // A legacy single detach has no retained pick. Never invent
                // a partial selection for a multiple detach.
                if property.values.len() != 1 {
                    return None;
                }
                let mut selected = super::CopiedSelection::default();
                selected.whole.push(target.clone());
                return Some((selected, Vec::new(), Vec::new(), Vec::new()));
            }
        } else if !path.is_empty() {
            return None;
        }
        let pick = entry.regroup_pick.as_ref()?;
        let PickKind::MakeUnique(geometry) = &pick.kind else {
            return None;
        };
        Some(pick.rows(geometry))
    }

    /// Replacement changes definitions, not the occurrence IDs or the
    /// observed indices of independent companions. Keep the original order.
    pub fn replacement_rows_with_annotations(
        &self,
        event: &formo_api::Event,
        path: &[String],
    ) -> Option<(super::CopiedSelection, Vec<usize>, Vec<usize>, Vec<usize>)> {
        if !path.is_empty() {
            return None;
        }
        let pick = self.live_history_entry(event)?.regroup_pick.as_ref()?;
        let PickKind::Replace(geometry) = &pick.kind else {
            return None;
        };
        Some(pick.rows(geometry))
    }

    fn check_regroup_pick(
        &self,
        request: &formo_api::Request,
        guides: &[usize],
        dimensions: &[usize],
        labels: &[usize],
    ) -> Result<Option<String>> {
        use formo_api::{Action, Step, Target, TopologyEdit::EraseElements};
        if request.action != Action::Apply || self.ctx.editing_group {
            return fail("scope", "Use a top-level workbench selection.");
        }
        // The normal dispatch gate additionally checks the exact aliases,
        // handles and detached rows before any component or group write.
        let promoted = match request.steps.as_slice() {
            [Step::Ungroup { id }]
                if !guides.is_empty() || !dimensions.is_empty() || !labels.is_empty() => {
                if request.base.as_deref() != Some(self.ctx.revision().as_str()) {
                    return fail("conflict", "Select the current group and companion rows again.");
                }
                if !self.is_container(id) || self.objects[self.index[id]].source_id().is_some() {
                    return fail("placement", "Select an ordinary top-level group with companions.");
                }
                // The native plan owns the original wrapper and the lift/weld
                // mapping. Never treat the wrapper as an in-place promotion.
                None
            }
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
                "Group, make a component or dissolve one selected group.",
            ),
        };
        self.check_retained_guides(guides)?;
        self.check_retained_annotations(dimensions, labels)?;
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

    /// Never restore only part of a selection containing annotations.
    pub fn regroup_rows(
        &self,
        event: &formo_api::Event,
        path: &[String],
    ) -> Option<(super::CopiedSelection, Vec<usize>)> {
        let (geometry, guides, dimensions, labels) =
            self.regroup_rows_with_annotations(event, path)?;
        (dimensions.is_empty() && labels.is_empty()).then_some((geometry, guides))
    }

    /// Selection for the live native regroup event, in its immediate parent.
    /// An unprovable weld clears selection instead of selecting the survivor.
    pub fn regroup_rows_with_annotations(
        &self,
        event: &formo_api::Event,
        path: &[String],
    ) -> Option<(super::CopiedSelection, Vec<usize>, Vec<usize>, Vec<usize>)> {
        let entry = self.live_history_entry(event)?;
        let undo = event.action == formo_api::Action::Undo;
        let receipt = &entry.receipt;
        let patch = &entry.patch;
        let mut rows = (
            super::CopiedSelection::default(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        let (selection, guides, dimensions, labels) = &mut rows;
        if let Some(pick) = &entry.regroup_pick {
            match &pick.kind {
                PickKind::Lock { path: parent, geometry } if parent.as_ref() == path => {
                    if undo {
                        return Some(pick.rows(geometry));
                    }
                    selection.parts.clone_from(&geometry.parts);
                    return Some(rows);
                }
                PickKind::Ungroup(original) => {
                    if patch.regroup.is_none()
                        || patch
                            .regroups()
                            .any(|g| !g.native || g.grouping || g.path != path)
                        || !patch.regroups().map(|g| &g.root.id).eq(&original.whole)
                    {
                        return None;
                    }
                    if undo {
                        return Some(pick.rows(original));
                    }
                }
                PickKind::Regroup { promoted } if path.is_empty() => {
                    if undo {
                        guides.extend_from_slice(&pick.guides);
                        dimensions.extend_from_slice(&pick.dimensions);
                        labels.extend_from_slice(&pick.labels);
                    }
                    if let Some(id) = promoted {
                        selection.whole.push(id.clone());
                        return Some(rows);
                    }
                }
                _ => return None,
            }
        }
        if let Some((edit, id)) = patch
            .member_edit
            .as_ref()
            .and_then(|edit| edit.component_id().map(|id| (edit, id)))
        {
            if edit.path != path {
                return None;
            }
            if undo {
                selection.parts.clone_from(patch.regroup_parts.as_deref()?);
            } else {
                selection.whole.push(id.clone());
            }
            return Some(rows);
        }
        if let Some(plan) = &patch.regroup {
            if !plan.native || plan.path != path {
                return None;
            }
            if plan.grouping != undo {
                selection
                    .whole
                    .extend(patch.regroups().map(|g| g.root.id.clone()));
                return Some(rows);
            }
            let joined = patch.joined.as_ref();
            if patch.regroup_parts.is_none()
                && (joined.is_some() || patch.regroups().any(|g| !g.weld.pairs.is_empty()))
            {
                return Some(Default::default());
            }
            let absorbed: HashSet<_> = patch
                .regroups()
                .flat_map(|g| g.weld.pairs.iter().map(|p| &p[0]))
                .chain(joined.into_iter().flat_map(|j| &j.ids))
                .collect();
            let parts = patch.regroup_parts.as_deref();
            selection.whole.extend(
                patch
                    .regroups()
                    .flat_map(|g| &g.members)
                    .filter(|id| {
                        !absorbed.contains(*id) && !parts.is_some_and(|p| p.contains_key(*id))
                    })
                    .cloned(),
            );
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
                return Some(rows);
            }
        }
        if let Some(parts) = &patch.regroup_parts {
            selection.parts.clone_from(parts);
        }
        Some(rows)
    }
}

impl Regroup {
    pub(super) fn plan(
        doc: &Document,
        path: Vec<String>,
        mut root: Object,
        ids: Option<Vec<String>>,
        parts: Vec<Creation>,
        allow_groups: bool,
        multi_budget: Option<&std::cell::Cell<usize>>,
        mut check: impl FnMut(&Object, &Mesh) -> Result<()>,
    ) -> Result<Self> {
        let grouping = ids.is_some();
        let multi = multi_budget.is_some();
        if multi && (!allow_groups || grouping || !path.is_empty()) {
            return fail("scope", "Select independent groups at the document root.");
        }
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

        // A shared copy retires a placement, not its shell definition.
        // Keep the actual owner for both directions of the journal entry.
        let released_definition = if allow_groups && !multi && !grouping && path.is_empty() {
            rows[position(&root.id)?]
                .container
                .as_ref()
                .and_then(|c| c.source.clone())
        } else {
            None
        };
        let released_component = released_definition.is_some();
        if released_component {
            doc.check_container_release(&root.id)?;
        }
        // Only a native, single root wrapper can carry a complete private
        // component subtree. Keep nested editing and multi-lift unchanged.
        let wraps_component = if allow_groups && !multi && path.is_empty() && !released_component {
            if let Some(ids) = &ids {
                let whole = ids
                    .iter()
                    .filter_map(|id| doc.index.get(id).map(|&i| &rows[i]));
                doc.check_shell_wrapper(&root, whole.chain(&parts))?
            } else {
                doc.check_shell_wrapper(&root, rows[position(&root.id)?].children().iter())?
            }
        } else {
            false
        };

        let mut nested = false;
        let mut linked = HashSet::new();
        let mut remaining = 65_536;
        let local_budget = std::cell::Cell::new(65_536);
        let budget = multi_budget.unwrap_or(&local_budget);
        let mut lifted = Vec::new();
        let mut members = Vec::new();
        let mut validate = |c: &Creation, parent: Option<Pose>| -> Result<()> {
            let occurrence = c.container.is_none() && c.source_id().is_some();
            if wraps_component && (c.container.is_none() || c.source_id().is_none()) {
                let Some(mesh) = c.mesh.as_ref().filter(|mesh| {
                    c.container.is_none() && doc.loose(&c.object, mesh) && !Self::protected(mesh)
                }) else {
                    return fail(
                        "placement",
                        "Select only editable loose geometry with this component.",
                    );
                };
                if let Some(parent) = parent {
                    parent.child(c.pose())?.placed(mesh.extent())?;
                }
            }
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
                if wraps_component {
                    // Both before and after, each leaf belongs to this same
                    // private shell. Its embedded mesh never needs a transfer.
                    hierarchy::measure(c, world, depth, budget, |row, pose| {
                        if row.container.is_some() {
                            return Ok(None);
                        }
                        let delta = world.orientation.apply(row.pose().origin);
                        if pose.exact_origin.is_some_and(|exact| exact != pose.origin)
                            || (0..3)
                                .any(|i| !super::display::placement_fits(world.origin[i], delta[i]))
                        {
                            return fail(
                                "precision",
                                "Keep the component leaves at their exact world placement.",
                            );
                        }
                        let mesh = doc.check_occurrence_pose(row, pose)?;
                        check(&row.object, mesh)?;
                        Ok(Some(mesh.extent()))
                    })?;
                } else if occurrence {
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
                    } else if released_component {
                        // The complete family was checked above. Transfer the
                        // leaf handle without opening or welding the instance.
                        linked.insert(c.source_id().ok_or_else(hierarchy::missing)?.to_owned());
                        doc.check_occurrence_pose(c, world)?
                    } else if multi {
                        // join_many checks all original peers once per source
                        // and resolves the combined file order before any lift.
                        doc.check_occurrence_pose(c, world)?
                    } else {
                        doc.check_occurrence(c, world, &mut linked, &mut remaining)?
                    };
                    if multi && (mesh.pictures().is_some() || mesh.has_hidden_elements()) {
                        return fail("locked", "Keep hidden geometry and pictures in place.");
                    }
                    if mesh.attributes().is_some_and(|a| {
                        a.faces.iter().any(|f| f.protected || f.hidden)
                            || a.edges.iter().any(|e| e.protected)
                    }) {
                        return fail("locked", "Keep protected component geometry in place.");
                    }
                    check(&c.object, mesh)?;
                } else {
                    let families = if multi {
                        BranchFamilies::MultiLift
                    } else {
                        BranchFamilies::CheckNow(&mut linked)
                    };
                    measure_branch(doc, c, world, depth, budget, families, &mut check)?;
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
                if wraps_component {
                    for part in &parts {
                        validate(part, None)?;
                    }
                }
                positions.sort_unstable();
                positions
            }
            None => {
                let first = position(&root.id)?;
                let group = &rows[first];
                if group.mesh.is_some()
                    || (group.source_id().is_some() && !released_component)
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
                if multi {
                    Self::check_plain_group(doc, group)?;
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
        // Multi-release checks the union of wrappers and affected peers.
        if !multi {
            data::check_relocation(doc, &doc.plugin_data, &selected)?;
        }

        if grouping && hierarchy::walk(&doc.objects).any(|c| c.object.id == root.id) {
            return Err(Failure::new("duplicate_id", "Group ID already in use."));
        }
        let slots = Slots(positions);
        let extra = root.child_count - members.len();
        // A native wrapper changes file order, not the identity of a rim.
        // For nested placements compare the actual tree during admission.
        let bind_curves = if allow_groups {
            // Multiple releases check file order once against the combined tree.
            multi
                || nested
                || !path.is_empty()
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
            multi,
            released_definition,
            nested,
            extracted: parts,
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
        self.transfers
            .iter()
            .flat_map(families::Transfer::visible)
            .chain(self.released_definition.as_deref())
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
            members: if self.multi
                || !self.path.is_empty()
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
        self.apply_placements(doc, forward);
        families::apply(doc, &self.transfers, forward);
    }

    fn apply_placements(&mut self, doc: &mut Document, forward: bool) {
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
    }
}
