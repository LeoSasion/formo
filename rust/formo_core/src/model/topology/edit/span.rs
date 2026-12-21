// SPDX-License-Identifier: GPL-3.0-or-later
//! Cross existing partitions along one observed straight stroke. Face
//! numbers constrain the editable span. Only original topology can
//! establish a joint. A rendered triangle never supplies a seam.
use super::{plane, visible_face, MeshTopology, Point, Result, Splits};
use crate::model::topology::{
    connectivity::SurfaceGraph,
    intersections::{collinear, projected_join},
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
