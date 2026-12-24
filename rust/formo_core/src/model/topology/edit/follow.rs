// SPDX-License-Identifier: GPL-3.0-or-later
//! Project each section along the preceding span onto its bisector plane.
//! Keep the authored boundary ids at station zero and close onto that exact seam.
use super::{
    boundary, fail, pair, plane, precise_point, relation, ElementKind, Failure, MeshTopology,
    Point, Relation, Result, Vec3,
};
use crate::model::topology::{connectivity::SurfaceGraph, linked};
use formo_api::MeshAttributes;
use std::collections::{HashMap, HashSet};

mod revolution;
pub(in crate::model) use revolution::radial_plane;
pub(in crate::model) enum Sweep {
    Path(bool),
    Revolve,
    TurnCircle(crate::model::geometry::Radial),
}

fn invalid() -> Failure {
    Failure::new(
        "follow_path",
        "Use one continuous path with enough clearance for the whole profile.",
    )
}

/// Reconstruct the two neighbours of each station run. At an end one
/// side is a single cap. Every other side must connect the corresponding
/// chords by a complete strip of quads, with consistent rail directions.
/// An internal bend and a closed sweep have no cap to start a pull proof.
pub(in crate::model) fn verify_sections(mesh: &MeshTopology, tags: &[u8]) -> Result<()> {
    let g = SurfaceGraph::read(mesh)?;
    if tags.len() != mesh.edges.len()
        || !mesh.hidden.is_empty()
        || g.uses.iter().enumerate().any(|(i, u)| {
            u.len() != 2 && !(u.is_empty() && tags[i] == 0 && mesh.soft.binary_search(&i).is_err())
        })
        || (0..mesh.faces.len()).any(|f| !g.oriented(f))
    {
        return Err(invalid());
    }
    let mut runs = vec![0..0];
    let mut start = 0;
    while start < tags.len() {
        let tag = tags[start];
        if tag == 0 {
            start += 1;
            continue;
        }
        let len = tags[start..].iter().take_while(|&&s| s == tag).count();
        if usize::from(tag) != runs.len()
            || !(2..=720).contains(&len)
            || mesh.edges[start..start + len]
                .windows(2)
                .any(|w| w[0][1] != w[1][0])
        {
            return Err(invalid());
        }
        runs.push(start..start + len);
        start += len;
    }
    if runs.len() < 3 {
        return Err(invalid());
    }
    let point = |v: usize| Vec3::from_array(mesh.points[v]);
    for (slot, range) in runs.iter().enumerate().skip(1) {
        let mut neighbors = [0usize; 2];
        for (j, neighbor) in neighbors.iter_mut().enumerate() {
            let side = |i: usize| {
                g.uses[i]
                    .iter()
                    .map(|&u| g.corners.at(u))
                    .find(|u| u.reversed == (j != 0))
                    .ok_or_else(invalid)
            };
            let first = side(range.start)?;
            if side(range.start + 1)?.face == first.face {
                for i in range.clone() {
                    let u = side(i)?;
                    if u.face != first.face || u.ring != first.ring {
                        return Err(invalid());
                    }
                }
                continue;
            }
            let mut rails = Vec::with_capacity(range.len() + 1);
            for (offset, i) in range.clone().enumerate() {
                let wall = side(i)?;
                let (_, other) = g.across_quad(wall).ok_or_else(invalid)?;
                let partner = usize::from(tags[other.edge]);
                if offset == 0 {
                    *neighbor = partner;
                }
                if partner == 0
                    || partner == slot
                    || *neighbor != partner
                    || runs[partner].len() != range.len()
                    || other.edge != runs[partner].start + offset
                    || other.reversed == wall.reversed
                {
                    return Err(invalid());
                }
                let [a, b] = mesh.edges[i];
                let [c, d] = mesh.edges[other.edge];
                for v in [a, b] {
                    let spine = g.around(wall, v).ok_or_else(invalid)?;
                    if tags[spine.edge] != 0 {
                        return Err(invalid());
                    }
                }
                if offset == 0 {
                    rails.push(point(c) - point(a));
                }
                rails.push(point(d) - point(b));
            }
            let dir = rails
                .iter()
                .max_by(|a, b| a.dot(**a).total_cmp(&b.dot(**b)))
                .ok_or_else(invalid)?
                .normalized();
            for delta in rails {
                let height = delta.dot(dir);
                let off = delta - dir * height;
                if !height.is_finite() || height <= 0.0001 || off.dot(off) >= 1e-8 {
                    return Err(invalid());
                }
            }
        }
        if neighbors[0] == neighbors[1] {
            return Err(invalid());
        }
        let degree = if neighbors.contains(&0) { 3 } else { 4 };
        if mesh.edges[range.clone()].windows(2).any(|w| {
            g.spokes(w[0][1])
                .iter()
                .filter(|&&e| !g.uses[e].is_empty())
                .count()
                != degree
        }) {
            return Err(invalid());
        }
    }
    // Softness on a mixed mesh is limited to verified shallow, unmarked seams.
    if !mesh.soft.is_empty() {
        let normals = mesh
            .faces
            .iter()
            .map(|rings| plane(&mesh.points, &rings[0]).map(|v| v.1))
            .collect::<Result<Vec<_>>>()?;
        for &i in &mesh.soft {
            let Some([a, b]) = g.uses.get(i).map(|uses| uses.as_slice()) else {
                return Err(invalid());
            };
            let dot = normals[g.corners.at(*a).face].dot(normals[g.corners.at(*b).face]);
            if tags[i] != 0 || !(0.85 < dot && dot < 0.99995) {
                return Err(invalid());
            }
        }
    }
    Ok(())
}

// A bend cannot be treated as a normal pull. Sweep just the original
// rings, then stitch their unchanged first station by identity. The same
// clearance proof runs again with every stationary neighbour present.
fn bend(
    mesh: &mut MeshTopology,
    attrs: &mut MeshAttributes,
    face: usize,
    path: &[Point],
    scale: f64,
) -> Result<Vec<Relation>> {
    if path.len() > 1025 {
        return Err(invalid());
    }
    let rings = &mesh.faces[face];
    let mut vertices = Vec::new();
    let mut shell = MeshTopology::default();
    let mut loops = Vec::new();
    for ring in rings {
        let first = vertices.len();
        vertices.extend_from_slice(ring);
        let row: Vec<_> = (first..vertices.len()).collect();
        shell.edges.extend(boundary(&row));
        loops.push(row);
    }
    let base = vertices.len();
    shell.points = vertices.iter().map(|&v| mesh.points[v]).collect();
    shell.faces.push(loops);
    let mut finish = MeshAttributes::default();
    let paint = attrs.faces.binary_search_by_key(&face, |r| r.face).ok();
    if let Some(i) = paint {
        let mut row = attrs.faces[i].clone();
        row.face = 0;
        finish.faces.push(row);
    }
    let (_, requested) = build(
        &mut shell,
        &mut finish,
        path,
        Sweep::Path(false),
        scale,
        None,
    )?;
    if vertices
        .iter()
        .enumerate()
        .any(|(i, &v)| mesh.points[v] != shell.points[i])
        || mesh.edges.len() + shell.edges.len() - base > 8192
    {
        return Err(invalid());
    }
    let mut exact = mesh.points.clone();
    for (i, &v) in vertices.iter().enumerate() {
        exact[v] = requested[i];
    }
    exact.extend_from_slice(&requested[base..]);
    vertices.extend(mesh.points.len()..exact.len());
    mesh.points.extend_from_slice(&shell.points[base..]);
    // Each source ring has one edge per vertex. Only new edges may
    // receive a soft flag. Never soften a preexisting divider.
    let offset = mesh.edges.len().checked_sub(base).ok_or_else(invalid)?;
    for e in shell.soft {
        if e < base {
            return Err(invalid());
        }
        mesh.soft.push(offset + e);
    }
    mesh.edges
        .extend(shell.edges[base..].iter().map(|e| e.map(|v| vertices[v])));
    let cap = mesh.faces.len();
    for (i, mut rings) in shell.faces.into_iter().enumerate() {
        for v in rings.iter_mut().flatten() {
            *v = vertices[*v];
        }
        if i == 0 {
            mesh.faces[face] = rings;
        } else {
            mesh.faces.push(rings);
        }
    }
    if let Some(i) = paint {
        for mut row in finish.faces {
            if row.face == 0 {
                row.face = face;
                attrs.faces[i] = row;
            } else {
                row.face += cap - 1;
                attrs.faces.push(row);
            }
        }
    }
    linked::validate_shell(&SurfaceGraph::read(mesh)?, &exact)?;
    Ok(vec![relation(ElementKind::Face, face, vec![face, cap])])
}

// An open, straight sweep normal to a shared sheet is a retained-base
// pull only if station zero leaves the entire original section fixed.
// Never translate an offset profile, trim a neighbour or cut through a
// solid just because the guide happens to point along a face normal.
fn attached(
    mesh: &mut MeshTopology,
    attrs: &mut MeshAttributes,
    face: usize,
    path: &[Point],
    scale: f64,
    retained: &mut super::super::opening::Retained,
    has_owner_paint: bool,
) -> Result<Vec<Relation>> {
    use super::super::{opening, pull};
    let [a, b, rest @ ..] = path else {
        return Err(invalid());
    };
    let rings = mesh.faces.get(face).ok_or_else(invalid)?;
    let (origin, normal, _) = plane(&mesh.points, &rings[0])?;
    let start = Vec3::from_array(*a) * scale;
    let delta = Vec3::from_array(*b) * scale - start;
    let distance = delta.dot(normal);
    let drift = delta - normal * distance;
    if !distance.is_finite()
        || distance.abs() <= 0.0001
        || drift.dot(drift) > (distance.abs() * 128. * f64::EPSILON).min(1e-7).powi(2)
        || (start - origin).dot(normal).abs() > 1e-7
        || rings
            .iter()
            .flatten()
            .any(|&v| (Vec3::from_array(mesh.points[v]) - start).dot(normal).abs() >= 0.00005)
    {
        return Err(invalid());
    }
    let graph = SurfaceGraph::read(mesh)?;
    let mut neighbors = HashSet::new();
    for u in graph.corners.face(face) {
        if graph.uses[u.edge].len() > 2 {
            return Err(invalid());
        }
        for &i in &graph.uses[u.edge] {
            let other = graph.corners.at(i).face;
            if other != face
                && neighbors.insert(other)
                && !mesh.faces[other]
                    .iter()
                    .all(|r| pull::coplanar(&mesh.points, origin, normal, r))
            {
                return Err(invalid());
            }
        }
    }
    if neighbors.is_empty() {
        return Err(invalid());
    }
    if !rest.is_empty() {
        *retained = opening::stored_controls(&graph);
        let changes = bend(mesh, attrs, face, path, scale)?;
        retained.remap(&changes)?;
        return Ok(changes);
    }
    let plan = pull::prepare(&graph, face, distance, true, attrs, None)?;
    if plan.back.is_some() || plan.reveal || plan.separate.is_some() {
        return Err(invalid());
    }
    retained.caps.extend_from_slice(&plan.verify);
    retained.opening = opening::opening_hints(&graph);
    pull::apply(mesh, plan, face, distance, true, attrs, retained, has_owner_paint)
}

pub(in crate::model) fn apply(
    mesh: &mut MeshTopology,
    attrs: &mut MeshAttributes,
    face: usize,
    path: &[Point],
    sweep: Sweep,
    scale: f64,
    roles: Option<&mut Vec<u8>>,
) -> Result<Vec<Relation>> {
    with_controls(
        mesh,
        attrs,
        face,
        path,
        sweep,
        scale,
        roles,
        &mut Default::default(),
        false,
    )
}

pub(super) fn with_controls(
    mesh: &mut MeshTopology,
    attrs: &mut MeshAttributes,
    face: usize,
    path: &[Point],
    sweep: Sweep,
    scale: f64,
    roles: Option<&mut Vec<u8>>,
    retained: &mut super::super::opening::Retained,
    has_owner_paint: bool,
) -> Result<Vec<Relation>> {
    let shared = mesh.faces.len() > 1
        && matches!(sweep, Sweep::Path(false))
        && mesh.curved.is_empty()
        && roles.is_none();
    if !shared && (mesh.faces.len() != 1 || face != 0)
        || !mesh.curved.is_empty() && roles.is_none() && !matches!(sweep, Sweep::TurnCircle(_))
        || !mesh.hidden.is_empty()
        || !mesh.soft.is_empty()
        || attrs
            .faces
            .iter()
            .any(|a| a.hidden || a.protected || a.texture.is_some() || a.back_texture.is_some())
        || attrs.edges.iter().any(|a| a.protected)
    {
        return fail(
            "follow_profile",
            "Use a visible, unprotected profile. Start an open path normal to the shared sheet.",
        );
    }
    // An open sweep reverses exactly one end. The straight attached
    // path uses a retained-base pull and keeps both ends in source order.
    if matches!(sweep, Sweep::Path(false)) && (!shared || path.len() > 2) {
        if let Ok(i) = attrs.faces.binary_search_by_key(&face, |r| r.face) {
            super::ensure_reversible(&attrs.faces[i], has_owner_paint)?;
        }
    }
    if shared {
        return attached(mesh, attrs, face, path, scale, retained, has_owner_paint);
    }
    build(mesh, attrs, path, sweep, scale, roles).map(|(changes, _)| changes)
}

fn build(
    mesh: &mut MeshTopology,
    attrs: &mut MeshAttributes,
    path: &[Point],
    sweep: Sweep,
    scale: f64,
    mut roles: Option<&mut Vec<u8>>,
) -> Result<(Vec<Relation>, Vec<Point>)> {
    let section_source = if let Sweep::TurnCircle(r) = sweep {
        Some(r)
    } else {
        None
    };
    let closed = !matches!(sweep, Sweep::Path(false));
    let n = path.len();
    if let Some(tags) = roles.as_deref() {
        if tags.len() != mesh.edges.len()
            || mesh.curved.iter().copied().ne(tags
                .iter()
                .enumerate()
                .filter_map(|(i, &s)| (s != 0).then_some(i)))
        {
            return Err(invalid());
        }
        let count = tags.iter().copied().max().unwrap_or_default();
        if n.saturating_mul(usize::from(count)) > usize::from(u8::MAX) {
            return fail(
                "wire_capacity",
                "The sweep would exceed 255 independent curves.",
            );
        }
    }
    let corners = mesh.faces[0].iter().map(Vec::len).sum::<usize>();
    let min_stations = if closed { 3 } else { 2 };
    if n > 1025 || n * corners > 4096 {
        return fail(
            "limit",
            "Use at most 1025 stations and 4096 section vertices across all stations.",
        );
    }
    if n < min_stations {
        return Err(invalid());
    }
    let spans = if closed { n } else { n - 1 };
    let stations = path
        .iter()
        .map(|&p| Vec3::from_array(p) * scale)
        .collect::<Vec<_>>();
    let spin = if matches!(sweep, Sweep::Revolve | Sweep::TurnCircle(_)) {
        Some(revolution::Spin::prepare(
            mesh,
            attrs,
            &stations,
            roles.as_deref_mut(),
            section_source,
        )?)
    } else {
        None
    };
    let mut rings = mesh.faces[0].clone();
    let dirs = if let Some(r) = &spin {
        r.dirs.clone()
    } else {
        (0..spans)
            .map(|i| {
                let d = stations[(i + 1) % n] - stations[i];
                if !d.dot(d).is_finite() || d.dot(d) <= 1e-8 {
                    return Err(invalid());
                }
                Ok(d.normalized())
            })
            .collect::<Result<Vec<_>>>()?
    };
    let (_, normal, _) = plane(&mesh.points, &rings[0])?;
    let facing = normal.dot(dirs[0]);
    if facing.abs() < 1e-8 {
        return Err(invalid());
    }
    // Hole walls point into the void regardless of the source ring winding.
    for (i, ring) in rings.iter_mut().enumerate() {
        if (plane(&mesh.points, ring)?.1.dot(dirs[0]) > 0.) != (i == 0) {
            ring.reverse();
        }
    }
    let ids: Vec<_> = rings.iter().flatten().copied().collect();
    let mut base = vec![usize::MAX; mesh.points.len()];
    for (at, &id) in ids.iter().enumerate() {
        base[id] = at;
    }
    let mut section = ids
        .iter()
        .map(|&i| Vec3::from_array(mesh.points[i]))
        .collect::<Vec<_>>();
    let mut exact = mesh.points.clone();
    let mut rows = Vec::with_capacity(n);
    // A path drawn from a profile corner can already be part of this
    // graph. Share only exact rail vertices, never weld a nearby point.
    use crate::model::linework::key;
    let source_edges: HashSet<_> = rings.iter().flat_map(|r| boundary(r).map(pair)).collect();
    let rails: Vec<_> = mesh
        .edges
        .iter()
        .filter(|&&e| !source_edges.contains(&pair(e)))
        .copied()
        .collect();
    let fixed: HashMap<_, _> = rails
        .iter()
        .flatten()
        .map(|&v| (v, mesh.points[v]))
        .collect();
    let mut loose: HashMap<_, _> = mesh
        .points
        .iter()
        .enumerate()
        .filter(|(i, _)| base[*i] == usize::MAX)
        .map(|(i, &p)| (key(p), i))
        .collect();
    let mut used = HashSet::new();
    for i in 0..n {
        let dir = dirs[i.saturating_sub(1)];
        let joint = if !closed && (i == 0 || i == spans) {
            dir
        } else {
            dirs[(i + spans - 1) % spans] + dirs[i]
        };
        let denom = joint.dot(dir);
        if denom <= 1e-9 {
            return Err(invalid());
        }
        let mut row = Vec::with_capacity(corners);
        for (j, v) in section.iter_mut().enumerate() {
            if let Some(r) = &spin {
                if i != 0 && r.pole(ids[j]) {
                    row.push(ids[j]);
                    continue;
                }
                *v = r.at(i, Vec3::from_array(mesh.points[ids[j]]));
                if let Some(other) = r.opposite(i, ids[j]) {
                    let stored = mesh.points[other];
                    let delta = *v - Vec3::from_array(stored);
                    if delta.dot(delta) >= 1e-14
                        || loose.remove(&key(stored)) != Some(other)
                        || !used.insert(key(stored))
                    {
                        return Err(invalid());
                    }
                    r.check(
                        Vec3::from_array(mesh.points[ids[j]]),
                        Vec3::from_array(stored),
                    )?;
                    exact[other] = v.to_array();
                    row.push(other);
                    continue;
                }
            } else {
                let distance = (stations[i] - *v).dot(joint) / denom;
                if i != 0 && distance <= 0.0001 {
                    return Err(invalid());
                }
                *v = *v + dir * distance;
            }
            let p = v.to_array();
            let q = precise_point(p, "The sweep would lose precision.")?;
            if let Some(r) = &spin {
                r.check(Vec3::from_array(mesh.points[ids[j]]), Vec3::from_array(q))?;
            }
            if !used.insert(key(q)) {
                return Err(invalid());
            }
            let index = if i == 0 {
                ids[j]
            } else if let Some(id) = loose.remove(&key(q)) {
                id
            } else {
                mesh.points.push(q);
                exact.push(p);
                mesh.points.len() - 1
            };
            mesh.points[index] = q;
            exact[index] = p;
            row.push(index);
        }
        rows.push(row);
    }
    if !loose.is_empty() || fixed.iter().any(|(&id, &p)| mesh.points[id] != p) {
        return Err(invalid());
    }
    let mut unused: HashSet<_> = rails.into_iter().map(pair).collect();
    let mut edges: HashSet<_> = mesh.edges.iter().copied().map(pair).collect();
    let index = |station: usize, v: usize| rows[station % n][base[v]];
    // Keep original edge addresses and directions. Append each marked
    // interval in source order before faces can insert it in winding order.
    if let Some(tags) = roles.as_deref_mut() {
        let count = tags.iter().copied().max().ok_or_else(invalid)?;
        let mut chords = Vec::new();
        for &e in &mesh.curved {
            let edge = mesh.edges[e];
            if !source_edges.contains(&pair(edge)) {
                return Err(invalid());
            }
            chords.push((edge, tags[e]));
        }
        for s in 1..n {
            for &(edge, slot) in &chords {
                let projected = edge.map(|v| index(s, v));
                if !edges.insert(pair(projected)) {
                    return Err(invalid());
                }
                mesh.curved.push(mesh.edges.len());
                mesh.edges.push(projected);
                tags.push((s * usize::from(count) + usize::from(slot)) as u8);
            }
        }
    }
    // Replace the source face. Only open paths have a surviving base.
    mesh.faces.clear();
    let mut add_face = |loops: Vec<Vec<usize>>| {
        for e in loops.iter().flat_map(|r| boundary(r)) {
            if edges.insert(pair(e)) {
                mesh.edges.push(e)
            }
        }
        mesh.faces.push(loops);
    };
    if !closed {
        add_face(
            rings
                .iter()
                .map(|r| r.iter().rev().copied().collect())
                .collect(),
        );
        add_face(
            rings
                .iter()
                .map(|r| r.iter().map(|&v| index(spans, v)).collect())
                .collect(),
        );
    }
    for (s, &dir) in dirs.iter().enumerate() {
        for &v in &ids {
            let a = index(s, v);
            let b = index(s + 1, v);
            if a == b && spin.as_ref().is_some_and(|r| r.pole(v)) {
                continue;
            }
            unused.remove(&pair([a, b]));
            for points in [&exact, &mesh.points] {
                let d = Vec3::from_array(points[b]) - Vec3::from_array(points[a]);
                let height = d.dot(dir);
                let off = d - dir * height;
                if height <= 0.0001 || off.dot(off) >= 1e-8 {
                    return Err(invalid());
                }
            }
        }
        for [a, b] in rings.iter().flat_map(|r| boundary(r)) {
            if section_source.is_some() && s * 2 == n {
                unused.remove(&pair([index(s, a), index(s, b)]));
            }
            let mut wall = vec![index(s, a), index(s, b), index(s + 1, b), index(s + 1, a)];
            if spin.is_some() {
                wall.dedup();
                if wall.first() == wall.last() {
                    wall.pop();
                }
                if wall.len() == 2 {
                    continue;
                }
            }
            add_face(vec![wall]);
        }
    }
    if !unused.is_empty() || mesh.edges.len() > 8192 {
        return Err(invalid());
    }
    if let Some(tags) = roles.as_deref_mut() {
        tags.resize(mesh.edges.len(), 0);
    }
    let graph = SurfaceGraph::read(mesh)?;
    if graph.uses.iter().any(|v| v.len() != 2) || (0..mesh.faces.len()).any(|i| !graph.oriented(i))
    {
        return Err(invalid());
    }
    linked::validate_shell(&graph, &exact).map_err(|err| {
        if err.code == "move_contact" {
            invalid()
        } else {
            err
        }
    })?;
    // Qt sweep_profile smooths shallow bends after stitching. Use both
    // incident faces in the completed graph, including the closing station.
    // Keep planar subdivisions, sharp corners and the original base hard.
    let normals = mesh
        .faces
        .iter()
        .map(|rings| {
            Ok([
                plane(&exact, &rings[0])?.1,
                plane(&mesh.points, &rings[0])?.1,
            ])
        })
        .collect::<Result<Vec<_>>>()?;
    mesh.soft = graph
        .uses
        .iter()
        .enumerate()
        .filter_map(|(edge, uses)| {
            let a = graph.corners.at(uses[0]).face;
            let b = graph.corners.at(uses[1]).face;
            if section_source.is_none() && mesh.curved.binary_search(&edge).is_ok()
                || !closed && (a == 0 || b == 0)
            {
                return None;
            }
            (0..2)
                .all(|k| {
                    let dot = normals[a][k].dot(normals[b][k]);
                    0.85 < dot && dot < 0.99995
                })
                .then_some(edge)
        })
        .collect();
    if let Some(tags) = roles {
        verify_sections(mesh, tags)?;
    }
    if let Some(source) = attrs.faces.first().cloned() {
        attrs.faces = (0..mesh.faces.len())
            .map(|face| {
                let mut row = source.clone();
                row.face = face;
                if !closed && face < 2 && (face == 0) == (facing > 0.) && !row.double_sided {
                    std::mem::swap(&mut row.material, &mut row.back_material);
                }
                row
            })
            .collect();
    }
    let mut changes = spin.map(|s| s.changes).unwrap_or_default();
    if closed {
        changes.push(relation(ElementKind::Face, 0, vec![]));
    }
    Ok((changes, exact))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follow_arc_section_proof_rejects_damaged_bends() {
        for closed in [false, true] {
            let mut mesh = MeshTopology {
                points: vec![
                    [0., 0., 0.],
                    [1., 0., 0.],
                    [1.25, 0.25, 0.],
                    [1., 1., 0.],
                    [0., 1., 0.],
                ],
                edges: vec![[0, 1], [1, 2], [2, 3], [3, 4], [4, 0]],
                faces: vec![vec![vec![0, 1, 2, 3, 4]]],
                curved: vec![1, 2],
                hidden: vec![],
                soft: vec![],
            };
            let path = [[0., 0., 0.], [0., 0., 4.], [5., 0., 4.], [5., 0., 0.]];
            let mut tags = vec![0, 1, 1, 0, 0];
            apply(
                &mut mesh,
                &mut MeshAttributes::default(),
                0,
                &path[..if closed { 4 } else { 3 }],
                Sweep::Path(closed),
                1.,
                Some(&mut tags),
            )
            .unwrap();
            verify_sections(&mesh, &tags).unwrap();
            let mid = mesh.curved[2];
            for fault in 0..8 {
                let mut m = mesh.clone();
                let mut t = tags.clone();
                match fault {
                    0 => t[mid] = 0,
                    1 => t[mid..mid + 2].fill(0),
                    2 => t[mid] = 3,
                    3 => m.edges[mid].reverse(),
                    4 => m.hidden.push(mid),
                    5 => m.soft.push(mid),
                    6 => m.points[m.edges[mid][1]][1] += 0.01,
                    _ => {
                        m.faces.pop().unwrap();
                    }
                }
                assert!(
                    verify_sections(&m, &t).is_err(),
                    "closed={closed}, fault={fault}"
                );
            }
        }
    }
}
