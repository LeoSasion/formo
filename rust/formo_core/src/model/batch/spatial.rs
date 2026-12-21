// SPDX-License-Identifier: GPL-3.0-or-later
//! Resolve current leaf placements once for all probes, including staged
//! edits and explicit member paths. The editable graph is optional.
use super::super::{analysis, topology};
use super::{fail, Batch, Host, Outcome, Result};
use formo_api::{ModelRay, PreviewTargets, SurfaceTarget, MAX_ANALYSES};
use std::collections::HashMap;

impl<H: Host> Batch<'_, H> {
    fn surface_selection(
        &mut self,
        targets: PreviewTargets,
        with_handles: bool,
        count: usize,
        limit: usize,
    ) -> Result<(Vec<SurfaceTarget>, Vec<analysis::Located>)> {
        if !(1..=MAX_ANALYSES).contains(&targets.requested_count())
            || count == 0
            || count > self.ray_budget
            || !(1..=64).contains(&limit)
            || count * limit > self.surface_hits_left
        {
            return fail("limit","Use 1 to 64 placements, 1 to 64 results per probe, up to 256 rays or surface probes and 1024 requested hits per batch.");
        }
        self.ray_budget -= count;
        self.surface_hits_left -= count * limit;
        self.project_surfaces(targets, with_handles)
    }

    pub(super) fn feature_reports(
        &mut self,
        targets: PreviewTargets,
        with_handles: bool,
    ) -> Result<Outcome> {
        if !(1..=MAX_ANALYSES).contains(&targets.requested_count()) {
            return fail("limit", "Select 1 to 64 placements for feature reports.");
        }
        let (targets, parts) = self.project_surfaces(targets, with_handles)?;
        let items = parts
            .into_iter()
            .enumerate()
            .map(|(i, part)| {
                self.control.check()?;
                part.feature_report().map_err(|mut error| {
                    error.item = Some(i);
                    error
                })
            })
            .collect::<Result<_>>()?;
        Ok(Outcome::FeatureReports { targets, items })
    }

    pub(super) fn project_surfaces(
        &mut self,
        targets: PreviewTargets,
        with_handles: bool,
    ) -> Result<(Vec<SurfaceTarget>, Vec<analysis::Located>)> {
        let mut table = Vec::with_capacity(targets.requested_count());
        let mut stamps = HashMap::<String, String>::new();
        let parts = self.map_occurrences(
            targets,
            "Select each surface placement once.",
            |batch, object, path| {
                let stamp = if with_handles {
                    let key = object.prototype_id.as_ref().unwrap_or(&object.id);
                    Some(if let Some(stamp) = stamps.get(key) {
                        stamp.clone()
                    } else {
                        let stamp = batch.surface_stamp(key)?;
                        stamps.insert(key.clone(), stamp.clone());
                        stamp
                    })
                } else {
                    None
                };
                table.push(topology::surface_target(
                    &batch.host.context().namespace,
                    &object,
                    path,
                    stamp,
                ));
                batch.locate_object(object)
            },
        )?;
        Ok((table, parts))
    }

    pub(super) fn trace_rays(
        &mut self,
        targets: PreviewTargets,
        rays: Vec<ModelRay>,
        limit: usize,
        with_handles: bool,
    ) -> Result<Outcome> {
        let (targets, parts) = self.surface_selection(targets, with_handles, rays.len(), limit)?;
        let items = analysis::trace(&parts, rays, self.scale, limit, self.control)?;
        Ok(Outcome::RayStacks { targets, items })
    }

    pub(super) fn classify_points(
        &mut self,
        targets: PreviewTargets,
        points: Vec<[f64; 3]>,
        tolerance: Option<f64>,
        with_handles: bool,
    ) -> Result<Outcome> {
        let tolerance_m = tolerance.map_or(1e-9, |v| v * self.scale);
        if !(0.0..=1e9).contains(&tolerance_m) {
            return fail(
                "tolerance",
                "Use a finite, nonnegative boundary tolerance in model range.",
            );
        }
        let size = targets.requested_count();
        let (targets, parts) = self.surface_selection(targets, with_handles, points.len(), size)?;
        let items = analysis::classify(
            &parts,
            points,
            self.scale,
            tolerance_m,
            &mut self.classification_work,
            self.control,
        )?;
        Ok(Outcome::PointClasses {
            targets,
            tolerance_m,
            items,
        })
    }

    pub(super) fn nearest_surfaces(
        &mut self,
        targets: PreviewTargets,
        points: Vec<[f64; 3]>,
        max_distance: Option<f64>,
        with_handles: bool,
    ) -> Result<Outcome> {
        let (targets, parts) = self.surface_selection(targets, with_handles, points.len(), 1)?;
        let items = analysis::nearest(&parts, points, self.scale, max_distance, self.control)?;
        Ok(Outcome::NearestSurfaces { targets, items })
    }
}
