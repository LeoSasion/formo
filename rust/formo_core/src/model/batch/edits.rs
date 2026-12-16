// SPDX-License-Identifier: GPL-3.0-or-later
//! A set is resolved against the current recipe state before changing any
//! members. The normal single-placement path owns validation and writes.
use super::super::geometry::{coordinate, pivoted, translate, Orientation};
use super::{fail, layer_label, name, Batch, Failure, Host, Object, ObjectEdit, Outcome, Result};
use formo_api::{EditTargets, MirrorAxis};
use std::collections::HashSet;

fn at(index: usize, mut failure: Failure) -> Failure {
    failure.item = Some(index);
    failure
}

impl<H: Host> Batch<'_, H> {
    pub(super) fn edit_one(
        &mut self,
        before: Object,
        edit: &ObjectEdit,
        index: usize,
    ) -> Result<Outcome> {
        let mut after = before.clone();
        let scale = self.scale;
        match edit {
            ObjectEdit::Translate { delta } => {
                let old = before.translation.ok_or_else(|| {
                    Failure::new(
                        "placement",
                        "Only supported upright leaf placements can be moved.",
                    )
                })?;
                after.translation = Some(translate(old, delta.map(|v| v * scale))?);
                self.measure(&after)?;
            }
            ObjectEdit::Mirror { axis, at } => {
                let old = before.translation.ok_or_else(|| {
                    Failure::new(
                        "placement",
                        "Only supported upright leaf placements can be mirrored.",
                    )
                })?;
                if let Some(at) = at {
                    let dim = match axis {
                        MirrorAxis::X => 0,
                        MirrorAxis::Y => 1,
                    };
                    let mut delta = [0.; 3];
                    delta[dim] = 2. * (coordinate(at * scale)? - old[dim]);
                    after.translation = Some(translate(old, delta)?);
                }
                let orientation = Orientation::from(&before).reflected(*axis);
                after.rotation_z = orientation.degrees;
                after.mirrored = orientation.mirrored;
                self.measure(&after)?;
            }
            ObjectEdit::RotateZ { degrees, pivot } => {
                let old = before.translation.ok_or_else(|| {
                    Failure::new(
                        "placement",
                        "Only supported upright leaf placements can be rotated.",
                    )
                })?;
                if degrees % 90 != 0 {
                    return fail("rotation", "Use an integral multiple of 90 degrees.");
                }
                let turn = degrees.rem_euclid(360) as u16;
                after.rotation_z = (before.rotation_z + turn) % 360;
                if let Some(center) = pivot {
                    after.translation = Some(pivoted(old, turn, center.map(|v| v * scale))?);
                }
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
            ObjectEdit::Rename { names } => after.name = name(names[index].clone())?,
        }
        Ok(self.update(before, after, matches!(edit, ObjectEdit::Paint { .. })))
    }

    pub(super) fn edit_objects(
        &mut self,
        targets: EditTargets,
        edit: ObjectEdit,
    ) -> Result<Outcome> {
        let count = match &targets {
            EditTargets::Items(items) => items.len(),
            EditTargets::Matching { expected, .. } => *expected,
        };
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

        let mut ids = Vec::with_capacity(count);
        match targets {
            EditTargets::Items(items) => {
                for (index, target) in items.into_iter().enumerate() {
                    ids.push(self.id(target).map_err(|bad| at(index, bad))?);
                }
            }
            EditTargets::Matching { filter, expected } => {
                let total = self.matching(&filter, 0, |_, row, i| {
                    if i < expected {
                        ids.push(row.id.to_owned());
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
        let mut seen = HashSet::with_capacity(count);
        for (index, id) in ids.iter().enumerate() {
            if !seen.insert(id.as_str()) {
                return Err(at(
                    index,
                    Failure::new(
                        "duplicate_target",
                        "Each placement may occur only once per edit step.",
                    ),
                ));
            }
            self.by_id(id)
                .and_then(Self::ensure_writable)
                .and_then(|before| self.edit_one(before, &edit, index))
                .map_err(|bad| at(index, bad))?;
        }
        Ok(Outcome::Edited {
            count,
            first_id: ids[0].clone(),
            last_id: ids[count - 1].clone(),
        })
    }
}
