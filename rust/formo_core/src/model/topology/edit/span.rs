// SPDX-License-Identifier: GPL-3.0-or-later
//! Cross existing partitions along one observed straight stroke. Face
//! numbers constrain the editable span. Only original topology can
//! establish a joint. A rendered triangle never supplies a seam.
use super::{plane, visible_face, MeshTopology, Point, Result, Splits};
use crate::model::topology::{
    connectivity::SurfaceGraph,
    intersections::{collinear, projected_join, projected_side},
};
use crate::segment::Projection;
use formo_api::{BoundaryPoint, EdgeUse, Failure, MeshAttributes};
use sculta_core::math::Vec3;
use std::collections::BTreeSet;

mod junction;

const TOLERANCE: f64 = 0.00005;

fn uncertain() -> Failure {
    Failure::new(
        "partition",
        "Cross each visible coplanar partition once, in drawing order.",
    )
}

fn precision() -> Failure {
    Failure::new("precision", "A partition joint changes at file precision.")
}

#[derive(Clone, Copy)]
enum Joint {
    Corner(usize),
    Split(usize, Point),
}

impl Joint {
    fn point(self, m: &MeshTopology) -> Point {
        match self {
            Self::Corner(v) => m.points[v],
            Self::Split(_, p) => p,
        }
    }
}

fn check_plane(mesh: &MeshTopology, face: usize, supports: &[(Vec3, Vec3)]) -> Result<()> {
    let rings = mesh.faces.get(face).ok_or_else(uncertain)?;
    let (_, n, _) = plane(&mesh.points, &rings[0])?;
    for &(anchor, normal) in supports {
        if n.dot(normal) < 1. - 5e-11
            || rings.iter().flatten().any(|&v| {
                (Vec3::from_array(mesh.points[v]) - anchor)
                    .dot(normal)
                    .abs()
                    >= TOLERANCE
            })
        {
            return Err(uncertain());
        }
    }
    Ok(())
}

/// Walk the complete planar disk around a joint where a segmented stroke
/// can change direction. Every occupied spoke needs two opposite uses.
/// Loose branches do not supply any part of the surface.
pub(in crate::model::topology) fn arc_disk(
    g: &SurfaceGraph<'_>,
    v: usize,
    faces: [usize; 2],
) -> Result<()> {
    arc_fan(g, v, faces, false, 0..0)
}

fn arc_fan(
    g: &SurfaceGraph<'_>,
    v: usize,
    faces: [usize; 2],
    open: bool,
    run: std::ops::Range<usize>,
) -> Result<()> {
    let [from, to] = faces;
    let mesh = g.mesh;
    let ordinary = |edge| {
        g.ordinary(edge)
            || (run.contains(&edge)
                && mesh.hidden.binary_search(&edge).is_err()
                && mesh.soft.binary_search(&edge).is_err())
    };
    let outer = &mesh.faces[from][0];
    let (origin, normal, axis) = plane(&mesh.points, outer)?;
    let (end, other, _) = plane(&mesh.points, &mesh.faces[to][0])?;
    let supports = [(origin, normal), (end, other)];
    let corner = outer.iter().position(|&i| i == v).ok_or_else(uncertain)?;
    let first = if open {
        // A removed panel leaves exactly one outgoing and one incoming
        // boundary. Traverse every remaining sector from the outgoing end.
        let mut ends = g.spokes(v).iter().filter_map(|&e| {
            let &[k] = g.uses[e].as_slice() else {
                return None;
            };
            let u = g.corners.at(k);
            (u.ring == 0 && mesh.faces[u.face][0][u.corner] == v).then_some(u)
        });
        let start = ends.next().ok_or_else(uncertain)?;
        if ends.next().is_some() {
            return Err(uncertain());
        }
        start
    } else {
        g.corners.face(from)[corner]
    };
    let mut outgoing = first;
    let degree = g
        .spokes(v)
        .iter()
        .filter(|&&e| !g.uses[e].is_empty())
        .count();
    let p = Vec3::from_array(mesh.points[v]);
    let mut total = 0.;
    let mut seen = false;
    for k in 0..degree {
        if outgoing.ring != 0 || !ordinary(outgoing.edge) {
            return Err(uncertain());
        }
        check_plane(mesh, outgoing.face, &supports)?;
        let previous = g.around(outgoing, v).ok_or_else(uncertain)?;
        let row = &mesh.faces[outgoing.face][0];
        if row[outgoing.corner] != v {
            return Err(uncertain());
        }
        let a = mesh.points[row[(outgoing.corner + 1) % row.len()]];
        let b = mesh.points[row[previous.corner]];
        let sign = projected_side([mesh.points[v], a], b, axis) * normal.to_array()[axis];
        let (a, b) = (Vec3::from_array(a) - p, Vec3::from_array(b) - p);
        if sign < 0. || sign == 0. && a.dot(b) >= 0. {
            return Err(uncertain());
        }
        total += a.cross(b).dot(normal).abs().atan2(a.dot(b));
        seen |= outgoing.face == to;
        if open && g.uses[previous.edge].len() == 1 {
            if k + 2 == degree
                && seen
                && ordinary(previous.edge)
                && total < std::f64::consts::TAU - 1e-7
            {
                return Ok(());
            }
            return Err(uncertain());
        }
        outgoing = g.twin(previous).ok_or_else(uncertain)?;
        if outgoing == first && !open {
            if k + 1 == degree && seen && (total - std::f64::consts::TAU).abs() < 1e-7 {
                return Ok(());
            }
            break;
        }
    }
    Err(uncertain())
}

/// A split arc keeps one ID across all panels. A missing side after
/// extracting a panel must end at a proven planar junction.
pub(in crate::model::topology) fn verify_divided_run(
    g: &SurfaceGraph<'_>,
    edges: std::ops::Range<usize>,
) -> Result<()> {
    let mut last: Option<[Option<usize>; 2]> = None;
    let mut owners = BTreeSet::new();
    let mut changed = false;
    for i in edges.clone() {
        let mut side = [None, None];
        for &k in &g.uses[i] {
            let u = g.corners.at(k);
            if u.ring != 0 || side[usize::from(u.reversed)].replace(u.face).is_some() {
                return Err(uncertain());
            }
        }
        let one = |s: [Option<usize>; 2]| s[0].or(s[1]).ok_or_else(uncertain);
        let current = one(side)?;
        if let Some(prev) = last {
            let v = g.mesh.edges[i][0];
            if side == prev {
                if g.spokes(v)
                    .iter()
                    .filter(|&&e| !g.uses[e].is_empty())
                    .count()
                    != 2
                {
                    return Err(uncertain());
                }
                continue;
            }
            let open = prev.contains(&None) || side.contains(&None);
            arc_fan(g, v, [one(prev)?, current], open, edges.clone())?;
            changed = true;
        }
        if !side.into_iter().flatten().all(|id| owners.insert(id)) {
            return Err(uncertain());
        }
        last = Some(side);
    }
    if !changed {
        return Err(uncertain());
    }
    Ok(())
}

fn meeting(
    g: &SurfaceGraph<'_>,
    from: usize,
    to: usize,
    line: [Point; 2],
    axis: usize,
    attrs: &MeshAttributes,
) -> Result<Joint> {
    let m = g.mesh;
    let mut joint = None;
    for &u in g.corners.face(from) {
        if u.ring != 0 || !g.twin(u).is_some_and(|v| v.face == to && v.ring == 0) {
            continue;
        }
        let indices = m.edges[u.edge];
        let edge = indices.map(|v| m.points[v]);
        let Some(p) = projected_join(edge, line, axis)? else {
            continue;
        };
        // A bent divider may be used at the start or end as well as
        // crossed in its interior. Only an interior hit changes faces.
        if line.contains(&p) && edge.contains(&p) {
            continue;
        }
        if !g.ordinary(u.edge) {
            return Err(uncertain());
        }
        let next = if let Some(i) = edge.iter().position(|&q| q == p) {
            Joint::Corner(indices[i])
        } else {
            Joint::Split(u.edge, p)
        };
        // Two collinear source segments can both lead to the same corner.
        match (joint, next) {
            (None, _) => joint = Some(next),
            (Some(Joint::Corner(a)), Joint::Corner(b)) if a == b => {}
            _ => return Err(uncertain()),
        }
    }
    let v = match joint {
        Some(split @ Joint::Split(..)) => return Ok(split),
        Some(Joint::Corner(v)) if g.corners.degree(v) == 2 => v,
        _ => junction::cross(g, [from, to], line, axis, attrs)?,
    };
    // Loose-wire contacts use one straight 3-D chord. A projected
    // coincidence must not bend that chord at an old vertex.
    if !collinear(line, m.points[v]) {
        return Err(precision());
    }
    Ok(Joint::Corner(v))
}

fn plan(
    mesh: &MeshTopology,
    faces: &[usize],
    ends: [BoundaryPoint; 2],
    vertices: [usize; 2],
    attrs: &MeshAttributes,
    splits: &Splits,
) -> Result<Vec<Joint>> {
    let g = SurfaceGraph::read(mesh)?;
    let (anchor, normal, axis) = plane(&mesh.points, &mesh.faces[faces[0]][0])?;
    let mut seen = BTreeSet::new();
    for &face in faces {
        if !seen.insert(face) {
            return Err(uncertain());
        }
        visible_face(attrs, face)?;
        check_plane(mesh, face, &[(anchor, normal)])?;
    }
    let visible = |e| !mesh.hidden.contains(&e) && !mesh.curved.contains(&e);
    for (i, end) in ends.into_iter().enumerate() {
        if end.parameter > 0. && end.parameter < 1. {
            if !visible(end.edge) {
                return Err(uncertain());
            }
            // Splitting an endpoint also inserts the point into *all*
            // adjacent rings, including any third face at a junction.
            for &i in &g.uses[end.edge] {
                visible_face(attrs, g.corners.at(i).face)?;
            }
        } else {
            // A vertex may be represented by either original boundary
            // edge. Require at least one visible incident edge on this loop.
            let face = if i == 0 {
                faces[0]
            } else {
                faces[faces.len() - 1]
            };
            if !g.corners.face(face).iter().any(|u| {
                u.ring == 0 && mesh.edges[u.edge].contains(&vertices[i]) && visible(u.edge)
            }) {
                return Err(uncertain());
            }
        }
    }
    let line = vertices.map(|v| mesh.points[v]);
    let stored = vertices.map(|v| {
        splits
            .rounded
            .iter()
            .find(|(i, _)| *i == v)
            .map_or(mesh.points[v], |&(_, p)| p)
    });
    let along = Projection::new(line[0], line[1]);
    let after = Projection::new(stored[0], stored[1]);
    let mut marks = Vec::with_capacity(faces.len() - 1);
    let mut previous = 0.;
    let mut next_previous = 0.;
    for pair in faces.windows(2) {
        let on = |stroke| meeting(&g, pair[0], pair[1], stroke, axis, attrs);
        let joint = on(line)?;
        let p = joint.point(mesh);
        let t = along.parameter(p);
        if t <= previous || t >= 1. || along.off2(p) >= TOLERANCE * TOLERANCE {
            return Err(uncertain());
        }
        previous = t;
        let rounded = p.map(|x| f64::from(x as f32));
        let at = after.parameter(rounded);
        if at <= next_previous || at >= 1. || after.off2(rounded) >= TOLERANCE * TOLERANCE {
            return Err(precision());
        }
        next_previous = at;
        if line != stored {
            match (joint, on(stored).map_err(|_| precision())?) {
                (Joint::Corner(a), Joint::Corner(b)) if a == b => {}
                (Joint::Split(a, _), Joint::Split(b, q))
                    if a == b
                        && (0..3).all(|i| {
                            (q[i] - p[i]).abs() < TOLERANCE && (q[i] - rounded[i]).abs() < TOLERANCE
                        }) => {}
                _ => return Err(precision()),
            }
        }
        marks.push(joint);
    }
    Ok(marks)
}

pub(super) fn cross(
    mesh: &mut MeshTopology,
    faces: &[usize],
    ends: [BoundaryPoint; 2],
    vertices: [usize; 2],
    attrs: &mut MeshAttributes,
    splits: &mut Splits,
) -> Result<Vec<usize>> {
    let marks = plan(mesh, faces, ends, vertices, attrs, splits)?;
    let mut joints = Vec::with_capacity(faces.len() + 1);
    joints.push(vertices[0]);
    for joint in marks {
        joints.push(match joint {
            Joint::Corner(v) => v,
            Joint::Split(edge, p) => splits.insert(mesh, edge, p, attrs)?,
        });
    }
    joints.push(vertices[1]);
    Ok(joints)
}
