// SPDX-License-Identifier: GPL-3.0-or-later
//! Author-specified incidence. Complete only missing boundary edges, without
//! intersections, welding, coplanar merging or implicit face discovery.
use super::{
    fail,
    geometry::{Point, WireMesh},
    linework::{self, MAX_ITEMS},
    profile, Result,
};
use formo_api::{Failure, MeshTopology};
use sculta_core::math::Vec3;
use serde::Serialize;
use std::{borrow::Cow, collections::HashMap};

#[derive(Clone, Debug, Default, Serialize)]
pub(super) struct Graph {
    #[serde(skip)]
    pub crossing: Option<Box<crate::model::topology::join::crossing::Crossing>>,
    #[serde(skip)]
    pub wire_circle: Option<Box<super::geometry::Radial>>,
    pub flags: Vec<u8>,
    #[serde(skip)]
    pub has_hidden: bool,
    #[serde(skip)]
    pub incidence: Vec<usize>,
    #[serde(skip)]
    pub loose: usize,
    /// Only holed faces need a derived triangulation for analysis.
    #[serde(skip)]
    pub pieces: HashMap<usize, Vec<[u32; 3]>>,
}

pub(super) fn pair([a, b]: [usize; 2]) -> [usize; 2] {
    [a.min(b), a.max(b)]
}

pub(super) fn boundary(ring: &[usize]) -> impl Iterator<Item = [usize; 2]> + '_ {
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(&a, &b)| [a, b])
}

fn bad_face(i: usize, msg: &str) -> Failure {
    let mut error = Failure::new("face", msg);
    error.item = Some(i);
    error
}

fn flags(indices: Vec<usize>, bit: u8, bytes: &mut [u8]) -> Result<()> {
    for index in indices {
        let Some(value) = bytes.get_mut(index).filter(|v| **v & bit == 0) else {
            return fail(
                "edge_flags",
                "Use each existing edge once in each flag list.",
            );
        };
        *value |= bit;
    }
    Ok(())
}

/// Twice the signed area vector, evaluated relative to the first corner.
pub(super) fn area_vector(points: &[Point], outer: &[usize]) -> Vec3 {
    let anchor = Vec3::from_array(points[outer[0]]);
    let p = |i| Vec3::from_array(points[i]) - anchor;
    outer[1..]
        .windows(2)
        .fold(Vec3::ZERO, |sum, e| sum + p(e[0]).cross(p(e[1])))
}

/// The dominant-axis projection is one-to-one on the plane. Work relative
/// to the first stored point to keep the plane check stable far from zero.
pub(super) fn plane(points: &[Point], outer: &[usize]) -> Result<(Vec3, Vec3, usize)> {
    let anchor = Vec3::from_array(points[outer[0]]);
    let normal = area_vector(points, outer);
    let norm = normal.dot(normal).sqrt();
    if norm <= 1e-12 {
        return fail("polygon", "A ring has no usable area.");
    }
    let [x, y, z] = normal.to_array().map(f64::abs);
    let axis = if z >= x.max(y) {
        2
    } else if x >= y {
        0
    } else {
        1
    };
    Ok((anchor, normal / norm, axis))
}

/// Local metric coordinates for offsets and separation on the actual plane.
pub(super) fn plane_axes(origin: Vec3, normal: Vec3, next: Vec3) -> [Vec3; 2] {
    let v = normal.cross(next - origin).normalized();
    [v.cross(normal), v]
}

pub(super) fn project(p: Point, axis: usize) -> [f64; 2] {
    [p[(axis + 1) % 3], p[(axis + 2) % 3]]
}

pub(super) fn validate(
    points: &[Point],
    rings: &[Vec<usize>],
    need_triangles: bool,
) -> Result<Option<Vec<[u32; 3]>>> {
    let (anchor, normal, axis) = plane(points, &rings[0])?;
    let mut projected: Vec<Vec<[f64; 2]>> = Vec::with_capacity(rings.len());
    let mut area: f64 = 0.;
    for (i, ring) in rings.iter().enumerate() {
        let mut xy = Vec::with_capacity(ring.len());
        for &id in ring {
            let p = points[id];
            if (Vec3::from_array(p) - anchor).dot(normal).abs() > 1e-4 {
                return fail(
                    "non_planar",
                    "All corners must lie on the face plane within 0.1 mm.",
                );
            }
            xy.push(project(p, axis));
        }
        let signed = profile::checked_area(&xy)?;
        if i != 0 {
            if signed.signum() == area.signum() {
                return fail("winding", "Wind every hole opposite to its outer loop.");
            }
            profile::check_hole(&projected[0], &projected[1..], &xy)?;
        }
        area += signed;
        projected.push(xy);
    }
    if rings.len() == 1 && !need_triangles {
        return Ok(None);
    }
    let mut local = Vec::new();
    let mut mapping = Vec::new();
    let mut ids = Vec::new();
    for (ring, xy) in rings.iter().zip(projected) {
        let start = local.len() as u32;
        local.extend(xy.into_iter().map(|[x, y]| [x, y, 0.]));
        mapping.extend(ring.iter().map(|&v| v as u32));
        ids.push((start..local.len() as u32).collect::<Vec<_>>());
    }
    let refs = ids.iter().map(Vec::as_slice).collect::<Vec<_>>();
    let triangles = profile::triangulate(&local, &refs, area, false).ok_or_else(|| {
        Failure::new(
            "polygon",
            "Cannot preserve every boundary in the surface projection.",
        )
    })?;
    Ok(Some(
        triangles
            .into_iter()
            .map(|t| t.map(|v| mapping[v as usize]))
            .collect(),
    ))
}

pub(super) fn build(input: MeshTopology, scale: f64, ids: &mut Vec<u16>) -> Result<WireMesh> {
    let MeshTopology {
        points,
        mut edges,
        faces,
        soft,
        hidden,
        curved,
    } = input;
    if !curved.is_empty() {
        return fail("curve", "Explicit edge flags do not encode a curve source.");
    }
    if points.len().max(edges.len()).max(faces.len()) > MAX_ITEMS {
        return fail(
            "limit",
            "Use at most 8192 points, edges and faces per mesh.",
        );
    }
    let mut index = HashMap::with_capacity(edges.len());
    for (i, &edge) in edges.iter().enumerate() {
        index.insert(pair(edge), i);
    }
    let mut graph = Graph {
        incidence: vec![0; edges.len()],
        ..Default::default()
    };
    let mut visited = vec![usize::MAX; points.len()];
    let mut triangles = 0;
    for (i, rings) in faces.iter().enumerate() {
        if rings.is_empty() || rings.len() > profile::MAX_HOLES + 1 {
            return Err(bad_face(
                i,
                "Each face needs an outer ring and at most 32 holes.",
            ));
        }
        let n = rings.iter().map(Vec::len).sum::<usize>();
        if n > profile::MAX_CORNERS || rings.iter().any(|r| r.len() < 3) {
            return Err(bad_face(
                i,
                "Use at least 3 corners per loop and at most 512 per face.",
            ));
        }
        triangles += n + 2 * (rings.len() - 1) - 2;
        if triangles > MAX_ITEMS {
            return fail("limit", "Use at most 8192 surface triangles per mesh.");
        }
        for ring in rings {
            for edge in boundary(ring) {
                if edge[0] >= points.len() || visited[edge[0]] == i {
                    return Err(bad_face(
                        i,
                        "Use distinct, in-range point indices within a face.",
                    ));
                }
                visited[edge[0]] = i;
                let j = *index.entry(pair(edge)).or_insert_with(|| {
                    edges.push(edge);
                    graph.incidence.push(0);
                    edges.len() - 1
                });
                graph.incidence[j] += 1;
            }
        }
    }
    graph.flags.resize(edges.len(), 0);
    flags(soft, 1, &mut graph.flags)?;
    graph.has_hidden = !hidden.is_empty();
    flags(hidden, 2, &mut graph.flags)?;
    graph.loose = graph.incidence.iter().filter(|&&n| n == 0).count();
    let mut wire = linework::ordered(points, Some(edges), scale, ids)?;
    let mut outer = Vec::with_capacity(faces.len());
    for (i, mut rings) in faces.into_iter().enumerate() {
        for v in rings.iter_mut().flatten() {
            *v = usize::from(ids[*v]);
        }
        let pieces = validate(&wire.points, &rings, false).map_err(|mut error| {
            error.item = Some(i);
            error
        })?;
        outer.push(rings.remove(0));
        if let Some(pieces) = pieces {
            graph.pieces.insert(i, pieces);
            wire.holes.resize_with(i, Vec::new);
            wire.holes.push(rings);
        }
    }
    wire.faces = Cow::Owned(outer);
    wire.explicit = Some(Box::new(graph));
    Ok(wire)
}
