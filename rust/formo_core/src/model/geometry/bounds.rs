// SPDX-License-Identifier: GPL-3.0-or-later
//! A measurement needs the actual local support points for non-axis
//! placements. Share the immutable wire and bound its orientation cache.
//! Translation is applied last and never enters the cache.
use super::{coordinate, fail, Mesh, Orientation, Point, Result, WireMesh};
use crate::model::hierarchy::Pose;
use formo_api::{Measurement, Placement};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub(in crate::model) struct Extent {
    pub stats: Measurement,
    wire: Option<Arc<WireMesh>>,
    pictures: Option<Arc<[super::super::textures::Reference]>>,
}

impl Mesh {
    pub(in crate::model) fn extent(&self) -> Extent {
        Extent {
            stats: self.local(),
            wire: self.wire_mesh.clone(),
            pictures: self.edits.as_ref().and_then(|e| e.pictures.clone()),
        }
    }
}

// The current live adapter supports signed permutations only.
#[cfg(feature = "python")]
impl From<Measurement> for Extent {
    fn from(stats: Measurement) -> Self {
        Self { stats, wire: None, pictures: None }
    }
}

type Limit = [Point; 2];
#[derive(Debug, Default)]
pub(in crate::model) struct Projections(Mutex<Vec<(Orientation, Limit)>>);

impl Clone for Projections {
    // A copy may be edited independently of the original.
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl WireMesh {
    fn oriented_bounds(&self, orientation: Orientation) -> Result<Limit> {
        const CAPACITY: usize = 8;
        if let Ok(entries) = self.projections.0.lock() {
            if let Some((_, bounds)) = entries.iter().find(|(key, _)| *key == orientation) {
                return Ok(*bounds);
            }
        }
        let mut bounds = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
        if let Some(scale) = orientation.stretch {
            crate::model::topology::check_instance_scale(self, scale.map(f64::from_bits))?;
        }
        for &p in &self.points {
            crate::include_position(&mut bounds, orientation.apply(p));
        }
        if let Ok(mut entries) = self.projections.0.lock() {
            if entries.len() == CAPACITY {
                entries.remove(0);
            }
            entries.push((orientation, bounds));
        }
        Ok(bounds)
    }
}

impl Extent {
    fn points(&self) -> impl Iterator<Item = Point> + '_ {
        let [lo, hi] = self.stats.bounds;
        let points = self.wire.as_ref().map_or(&[][..], |w| &w.points[..]);
        let corners = if self.wire.is_some() { 0 } else { 8 };
        let supports = self.pictures.as_deref().unwrap_or_default().iter().flat_map(|image| image.plane_points());
        points.iter().copied().chain(supports).chain((0..corners).map(move |mask| {
            std::array::from_fn(|i| if mask & (1 << i) == 0 { lo[i] } else { hi[i] })
        }))
    }

    /// An exact diagonal can project to a constant even if two sin/cos
    /// products differ by a few ulps. Ignore only f64 arithmetic noise
    /// when testing a collapsed range, never change the stored direction.
    fn roundoff(&self, span: f64) -> bool {
        let size = self
            .stats
            .bounds
            .into_iter()
            .flatten()
            .map(f64::abs)
            .fold(0., f64::max);
        span <= 16. * f64::EPSILON * size
    }

    fn project(&self, orientation: Orientation, aligned: bool) -> Result<Measurement> {
        let mut stats = self.stats.clone();
        if orientation == Orientation::default() {
            return Ok(stats);
        }
        let [lo, hi] = stats.bounds;
        if (0..3).any(|i| lo[i] > hi[i]) {
            return fail("precision", "Invalid placement bounds.");
        }
        stats.bounds = if aligned {
            // For a signed permutation the two opposite corners are still
            // extrema even for a non-rectangular leaf.
            let [mut min, mut max] = stats.bounds.map(|p| orientation.apply(p));
            for i in 0..3 {
                if min[i] > max[i] {
                    std::mem::swap(&mut min[i], &mut max[i]);
                }
            }
            [min, max]
        } else if self.pictures.is_some() {
            let mut bounds = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
            for p in self.points() {
                crate::include_position(&mut bounds, orientation.apply(p));
            }
            bounds
        } else if let Some(wire) = &self.wire {
            wire.oriented_bounds(orientation)?
        } else {
            // Only a compact rectangle or cuboid can use the support
            // corners of its local box in an oblique direction.
            let mut bounds = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
            for p in self.points() {
                crate::include_position(&mut bounds, orientation.apply(p));
            }
            bounds
        };
        Ok(stats)
    }
}

/// Half the 0.1 mm weld distance. Both headless and desktop use this
/// bound on the cumulative error, not a separate budget at each level.
pub(in crate::model) const DISPLAY_TOLERANCE_M: f64 = 0.00005;

pub(in crate::model) fn projects_accurately(
    world: &Placement,
    exact_origin: Point,
    bounds: Limit,
    mut points: impl Iterator<Item = Point>,
) -> bool {
    let drift = (0..3)
        .map(|i| (world.origin[i] - exact_origin[i]).abs())
        .fold(0., f64::max);
    if drift >= DISPLAY_TOLERANCE_M {
        return false;
    }
    // Below 2^10 m the worst final f32 rounding is 2^-15 m.
    if drift + 1. / 32768. < DISPLAY_TOLERANCE_M
        && bounds.into_iter().flatten().all(|v| v.abs() < 1024.)
    {
        return true;
    }
    points.all(|p| {
        let projected = world.frame.apply(p);
        (0..3).all(|i| {
            coordinate(world.origin[i] + projected[i]).is_ok_and(|stored| {
                (stored - (exact_origin[i] + projected[i])).abs() < DISPLAY_TOLERANCE_M
            })
        })
    })
}

pub(in crate::model) fn placed(
    extent: Extent,
    origin: Point,
    orientation: Orientation,
) -> Result<Measurement> {
    Pose {
        origin,
        orientation,
        exact_origin: None,
    }
    .placed(extent)
}

impl Pose {
    pub(in crate::model) fn placed(self, extent: Extent) -> Result<Measurement> {
        if self.orientation.stretch.is_some()
            && extent.wire.as_ref().is_some_and(|wire| {
                wire.cylinder.is_some() || wire.radial.is_some() || !wire.edge_roles.is_empty()
            })
        {
            return fail(
                "shared_geometry",
                "Keep analytic curves at their original instance scale.",
            );
        }
        if let Some(scale) = self.orientation.stretch.filter(|_| extent.wire.is_none()) {
            let [lo, hi] = extent.stats.bounds;
            if (0..3).any(|i| hi[i] > lo[i] && (hi[i] - lo[i]) * f64::from_bits(scale[i]) <= 0.0001)
            {
                return fail(
                    "precision",
                    "A scaled side would collapse at model precision.",
                );
            }
        }
        for image in extent.pictures.as_deref().unwrap_or_default() {
            image.placed(&self.into())?;
        }
        let aligned = self.orientation.aligned() && self.orientation.stretch.is_none();
        let mut geometry = extent.project(self.orientation, aligned)?;
        for (i, delta) in self.origin.into_iter().enumerate() {
            let [low, high] = geometry.bounds.map(|v| v[i]);
            let min = coordinate(low + delta)?;
            let max = coordinate(high + delta)?;
            if high < low || (high > low && max == min && (aligned || !extent.roundoff(high - low)))
            {
                return fail(
                    "precision",
                    "This placement collapses a dimension at model precision.",
                );
            }
            geometry.bounds[0][i] = min;
            geometry.bounds[1][i] = max;
        }
        if (!aligned || extent.pictures.is_some() || self.exact_origin.is_some() || self.orientation.stretch.is_some())
            && !projects_accurately(
                &self.into(),
                self.exact_origin.unwrap_or(self.origin),
                geometry.bounds,
                extent.points(),
            )
        {
            return fail(
                "precision",
                "Use a local origin to preserve the oblique placement.",
            );
        }
        Ok(geometry)
    }
}
