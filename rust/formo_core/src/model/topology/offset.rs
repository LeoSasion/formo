// SPDX-License-Identifier: GPL-3.0-or-later
//! Partition a single face into two regions sharing a real, editable loop.
//! Offsets are in the local plane, not the dominant-axis projection.
use super::super::{
    explicit::{plane, plane_axes},
    fail,
    geometry::{precise_point, Point},
    profile::MAX_CORNERS,
    Result,
};
use crate::{
    planar::{self, XY},
    segment::Projection,
};
use formo_api::{Failure, MeshTopology};
use i_overlay::mesh::float::{
    outline::offset::OutlineOffset,
    style::{LineJoin, OutlineStyle},
};
use sculta_core::math::Vec3;

fn invalid() -> Failure {
    Failure::new(
        "offset",
        "Choose a smaller offset with one simple surviving region.",
    )
}

fn xy3([x, y]: XY) -> Point {
    [x, y, 0.]
}

pub(in crate::model) fn isolated(
    faces: usize,
    edges: usize,
    loops: impl Iterator<Item = usize>,
) -> bool {
    faces == 1 && loops.sum::<usize>() == edges
}

/// A collapsed segment and an added bevel may leave the point count
/// unchanged. Require the original directed supports in cyclic order.
fn follows_edges(outer: &[XY], shifted: &[XY], distance: f64) -> bool {
    let n = outer.len();
    (0..n).any(|first| {
        (0..n).all(|i| {
            let [x, y] = outer[i];
            let [u, v] = outer[(i + 1) % n];
            let (dx, dy) = (u - x, v - y);
            let len = dx.hypot(dy);
            let on_line =
                |[a, b]: XY| ((dx * (b - y) - dy * (a - x)) / len - distance).abs() < 1e-7;
            let p = shifted[(first + i) % n];
            let q = shifted[(first + i + 1) % n];
            on_line(p) && on_line(q) && dx * (q[0] - p[0]) + dy * (q[1] - p[1]) > 0.
        })
    })
}

/// The outline library removes collinear corners. A user split is part of
/// the model. Keep it only if its perpendicular translation still lies in
/// exactly one new segment. An offset must not silently erase a division.
fn offset_loop(outer: &[XY], distance: f64) -> Result<Vec<XY>> {
    let n = outer.len();
    if n > MAX_CORNERS / 2 {
        return fail("limit", "The band must fit both boundaries in 512 corners.");
    }
    let mut splits = vec![];
    let unit = |[a, b]: XY, [x, y]: XY| {
        let norm = (x - a).hypot(y - b);
        [(x - a) / norm, (y - b) / norm]
    };
    for (i, &p) in outer.iter().enumerate() {
        let [u, v] = unit(outer[(i + n - 1) % n], p);
        let [x, y] = unit(p, outer[(i + 1) % n]);
        let dot = u * x + v * y;
        let turn = u * y - v * x;
        // The previous tool cuts a miter beyond two offset lengths
        // measured along the shifted edge. Do not substitute a clipped tip.
        if turn * distance < 0. && dot <= -0.6 {
            return fail(
                "offset_corner",
                "This offset requires a bevel at an acute corner.",
            );
        }
        if turn.abs() < 1e-12 && dot > 0. {
            splits.push([p[0] - distance * v, p[1] + distance * u]);
        }
    }
    let style = OutlineStyle::new(-distance)
        .line_join(LineJoin::Miter(2. * 0.5_f64.atan()))
        .miter_min_turn(0.);
    let regions = (&outer).outline_as::<i64>(&style);
    let [region] = regions.as_slice() else {
        return Err(invalid());
    };
    let [raw] = region.as_slice() else {
        return Err(invalid());
    };
    // Intersections of shifted diagonal edges can leave construction
    // vertices on a straight segment. Remove only these geometric
    // redundancies here. Original user splits are restored below.
    let n_raw = raw.len();
    let ring: Vec<_> = raw
        .iter()
        .copied()
        .enumerate()
        .filter_map(|(i, p)| {
            let a = raw[(i + n_raw - 1) % n_raw];
            let b = raw[(i + 1) % n_raw];
            let edge = Projection::new(xy3(a), xy3(b));
            (edge.off2(xy3(p)) >= 1e-18).then_some(p)
        })
        .collect();
    if ring.len() < 3 || ring.len() + splits.len() != n {
        return Err(invalid());
    }
    if splits.is_empty() {
        return Ok(ring);
    }
    let mut insertions = vec![Vec::new(); ring.len()];
    for p in splits {
        let mut hit = None;
        for (i, &a) in ring.iter().enumerate() {
            let b = ring[(i + 1) % ring.len()];
            let edge = Projection::new(xy3(a), xy3(b));
            let t = edge.parameter(xy3(p));
            if t <= 0. || t >= 1. || edge.off2(xy3(p)) >= 1e-14 {
                continue;
            }
            if hit.replace((i, t)).is_some() {
                return Err(invalid());
            }
        }
        let (i, t) = hit.ok_or_else(invalid)?;
        insertions[i].push((t, p));
    }
    let mut full = Vec::with_capacity(n);
    for (&start, mut rest) in ring.iter().zip(insertions) {
        full.push(start);
        rest.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        full.extend(rest.into_iter().map(|(_, p)| p));
    }
    Ok(full)
}

pub(super) fn contour(
    mesh: &MeshTopology,
    face: usize,
    distance: f64,
) -> Result<(Vec<Point>, Vec<usize>)> {
    let rings = mesh
        .faces
        .get(face)
        .ok_or_else(|| Failure::new("face", "Choose a current face."))?;
    if mesh.faces.len() > 1 {
        // A new inner panel cannot absorb an existing boundary or
        // expand through the neighboring faces of a solid.
        if distance <= 0. || rings.len() != 1 {
            return fail("offset_scope", "Offset a simple face toward its interior.");
        }
    } else if !isolated(
        mesh.faces.len(),
        mesh.edges.len(),
        rings.iter().map(Vec::len),
    ) {
        return fail(
            "offset_scope",
            "Choose an independent planar face without free edges.",
        );
    }
    if !distance.is_finite() || distance.abs() <= 1e-4 || distance.abs() > 1e9 {
        return fail("size", "Offset by more than the weld tolerance of 0.1 mm.");
    }
    let (origin, normal, _) = plane(&mesh.points, &rings[0])?;
    let [du, dv] = plane_axes(origin, normal, Vec3::from_array(mesh.points[rings[0][1]]));
    let local = |i: usize| {
        let delta = Vec3::from_array(mesh.points[i]) - origin;
        [delta.dot(du), delta.dot(dv)]
    };
    let outer: Vec<_> = rings[0].iter().copied().map(local).collect();
    let path = offset_loop(&outer, distance)?;
    if !follows_edges(&outer, &path, distance) {
        return Err(invalid());
    }
    let points = path
        .iter()
        .map(|&[x, y]| (origin + du * x + dv * y).to_array())
        .collect();
    let mut enclosed = Vec::new();
    if distance > 0. {
        for (i, hole) in rings.iter().enumerate().skip(1) {
            // The explicit builder checks strict containment after rounding.
            if planar::inside::<Failure>(&path, local(hole[0]), |_, _| Ok(false))? {
                enclosed.push(i);
            }
        }
    }
    Ok((points, enclosed))
}

pub(super) fn apply_isolated(
    mesh: &mut MeshTopology,
    face: usize,
    distance: f64,
    mut points: Vec<Point>,
    enclosed: &[usize],
) -> Result<()> {
    for p in &mut points {
        *p = precise_point(*p, "The offset is too far from the local origin.")?;
    }
    let next: Vec<_> = (mesh.points.len()..mesh.points.len() + points.len()).collect();
    // The old directed edges stay first. Explicit construction appends
    // missing edges once for both faces and publishes the point permutation.
    if distance > 0. {
        super::edit::insert_panel(mesh, face, next, enclosed);
        // Offsets have always enumerated the new ring before existing holes.
        mesh.faces[face][1..].rotate_right(1);
    } else {
        let mut hole = mesh.faces[face][0].clone();
        hole.reverse();
        mesh.faces.push(vec![next, hole]);
    }
    mesh.points.extend(points);
    // Check the stored coordinates against the very plane that subsequent
    // picks and pulls will use. Per-axis rounding alone is insufficient on
    // a tilted face. Explicit construction adds one edge per new corner.
    let band = if distance > 0. {
        face
    } else {
        mesh.faces.len() - 1
    };
    let (anchor, normal, _) = plane(&mesh.points, &mesh.faces[band][0])?;
    if !mesh
        .faces
        .iter()
        .flatten()
        .all(|r| super::pull::coplanar(&mesh.points, anchor, normal, r))
    {
        return fail("precision", "Cannot keep the band and panel on one plane.");
    }
    Ok(())
}
