// SPDX-License-Identifier: GPL-3.0-or-later
//! A point contact alone does not connect two faces. For a transition
//! through a junction, walk the entire disk of incident surface sectors.
use super::{uncertain, visible_face, EdgeUse, MeshAttributes, Point, Result, SurfaceGraph, Vec3};
use crate::model::topology::intersections::projected_side;
use crate::segment::Projection;

pub(super) fn cross(
    graph: &SurfaceGraph<'_>,
    faces: [usize; 2],
    line: [Point; 2],
    axis: usize,
    attrs: &MeshAttributes,
) -> Result<usize> {
    let mesh = graph.mesh;
    let [from, to] = faces;
    let chord = Projection::new(line[0], line[1]);
    let outer = &mesh.faces[from][0];
    let mut candidates = outer.iter().enumerate().filter(|&(_, &v)| {
        let p = mesh.points[v];
        if projected_side(line, p, axis) != 0. {
            return false;
        }
        let t = chord.parameter(p);
        t > 0. && t < 1. && mesh.faces[to][0].contains(&v)
    });
    let (corner, &v) = candidates.next().ok_or_else(uncertain)?;
    if candidates.next().is_some() {
        return Err(uncertain());
    }
    let point = mesh.points[v];
    let (origin, normal, _) = super::plane(&mesh.points, outer)?;
    let (end, other, _) = super::plane(&mesh.points, &mesh.faces[to][0])?;
    // Long neighboring sectors can exceed the tolerance relative to
    // only one side of the transition. The drawing order cannot decide.
    let supports = [(origin, normal), (end, other)];
    let first = graph.corners.face(from)[corner];
    let mut outgoing = first;
    let degree = graph.corners.degree(v);
    let mut reached = false;
    for k in 0..degree {
        let EdgeUse {
            face, ring, corner, ..
        } = outgoing;
        if ring != 0 || !graph.ordinary(outgoing.edge) {
            return Err(uncertain());
        }
        // Faces touched only at the junction stay intact, but they must
        // describe the same visible sheet. Never skip a fold or hidden gap.
        visible_face(attrs, face)?;
        super::check_plane(mesh, face, &supports)?;
        let previous = graph.around(outgoing, v).ok_or_else(uncertain)?;
        let row = &mesh.faces[face][0];
        if row[corner] != v {
            return Err(uncertain());
        }
        let a = mesh.points[row[(corner + 1) % row.len()]];
        let b = mesh.points[row[previous.corner]];
        // Convex or straight sectors, one revolution. Only the two cut
        // faces may straddle the stroke. Every other sector must lie
        // strictly on one side, excluding overlaps and double winding.
        let turn = projected_side([point, a], b, axis) * normal.to_array()[axis];
        if turn < 0.
            || (turn == 0. && {
                let p = Vec3::from_array(point);
                (Vec3::from_array(a) - p).dot(Vec3::from_array(b) - p) >= 0.
            })
        {
            return Err(uncertain());
        }
        let side = [a, b].map(|q| projected_side(line, q, axis));
        let crosses = side[0].is_sign_positive() != side[1].is_sign_positive();
        if side.contains(&0.) || crosses != (face == from || face == to) {
            return Err(uncertain());
        }
        reached |= face == to;
        outgoing = graph.twin(previous).ok_or_else(uncertain)?;
        if outgoing.face == from {
            if reached && k + 1 == degree && outgoing.corner == first.corner && outgoing.ring == 0 {
                return Ok(v);
            }
            break;
        }
    }
    Err(uncertain())
}
