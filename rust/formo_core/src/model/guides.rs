// SPDX-License-Identifier: GPL-3.0-or-later
//! World-space construction aids. Leaders are display-only and never form edges.
use super::{
    fail,
    geometry::{direction, point, precise_point, Point, DISPLAY_TOLERANCE_M},
    Result,
};
use formo_api::{ConstructionGuide, Failure};
use sculta_core::math::Vec3;

pub(super) const MAX_ROWS: usize = 8192;

pub(super) fn valid(guide: &ConstructionGuide) -> bool {
    let stored = |p| point(p).is_ok_and(|v| v == p);
    if !stored(guide.point) || guide.origin.is_some_and(|p| !stored(p)) {
        return false;
    }
    if let Some(r) = guide.radius {
        if guide.direction.is_none()
            || !r.is_finite()
            || r < 0.0001
            || (r - f64::from(r as f32)).abs() >= 0.00005
            || guide.point.iter().any(|v| v.abs() + r > 1e9)
        {
            return false;
        }
    }
    guide.direction.is_none_or(|dir| {
        let v = Vec3::from_array(dir);
        guide.origin.is_none() && stored(dir) && (v.dot(v) - 1.).abs() < 1e-6
    })
}

pub(super) fn translated(mut guide: ConstructionGuide, delta: Point) -> Result<ConstructionGuide> {
    let shift = |p: Point| {
        precise_point(
            std::array::from_fn(|i| p[i] + delta[i]),
            "The translated guide loses precision.",
        )
    };
    let next = shift(guide.point)?;
    if next == guide.point {
        return fail("unchanged", "Move the guide by a visible distance.");
    }
    if let Some(origin) = guide.origin {
        let moved = shift(origin)?;
        if moved == next
            || (0..3).any(|i| {
                ((next[i] - moved[i]) - (guide.point[i] - origin[i])).abs() >= DISPLAY_TOLERANCE_M
            })
        {
            return fail("precision", "Cannot preserve the guide leader.");
        }
        guide.origin = Some(moved);
    }
    guide.point = next;
    if !valid(&guide) {
        return fail("guide", "Keep the entire guide in range.");
    }
    Ok(guide)
}

pub(super) fn rotated(
    mut guide: ConstructionGuide,
    axis: formo_api::RotationAxis,
    degrees: f64,
    pivot: Point,
) -> Result<ConstructionGuide> {
    if !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&degrees) || degrees % 360. == 0. {
        return fail(
            "rotation",
            "Use a nonzero turn in the supported degree range.",
        );
    }
    let turn = super::geometry::Orientation::about(axis, degrees)?;
    let (next, _) = turn.pivoted(guide.point, pivot)?;
    if let Some(origin) = guide.origin {
        let (moved, _) = turn.pivoted(origin, pivot)?;
        let expected = turn.apply(std::array::from_fn(|i| guide.point[i] - origin[i]));
        if moved == next
            || (0..3).any(|i| ((next[i] - moved[i]) - expected[i]).abs() >= DISPLAY_TOLERANCE_M)
        {
            return fail("precision", "Cannot preserve the rotated guide leader.");
        }
        guide.origin = Some(moved);
    }
    if let Some(dir) = guide.direction {
        let rotated = turn.apply(dir);
        let saved = point(rotated)?;
        if (0..3).any(|i| {
            (rotated[i] != 0. && saved[i] == 0.)
                || (rotated[i] - saved[i]).abs() * guide.radius.unwrap_or(1.) >= DISPLAY_TOLERANCE_M
        }) {
            return fail("precision", "Cannot preserve the guide direction.");
        }
        guide.direction = Some(saved);
    }
    guide.point = next;
    if !valid(&guide) {
        return fail("guide", "Keep the entire guide in range.");
    }
    Ok(guide)
}

pub(super) fn circle(
    layer: Option<String>,
    center: Point,
    normal: Point,
    rim: Option<Point>,
    radius: Option<f64>,
    scale: f64,
) -> Result<ConstructionGuide> {
    let bad = || Failure::new("guide", "Specify a guide plane and one valid radius.");
    let center = center.map(|v| v * scale);
    let axis = direction(normal).ok_or_else(bad)?;
    let r = match (rim, radius) {
        (None, Some(r)) => r * scale,
        (Some(p), None) => {
            let v = Vec3::from_array(p.map(|v| v * scale)) - Vec3::from_array(center);
            let offset = v - axis * v.dot(axis);
            offset.dot(offset).sqrt()
        }
        _ => return Err(bad()),
    };
    let guide = ConstructionGuide {
        point: precise_point(center, "The guide center exceeds model precision.")?,
        direction: Some(point(axis.to_array())?),
        origin: None,
        radius: Some(r),
        layer,
    };
    if !valid(&guide) {
        return Err(bad());
    }
    Ok(guide)
}

// Older workbenches require circles in a dedicated FM array.
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) enum Kind {
    #[serde(rename = "circle")]
    Circle,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Circle {
    center: Point,
    kind: Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    layer: Option<String>,
    normal: Point,
    radius: f64,
}

impl Circle {
    pub(super) fn from_guide(g: &ConstructionGuide) -> Option<Self> {
        Some(Self {
            center: g.point,
            kind: Kind::Circle,
            layer: g.layer.clone(),
            normal: g.direction?,
            radius: g.radius?,
        })
    }

    pub(super) fn into_guide(self) -> ConstructionGuide {
        ConstructionGuide {
            point: self.center,
            direction: Some(self.normal),
            layer: self.layer,
            origin: None,
            radius: Some(self.radius),
        }
    }
}

pub(super) fn make(
    layer: Option<String>,
    at: Point,
    origin: Option<Point>,
    parallel_to: Option<[Point; 2]>,
    distance: Option<f64>,
    scale: f64,
) -> Result<ConstructionGuide> {
    let coordinate = |p: Point| {
        let metres = p.map(|v| v * scale);
        precise_point(metres, "The guide is too far from the origin.")?;
        Ok(Vec3::from_array(metres))
    };
    let bad = || Failure::new("guide", "Pick a distinct construction direction.");
    let mut cursor = coordinate(at)?;
    let origin = origin.map(coordinate).transpose()?;
    let (base, axis) = if let Some([a, b]) = parallel_to {
        if origin.is_some() {
            return fail("guide", "A line cannot have a point leader.");
        }
        let a = coordinate(a)?;
        let v = coordinate(b)? - a;
        if v.dot(v) < 1e-8 {
            return Err(bad());
        }
        let axis = direction(v.to_array()).ok_or_else(bad)?;
        (Some(a + axis * (cursor - a).dot(axis)), Some(axis))
    } else {
        (origin, None)
    };
    let to_stored = |p: Vec3| precise_point(p.to_array(), "The guide exceeds model precision.");
    if let Some(distance) = distance {
        let base = base.ok_or_else(bad)?;
        let offset = distance * scale;
        let ray = cursor - base;
        if offset.abs() < 0.0001 || ray.dot(ray) < 1e-12 {
            return Err(bad());
        }
        cursor = base + direction(ray.to_array()).ok_or_else(bad)? * offset;
    }
    let guide = ConstructionGuide {
        point: to_stored(cursor)?,
        direction: axis.map(to_stored).transpose()?,
        origin: origin.map(to_stored).transpose()?,
        radius: None,
        layer,
    };
    if !valid(&guide) || guide.origin == Some(guide.point) {
        return Err(bad());
    }
    Ok(guide)
}
