// SPDX-License-Identifier: GPL-3.0-or-later
//! Local incidence edits on one scoped graph. Indices here are the authored
//! point and edge order seen by the caller. The builder verifies the resulting
//! graph and translates the point order once at the storage boundary.
use super::super::{
    explicit::{boundary, pair, plane, project},
    fail,
    geometry::point,
    Result,
};
use crate::{
    planar::{self, XY},
    segment::Projection,
};
use formo_api::{
    Element, ElementKind, Failure, MeshTopology, Relation, TopologyEdit, VertexPosition,
};
use sculta_core::math::Vec3;

fn relation(kind: ElementKind, index: usize, targets: Vec<usize>) -> Relation {
    Relation {
        source: Element { kind, index },
        targets,
    }
}

fn get_edge(mesh: &MeshTopology, index: usize) -> Result<[usize; 2]> {
    mesh.edges
        .get(index)
        .copied()
        .ok_or_else(|| Failure::new("edge", "Select a current edge."))
}

fn split_edge(mesh: &mut MeshTopology, edge: usize, t: f64) -> Result<Vec<Relation>> {
    let [a, b] = get_edge(mesh, edge)?;
    if !(0. < t && t < 1.) {
        return fail("parameter", "Split strictly between the edge endpoints.");
    }
    let [p, q] = [mesh.points[a], mesh.points[b]];
    let mid = point(std::array::from_fn(|i| p[i] + (q[i] - p[i]) * t))?;
    if Projection::new(p, q).off2(mid) > 1e-8 {
        return fail(
            "precision",
            "The split point falls off the stored edge by more than 0.1 mm.",
        );
    }
    let next = mesh.edges.len();
    let v = mesh.points.len();
    mesh.points.push(mid);
    mesh.edges[edge] = [a, v];
    mesh.edges.push([v, b]);
    for flags in [&mut mesh.soft, &mut mesh.hidden] {
        if flags.contains(&edge) {
            flags.push(next);
        }
    }
    for ring in mesh.faces.iter_mut().flatten() {
        let at = boundary(ring).position(|e| pair(e) == pair([a, b]));
        if let Some(i) = at {
            ring.insert(i + 1, v);
        }
    }
    Ok(vec![relation(ElementKind::Edge, edge, vec![edge, next])])
}

fn split_face(mesh: &mut MeshTopology, face: usize, vertices: [usize; 2]) -> Result<Vec<Relation>> {
    let rings = mesh
        .faces
        .get(face)
        .ok_or_else(|| Failure::new("face", "Select a current face."))?;
    let outer = &rings[0];
    let [Some(i), Some(j)] = vertices.map(|v| outer.iter().position(|&p| p == v)) else {
        return fail("diagonal", "Choose two vertices of this outer loop.");
    };
    if i == j || mesh.edges.iter().any(|&e| pair(e) == pair(vertices)) {
        return fail("diagonal", "Select a new interior diagonal.");
    }
    let (lo, hi) = (i.min(j), i.max(j));
    let (_, _, axis) = plane(&mesh.points, outer)?;
    let xy = |v: usize| project(mesh.points[v], axis);
    let segment = vertices.map(xy);
    let midpoint = std::array::from_fn(|d| (segment[0][d] + segment[1][d]) * 0.5);
    let inside = |r: &[XY], p| planar::inside::<Failure>(r, p, |_, _| Ok(false));
    let projected = |ring: &[usize]| ring.iter().copied().map(xy).collect::<Vec<_>>();
    if !inside(&projected(outer), midpoint)?
        || rings.iter().any(|ring| {
            boundary(ring).any(|e| {
                !e.iter().any(|p| vertices.contains(p))
                    && planar::segments_meet(segment, e.map(xy), 1e-12)
            })
        })
    {
        return fail(
            "diagonal",
            "The diagonal crosses a boundary or leaves the face.",
        );
    }
    // Keep the child containing the first directed outer segment in place.
    let mut a = vec![outer[..=lo]
        .iter()
        .chain(&outer[hi..])
        .copied()
        .collect::<Vec<_>>()];
    let mut b = vec![outer[lo..=hi].to_vec()];
    let side = projected(&a[0]);
    for hole in &rings[1..] {
        if inside(&side, xy(hole[0]))? {
            a.push(hole.clone());
        } else {
            b.push(hole.clone());
        }
    }
    let second = mesh.faces.len();
    if lo == 0 {
        std::mem::swap(&mut a, &mut b);
    }
    mesh.faces[face] = a;
    mesh.faces.push(b);
    mesh.edges.push(vertices);
    Ok(vec![relation(ElementKind::Face, face, vec![face, second])])
}

/// Rotate an outer loop so the common edge is its implicit closing pair.
fn cut_at(ring: &[usize], start: usize) -> Vec<usize> {
    let next = start + 1;
    ring[next..].iter().chain(&ring[..next]).copied().collect()
}

fn merge_faces(
    mesh: &mut MeshTopology,
    edge: usize,
    attrs: &mut formo_api::MeshAttributes,
) -> Result<Vec<Relation>> {
    let seam = pair(get_edge(mesh, edge)?);
    let mut found = Vec::new();
    for (i, rings) in mesh.faces.iter().enumerate() {
        for (k, ring) in rings.iter().enumerate() {
            if let Some(j) = boundary(ring).position(|e| pair(e) == seam) {
                if k != 0 || found.len() == 2 {
                    return fail("seam", "Merge exactly two outer loops sharing this edge.");
                }
                found.push((i, cut_at(ring, j)));
            }
        }
    }
    let [(first, a), (other, b)] = found.as_slice() else {
        return fail("seam", "Select an edge incident to two faces.");
    };
    let (first, other) = (*first, *other);
    crate::model::attributes::merge(attrs, edge, first, other)?;
    if a.first() != b.last() || a.last() != b.first() {
        return fail(
            "winding",
            "The faces must traverse their shared edge in opposite directions.",
        );
    }
    let (anchor, normal, _) = plane(&mesh.points, a)?;
    if mesh.faces[other].iter().flatten().any(|&i| {
        (Vec3::from_array(mesh.points[i]) - anchor)
            .dot(normal)
            .abs()
            > 1e-4
    }) {
        return fail("non_planar", "Only coplanar faces may be merged.");
    }
    let mut ring = a.clone();
    ring.extend_from_slice(&b[1..b.len() - 1]);
    let seed = mesh.faces[first][0][0];
    if let Some(i) = ring.iter().position(|&v| v == seed) {
        ring.rotate_left(i);
    }
    mesh.faces[first][0] = ring;
    let removed = mesh.faces.remove(other);
    mesh.faces[first].extend(removed.into_iter().skip(1));
    mesh.edges.remove(edge);
    for flags in [&mut mesh.soft, &mut mesh.hidden] {
        flags.retain_mut(|i| {
            if *i == edge {
                return false;
            }
            if *i > edge {
                *i -= 1;
            }
            true
        });
    }
    let mut changes = vec![
        relation(ElementKind::Edge, edge, vec![]),
        relation(ElementKind::Face, first, vec![first]),
        relation(ElementKind::Face, other, vec![first]),
    ];
    for (kind, start, count) in [
        (ElementKind::Face, other, mesh.faces.len()),
        (ElementKind::Edge, edge, mesh.edges.len()),
    ] {
        changes.extend((start..count).map(|i| relation(kind, i + 1, vec![i])));
    }
    Ok(changes)
}

fn move_vertices(
    mesh: &mut MeshTopology,
    positions: Vec<VertexPosition>,
    scale: f64,
) -> Result<Vec<Relation>> {
    if positions.is_empty() || positions.len() > mesh.points.len() {
        return fail("vertex", "Move one or more distinct, existing vertices.");
    }
    let mut seen = vec![false; mesh.points.len()];
    let mut changed = false;
    for (i, p) in positions.into_iter().enumerate() {
        if p.vertex >= seen.len() || std::mem::replace(&mut seen[p.vertex], true) {
            let mut error = Failure::new("vertex", "Use each current vertex at most once.");
            error.item = Some(i);
            return Err(error);
        }
        let v = point(p.point.map(|n| n * scale))?;
        changed |= mesh.points[p.vertex] != v;
        mesh.points[p.vertex] = v;
    }
    if !changed {
        return fail("unchanged", "No vertex changed at model precision.");
    }
    Ok(Vec::new())
}

pub(super) fn apply(
    mesh: &mut MeshTopology,
    edit: TopologyEdit,
    scale: f64,
    attrs: &mut formo_api::MeshAttributes,
) -> Result<Vec<Relation>> {
    match edit {
        TopologyEdit::SetAttributes { attributes } => {
            crate::model::attributes::replace(
                attrs,
                attributes,
                mesh.edges.len(),
                mesh.faces.len(),
            )?;
            Ok(Vec::new())
        }
        TopologyEdit::SplitEdge { edge, parameter } => {
            let change = split_edge(mesh, edge, parameter)?;
            if let Ok(i) = attrs.edges.binary_search_by_key(&edge, |v| v.edge) {
                attrs.edges.push(formo_api::EdgeAttributes {
                    edge: mesh.edges.len() - 1,
                    ..attrs.edges[i].clone()
                });
            }
            Ok(change)
        }
        TopologyEdit::SplitFace { face, vertices } => {
            let change = split_face(mesh, face, vertices)?;
            if let Ok(i) = attrs.faces.binary_search_by_key(&face, |v| v.face) {
                attrs.faces.push(formo_api::FaceAttributes {
                    face: mesh.faces.len() - 1,
                    ..attrs.faces[i].clone()
                });
            }
            Ok(change)
        }
        TopologyEdit::MergeFaces { edge } => merge_faces(mesh, edge, attrs),
        TopologyEdit::ReverseFaces { faces } => {
            if faces.is_empty() || faces.len() > mesh.faces.len() {
                return fail("face", "Reverse one or more distinct faces.");
            }
            let mut seen = vec![false; mesh.faces.len()];
            for (i, face) in faces.into_iter().enumerate() {
                if face >= seen.len() || std::mem::replace(&mut seen[face], true) {
                    let mut error = Failure::new("face", "Choose each current face only once.");
                    error.item = Some(i);
                    return Err(error);
                }
                for ring in &mut mesh.faces[face] {
                    ring[1..].reverse();
                }
            }
            Ok(Vec::new())
        }
        TopologyEdit::MoveVertices { positions } => move_vertices(mesh, positions, scale),
    }
}
