// SPDX-License-Identifier: GPL-3.0-or-later
//! A set is resolved against the current recipe state before changing any
//! members. The normal single-placement path owns validation and writes.
use super::super::analysis;
use super::super::geometry::{coordinate, translate, Orientation};
use super::{fail, layer_label, name, Batch, Failure, Host, Object, ObjectEdit, Outcome, Result};
use formo_api::{
    Axis, ClearanceTargets, EditTargets, PreviewTargets, PreviewView, SelectionTargets,
};
use std::collections::HashSet;

fn at(index: usize, mut failure: Failure) -> Failure {
    failure.item = Some(index);
    failure
}

fn rotate(
    item: &mut Object,
    axis: Axis,
    degrees: i32,
    pivot: Option<[f64; 3]>,
    scale: f64,
) -> Result<()> {
    let old = item.translation.ok_or_else(|| {
        Failure::new(
            "placement",
            "Only supported axis-aligned placements can be rotated.",
        )
    })?;
    if degrees % 90 != 0 {
        return fail("rotation", "Use an integral multiple of 90 degrees.");
    }
    let turn = Orientation::turn(axis, degrees.rem_euclid(360) as u16);
    turn.after(Orientation::from(&*item)).write(item);
    if let Some(center) = pivot {
        item.translation = Some(turn.pivoted(old, center.map(|v| v * scale))?);
    }
    Ok(())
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
        let mut after = before.clone();
        let scale = self.scale;
        match edit {
            ObjectEdit::Translate { delta } => {
                let old = before.translation.ok_or_else(|| {
                    Failure::new(
                        "placement",
                        "Only supported axis-aligned placements can be moved.",
                    )
                })?;
                after.translation = Some(translate(old, delta.map(|v| v * scale))?);
                self.measure(&after)?;
            }
            ObjectEdit::Mirror { axis, at } => {
                let old = before.translation.ok_or_else(|| {
                    Failure::new(
                        "placement",
                        "Only supported axis-aligned placements can be mirrored.",
                    )
                })?;
                if let Some(at) = at {
                    let dim = axis.index();
                    let mut delta = [0.; 3];
                    delta[dim] = 2. * (coordinate(at * scale)? - old[dim]);
                    after.translation = Some(translate(old, delta)?);
                }
                let orientation = Orientation::from(&before).reflected(*axis);
                orientation.write(&mut after);
                self.measure(&after)?;
            }
            ObjectEdit::RotateZ { degrees, pivot } => {
                rotate(
                    &mut after,
                    Axis::Z,
                    *degrees,
                    pivot.map(|[x, y]| [x, y, 0.]),
                    scale,
                )?;
                self.measure(&after)?;
            }
            ObjectEdit::Rotate {
                axis,
                degrees,
                pivot,
            } => {
                rotate(&mut after, *axis, *degrees, *pivot, scale)?;
                self.measure(&after)?;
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
        Ok(self.update(before, after, matches!(edit, ObjectEdit::Paint { .. })))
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
        let parts = self.map_selection(
            targets,
            "Each placement may occur only once per snap query.",
            |batch, object| {
                batch.analysis.reserve_object()?;
                let (total, mut edges) = batch.edge_page(&object, 0, batch.snap_edges_left)?;
                if total > batch.snap_edges_left {
                    return fail(
                        "limit",
                        "Snap to at most 32768 edges per batch, including hidden edges.",
                    );
                }
                batch.snap_edges_left -= total;
                if !include_hidden {
                    edges.retain(|edge| !edge.hidden);
                }
                Ok((object.id, edges))
            },
        )?;
        Ok(probes.snap(&parts))
    }

    pub(super) fn cast_rays(
        &mut self,
        targets: PreviewTargets,
        rays: Vec<formo_api::ModelRay>,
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
        let parts = self.selection(targets, "Each placement may occur only once per ray query.")?;
        analysis::cast(parts, rays, self.scale)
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
        analysis::check_clearances(parts, max_gap * self.scale, offset, limit)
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

    pub(super) fn edit_objects(
        &mut self,
        targets: EditTargets,
        edit: ObjectEdit,
    ) -> Result<Outcome> {
        let count = targets.requested_count();
        if count == 0 || count > self.edit_budget {
            return fail(
                "limit",
                "Select at least one object and edit at most 8192 batch targets per recipe.",
            );
        }
        self.edit_budget -= count;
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
