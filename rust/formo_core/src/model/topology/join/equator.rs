// SPDX-License-Identifier: GPL-3.0-or-later
//! Reuse an entire circular boundary on a turned shell. No projection,
//! splitting or partial overlap can authorize this three-sided seam.
use super::{
    conflict, distance, inherit, limit, pair, plane, project, Mesh, MeshTopology, Object, Plan,
    Result,
};
use crate::model::{geometry::Radial, topology::connectivity::SurfaceGraph};
use sculta_core::math::Vec3;
use std::collections::{HashMap, HashSet};

pub(in crate::model) struct Equator {
    pub profile: Radial,
    pub vertices: Vec<usize>,
}

/// The final face is the disk. The order of its outer loop retains the
/// source seam and winding. Verify the complete fan again on FM import.
pub(in crate::model) fn verify(
    mesh: &MeshTopology,
    section: Radial,
    disk: Radial,
) -> Result<Vec<usize>> {
    verify_at(mesh, section, disk, 0..section.sides as usize)
}

pub(super) fn verify_at(
    mesh: &MeshTopology,
    section: Radial,
    disk: Radial,
    profile: std::ops::Range<usize>,
) -> Result<Vec<usize>> {
    let last = mesh.faces.len().checked_sub(1).ok_or_else(conflict)?;
    let [ring] = mesh.faces[last].as_slice() else {
        return Err(conflict());
    };
    if last == 0
        || !disk.smooth
        || disk.height != 0.
        || disk.radius != section.radius
        || disk.sides as usize != ring.len()
        || !(3..=512).contains(&ring.len())
        || !mesh.hidden.is_empty()
    {
        return Err(conflict());
    }
    let graph = SurfaceGraph::read(mesh)?;
    if graph.uses.iter().any(|u| !(2..=3).contains(&u.len())) {
        return Err(conflict());
    }
    // After removing the disk, the shell must be connected across edges.
    // For a closed oriented shell with two uses per edge, Euler 2 also
    // excludes pinched vertices (splitting a disconnected fan raises it).
    if mesh.points.len() + last != mesh.edges.len() + 2
        || (0..mesh.points.len()).any(|v| graph.spokes(v).len() < 3)
    {
        return Err(conflict());
    }
    let mut seen = vec![false; last];
    let mut pending = vec![0];
    while let Some(i) = pending.pop() {
        if std::mem::replace(&mut seen[i], true) {
            continue;
        }
        for &corner in graph.corners.face(i) {
            for other in graph.adjacent(corner) {
                if other.face != last && !seen[other.face] {
                    pending.push(other.face);
                }
            }
        }
    }
    if seen.contains(&false) {
        return Err(conflict());
    }
    let (origin, normal, _) = plane(&mesh.points, ring)?;
    let tol = (disk.radius * 5e-7).clamp(1e-8, 0.00005);
    if normal.to_array()[2].abs() > 1e-7 || origin.dot(normal).abs() >= tol {
        return Err(conflict());
    }
    let point = |i: usize| Vec3::from_array(mesh.points[i]);
    let axis = point(ring[0]);
    let y = normal.cross(axis);
    let mut signed = Vec::with_capacity(mesh.points.len());
    let seam: HashSet<_> = ring.iter().copied().collect();
    for v in 0..mesh.points.len() {
        let p = point(v);
        let h = p.dot(normal);
        if (p.dot(p).sqrt() - disk.radius).abs() >= tol || seam.contains(&v) != (h.abs() < tol) {
            return Err(conflict());
        }
        signed.push(if seam.contains(&v) {
            0
        } else if h > 0. {
            1
        } else {
            -1
        });
    }
    for (i, &v) in ring.iter().enumerate() {
        let (s, c) = (std::f64::consts::TAU * i as f64 / ring.len() as f64).sin_cos();
        let error = point(v) - axis * c - y * s;
        if error.dot(error) >= tol * tol {
            return Err(conflict());
        }
    }
    let mut sides = Vec::with_capacity(last);
    for f in &mesh.faces[..last] {
        let [r] = f.as_slice() else {
            return Err(conflict());
        };
        let mut side = 0;
        let mut on_plane = 0;
        for &v in r {
            if signed[v] == 0 {
                on_plane += 1;
                continue;
            }
            if side != 0 && side != signed[v] {
                return Err(conflict());
            }
            side = signed[v];
        }
        if side == 0
            || on_plane > 2
            || on_plane == 2
                && !r
                    .iter()
                    .zip(r.iter().cycle().skip(1))
                    .any(|(&a, &b)| signed[a] == 0 && signed[b] == 0)
        {
            return Err(conflict());
        }
        sides.push(side);
    }
    let mut shared = Vec::with_capacity(ring.len());
    for (i, uses) in graph.uses.iter().enumerate() {
        let [v, w] = mesh.edges[i];
        let mut shell = uses
            .iter()
            .map(|&j| graph.corners.at(j))
            .filter(|u| u.face != last);
        let a = shell.next().ok_or_else(conflict)?;
        let b = shell.next().ok_or_else(conflict)?;
        if shell.next().is_some() || a.reversed == b.reversed {
            return Err(conflict());
        }
        if seam.contains(&v) && seam.contains(&w) {
            if uses.len() != 3 || sides[a.face] == sides[b.face] || profile.contains(&i) {
                return Err(conflict());
            }
            shared.push(i);
        } else if uses.len() != 2 {
            return Err(conflict());
        }
    }
    if shared.len() != ring.len() {
        return Err(conflict());
    }
    Ok(shared)
}

pub(super) fn plan(
    (dst, base): (&Object, &Mesh),
    (src, incoming): (&Object, &Mesh),
    a: &MeshTopology,
    b: &MeshTopology,
    budget: &mut usize,
) -> Result<Option<Box<Plan>>> {
    let (Some(section), Some(disk)) = (base.section_circle(), incoming.radial()) else {
        return Ok(None);
    };
    if base.equator().is_some()
        || !disk.smooth
        || disk.height != 0.
        || disk.radius != section.radius
        || b.faces.len() != 1
    {
        return Ok(None);
    }
    *budget = budget
        .checked_sub(a.points.len().saturating_mul(b.points.len()))
        .ok_or_else(limit)?;
    if src.translation.unwrap_or_default() != dst.translation.unwrap_or_default() {
        return Ok(None);
    }
    let mut projected = b.clone();
    project(src, dst, &mut projected)?;
    let mut vertices = Vec::with_capacity(b.points.len());
    for &p in &projected.points {
        let mut matches = a
            .points
            .iter()
            .enumerate()
            .filter(|&(_, &q)| distance(p, q) < (disk.radius * 64. * f64::EPSILON).min(1e-7));
        let Some((i, _)) = matches.next() else {
            return Ok(None);
        };
        if matches.next().is_some() {
            return Err(conflict());
        }
        vertices.push(i);
    }
    if vertices.iter().copied().collect::<HashSet<_>>().len() != vertices.len()
        || !super::editable(incoming)
        || [base, incoming]
            .iter()
            .filter_map(|m| m.attributes())
            .any(|t| {
                crate::model::attributes::positioned(t)
                    || t.faces.iter().any(|r| r.hidden || r.protected)
                    || t.edges.iter().any(|r| r.protected)
            })
    {
        return Err(conflict());
    }
    let mut graph = a.clone();
    graph
        .faces
        .push(vec![b.faces[0][0].iter().map(|&i| vertices[i]).collect()]);
    let shared = verify(&graph, section, disk)?;
    let slots: HashMap<_, _> = shared.iter().map(|&i| (pair(graph.edges[i]), i)).collect();
    graph.soft.retain(|e| shared.binary_search(e).is_err());
    let mut attrs = base.attributes().cloned().unwrap_or_default();
    let mut extra = incoming.attributes().cloned().unwrap_or_default();
    let per_face_paint = dst.material != src.material;
    if per_face_paint {
        inherit(&mut attrs, dst, a.faces.len());
        inherit(&mut extra, src, 1);
    }
    for mut row in extra.faces {
        row.face = a.faces.len();
        attrs.faces.push(row);
    }
    for mut row in extra.edges {
        let edge = pair(b.edges[row.edge].map(|i| vertices[i]));
        row.edge = *slots.get(&edge).ok_or_else(conflict)?;
        if let Some(other) = attrs.edges.iter().find(|e| e.edge == row.edge) {
            if other != &row {
                return Err(conflict());
            }
        } else {
            attrs.edges.push(row);
        }
    }
    attrs.edges.sort_by_key(|e| e.edge);
    Ok(Some(Box::new(Plan {
        incoming: None,
        disk: None,
        graph,
        attrs,
        per_face_paint,
        relations: Vec::new(),
        wire_roles: None,
        controls: Default::default(),
        crossing: None,
        equator: Some(Equator {
            profile: disk,
            vertices,
        }),
    })))
}
