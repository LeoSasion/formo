// SPDX-License-Identifier: GPL-3.0-or-later
//! Quantities are additive per placement, including overlapping instances.
//! Share only the inspect result, never the placed bounds or addition order.
use super::super::geometry::{accumulate, empty_measurement};
use super::{fail, Batch, Host, Orientation, Outcome, Result};
use formo_api::EditTargets;
use std::collections::HashMap;

impl<H: Host> Batch<'_, H> {
    pub(super) fn summarize(&mut self, targets: EditTargets) -> Result<Outcome> {
        let placements = targets.requested_count();
        if placements == 0 || placements > self.summary_budget {
            return fail("limit", "Summarize 1 to 8192 placements per recipe.");
        }
        self.summary_budget -= placements;
        let mut geometry = empty_measurement();
        let (mut solids, mut area_m2, mut volume) = (0, 0.0_f64, 0.0_f64);
        // Scope this map to a single step. Edits between two summaries
        // can replace the mesh or change which object owns a definition.
        let mut sources = HashMap::<String, HashMap<Orientation, _>>::new();
        self.map_selection(
            targets,
            "A summary must use distinct placements.",
            |batch, object| {
                let owner = object.prototype_id.as_ref().unwrap_or(&object.id);
                let variants = sources.entry(owner.clone()).or_default();
                let orientation = Orientation::from(&object);
                let (area, solid) = if let Some(&known) = variants.get(&orientation) {
                    known
                } else {
                    let values = batch.locate_object(object.clone())?.quantities();
                    variants.insert(orientation, values);
                    values
                };
                accumulate(&mut geometry, batch.measure(&object)?)?;
                area_m2 += area;
                if let Some(v) = solid {
                    solids += 1;
                    volume += v;
                }
                if !area_m2.is_finite() || !volume.is_finite() {
                    return fail("range", "The selected quantities exceed model precision.");
                }
                Ok(())
            },
        )?;
        Ok(Outcome::Summary {
            placements,
            sources: sources.len(),
            geometry,
            solids,
            area_m2,
            volume_m3: (solids == placements).then_some(volume),
        })
    }
}
