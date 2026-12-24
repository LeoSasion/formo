// SPDX-License-Identifier: GPL-3.0-or-later
//! Project a closed half shell onto the support plane. Opposing traversals
//! cancel, leaving the cross-section immediately on that side of the face.
//! The first operand owns coplanar overlap. Never shift either plane.
use super::*;
use i_overlay::{
    core::{
        fill_rule::FillRule,
        overlay::{Overlay, ShapeType},
        overlay_rule::OverlayRule,
    },
    i_float::int::point::IntPoint,
};
type Pixel = IntPoint<i64>;

pub(super) fn face(
    src: &MeshTopology,
    f: usize,
    other: &MeshTopology,
    second: bool,
    mode: Mode,
    work: &mut usize,
    mut emit: impl FnMut(Vec<Vec<Point>>) -> Result<()>,
) -> Result<()> {
    let rings = &src.faces[f];
    let (anchor, normal, axis) = shell::support(&src.points, &rings[0])?;
    let cost =
        other.points.len() + 2 * other.edges.len() + rings.iter().map(Vec::len).sum::<usize>();
    *work = work.checked_sub(cost).ok_or_else(limit)?;
    let origin = anchor.to_array();
    let d = normal.to_array();
    let (x, y) = ((axis + 1) % 3, (axis + 2) % 3);
    let span = rings
        .iter()
        .flatten()
        .map(|&v| &src.points[v])
        .chain(&other.points)
        .map(|p| (p[x] - origin[x]).abs().max((p[y] - origin[y]).abs()))
        .fold(0., f64::max);
    let step = 2f64.powi(span.log2().ceil() as i32 - 53);
    if step > 1e-9 || step <= 0. {
        return Err(precision());
    }
    let pixel = |p: Point| {
        Pixel::new(
            ((p[x] - origin[x]) / step).round() as i64,
            ((p[y] - origin[y]) / step).round() as i64,
        )
    };
    // Preserve original controls verbatim on retained intervals. Refitting
    // them to a stored polygon's plane would move its neighboring faces.
    let mut original = std::collections::BTreeMap::new();
    for &v in rings.iter().flatten() {
        let p = src.points[v];
        let q = pixel(p);
        if original.insert((q.x, q.y), p).is_some() {
            return Err(precision());
        }
    }
    let lift = |v: Pixel| {
        if let Some(&p) = original.get(&(v.x, v.y)) {
            return p;
        }
        let mut p = origin;
        let dx = v.x as f64 * step;
        let dy = v.y as f64 * step;
        p[x] += dx;
        p[y] += dy;
        p[axis] -= (dx * d[x] + dy * d[y]) / d[axis];
        p
    };
    let mut overlay = Overlay::<i64>::new(cost);
    for ring in rings {
        let path = ring
            .iter()
            .map(|&v| pixel(src.points[v]))
            .collect::<Vec<_>>();
        overlay.add_contour(&path, ShapeType::Subject);
    }
    // Union keeps the outside of the positive half. Intersection keeps
    // the inside of the negative half. Difference reverses the cutter.
    let sign = if mode == Mode::Union { 1. } else { -1. };
    let heights = other
        .points
        .iter()
        .map(|&p| {
            let delta = point(p) - anchor;
            let h = delta.dot(normal) * sign;
            let err = 32. * f64::EPSILON * (1. + delta.dot(delta).sqrt());
            if h.abs() <= err {
                Ok(0.)
            } else if h.abs() < 1e-9 {
                Err(precision())
            } else {
                Ok(h)
            }
        })
        .collect::<Result<Vec<_>>>()?;
    let mut excluded = Vec::new();
    for face in &other.faces {
        if face.iter().flatten().all(|&v| heights[v] == 0.) {
            if second {
                for ring in face {
                    excluded.push(
                        ring.iter()
                            .map(|&v| pixel(other.points[v]))
                            .collect::<Vec<_>>(),
                    );
                }
            }
            continue;
        }
        for ring in face {
            if !ring.iter().any(|&v| heights[v] > 0.) {
                continue;
            }
            let mut path = Vec::with_capacity(ring.len());
            for edge in boundary(ring) {
                let u = edge[0];
                if heights[u] >= 0. {
                    path.push(pixel(other.points[u]));
                }
                // Both adjacent faces must use exactly the same intersection.
                let [a, b] = pair(edge);
                if heights[a] * heights[b] < 0. {
                    let t = heights[a] / (heights[a] - heights[b]);
                    let start = point(other.points[a]);
                    path.push(pixel(
                        (start + (point(other.points[b]) - start) * t).to_array(),
                    ));
                }
            }
            if path.len() >= 3 {
                overlay.add_contour(&path, ShapeType::Clip);
            }
        }
    }
    let inside = mode == Mode::Intersection || (second && mode == Mode::Difference);
    let mut shapes = overlay.overlay(
        if inside {
            OverlayRule::Intersect
        } else {
            OverlayRule::Difference
        },
        FillRule::NonZero,
    );
    if !excluded.is_empty() && !shapes.is_empty() {
        let mut clean = Overlay::<i64>::new(cost);
        for ring in shapes.iter().flatten() {
            clean.add_contour(ring, ShapeType::Subject);
        }
        for ring in &excluded {
            clean.add_contour(ring, ShapeType::Clip);
        }
        shapes = clean.overlay(OverlayRule::Difference, FillRule::NonZero);
    }
    let reverse = second && mode == Mode::Difference;
    for shape in shapes {
        let mut out = Vec::with_capacity(shape.len());
        for (i, path) in shape.into_iter().enumerate() {
            let mut points = path.into_iter().map(lift).collect::<Vec<_>>();
            if points.len() < 3 {
                return Err(precision());
            }
            let dir = points[1..]
                .windows(2)
                .fold(Vec3::ZERO, |sum, p| {
                    sum + (point(p[0]) - point(points[0])).cross(point(p[1]) - point(points[0]))
                })
                .dot(normal);
            if dir.abs() < 1e-12 {
                return Err(precision());
            }
            if (dir < 0.) != (reverse ^ (i != 0)) {
                points.reverse();
            }
            out.push(points);
        }
        emit(out)?;
    }
    Ok(())
}
