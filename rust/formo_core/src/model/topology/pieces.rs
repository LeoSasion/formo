// SPDX-License-Identifier: GPL-3.0-or-later
//! Physical pieces on the original directed rings. A point contact need
//! not join two closed shells, and a loose wire must never bridge them.
use super::{connectivity::Corners, fail, Result};
use crate::{
    model::explicit::{area_vector, plane},
    skin::incidence::Components,
};
use formo_api::{Element, ElementKind, MeshTopology};
use sculta_core::math::Vec3;
use std::collections::{BTreeMap, BTreeSet};

fn shells(g: &MeshTopology, corners: &Corners, uses: &[Vec<usize>]) -> Result<Vec<usize>> {
    let mut faces = Components::new(g.faces.len());
    let mut work = 4_194_304usize;
    let normals = g
        .faces
        .iter()
        .map(|f| plane(&g.points, &f[0]).map(|(_, n, _)| n))
        .collect::<Result<Vec<_>>>()?;
    for (edge, fan) in uses.iter().enumerate() {
        if let &[a, b] = fan.as_slice() {
            faces.connect(&mut Some(corners.at(a).face), corners.at(b).face);
            continue;
        }
        if fan.len() < 3 {
            continue;
        }
        work = work
            .checked_sub(fan.len() * fan.len())
            .ok_or_else(super::topology_limit)?;
        let [a, b] = g.edges[edge].map(|v| Vec3::from_array(g.points[v]));
        let axis = (b - a) / (b - a).len();
        let mut sides = Vec::with_capacity(fan.len());
        for &i in fan {
            let u = corners.at(i);
            let n = normals[u.face];
            let flip = u.ring != 0 && area_vector(&g.points, &g.faces[u.face][u.ring]).dot(n) > 0.;
            let w = n.cross(if u.reversed ^ flip { axis * -1. } else { axis });
            if w.len() < 1e-12 {
                return fail("edge", "Check the faces along the shared edge.");
            }
            sides.push((u.face, n, w / w.len()));
        }
        let mut choices = vec![None; fan.len()];
        for (i, &(_, n, w)) in sides.iter().enumerate() {
            // Rotate into the material behind this face. Opposite skins
            // pressed together are one full turn apart. Never use face
            // order as a tie breaker for indistinguishable candidates.
            let tangent = axis.cross(w);
            let sense = if tangent.dot(n) > 0. { -1. } else { 1. };
            let mut best = None;
            for (j, &(_, other, v)) in sides.iter().enumerate() {
                if i == j {
                    continue;
                }
                let turn = std::f64::consts::TAU;
                let mut angle = (sense * tangent.dot(v).atan2(w.dot(v))).rem_euclid(turn);
                if angle.min(turn - angle) < 0.001 {
                    angle = turn;
                }
                let key = (
                    (angle * 1000.).round_ties_even() as usize,
                    other.dot(w) >= 0.,
                );
                if best.is_none_or(|b| key < b) {
                    choices[i] = Some(j);
                    best = Some(key);
                } else if best == Some(key) {
                    choices[i] = None;
                }
            }
        }
        for (i, &j) in choices.iter().enumerate() {
            if let Some(k) = j.filter(|&k| choices[k] == Some(i)) {
                faces.connect(&mut Some(sides[i].0), sides[k].0);
            }
        }
    }
    Ok(faces.labels())
}

fn vertices<'a>(g: &'a MeshTopology, fs: &'a [usize]) -> impl Iterator<Item = usize> + 'a {
    fs.iter()
        .flat_map(|&i| g.faces[i].iter().flatten().copied())
}

fn solid(g: &MeshTopology, corners: &Corners, fs: &[usize]) -> bool {
    if fs.len() < 4 {
        return false;
    }
    let mut odd = BTreeSet::new();
    for &i in fs {
        for u in corners.face(i) {
            if !odd.insert(u.edge) {
                odd.remove(&u.edge);
            }
        }
    }
    if !odd.is_empty() {
        return false;
    }
    let mut bounds = [g.points[g.faces[fs[0]][0][0]]; 2];
    for i in vertices(g, fs) {
        crate::include_position(&mut bounds, g.points[i]);
    }
    (0..3).all(|i| bounds[1][i] - bounds[0][i] >= 0.001)
}

#[derive(Default)]
struct Part {
    faces: Vec<usize>,
    edges: Vec<usize>,
}

pub(in crate::model) fn identify(g: &MeshTopology) -> Result<Vec<Vec<Element>>> {
    let corners = Corners::new(g)?;
    let uses = corners.by_edge(g.edges.len());
    let labels = shells(g, &corners, &uses)?;
    let mut groups = BTreeMap::<usize, Vec<usize>>::new();
    for (i, k) in labels.into_iter().enumerate() {
        groups.entry(k).or_default().push(i);
    }
    let mut pieces = Vec::new();
    let mut owner = vec![BTreeSet::new(); g.points.len()];
    let mut fragments = Components::new(g.faces.len());
    let mut first = vec![None; g.points.len()];
    let mut open = vec![];
    for (key, fs) in groups {
        if solid(g, &corners, &fs) {
            for v in vertices(g, &fs) {
                owner[v].insert(pieces.len());
            }
            pieces.push(Part {
                faces: fs,
                ..Default::default()
            });
        } else {
            for v in vertices(g, &fs) {
                fragments.connect(&mut first[v], key);
            }
            open.push((key, fs));
        }
    }
    let labels = fragments.labels();
    let mut clusters = BTreeMap::<usize, Vec<usize>>::new();
    for (key, fs) in open {
        clusters.entry(labels[key]).or_default().extend(fs);
    }
    for fs in clusters.into_values() {
        let points = vertices(g, &fs).collect::<BTreeSet<_>>();
        let mut votes = BTreeMap::<usize, usize>::new();
        for &v in &points {
            for &k in &owner[v] {
                *votes.entry(k).or_default() += 1;
            }
        }
        let mut winners = votes
            .into_iter()
            .filter(|(_, count)| count * 2 >= points.len());
        if let (Some((k, _)), None) = (winners.next(), winners.next()) {
            pieces[k].faces.extend(fs);
        } else {
            pieces.push(Part {
                faces: fs,
                ..Default::default()
            });
        }
    }
    let mut ids = vec![0; g.faces.len()];
    for (i, p) in pieces.iter().enumerate() {
        for &f in &p.faces {
            ids[f] = i;
        }
        for v in vertices(g, &p.faces) {
            owner[v].insert(i);
        }
    }
    let mut wires = Components::new(g.points.len());
    let mut loose = Vec::new();
    for (e, incident) in uses.iter().enumerate() {
        if incident.is_empty() {
            if g.hidden.binary_search(&e).is_ok() {
                return fail("hidden", "Keep hidden wires intact.");
            }
            let [a, b] = g.edges[e];
            wires.connect(&mut Some(a), b);
            loose.push(e);
        } else {
            for part in incident
                .iter()
                .map(|&u| ids[corners.at(u).face])
                .collect::<BTreeSet<_>>()
            {
                pieces[part].edges.push(e);
            }
        }
    }
    let labels = wires.labels();
    let mut runs = BTreeMap::<usize, Vec<usize>>::new();
    for e in loose {
        runs.entry(labels[g.edges[e][0]]).or_default().push(e);
    }
    for edges in runs.into_values() {
        let hits = edges
            .iter()
            .flat_map(|&e| g.edges[e])
            .flat_map(|v| owner[v].iter().copied())
            .collect::<BTreeSet<_>>();
        if hits.len() == 1 {
            pieces[*hits.first().unwrap()].edges.extend(edges);
        } else {
            pieces.push(Part {
                edges,
                ..Default::default()
            });
        }
    }
    pieces.sort_by_key(|p| std::cmp::Reverse((p.faces.len(), p.edges.len())));
    Ok(pieces
        .into_iter()
        .map(|mut part| {
            part.faces.sort_unstable();
            part.edges.sort_unstable();
            part.faces
                .into_iter()
                .map(|index| Element {
                    kind: ElementKind::Face,
                    index,
                })
                .chain(part.edges.into_iter().map(|index| Element {
                    kind: ElementKind::Edge,
                    index,
                }))
                .collect()
        })
        .collect())
}

/// Gather only the rows proven by identify. Preserve original row order
/// for flags, face styles and both texture maps. This is not an arbitrary
/// element selection, every face already brings all of its boundary edges.
pub(in crate::model) fn gather(
    src: &MeshTopology,
    table: Option<&formo_api::MeshAttributes>,
    part: &[Element],
) -> Result<(MeshTopology, formo_api::MeshAttributes)> {
    let mut g = MeshTopology::default();
    let mut attrs = formo_api::MeshAttributes::default();
    let mut vertices = BTreeMap::new();
    for i in part
        .iter()
        .filter(|e| e.kind == ElementKind::Edge)
        .map(|e| e.index)
    {
        let edge = g.edges.len();
        g.edges.push(src.edges[i].map(|v| {
            *vertices.entry(v).or_insert_with(|| {
                g.points.push(src.points[v]);
                g.points.len() - 1
            })
        }));
        if src.soft.binary_search(&i).is_ok() {
            g.soft.push(edge);
        }
        if src.hidden.binary_search(&i).is_ok() {
            g.hidden.push(edge);
        }
        if let Some(t) = table {
            if let Ok(j) = t.edges.binary_search_by_key(&i, |r| r.edge) {
                let mut r = t.edges[j].clone();
                r.edge = edge;
                attrs.edges.push(r);
            }
        }
    }
    for i in part
        .iter()
        .filter(|e| e.kind == ElementKind::Face)
        .map(|e| e.index)
    {
        let face = g.faces.len();
        let mut rings = src.faces[i].clone();
        for v in rings.iter_mut().flatten() {
            *v = *vertices
                .get(v)
                .ok_or_else(|| formo_api::Failure::new("edge", "Keep the entire face boundary."))?;
        }
        g.faces.push(rings);
        if let Some(t) = table {
            if let Ok(j) = t.faces.binary_search_by_key(&i, |r| r.face) {
                let mut r = t.faces[j].clone();
                r.face = face;
                attrs.faces.push(r);
            }
        }
    }
    Ok((g, attrs))
}

/// Only ordinary open sheets can contribute to a closed skin across
/// placements. A wire, a fan or an existing solid is never a join hint.
pub(in crate::model) fn open_rim(g: &MeshTopology) -> Result<Vec<[usize; 2]>> {
    let corners = Corners::new(g)?;
    let mut rim = vec![];
    for (i, uses) in corners.by_edge(g.edges.len()).iter().enumerate() {
        match uses.len() {
            1 => rim.push(g.edges[i]),
            2 => (),
            _ => return Ok(vec![]),
        }
    }
    Ok(rim)
}

pub(in crate::model) fn closed_shell(g: &MeshTopology) -> Result<bool> {
    let corners = Corners::new(g)?;
    Ok(corners.by_edge(g.edges.len()).iter().all(|v| v.len() == 2)
        && solid(g, &corners, &(0..g.faces.len()).collect::<Vec<_>>())
        && identify(g)?.len() == 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn block(g: &mut MeshTopology, origin: [i32; 3]) {
        let mut v = [0; 8];
        for i in 0..8 {
            let p = std::array::from_fn(|k| f64::from(origin[k]) + ((i >> k) & 1) as f64);
            v[i] = g.points.iter().position(|&x| x == p).unwrap_or_else(|| {
                g.points.push(p);
                g.points.len() - 1
            });
        }
        for indices in [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ] {
            let ring = indices.map(|i| v[i]);
            for [a, b] in crate::model::explicit::boundary(&ring) {
                if !g.edges.contains(&[a, b]) && !g.edges.contains(&[b, a]) {
                    g.edges.push([a, b]);
                }
            }
            g.faces.push(vec![ring.to_vec()]);
        }
    }
    #[test]
    fn pieces_common_corner_does_not_arbitrarily_claim_a_wire() {
        let mut g = MeshTopology::default();
        block(&mut g, [0; 3]);
        block(&mut g, [1, 1, 1]);
        g.points.push([3., 0., 1.]);
        g.edges.push([7, g.points.len() - 1]);
        for _ in 0..2 {
            let parts = identify(&g).unwrap();
            assert_eq!(parts.iter().map(Vec::len).collect::<Vec<_>>(), [18, 18, 1]);
            g.faces.reverse();
        }
    }

    #[test]
    fn pieces_keep_corner_patch_but_not_floating_sheet() {
        let mut g = MeshTopology::default();
        block(&mut g, [0; 3]);
        g.edges.push([3, 0]);
        g.faces.push(vec![vec![0, 1, 3]]);
        g.points.extend([
            [0.2, 0., 0.2],
            [0.8, 0., 0.2],
            [0.8, 0., 0.8],
            [0.2, 0., 0.8],
        ]);
        g.edges.extend([[8, 9], [9, 10], [10, 11], [11, 8]]);
        g.faces.push(vec![vec![8, 9, 10, 11]]);
        let parts = identify(&g).unwrap();
        assert_eq!(
            parts
                .iter()
                .map(|p| p.iter().filter(|e| e.kind == ElementKind::Face).count())
                .collect::<Vec<_>>(),
            [7, 1]
        );
    }

    #[test]
    fn pieces_edge_corner_and_coincident_sides_keep_both_boxes() {
        for offset in [[1, 1, 1], [1, 1, 0], [1, 0, 0], [3, 0, 0]] {
            let mut g = MeshTopology::default();
            block(&mut g, [0; 3]);
            block(&mut g, offset);
            for _ in 0..2 {
                let parts = identify(&g).unwrap();
                assert_eq!(parts.len(), 2, "{offset:?}");
                for (i, p) in parts.iter().enumerate() {
                    assert_eq!(p.len(), 18);
                    let faces = p
                        .iter()
                        .filter(|e| e.kind == ElementKind::Face)
                        .map(|e| e.index / 6)
                        .collect::<Vec<_>>();
                    assert_eq!(faces, vec![i; 6], "{offset:?}");
                }
                g.edges.reverse();
                for e in &mut g.edges {
                    e.reverse();
                }
                g.faces.reverse();
            }
        }
    }
}
