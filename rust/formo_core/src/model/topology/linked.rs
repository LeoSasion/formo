// SPDX-License-Identifier: GPL-3.0-or-later
//! Direct edits use the existing vertex identities. All incident surfaces and
//! wires move with them, including every side of a non-manifold junction.
mod sweep;

use super::{connectivity::SurfaceGraph, fail, opening, Result};
use crate::model::geometry::{precise_point, Point};
use formo_api::{Element, ElementKind, Failure, MeshAttributes, VertexPosition};
use sculta_core::math::Vec3;

const GAP: f64 = 0.0001;

#[derive(Clone, Copy)]
struct Track {
    from: Vec3,
    requested: Vec3,
    stored: Vec3,
}

impl Track {
    fn moving(self) -> bool {
        self.from != self.stored
    }
}

pub(super) fn shifted(
    graph: &SurfaceGraph<'_>,
    element: Element,
    delta: Point,
    attrs: &MeshAttributes,
) -> Result<Vec<VertexPosition>> {
    let mesh = graph.mesh;
    let missing = || {
        Failure::new(
            "element",
            "Pick an existing vertex, edge or face on this mesh.",
        )
    };
    let i = element.index;
    let vertices = match element.kind {
        ElementKind::Vertex if i < mesh.points.len() => vec![i],
        ElementKind::Vertex => return Err(missing()),
        ElementKind::Edge => mesh.edges.get(i).ok_or_else(missing)?.to_vec(),
        ElementKind::Face => mesh
            .faces
            .get(i)
            .ok_or_else(missing)?
            .iter()
            .flatten()
            .copied()
            .collect(),
    };
    let d = Vec3::from_array(delta);
    if !d.dot(d).is_finite() || d.dot(d) <= GAP * GAP {
        return fail("distance", "Move the element by more than 0.1 mm.");
    }
    let protected = opening::protected_vertices(mesh, Some(attrs));
    if vertices.iter().any(|v| protected.contains(v)) {
        return fail("hidden", "The edit would move a hidden edge or face.");
    }
    let mut tracks = mesh
        .points
        .iter()
        .map(|&p| {
            let from = Vec3::from_array(p);
            Track {
                from,
                requested: from,
                stored: from,
            }
        })
        .collect::<Vec<_>>();
    let mut positions = Vec::with_capacity(vertices.len());
    for vertex in vertices {
        let t = &mut tracks[vertex];
        t.requested = t.from + d;
        let point = precise_point(
            t.requested.to_array(),
            "Cannot preserve the requested displacement at this location.",
        )?;
        t.stored = Vec3::from_array(point);
        let motion = t.stored - t.from;
        if motion.dot(d.normalized()) <= GAP {
            return fail("precision", "The stored displacement must exceed 0.1 mm.");
        }
        positions.push(VertexPosition { vertex, point });
    }
    if mesh
        .soft
        .iter()
        .chain(mesh.curved.iter())
        .any(|&e| mesh.edges[e].iter().any(|&v| tracks[v].moving()))
    {
        return fail("curve", "Do not bend or detach a smooth or curved edge.");
    }
    sweep::verify(graph, &tracks)?;
    Ok(positions)
}
