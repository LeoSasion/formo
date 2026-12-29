// SPDX-License-Identifier: GPL-3.0-or-later
//! Positive local scaling around a fraction of the model bounds or a world point.
//! Never re-project the f32 viewport cage into a translated or oblique frame.
use super::{
    coordinate, fail, point, Mesh, Orientation, Point, Result, WireMesh, DISPLAY_TOLERANCE_M,
};
use crate::model::topology;
use formo_api::{Failure, Object};
use std::array::from_fn;

pub(in crate::model) enum ScalePivot {
    Anchor(Point),
    World(Point),
    LocalOrigin,
}

pub(in crate::model) fn extend_scale_bounds(bounds: &mut [Point; 2], p: Point) {
    for i in 0..3 {
        bounds[0][i] = bounds[0][i].min(p[i]);
        bounds[1][i] = bounds[1][i].max(p[i]);
    }
}

fn resized(p: Point, factors: Point) -> Point {
    from_fn(|i| p[i] * factors[i])
}

fn verify(
    before: &WireMesh,
    after: &WireMesh,
    factors: Point,
    frame: Orientation,
    exact: Point,
    stored: Point,
) -> Result<()> {
    if before.edges != after.edges
        || before.faces != after.faces
        || before.holes != after.holes
        || before.edge_roles != after.edge_roles
        || before.points.len() != after.points.len()
    {
        return fail(
            "protected_mesh",
            "Cannot preserve the original element order.",
        );
    }
    for (i, factor) in factors.into_iter().enumerate() {
        let span = |mesh: &WireMesh| mesh.bounds[1][i] - mesh.bounds[0][i];
        if factor == 1. {
            continue;
        }
        if span(after) <= 0. || span(after).total_cmp(&span(before)) != factor.total_cmp(&1.) {
            return fail(
                "precision",
                "Cannot preserve the scaled extent at model precision.",
            );
        }
        // Positive scaling is monotone. Two different local planes can
        // nevertheless round onto the same stored coordinate inside a box.
        let mut planes = std::collections::HashMap::new();
        for (src, dst) in before.points.iter().zip(&after.points) {
            let key = if dst[i] == 0. { 0 } else { dst[i].to_bits() };
            if planes.insert(key, src[i]).is_some_and(|old| old != src[i]) {
                return fail("precision", "Distinct coordinate planes would merge.");
            }
        }
    }
    for (&src, &dst) in before.points.iter().zip(&after.points) {
        let goal = resized(src, factors);
        let expected = frame.apply(goal);
        let actual = frame.apply(dst);
        for i in 0..3 {
            let shown = coordinate(stored[i] + actual[i])?;
            if (dst[i] - goal[i]).abs() >= DISPLAY_TOLERANCE_M
                || (shown - (exact[i] + expected[i])).abs() >= DISPLAY_TOLERANCE_M
            {
                return fail("precision", "A scaled vertex would lose precision.");
            }
        }
    }
    Ok(())
}

impl Mesh {
    fn scaled_primitive(&self, wire: &WireMesh, [x, y, z]: Point) -> Result<Self> {
        let height = self.size[2] * z;
        if let Some(r) = wire.radial {
            if x != y {
                return fail("curve", "Use equal radial factors to preserve the curve.");
            }
            return Self::regular_profile(super::Radial {
                radius: r.radius * x,
                height,
                ..r
            });
        }
        if let Some(c) = wire.cylinder {
            if x != y {
                return fail("curve", "Use equal radial factors to preserve a cylinder.");
            }
            return Self::cylinder(c.radius * x, height, c.segments);
        }
        if self.wire_mesh.is_none() {
            let [u, v, _] = self.size;
            return if self.is_solid() {
                Self::cuboid(u * x, v * y, height)
            } else {
                Self::rectangle(u * x, v * y)
            };
        }
        if wire.faces.is_empty() {
            return Self::linework(
                wire.points.iter().map(|&p| resized(p, [x, y, z])).collect(),
                Some(wire.edges.to_vec()),
                1.,
            );
        }
        self.remap_profile(wire, height, |[u, v]| [u * x, v * y])
    }

    pub(in crate::model) fn scale_local(
        &mut self,
        (namespace, object): (&str, &Object),
        mut factors: Point,
        pivot: ScalePivot,
        budgets: (&mut usize, &mut usize),
    ) -> Result<(Point, Point)> {
        if self.pictures().is_some() {
            return fail("reference_image", "Ungroup this picture before resizing it.");
        }
        if factors.iter().any(|&v| !v.is_finite() || v <= 0.)
            || matches!(pivot, ScalePivot::Anchor(a) if a.iter().any(|v| !(0.0..=1.0).contains(v)))
        {
            return fail(
                "scale",
                "Use positive factors and anchor fractions in [0, 1].",
            );
        }
        let origin = object.translation.ok_or_else(|| {
            Failure::new(
                "placement",
                "Select an independent group with a supported placement.",
            )
        })?;
        let frame = Orientation::from(object);
        let before = self.shared_wire();
        let [min, max] = before.bounds;
        let fixed = match pivot {
            ScalePivot::LocalOrigin => [0.; 3],
            ScalePivot::Anchor(a) => from_fn(|i| min[i] + (max[i] - min[i]) * a[i]),
            ScalePivot::World(p) => {
                super::precise_point(p, "Choose a pivot that can be displayed precisely.")?;
                formo_api::Placement {
                    origin,
                    frame: frame.rows(),
                }
                .local_point(p)
            }
        };
        let shift = from_fn(|i| {
            if min[i] == max[i] {
                factors[i] = 1.;
            }
            fixed[i] * (1. - factors[i])
        });
        if factors == [1.; 3] {
            return fail("unchanged", "Scale a nonzero extent.");
        }
        let delta = frame.apply(shift);
        let exact = from_fn(|i| origin[i] + delta[i]);
        let stored = point(exact)?;
        if (0..3).any(|i| (exact[i] - stored[i]).abs() >= DISPLAY_TOLERANCE_M) {
            return fail("precision", "Cannot keep the fixed anchor at this scale.");
        }
        if self.is_explicit() {
            // Reuse explicit mesh validation, history and reference transfer.
            topology::apply(
                self,
                (namespace, object, None),
                None,
                None,
                topology::Mutation::Scale(factors),
                1.,
                budgets,
            )?;
        } else {
            let mut next = self.scaled_primitive(&before, factors)?;
            if let Some(count) = before.stroke_segments() {
                next.tag_stroke(count)?;
            }
            next.edits = self.edits.clone();
            *self = next;
        }
        verify(&before, &self.wire(), factors, frame, exact, stored)?;
        Ok((stored, factors))
    }
}
