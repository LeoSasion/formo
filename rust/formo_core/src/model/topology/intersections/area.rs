// SPDX-License-Identifier: GPL-3.0-or-later
//! Overlay preserves the outer/hole hierarchy. If no area survives, test
//! original boundaries for closed edge intervals and isolated contacts.
use super::{faces::Face, linear::Line, Contact, Hit, Issue::Precision, Point, Result, Span};
use crate::model::{explicit::project, fail};
use i_overlay::{
    core::{
        fill_rule::FillRule,
        overlay::{Overlay, ShapeType},
        overlay_rule::OverlayRule,
    },
    i_float::int::point::IntPoint,
    i_shape::int::area::Area,
};
use std::collections::HashMap;

pub(super) fn overlap(a: &Face, b: &Face, output: usize) -> Result<Contact> {
    let axis = a.axis;
    let normal = a.normal.to_array();
    let lo = project(a.bounds.min.min(b.bounds.min).to_array(), axis);
    let hi = project(a.bounds.max.max(b.bounds.max).to_array(), axis);
    // Keep nearby coordinates local on large-offset models. Prefer a zero
    // origin when the data straddles zero to avoid rounding away small gaps.
    let origin: [f64; 2] = std::array::from_fn(|k| {
        if lo[k] > hi[k] - lo[k] || hi[k] < lo[k] - hi[k] {
            lo[k]
        } else {
            0.
        }
    });
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]);
    let grid_m = 2f64.powi(span.log2().ceil() as i32 - 56);
    let encode = |p: Point| {
        let [x, y] = project(p, axis);
        IntPoint::new(
            ((x - origin[0]) / grid_m).round() as i64,
            ((y - origin[1]) / grid_m).round() as i64,
        )
    };
    let mut overlay = Overlay::<i64>::new(a.points.len() + b.points.len());
    let mut original = HashMap::new();
    for (face, kind) in [(a, ShapeType::Subject), (b, ShapeType::Clip)] {
        for ring in &face.rings {
            let mut contour = Vec::with_capacity(ring.len());
            for &i in ring {
                let p = face.points[i];
                let v = encode(p);
                if original.insert((v.x, v.y), p).is_some_and(|q| q != p) {
                    return Ok(Err(Precision));
                }
                contour.push(v);
            }
            if contour.area_two() == 0 {
                return Ok(Err(Precision));
            }
            overlay.add_contour(&contour, kind);
        }
    }
    let shapes = overlay.overlay(OverlayRule::Intersect, FillRule::EvenOdd);
    if shapes.is_empty() {
        return boundaries(a, b, output);
    }
    if shapes.iter().flatten().map(Vec::len).sum::<usize>() > output {
        return fail("limit", "Reduce the size of the planar intersection.");
    }
    // At most 4096 terms, each coordinate at most 2^57. Twice the
    // projected area including holes fits in the i64 engine's i128 sum.
    let area_m2 = (shapes.area_two() as f64).abs() * 0.5 * grid_m.powi(2) / normal[axis].abs();
    if area_m2 <= 0. {
        return Ok(Err(Precision));
    }
    let lift = |v: IntPoint<i64>| {
        if let Some(&p) = original.get(&(v.x, v.y)) {
            return p;
        }
        let start = a.points[0];
        let mut p = start;
        let (i, j) = ((axis + 1) % 3, (axis + 2) % 3);
        p[i] = origin[0] + v.x as f64 * grid_m;
        p[j] = origin[1] + v.y as f64 * grid_m;
        p[axis] -= (normal[i] * (p[i] - start[i]) + normal[j] * (p[j] - start[j])) / normal[axis];
        p
    };
    let mut regions = Vec::new();
    for shape in shapes {
        let mut region = Vec::new();
        for ring in shape {
            let pts: Vec<_> = ring.into_iter().map(lift).collect();
            if pts.len() < 3 || pts.first() == pts.last() || pts.windows(2).any(|w| w[0] == w[1]) {
                return Ok(Err(Precision));
            }
            region.push(pts);
        }
        regions.push(region);
    }
    Ok(Ok(Hit::PlanarOverlap {
        regions,
        area_m2,
        grid_m,
        projection_axis: axis,
    }))
}

fn boundaries(a: &Face, b: &Face, output: usize) -> Result<Contact> {
    let mut points = Vec::new();
    let mut segments: Vec<Span> = Vec::new();
    let line = |p| Line { p, finite: true };
    for x in a.edges() {
        for y in b.edges() {
            if (0..3).any(|k| {
                x[0][k].max(x[1][k]) < y[0][k].min(y[1][k])
                    || y[0][k].max(y[1][k]) < x[0][k].min(x[1][k])
            }) {
                continue;
            }
            match line(x).intersect(line(y)) {
                Ok(Hit::Disjoint) => {}
                Ok(Hit::Linear {
                    points: p,
                    segments: s,
                }) => {
                    for v in p {
                        // A proper transverse crossing means an area has
                        // disappeared in quantization. Do not call it a point.
                        if !x.contains(&v) && !y.contains(&v) {
                            return Ok(Err(Precision));
                        }
                        if !points.contains(&v) {
                            points.push(v);
                        }
                    }
                    segments.extend(s);
                    if segments.len() * 2 > output || points.len() > output {
                        return fail("limit", "Reduce the size of the boundary intersection.");
                    }
                }
                _ => return Ok(Err(Precision)),
            }
        }
    }
    points.retain(|p| !segments.iter().any(|s| s.contains(p)));
    Ok(Ok(if points.is_empty() && segments.is_empty() {
        Hit::Disjoint
    } else {
        Hit::Linear { points, segments }
    }))
}
