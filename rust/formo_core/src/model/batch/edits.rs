// SPDX-License-Identifier: GPL-3.0-or-later
//! A set is resolved against the current recipe state before changing any
//! members. The normal single-placement path owns validation and writes.
use super::super::analysis;
use super::super::geometry::{translate, Orientation};
use super::{fail, layer_label, name, Batch, Failure, Host, Object, ObjectEdit, Outcome, Result};
use formo_api::{
    Axis, ClearanceTargets, EditTargets, PreviewTargets, PreviewView, RotationAxis,
    SelectionTargets,
};
use std::collections::HashSet;

fn at(index: usize, mut failure: Failure) -> Failure {
    failure.item = Some(index);
    failure
}

fn rotate<H: Host>(
    item: &mut Object,
    axis: RotationAxis,
    degrees: f64,
    pivot: Option<[f64; 3]>,
    scale: f64,
) -> Result<Option<[f64; 3]>> {
    let old = item
        .translation
        .ok_or_else(|| Failure::new("placement", "Select a supported placement to rotate."))?;
    if !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&degrees) {
        return fail(
            "rotation",
            "Use a finite angle within the signed 32-bit degree range.",
        );
    }
    if !H::RIGID_PLACEMENTS && (axis.cardinal().is_none() || degrees % 90. != 0.) {
        return fail(
            "rotation",
            "This host supports only quarter turns. Use a native document for other angles.",
        );
    }
    let turn = Orientation::about(axis, degrees)?;
    turn.after(Orientation::from(&*item)).write(item);
    if let Some(center) = pivot {
        let (stored, exact) = turn.pivoted(old, center.map(|v| v * scale))?;
        item.translation = Some(stored);
        // Carry actual rounding into the vertex/descendant check. Exact
        // permutations with no loss preserve headless local placements.
        return Ok((!turn.aligned() || stored != exact).then_some(exact));
    }
    Ok(None)
}

impl<H: Host> Batch<'_, H> {
    pub(super) fn edit_one(
        &mut self,
        before: Object,
        edit: &ObjectEdit,
        index: usize,
    ) -> Result<Outcome> {
        let object = self.stage_edit(before, edit, index)?.clone();
        Ok(Outcome::Object { object })
    }

    fn stage_edit(&mut self, before: Object, edit: &ObjectEdit, index: usize) -> Result<&Object> {
        if matches!(edit, ObjectEdit::Translate { .. } | ObjectEdit::Mirror { .. }
            | ObjectEdit::RotateZ { .. } | ObjectEdit::Rotate { .. })
        {
            let owner = before.prototype_id.as_deref().unwrap_or(&before.id);
            if let Some(images) = self.host.pictures(owner) {
                for image in images { self.writable_layer(&image.layer)?; }
            }
        }
        let mut after = before.clone();
        let scale = self.scale;
        match edit {
            ObjectEdit::Translate { delta } => {
                let old = before.translation.ok_or_else(|| {
                    Failure::new("placement", "Select a supported placement to move.")
                })?;
                let delta = delta.map(|v| v * scale);
                let stored = translate(old, delta)?;
                after.translation = Some(stored);
                let exact = std::array::from_fn(|i| old[i] + delta[i]);
                // An exact translation may be temporary in a batch. Verify
                // its projected labels and display on the final pose, as
                // for an exact axis permutation. Check lossy origins now.
                self.measure_at(&(&after).into(), (stored != exact).then_some(exact))?;
            }
            ObjectEdit::Mirror { axis, at } => {
                let old = before.translation.ok_or_else(|| {
                    Failure::new("placement", "Select a supported placement to mirror.")
                })?;
                // Rounding the plane first doubles its error at the reflected origin.
                let exact = if let Some(at) = at {
                    let mut pivot = old;
                    pivot[axis.index()] = at * scale;
                    let reflection = Orientation::default().reflected(*axis);
                    let (stored, destination) = reflection.pivoted(old, pivot)?;
                    after.translation = Some(stored);
                    (stored != destination).then_some(destination)
                } else {
                    None
                };
                let orientation = Orientation::from(&before).reflected(*axis);
                orientation.write(&mut after);
                self.measure_at(&(&after).into(), exact)?;
            }
            ObjectEdit::RotateZ { degrees, pivot } => {
                let exact = rotate::<H>(
                    &mut after,
                    Axis::Z.into(),
                    *degrees,
                    pivot.map(|[x, y]| [x, y, 0.]),
                    scale,
                )?;
                self.measure_at(&(&after).into(), exact)?;
            }
            ObjectEdit::Rotate {
                axis,
                degrees,
                pivot,
            } => {
                let exact = rotate::<H>(&mut after, *axis, *degrees, *pivot, scale)?;
                self.measure_at(&(&after).into(), exact)?;
            }
            // Single-object calls always start at zero. In an edit_objects
            // step, the resource is identical for every target and its
            // registry cannot change until the next step. Keep the first
            // lookup after checking the first object, preserving error order.
            ObjectEdit::AssignLayer { layer } => {
                if index == 0 {
                    self.writable_layer(layer)?;
                }
                after.layer = layer_label(layer);
            }
            ObjectEdit::ClearPaint => after.material = None,
            ObjectEdit::Paint { material } => {
                if index == 0 && self.material(material)?.is_none() {
                    return fail("missing_material", "Use an existing document material.");
                }
                after.material = Some(material.clone());
            }
            ObjectEdit::SetHidden { hidden } => after.hidden = *hidden,
            ObjectEdit::SetLocked { locked } => after.locked = *locked,
            ObjectEdit::Rename { names } => after.name = name(names[index].clone())?,
        }
        Ok(self.update(
            before,
            after,
            matches!(edit, ObjectEdit::Paint { .. } | ObjectEdit::ClearPaint),
        ))
    }

    /// Resolve one ordered selection against the current recipe, including
    /// newly created aliases and staged edits. Callers bound the count first.
    fn selected<T, const MAX: usize, const MIN: usize>(
        &mut self,
        targets: SelectionTargets<MAX, MIN>,
        complete_rows: usize,
        mut collect: impl FnMut(String, Option<&Object>) -> T,
    ) -> Result<Vec<T>> {
        let count = targets.requested_count();
        let mut rows = Vec::with_capacity(count);
        match targets {
            SelectionTargets::Items(items) => {
                for (index, target) in items.into_iter().enumerate() {
                    let id = self.id(target).map_err(|bad| at(index, bad))?;
                    rows.push(collect(id, None));
                }
            }
            SelectionTargets::Matching { filter, expected } => {
                let total = self.matching(&filter, complete_rows, |_, row, i| {
                    if i < expected {
                        rows.push(collect(row.id.to_owned(), row.complete));
                    }
                    Ok(())
                })?;
                if total != expected {
                    return Err(Failure::new(
                        "count_mismatch",
                        &format!(
                            "Expected {expected} objects, found {total}. Refresh the selection."
                        ),
                    ));
                }
            }
        }

        self.index_batch(count);
        Ok(rows)
    }

    pub(super) fn snap_points(
        &mut self,
        targets: PreviewTargets,
        points: Vec<[f64; 3]>,
        tolerance: f64,
        feature: Option<formo_api::SnapFeature>,
        include_hidden: bool,
        with_handles: bool,
    ) -> Result<Outcome> {
        if !(1..=formo_api::MAX_ANALYSES).contains(&targets.requested_count())
            || points.is_empty()
            || points.len() > self.snap_points_left
        {
            return fail(
                "limit",
                "Select 1 to 64 placements and snap up to 256 points per batch.",
            );
        }
        self.snap_points_left -= points.len();
        let probes = super::super::snap::Probes::new(points, tolerance, feature, self.scale)?;
        if with_handles {
            let (instances, definitions) = self.read_graphs(targets, None)?;
            return probes.snap_graphs(
                instances,
                &definitions,
                include_hidden,
                &mut self.snap_edges_left,
                self.control,
            );
        }
        let parts = self.map_selection(
            targets,
            "Each placement may occur only once per snap query.",
            |batch, object| {
                batch.analysis.reserve_object()?;
                let (total, edges) = batch.edge_page(&object, 0, batch.snap_edges_left)?;
                super::super::snap::charge_edges(&mut batch.snap_edges_left, total)?;
                Ok((
                    object.id,
                    edges
                        .into_iter()
                        .filter(|e| include_hidden || !e.hidden)
                        .map(Into::into)
                        .collect(),
                ))
            },
        )?;
        probes.snap(&parts, Vec::new(), self.control)
    }

    pub(super) fn cast_rays(
        &mut self,
        targets: PreviewTargets,
        rays: Vec<formo_api::ModelRay>,
        with_handles: bool,
    ) -> Result<Outcome> {
        if !(1..=formo_api::MAX_ANALYSES).contains(&targets.requested_count())
            || rays.is_empty()
            || rays.len() > self.ray_budget
        {
            return fail(
                "limit",
                "Select 1 to 64 placements and cast up to 256 rays per batch.",
            );
        }
        self.ray_budget -= rays.len();
        let (targets, parts) = if with_handles {
            self.project_surfaces(targets, true)?
        } else {
            let parts =
                self.selection(targets, "Each placement may occur only once per ray query.")?;
            (Vec::new(), parts)
        };
        let items = analysis::cast(&parts, rays, self.scale, with_handles, self.control)?;
        Ok(Outcome::RayHits { targets, items })
    }

    pub(super) fn render_selection(
        &mut self,
        targets: PreviewTargets,
        view: PreviewView,
        size: usize,
    ) -> Result<Outcome> {
        self.analysis.reserve_render(size)?;
        let count = targets.requested_count();
        if !(1..=formo_api::MAX_ANALYSES).contains(&count) {
            return fail("limit", "Preview 1 to 64 placements together.");
        }
        let parts = self.selection(targets, "Each placement may occur only once per preview.")?;
        analysis::render_selection(parts, view, size)
    }

    pub(super) fn check_clearances(
        &mut self,
        targets: ClearanceTargets,
        max_gap: f64,
        offset: usize,
        limit: usize,
    ) -> Result<Outcome> {
        if !(2..=formo_api::MAX_ANALYSES).contains(&targets.requested_count()) {
            return fail("limit", "Check 2 to 64 different solids.");
        }
        if !max_gap.is_finite() || max_gap < 0.0 {
            return fail("range", "Use a nonnegative finite maximum gap.");
        }
        let parts = self.selection(
            targets,
            "Each placement may occur only once per clearance check.",
        )?;
        analysis::check_clearances(parts, max_gap * self.scale, offset, limit, self.control)
    }

    fn selection<const MIN: usize>(
        &mut self,
        targets: SelectionTargets<{ formo_api::MAX_ANALYSES }, MIN>,
        duplicate: &str,
    ) -> Result<Vec<analysis::Located>> {
        self.map_selection(targets, duplicate, Self::locate_object)
    }

    pub(super) fn map_selection<const MAX: usize, const MIN: usize, T>(
        &mut self,
        targets: SelectionTargets<MAX, MIN>,
        duplicate: &str,
        mut project: impl FnMut(&mut Self, Object) -> Result<T>,
    ) -> Result<Vec<T>> {
        // A broad read needs every matched object anyway. Let the host
        // send complete pages instead of a second call for each match.
        // Sparse projections and changed definitions still use by_id.
        let count = targets.requested_count();
        let mut rows = match targets {
            SelectionTargets::Items(items)
                if items
                    .iter()
                    .any(|t| matches!(t, formo_api::Target::Member { .. })) =>
            {
                let mut rows = Vec::with_capacity(count);
                for (index, target) in items.into_iter().enumerate() {
                    let object = self.query_leaf(target).map_err(|bad| at(index, bad))?;
                    rows.push((object.id.clone(), Some(object)));
                }
                rows
            }
            other => self.selected(other, count, |id, object| (id, object.cloned()))?,
        };
        let mut seen = HashSet::with_capacity(rows.len());
        let mut parts = Vec::with_capacity(rows.len());
        for (index, (id, record)) in rows.iter_mut().enumerate() {
            self.control.check()?;
            if !seen.insert(id.as_str()) {
                return Err(at(index, Failure::new("duplicate_target", duplicate)));
            }
            let object = match record.take() {
                Some(item) => self.effective_object(item),
                None => self.by_id(id).map_err(|bad| at(index, bad))?,
            };
            parts.push(project(self, object).map_err(|bad| at(index, bad))?);
        }
        Ok(parts)
    }

    fn for_edit(&self, object: Object, edit: &ObjectEdit) -> Result<Object> {
        // Like the workbench, allow clearing the corresponding flag even
        // under a protected layer. Never clear another flag or the layer.
        let clearing = match edit {
            ObjectEdit::SetHidden { hidden: false } => {
                object.hidden || !self.can_edit_layer(object.layer.as_deref())
            }
            ObjectEdit::SetLocked { locked: false } => {
                object.locked || !self.can_edit_layer(object.layer.as_deref())
            }
            _ => false,
        };
        if clearing {
            return Ok(object);
        }
        Self::ensure_writable(self.effective_object(object))
    }

    pub(super) fn check_distinct_roots(&self, ids: &[String]) -> Result<()> {
        let mut unique = HashSet::with_capacity(ids.len());
        for (i, id) in ids.iter().enumerate() {
            self.control.check()?;
            if !unique.insert(id.as_str()) {
                return Err(at(
                    i,
                    Failure::new("duplicate_target", "Supply each ID once."),
                ));
            }
            self.writable(formo_api::Target::Id { id: id.clone() })
                .map_err(|e| at(i, e))?;
        }
        Ok(())
    }

    pub(super) fn group_objects(&mut self, ids: Vec<String>, name: String) -> Result<Outcome> {
        self.group_with_parts(ids, name, Vec::new())
    }

    pub(super) fn group_with_parts(
        &mut self,
        ids: Vec<String>,
        name: String,
        parts: Vec<crate::model::Creation>,
    ) -> Result<Outcome> {
        if ids.is_empty() || ids.len() + parts.len() > formo_api::MAX_GROUP_MEMBERS {
            return fail("limit", "Group between 1 and 255 independent objects.");
        }
        self.check_distinct_roots(&ids)?;
        let mut id = self.new_root_id(None)?;
        if self.dry_run {
            // Size admission also charges the parent in every redirected anchor.
            id = format!("{id:0<32}");
        }
        let mut root = self.placement_record(id, Some(name), [0.; 3], "", None)?;
        root.child_count = ids.len() + parts.len();
        self.regroup(Vec::new(), root, Some(ids), parts)
    }

    pub(super) fn ungroup(&mut self, id: String) -> Result<Outcome> {
        let root = self.writable(formo_api::Target::Id { id })?;
        if self.multi_ungroup_budget.is_some() {
            let mut count = root.child_count;
            for plan in self.patch.regroups() {
                if plan.root.id == root.id {
                    return fail("duplicate_target", "Select each group only once.");
                }
                count += plan.members.len();
            }
            if count > formo_api::MAX_GROUP_MEMBERS {
                return fail("limit", "Dissolve at most 255 members together.");
            }
        }
        self.regroup(Vec::new(), root, None, Vec::new())
    }

    pub(super) fn regroup(
        &mut self,
        path: Vec<String>,
        root: Object,
        ids: Option<Vec<String>>,
        parts: Vec<crate::model::Creation>,
    ) -> Result<Outcome> {
        let plan = self.host.plan_regroup(
            path,
            root,
            ids,
            parts,
            self.regroup_containers,
            self.multi_ungroup_budget.as_ref(),
            |item, mesh| {
                self.control.check()?;
                if !self.allowed(&item.into()) {
                    return fail(
                        "locked",
                        "Keep hidden, locked or protected members in place.",
                    );
                }
                self.check_mesh_labels(mesh)
            },
        )?;
        let result = Outcome::Reparented {
            parent: plan.parent_change(),
            ids: plan.members.clone(),
        };
        self.patch.attribute_topics.layers |= plan.root.layer.is_some();
        self.patch.attribute_topics.materials |= plan.root.material.is_some();
        if self.multi_ungroup_budget.is_some() && self.patch.regroup.is_some() {
            self.patch.additional_regroups.push(plan);
        } else {
            self.patch.regroup = Some(Box::new(plan));
        }
        Ok(result)
    }

    pub(super) fn remove_objects(&mut self, ids: Vec<String>) -> Result<Outcome> {
        if ids.is_empty() || ids.len() > formo_api::MAX_REMOVALS {
            return fail("limit", "Confirm between 1 and 255 top-level object IDs.");
        }
        self.check_distinct_roots(&ids)?;
        let removal = self.host.plan_removal(
            ids,
            self.remove_groups.as_deref(),
            self.patch.dimension_edit.as_ref(),
            |mesh| self.check_mesh_labels(mesh),
        )?;
        self.patch.attribute_topics.include(removal.topics);
        let ids = removal.ids.clone();
        self.patch.removal = Some(Box::new(removal));
        Ok(Outcome::Removed { ids })
    }

    pub(super) fn edit_objects(
        &mut self,
        targets: EditTargets,
        edit: ObjectEdit,
    ) -> Result<Outcome> {
        let count = targets.requested_count();
        self.reserve_edits(count)?;
        if matches!(&edit, ObjectEdit::Rename { names } if names.len() != count) {
            return fail("names", "Supply one name per selected object.");
        }

        // A broad flag selection can consume the same complete pages as
        // a read. Sparse projections and changed definitions resolve by ID.
        let flags = matches!(
            edit,
            ObjectEdit::SetHidden { .. } | ObjectEdit::SetLocked { .. }
        );
        let limit = if flags { count } else { 0 };
        let mut rows = self.selected(targets, limit, |id, item| (id, item.cloned()))?;
        let mut seen = HashSet::with_capacity(count);
        for (index, (id, record)) in rows.iter_mut().enumerate() {
            self.control.check()?;
            if !seen.insert(id.as_str()) {
                return Err(at(
                    index,
                    Failure::new(
                        "duplicate_target",
                        "Each placement may occur only once per edit step.",
                    ),
                ));
            }
            let object = match record.take() {
                Some(item) => item,
                None => self.raw_object(id).map_err(|bad| at(index, bad))?,
            };
            let before = self.for_edit(object, &edit).map_err(|bad| at(index, bad))?;
            self.stage_edit(before, &edit, index)
                .map_err(|bad| at(index, bad))?;
        }
        Ok(Outcome::Edited {
            count,
            first_id: rows[0].0.clone(),
            last_id: rows[count - 1].0.clone(),
        })
    }
}
