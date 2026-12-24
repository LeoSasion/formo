// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

impl Geometry {
    pub(super) fn bevel_hit(
        &self,
        cursor: CursorProjection,
        vertices: bool,
    ) -> Option<BevelTarget> {
        let hit = self.linked_hit(cursor, InferenceOptions::default())?;
        let edge = hit.source.edge?;
        let [a, b] = self.pick_edge(edge);
        let point = glam::DVec3::from(self.resolve_pick(hit).position);
        let BoundaryPick::Linked(id, grip) = self.pick_element(cursor, &[], hit, true)? else {
            return None;
        };
        if !vertices && grip.kind != "edge" {
            return None;
        }
        Some(BevelTarget {
            id,
            original: Some(usize::from(edge.source_edge?)),
            end: vertices
                .then(|| usize::from(point.distance_squared(b) < point.distance_squared(a))),
        })
    }
}

impl Viewport {
    pub(crate) fn bevel_size(
        &self,
        pointer: Pos2,
        targets: &[BevelTarget],
        vertices: bool,
    ) -> Option<f64> {
        let frame = self.camera.frame(self.last_rect, self.geometry.bounds);
        let ray = frame.ray(self.last_rect, pointer);
        let hit = self.geometry.surface_at(ray);
        targets
            .iter()
            .filter_map(|target| {
                let [a, b] = self
                    .copy_source(&target.id)?
                    .edge(target.original?)?
                    .map(glam::DVec3::from);
                let p = hit
                    .or_else(|| ray.plane(a.as_vec3(), ray.direction))?
                    .as_dvec3();
                let d = if vertices {
                    match target.end {
                        Some(0) => p.distance(a),
                        Some(_) => p.distance(b),
                        None => p.distance(a).min(p.distance(b)),
                    }
                } else {
                    (p - a).cross((b - a).normalize_or_zero()).length()
                };
                (d.is_finite() && d > 0.0001).then_some(d)
            })
            .min_by(f64::total_cmp)
    }
}
