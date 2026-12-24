// SPDX-License-Identifier: GPL-3.0-or-later
//! Remove artificial coplanar seams only between different operands.
//! Never consume a same-operand divider, a finish boundary or a marked edge.
use super::*;
use crate::skin::incidence::Components;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn adjacent(s: Solid, split: usize, work: &mut usize) -> Result<Solid> {
    let m = &s.graph;
    if split == 0 || split == m.faces.len() {
        return Ok(s);
    }
    let g = SurfaceGraph::read(m)?;
    let mut labels = Components::new(m.faces.len());
    let mut joins = BTreeSet::new();
    let mut protected = vec![false; m.points.len()];
    let paint = |face| {
        s.attrs
            .faces
            .binary_search_by_key(&face, |r| r.face)
            .ok()
            .map(|i| {
                let mut row = s.attrs.faces[i].clone();
                row.face = 0;
                row
            })
    };
    let normals = m
        .faces
        .iter()
        .map(|rings| plane(&m.points, &rings[0]))
        .collect::<Result<Vec<_>>>()?;
    let sides = |uses: &[usize]| [g.corners.at(uses[0]).face, g.corners.at(uses[1]).face];
    for (e, uses) in g.uses.iter().enumerate() {
        if m.hidden.binary_search(&e).is_ok()
            || m.soft.binary_search(&e).is_ok()
            || s.attrs.edges.binary_search_by_key(&e, |r| r.edge).is_ok()
        {
            for v in m.edges[e] {
                protected[v] = true;
            }
            continue;
        }
        let [a, b] = sides(uses);
        if (a < split) == (b < split) || paint(a) != paint(b) {
            continue;
        }
        let (o, n, _) = normals[a];
        let delta = n - normals[b].1;
        if delta.dot(delta) > 1e-22 {
            continue;
        }
        let count = m.faces[b].iter().map(Vec::len).sum::<usize>();
        *work = work.checked_sub(count).ok_or_else(limit)?;
        if m.faces[b]
            .iter()
            .flatten()
            .any(|&v| (point(m.points[v]) - o).dot(n).abs() > 1e-10)
        {
            continue;
        }
        labels.connect(&mut Some(a), b);
        joins.insert(e);
    }
    if joins.is_empty() {
        return Ok(s);
    }
    let mut labels = labels.labels();
    let mut blocked = BTreeSet::new();
    for (e, uses) in g.uses.iter().enumerate() {
        let [a, b] = sides(uses);
        if labels[a] == labels[b] && !joins.contains(&e) {
            blocked.insert(labels[a]);
        }
    }
    for (i, v) in labels.iter_mut().enumerate() {
        if blocked.contains(v) {
            *v = i;
        }
    }
    let mut degree = vec![0; m.points.len()];
    let mut touched = vec![false; m.points.len()];
    let mut paths = vec![BTreeMap::new(); m.faces.len()];
    for (e, uses) in g.uses.iter().enumerate() {
        let [a, b] = sides(uses);
        if labels[a] == labels[b] {
            for v in m.edges[e] {
                touched[v] = true;
            }
            continue;
        }
        for v in m.edges[e] {
            degree[v] += 1;
        }
        for &i in uses {
            let u = g.corners.at(i);
            let mut edge = m.edges[e];
            if u.reversed {
                edge.reverse();
            }
            if paths[labels[u.face]].insert(edge[0], edge[1]).is_some() {
                // A self-touching projected region needs distinct faces.
                return Ok(s);
            }
        }
    }
    let mut build = stitch::Builder::default();
    for (i, mut path) in paths.into_iter().enumerate() {
        if path.is_empty() {
            continue;
        }
        let mut outer = None;
        let mut holes = Vec::new();
        while let Some(&start) = path.keys().next() {
            let mut ring = Vec::new();
            let mut v = start;
            loop {
                ring.push(v);
                v = path.remove(&v).ok_or_else(invalid)?;
                if v == start {
                    break;
                }
            }
            let n = ring.len();
            let mut points = Vec::new();
            for (k, &v) in ring.iter().enumerate() {
                if touched[v] && degree[v] == 2 && !protected[v] {
                    let a = point(m.points[ring[(k + n - 1) % n]]);
                    let b = point(m.points[ring[(k + 1) % n]]);
                    let p = point(m.points[v]);
                    let delta = (p - a).cross((b - a).normalized());
                    if (p - a).dot(b - p) > 0. && delta.dot(delta) < 1e-22 {
                        continue;
                    }
                }
                points.push(m.points[v]);
            }
            if plane(&m.points, &ring)?.1.dot(normals[i].1) > 0. {
                if outer.replace(points).is_some() {
                    return Ok(s);
                }
            } else {
                holes.push(points);
            }
        }
        holes.insert(0, outer.ok_or_else(invalid)?);
        build.add(holes, paint(i).as_ref())?;
    }
    build.finish(&[&s], work)?.ok_or_else(empty)
}
