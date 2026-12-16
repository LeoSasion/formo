// SPDX-License-Identifier: GPL-3.0-or-later
//! Surface probes over the original face picking index.
//! closest_point adapts Sculta contributors' closest_pt_on_tri (Ericson).
//! https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/spatial.rs#L106
//! FORMO changes 2026-12-17: reuse edge vectors and project interior points
//! onto the triangle plane. Keep face ownership outside the predicate.
use super::{fail, indexed, tables, Aabb, Failure, Located, Result, Triangle, Vec3, BLOCK};
use formo_api::{NearestSurface, SurfaceHit};
use std::collections::HashSet;

/// Closest point on triangle `(a, b, c)` to point `p` (Ericson, Real-Time Collision Detection).
#[inline]
fn closest_point(p: Vec3, tri: &Triangle) -> Vec3 {
    let (a, ab, ac) = (tri.a, tri.ab, tri.ac);
    let (b, c) = (a + ab, a + ac);
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return a + ab * v;
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return a + ac * w;
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return b + (c - b) * w;
    }
    // Project interior points directly to avoid reconstructing a point
    // via two rounded weights, especially at a zero-distance threshold.
    let normal = ab.cross(ac);
    p - normal * (normal.dot(ap) / normal.len_sq())
}

pub(in crate::model) fn nearest(
    parts: &[Located],
    points: Vec<[f64; 3]>,
    scale: f64,
    max_distance: Option<f64>,
) -> Result<Vec<Option<NearestSurface>>> {
    let max_distance = max_distance.map(|d| d * scale);
    if max_distance.is_some_and(|d| !d.is_finite() || d < 0.) {
        return fail("range", "Use a finite nonnegative distance.");
    }
    let max = max_distance.unwrap_or(f64::INFINITY);
    let tables = tables(parts, points.len())?;
    let mut output = Vec::with_capacity(points.len());
    let mut ties = HashSet::new();
    for (probe, raw) in points.into_iter().enumerate() {
        let point = Vec3::from_array(raw.map(|v| v * scale));
        if !point.is_finite() || point.to_array().iter().any(|v| v.abs() > 1e9) {
            return Err(indexed(
                probe,
                Failure::new(
                    "range",
                    "Use finite probe coordinates within one billion metres.",
                ),
            ));
        }
        let mut best = max * max;
        let mut answer = None;
        ties.clear();
        for (target, (part, &(index, tree))) in parts.iter().zip(&tables).enumerate() {
            let p = point - part.offset;
            let mut invalid = false;
            let mut check = |piece: usize, bound: &mut f64| {
                let tri = &index.pieces[piece];
                let q = closest_point(p, tri);
                let d2 = (p - q).len_sq();
                if !d2.is_finite() {
                    invalid = true;
                    return;
                }
                if d2 > *bound {
                    return;
                }
                if d2 < *bound {
                    answer = None;
                    ties.clear();
                }
                *bound = d2;
                ties.insert((target, tri.face));
                if answer.is_none_or(|(a, b, _)| (target, piece) < (a, b)) {
                    answer = Some((target, piece, q + part.offset));
                }
            };
            if let Some(tree) = tree {
                // Keep equality in the broad phase so shared edges count all
                // touching original faces regardless of tree traversal order.
                tree.traverse_closest(&Aabb { min: p, max: p }, &mut best, true, |leaf, bound| {
                    for &block in leaf {
                        let start = block as usize * BLOCK;
                        for piece in start..(start + BLOCK).min(index.pieces.len()) {
                            check(piece, bound);
                        }
                    }
                    false
                });
            } else {
                for i in 0..index.pieces.len() {
                    check(i, &mut best);
                }
            }
            if invalid {
                return Err(indexed(
                    probe,
                    Failure::new("geometry", "Unreliable triangle projection."),
                ));
            }
        }
        output.push(answer.map(|(target, piece, point)| {
            let tri = &tables[target].0.pieces[piece];
            NearestSurface {
                ties: ties.len(),
                hit: SurfaceHit {
                    target,
                    face: tri.face,
                    point: point.to_array(),
                    normal: tri.normal.to_array(),
                    distance_m: best.sqrt(),
                    front: None,
                },
            }
        }));
    }
    Ok(output)
}
