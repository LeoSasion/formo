// SPDX-License-Identifier: GPL-3.0-or-later
//! Partition only the original faces that a linked displacement would warp.
//! All cuts precede the sweep. No intermediate graph enters the document.
use super::{
    boundary, divide, fail, pair, plane, relation, ElementKind, MeshTopology, Point, Relation,
    Result, Splits,
};
use crate::model::{explicit, topology::opening};
use formo_api::{EdgeAttributes, MeshAttributes};
use sculta_core::math::Vec3;
use std::collections::BTreeMap;

fn warped(points: &[Point], ring: &[usize]) -> Result<bool> {
    let (anchor, normal, _) = plane(points, ring)?;
    Ok(ring
        .iter()
        .any(|&v| (Vec3::from_array(points[v]) - anchor).dot(normal).abs() > 1e-4))
}

fn needs_fold(request: &[Point], stored: &[Point], ring: &[usize]) -> Result<bool> {
    let required = warped(request, ring)?;
    if required != warped(stored, ring)? {
        return fail("precision", "The crease would change at storage precision.");
    }
    Ok(required)
}

// Match the original strip construction. Start at the fixed-to-moving
// transition regardless of the stored first corner. Each triangle spans
// both runs. Positive projected areas prove coverage of a simple polygon
// by this oriented triangulation. Otherwise use the source triangulator.
fn triangles(points: &[Point], ring: &[usize], stored: &[Point]) -> Result<Vec<[usize; 3]>> {
    let moving = |i: usize| stored[i] != points[i];
    let mut starts = boundary(ring).filter(|&[a, b]| !moving(a) && moving(b));
    if let Some([_, first]) = starts.next() {
        if starts.next().is_none() {
            let mut order = ring.to_vec();
            order.rotate_left(ring.iter().position(|&v| v == first).unwrap());
            let m = order.iter().take_while(|&&v| moving(v)).count();
            let tris: Vec<_> = order[m..]
                .windows(2)
                .map(|w| [first, w[0], w[1]])
                .chain(order[..m].windows(2).map(|w| [w[0], w[1], order[m]]))
                .collect();
            let normal = plane(points, ring)?.1;
            if tris
                .iter()
                .all(|t| explicit::area_vector(points, t).dot(normal) > 1e-12)
            {
                return Ok(tris);
            }
        }
    }
    let mut canonical = ring.to_vec();
    let start = ring
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| points[**a].partial_cmp(&points[**b]).unwrap())
        .unwrap()
        .0;
    canonical.rotate_left(start);
    Ok(explicit::validate(points, &[canonical], true)?
        .unwrap()
        .into_iter()
        .map(|t| t.map(|v| v as usize))
        .collect())
}

fn diagonals(
    points: &[Point],
    ring: &[usize],
    requested: &[Point],
    stored: &[Point],
) -> Result<Vec<[usize; 2]>> {
    let mut opposite = BTreeMap::<[usize; 2], usize>::new();
    let mut diagonals = Vec::new();
    for tri in triangles(points, ring, stored)? {
        for k in 0..3 {
            let [a, b, c] = [tri[k], tri[(k + 1) % 3], tri[(k + 2) % 3]];
            if let Some(d) = opposite.insert(pair([a, b]), c) {
                if needs_fold(requested, stored, &[a, d, b, c])? {
                    diagonals.push([a, b]);
                }
            }
        }
    }
    if diagonals.is_empty() {
        return fail("precision", "Cannot resolve the creases of this face.");
    }
    Ok(diagonals)
}

/// Candidate lines, in the same local coordinates and storage precision as
/// the edit. The display never grants clearance or permission to commit.
pub(in crate::model) fn preview(
    points: &[Point],
    moved: &[bool],
    transform: impl Fn(Point) -> Result<Point>,
) -> Result<Vec<[Point; 2]>> {
    let ring: Vec<_> = (0..points.len()).collect();
    let requested: Vec<_> = points
        .iter()
        .zip(moved)
        .map(|(&p, &m)| if m { transform(p) } else { Ok(p) })
        .collect::<Result<_>>()?;
    let stored = requested
        .iter()
        .map(|&p| crate::model::geometry::precise_point(p, "The fold would lose precision."))
        .collect::<Result<Vec<_>>>()?;
    if !needs_fold(&requested, &stored, &ring)? {
        return Ok(Vec::new());
    }
    Ok(diagonals(points, &ring, &requested, &stored)?
        .into_iter()
        .map(|pair| pair.map(|i| stored[i]))
        .collect())
}

pub(in crate::model::topology) fn partition(
    mesh: &mut MeshTopology,
    attrs: &mut MeshAttributes,
    requested: &[Point],
    stored: &[Point],
    retained: &mut opening::Retained,
) -> Result<Vec<Relation>> {
    let mut changes = Vec::new();
    let mut remaining = 128usize;
    for face in 0..mesh.faces.len() {
        let rings = &mesh.faces[face];
        let ring = &rings[0];
        let moved = |&v: &usize| stored[v] != mesh.points[v];
        if ring.len() <= 3
            || !ring.iter().any(moved)
            || ring.iter().all(moved)
            || !needs_fold(requested, stored, ring)?
        {
            continue;
        }
        if rings.len() != 1
            || !mesh.curved.is_empty()
            || attrs.faces.iter().any(|r| r.face == face && r.protected)
        {
            return fail(
                "protected",
                "Keep holes, curves and protected faces intact when folding.",
            );
        }
        if ring.len() > 130 {
            return fail("limit", "Choose a smaller face for folding.");
        }
        if changes.is_empty() {
            *retained = opening::graph_controls(mesh)?;
        }
        let diagonals = diagonals(&mesh.points, ring, requested, stored)?;
        if diagonals.len() > remaining {
            return fail("limit", "Use at most 128 creases per linked move.");
        }
        remaining -= diagonals.len();
        let mut children = vec![face];
        for vertices in diagonals {
            let parent = *children
                .iter()
                .find(|&&i| vertices.iter().all(|v| mesh.faces[i][0].contains(v)))
                .ok_or_else(|| formo_api::Failure::new("diagonal", "Fold lines must not cross."))?;
            let child = mesh.faces.len();
            let edge = mesh.edges.len();
            let split = divide(mesh, &[parent], &vertices, false, attrs, Splits::default())?;
            if mesh.edges.len() != edge + 1
                || mesh.faces.len() != child + 1
                || pair(mesh.edges[edge]) != pair(vertices)
                || split.len() != 1
            {
                return fail("diagonal", "Keep the original edges intact while folding.");
            }
            if let Ok(i) = attrs.faces.binary_search_by_key(&face, |r| r.face) {
                if let Some(layer) = attrs.faces[i].layer.clone() {
                    attrs.edges.push(EdgeAttributes {
                        edge,
                        layer: Some(layer),
                        ..Default::default()
                    });
                }
            }
            children.push(child);
        }
        for &i in &children {
            explicit::validate(stored, &mesh.faces[i], false)?;
            explicit::validate(requested, &mesh.faces[i], false)?;
        }
        changes.push(relation(ElementKind::Face, face, children));
    }
    if !changes.is_empty() {
        retained.remap(&changes)?;
    }
    Ok(changes)
}
