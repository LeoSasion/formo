// SPDX-License-Identifier: GPL-3.0-or-later
//! World point vs each occurrence, using the same calibrated surface and
//! hit table as nearest_surfaces. Winding adapts the Sculta contributors'
//! point_inside_triangles, GPL-3.0-or-later.
//! https://github.com/wrong-nebula/sculta/blob/bdf85539a2b458ba50e2acd92ec8a15d3bbc048b/crates/sculta-core/src/spatial.rs#L357
//! FORMO changes 2026-12-17: cached triangle edges, relative coordinates,
//! compensated sum and an explicit uncertain state away from unit winding.
mod prism;
use super::{index, indexed, nearest, Failure, Index, Located, Result, Triangle, Vec3};
use formo_api::{PointLocations, PointRelation, SolidIssue, Topology};
pub(super) use prism::Prism;

fn issue(t: &Topology) -> Option<SolidIssue> {
    use SolidIssue::*;
    if t.volume_m3.is_some() {
        return None;
    }
    Some(if t.loose_edges > 0 {
        LooseEdges
    } else if t.non_manifold_edges > 0 || t.non_manifold_vertices > 0 {
        NonManifold
    } else if t.degenerate_faces > 0 {
        Degenerate
    } else if t.boundary_edges > 0 || !t.watertight {
        OpenShell
    } else if t.shells != 1 {
        MultipleShells
    } else if !t.consistent_winding {
        Winding
    } else {
        NoUsableVolume
    })
}

/// A box can prove exclusion only. Boundary has already been checked using
/// the original faces, including interior rings and shared seams.
fn relation(part: &Located, index: &Index, point: Vec3, tolerance_m: f64) -> PointRelation {
    let origin = part.data.mesh.verts.first().copied().unwrap_or(Vec3::ZERO);
    let p = point - (part.offset + origin);
    let bounds = part.data.bounds();
    let lo = (bounds.min - origin).to_array();
    let hi = (bounds.max - origin).to_array();
    if p.to_array()
        .iter()
        .enumerate()
        .any(|(i, &x)| x < lo[i] || x > hi[i])
    {
        return PointRelation::Outside;
    }
    // Keep a generous guard for rounding at a nearly coincident side.
    // Tight or zero tolerance continues through the 3D predicate.
    if tolerance_m >= index.extent * 1e-10 {
        if let Some(prism) = index
            .prism
            .get_or_init(|| Prism::detect(&part.data, origin))
        {
            return if prism.contains_projection(p) {
                PointRelation::Inside
            } else {
                PointRelation::Outside
            };
        }
    }
    winding(&index.pieces, origin, p)
}

fn winding(pieces: &[Triangle], origin: Vec3, p: Vec3) -> PointRelation {
    let mut sum = 0.;
    let mut correction = 0.;
    for tri in pieces {
        let a = (tri.a - origin) - p;
        let b = a + tri.ab;
        let c = a + tri.ac;
        let la = a.len();
        let lb = b.len();
        let lc = c.len();
        let det = a.dot(b.cross(c));
        let denom = la * lb * lc + a.dot(b) * lc + b.dot(c) * la + c.dot(a) * lb;
        if det == 0. && denom == 0. {
            return PointRelation::Indeterminate {
                reason: SolidIssue::Uncertain,
            };
        }
        let delta = det.atan2(denom) - correction;
        let next = sum + delta;
        correction = (next - sum) - delta;
        sum = next;
    }
    let winding = (sum / std::f64::consts::TAU).abs();
    if winding <= 1e-7 {
        PointRelation::Outside
    } else if (winding - 1.).abs() <= 1e-7 {
        PointRelation::Inside
    } else {
        PointRelation::Indeterminate {
            reason: SolidIssue::Uncertain,
        }
    }
}

pub(in crate::model) fn classify(
    parts: &[Located],
    points: Vec<[f64; 3]>,
    scale: f64,
    tolerance_m: f64,
    work: &mut usize,
) -> Result<Vec<PointLocations>> {
    let probes = nearest::world_points(points, scale).collect::<Result<Vec<_>>>()?;
    let mut rows: Vec<_> = probes
        .iter()
        .map(|_| PointLocations {
            relations: Vec::with_capacity(parts.len()),
        })
        .collect();
    for (target, part) in parts.iter().enumerate() {
        if let Some(reason) = issue(part.data.topology()) {
            for row in &mut rows {
                row.relations.push(PointRelation::Indeterminate { reason });
            }
            continue;
        }
        let table = index(&part.data).map_err(|e| indexed(target, e))?;
        *work = work
            .checked_sub(probes.len() * table.pieces.len())
            .ok_or_else(|| {
                indexed(
                    target,
                    Failure::new(
                        "limit",
                        "Reduce the product of triangle and classification probe counts.",
                    ),
                )
            })?;
        let adjacent = nearest::project(
            std::slice::from_ref(part),
            probes.iter().copied().map(Ok),
            tolerance_m,
        )?;
        for ((&p, row), near) in probes.iter().zip(&mut rows).zip(adjacent) {
            row.relations.push(if let Some(mut nearest) = near {
                nearest.hit.target = target;
                PointRelation::Boundary { nearest }
            } else {
                relation(part, table, p, tolerance_m)
            });
        }
    }
    Ok(rows)
}
