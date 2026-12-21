// SPDX-License-Identifier: GPL-3.0-or-later
//! Surface probes over the original face picking index.
//! closest_point adapts Sculta contributors' closest_pt_on_tri (Ericson).
//! https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/spatial.rs#L106
//! FORMO changes 2026-12-17: reuse edge vectors and project interior points
//! onto the triangle plane. Keep face ownership outside the predicate.
use super::{fail, indexed, tables, Aabb, Failure, Located, Result, Triangle, Vec3, BLOCK};
use formo_api::{NearestSurface, SurfaceHit};
use std::collections::HashSet;

/// Evaluate a shared edge the same way from either incident face. Ericson's
/// region tests can describe it as AB, AC or BC with reversed winding.
#[inline]
fn edge_projection(p: Vec3, u: Vec3, v: Vec3) -> Vec3 {
    let (a, b) = if u.to_array() < v.to_array() {
        (u, v)
    } else {
        (v, u)
    };
    let edge = b - a;
    let t = (p - a).dot(edge) / edge.len_sq();
    if t <= 0. {
        a
    } else if t >= 1. {
        b
    } else {
        a + edge * t
    }
}

/// Closest point on triangle `(a, b, c)` to point `p` (Ericson, Real-Time Collision Detection).
#[inline]
fn closest_point(p: Vec3, tri: &Triangle, anchor: Vec3) -> Vec3 {
    let (a, ab, ac) = (tri.a - anchor, tri.ab, tri.ac);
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
        return edge_projection(p, a, b);
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return edge_projection(p, a, c);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return edge_projection(p, b, c);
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
    control: &crate::model::RequestControl,
) -> Result<Vec<Option<NearestSurface>>> {
    let max_distance = max_distance.map(|d| d * scale);
    if max_distance.is_some_and(|d| !d.is_finite() || d < 0.) {
        return fail("range", "Use a finite nonnegative distance.");
    }
    project(
        parts,
        world_points(points, scale),
        max_distance.unwrap_or(f64::INFINITY),
        control,
    )
}

pub(super) fn world_points(
    points: Vec<[f64; 3]>,
    scale: f64,
) -> impl ExactSizeIterator<Item = Result<Vec3>> {
    points.into_iter().enumerate().map(move |(probe, raw)| {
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
        Ok(point)
    })
}

pub(super) fn project(
    parts: &[Located],
    points: impl ExactSizeIterator<Item = Result<Vec3>>,
    max: f64,
    control: &crate::model::RequestControl,
) -> Result<Vec<Option<NearestSurface>>> {
    let tables = tables(parts, points.len())?;
    let mut output = Vec::with_capacity(points.len());
    let mut ties = HashSet::new();
    for (probe, point) in points.enumerate() {
        control.check()?;
        let point = point?;
        let mut best = max * max;
        let mut answer = None;
        ties.clear();
        for (target, (part, &(index, tree))) in parts.iter().zip(&tables).enumerate() {
            // The live projection is rebased on its first vertex, while a
            // staged or native mesh retains local coordinates. Use one common
            // frame for the exact predicate so changing hosts cannot swap
            // adjacent faces because of a differently rounded subtraction.
            let anchor = part.data.mesh.verts.first().copied().unwrap_or(Vec3::ZERO);
            let origin = part.offset + anchor;
            let p = point - origin;
            let mut invalid = false;
            let mut check = |piece: usize, bound: &mut f64| {
                let tri = &index.pieces[piece];
                let q = closest_point(p, tri, anchor);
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
                    answer = Some((target, piece, q + origin));
                }
            };
            if let Some(tree) = tree {
                // Keep equality in the broad phase so shared edges count all
                // touching original faces regardless of tree traversal order.
                // Tree bounds live in the original projection frame. Expand
                // only the broad phase for the change of floating origin.
                let local = point - part.offset;
                let pad = (point.len() + part.offset.len() + anchor.len() + index.extent)
                    * 16.
                    * f64::EPSILON;
                let e = Vec3::new(pad, pad, pad);
                tree.traverse_closest(
                    &Aabb {
                        min: local - e,
                        max: local + e,
                    },
                    &mut best,
                    true,
                    |leaf, bound| {
                        for &block in leaf {
                            let start = block as usize * BLOCK;
                            for piece in start..(start + BLOCK).min(index.pieces.len()) {
                                check(piece, bound);
                            }
                        }
                        false
                    },
                );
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
