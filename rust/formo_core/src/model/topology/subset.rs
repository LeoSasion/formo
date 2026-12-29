// SPDX-License-Identifier: GPL-3.0-or-later
//! Filter original rows before the explicit builder assigns first-use IDs.
use super::edit::{compact, consume_edges, merge_faces, relation, visible_face};
use crate::model::{
    explicit::{boundary, pair, plane},
    fail, Result,
};
use formo_api::{Element, ElementKind, Failure, MeshAttributes, MeshTopology, Relation};
use sculta_core::math::Vec3;
use std::collections::HashMap;

#[derive(PartialEq)]
pub(in crate::model) enum Mode {
    Copy,
    Erase,
    Detach,
}

/// A broken inner loop leaves its outer face intact. Only fill an empty
/// opening or dissolve a complete matching panel, never a reveal or a fan.
fn heal_loops(
    graph: &mut MeshTopology,
    attrs: &MeshAttributes,
    lookup: &HashMap<[usize; 2], usize>,
    uses: &mut [Vec<usize>],
    edges: &[bool],
    faces: &mut [bool],
) -> Result<HashMap<usize, usize>> {
    use super::intersections::check_seams;
    let mut redirect = HashMap::new();
    let mut budget = 4_194_304;
    let mut all_edges = Vec::new();
    for parent in 0..graph.faces.len() {
        if faces[parent] || graph.faces[parent].len() == 1 {
            continue;
        }
        let mut healed = Vec::new();
        for k in 1..graph.faces[parent].len() {
            let hole = &graph.faces[parent][k];
            let rim: Vec<_> = boundary(hole).map(|e| lookup[&pair(e)]).collect();
            if !rim.iter().any(|&e| edges[e]) {
                continue;
            }
            visible_face(attrs, parent)?;
            if rim.iter().all(|&e| uses[e].as_slice() == [parent]) {
                // Check both directions before adding area. An unrelated
                // sheet may enclose the hole without crossing its interior.
                super::charge(graph, &mut budget)?;
                if all_edges.is_empty() {
                    all_edges.extend(0..graph.edges.len());
                }
                let n = graph.faces.len();
                graph.faces.push(vec![hole.clone()]);
                check_seams(graph, n..n + 1, &all_edges, &mut budget)?;
                graph.faces.pop();
                check_seams(graph, 0..parent, &rim, &mut budget)?;
                check_seams(graph, parent + 1..n, &rim, &mut budget)?;
            } else {
                let incident = &uses[rim[0]];
                let Some(child) = incident.iter().copied().find(|&f| f != parent) else {
                    return fail("seam", "Keep the complete opening boundary.");
                };
                if graph.faces[child].len() != 1
                    || !super::pull::same_seam(hole, &graph.faces[child][0])
                    || !rim
                        .iter()
                        .all(|&e| uses[e].len() == 2 && uses[e].contains(&child))
                {
                    return fail(
                        "seam",
                        "Keep the boundary of a through opening or a divided panel.",
                    );
                }
                visible_face(attrs, child)?;
                if !faces[child] {
                    for &e in &rim {
                        if edges[e] {
                            crate::model::attributes::check_merge(attrs, e, parent, child)?;
                        }
                    }
                    redirect.insert(child, parent);
                    faces[child] = true;
                }
            }
            for e in rim {
                if edges[e] {
                    uses[e].clear();
                }
            }
            redirect.insert(parent, parent);
            healed.push(k);
        }
        if !healed.is_empty() {
            let mut k = 0;
            graph.faces[parent].retain(|_| {
                let keep = healed.binary_search(&k).is_err();
                k += 1;
                keep
            });
        }
    }
    Ok(redirect)
}

/// Dissolve a whole curved divider at once. Merging its first segment
/// alone would create a self-touching loop along every remaining segment.
fn heal_curve(
    graph: &mut MeshTopology,
    attrs: &MeshAttributes,
    uses: &[Vec<usize>],
    seams: &[usize],
) -> Result<[usize; 2]> {
    let invalid = || {
        Failure::new(
            "seam",
            "Select one complete shared arc on two coplanar faces.",
        )
    };
    let &[a, b] = uses[seams[0]].as_slice() else {
        return Err(invalid());
    };
    let mut shared = std::collections::HashSet::new();
    for &i in seams {
        if uses[i] != [a, b] {
            return Err(invalid());
        }
        crate::model::attributes::check_merge(attrs, i, a, b)?;
        shared.insert(pair(graph.edges[i]));
    }
    let outside = |ring: &[usize]| -> Result<Vec<usize>> {
        let on: Vec<_> = boundary(ring).map(|e| shared.contains(&pair(e))).collect();
        let start = (0..on.len())
            .find(|&i| !on[i] && on[(i + on.len() - 1) % on.len()])
            .ok_or_else(invalid)?;
        let kept = ring.len().checked_sub(seams.len()).ok_or_else(invalid)?;
        if !(0..on.len()).all(|k| on[(start + k) % on.len()] == (k >= kept)) {
            return Err(invalid());
        }
        Ok((0..=kept).map(|k| ring[(start + k) % ring.len()]).collect())
    };
    let mut ring = outside(&graph.faces[a][0])?;
    let other = outside(&graph.faces[b][0])?;
    if ring.first() != other.last() || ring.last() != other.first() {
        return Err(invalid());
    }
    ring.extend_from_slice(&other[1..other.len() - 1]);
    let (_, n, _) = plane(&graph.points, &ring)?;
    for f in [a, b] {
        if n.dot(plane(&graph.points, &graph.faces[f][0])?.1) <= 0. {
            return Err(invalid());
        }
    }
    let seed = graph.faces[a][0][0];
    if let Some(at) = ring.iter().position(|&v| v == seed) {
        ring.rotate_left(at);
    }
    graph.faces[a][0] = ring;
    let holes = graph.faces[b].split_off(1);
    graph.faces[a].extend(holes);
    Ok([a, b])
}

pub(in crate::model) fn filter(
    graph: &mut MeshTopology,
    attrs: &mut MeshAttributes,
    elements: &[Element],
    mode: Mode,
) -> Result<Vec<Relation>> {
    // Check the original table before filtering, including records which
    // would otherwise disappear along with the removed rows.
    crate::model::attributes::check_mapped(attrs, graph.edges.len(), graph.faces.len())?;
    let mut vertices = vec![false; graph.points.len()];
    let mut edges = vec![false; graph.edges.len()];
    let mut faces = vec![false; graph.faces.len()];
    if elements.is_empty() || elements.len() > vertices.len() + edges.len() + faces.len() {
        return fail("selection", "Select existing edges or faces.");
    }
    for element in elements {
        let rows = match element.kind {
            ElementKind::Vertex => &mut vertices,
            ElementKind::Edge => &mut edges,
            ElementKind::Face => &mut faces,
        };
        let Some(false) = rows.get(element.index) else {
            return fail("selection", "Select each current element only once.");
        };
        rows[element.index] = true;
    }
    let lookup: HashMap<_, _> = graph
        .edges
        .iter()
        .enumerate()
        .map(|(i, &e)| (pair(e), i))
        .collect();
    let mut uses = vec![Vec::new(); edges.len()];
    let mut covered = vec![false; vertices.len()];
    for (face, rings) in graph.faces.iter().enumerate() {
        for edge in rings.iter().flat_map(|ring| boundary(ring)) {
            let i = *lookup
                .get(&pair(edge))
                .ok_or_else(|| Failure::new("edge", "Missing boundary edge."))?;
            uses[i].push(face);
            if mode == Mode::Copy && faces[face] {
                edges[i] = true
            } else if mode == Mode::Detach && faces[face] {
                // An explicit corner can travel with its face, including a hole
                // rim. Leave the source edge unless it was selected separately.
                covered[edge[0]] = true;
                covered[edge[1]] = true;
            }
        }
    }
    for (i, &[a, b]) in graph.edges.iter().enumerate() {
        if mode == Mode::Erase && (vertices[a] || vertices[b]) {
            edges[i] = true
        }
        if !edges[i] {
            continue;
        }
        covered[a] = true;
        covered[b] = true;
        if mode == Mode::Detach && uses[i].iter().any(|&f| !faces[f]) {
            edges[i] = false
        }
    }
    if vertices.iter().zip(covered).any(|(&v, used)| v && !used) {
        return fail(
            "isolated_vertex",
            "Select an edge or face containing each point.",
        );
    }
    // A face carries its complete perimeter (including holes) into the
    // new mesh. Detachment leaves shared rows with the stationary side.
    // A hidden edge cannot be targeted on its own, or erased this way.
    if graph
        .hidden
        .iter()
        .any(|&i| edges[i] && (mode == Mode::Erase || !uses[i].iter().any(|&f| faces[f])))
    {
        return fail("hidden", "Keep hidden edges intact.");
    }
    let mut seams = Vec::new();
    let mut healed = HashMap::new();
    if mode == Mode::Erase {
        healed = heal_loops(graph, attrs, &lookup, &mut uses, &edges, &mut faces)?;
        for (i, incident) in uses.iter().enumerate() {
            if !edges[i] {
                continue;
            }
            if let &[a, b] = incident.as_slice() {
                if !faces[a] && !faces[b] && !graph.edges[i].iter().any(|&v| vertices[v]) {
                    let (p, n, _) = plane(&graph.points, &graph.faces[a][0])?;
                    if graph.faces[b]
                        .iter()
                        .flatten()
                        .all(|&v| (Vec3::from_array(graph.points[v]) - p).dot(n).abs() <= 1e-4)
                    {
                        visible_face(attrs, a)?;
                        visible_face(attrs, b)?;
                        seams.push(i);
                    }
                }
            }
        }
        if !seams.is_empty() && seams.len() == elements.len() {
            if seams.len() > 1 && seams.iter().all(|i| graph.curved.binary_search(i).is_ok()) {
                // One marked path may have been drawn across several
                // panels. Heal each disjoint pair once, leaving intersecting
                // dividers and their original controls in place.
                let invalid = || Failure::new("seam", "Select one continuous shared arc.");
                if seams
                    .windows(2)
                    .any(|w| w[0] + 1 != w[1] || graph.edges[w[0]][1] != graph.edges[w[1]][0])
                {
                    return Err(invalid());
                }
                for span in seams.chunk_by(|&i, &j| uses[i] == uses[j]) {
                    let [a, b] = heal_curve(graph, attrs, &uses, span)?;
                    if healed.insert(a, a).is_some() || healed.insert(b, a).is_some() {
                        return Err(invalid());
                    }
                    faces[b] = true;
                }
                for i in seams.drain(..) {
                    uses[i].clear();
                }
            } else {
                return dissolve(graph, attrs, &seams);
            }
        }
        for &i in &seams {
            edges[i] = false;
        }
        for (i, incident) in uses.iter().enumerate() {
            if edges[i] {
                for &f in incident {
                    faces[f] = true
                }
            }
        }
        if healed.values().any(|&parent| faces[parent])
            || seams.iter().any(|&i| uses[i].iter().any(|&f| faces[f]))
        {
            return fail("seam", "Keep both faces when dissolving a shared seam.");
        }
    }
    for (i, &active) in faces.iter().enumerate() {
        if active {
            visible_face(attrs, i)?
        }
    }
    let removed = |rows: &[bool]| {
        rows.iter()
            .enumerate()
            .filter_map(|(i, &v)| (v != (mode == Mode::Copy)).then_some(i))
            .collect::<Vec<_>>()
    };
    let drop_edges = removed(&edges);
    if drop_edges.len() == graph.edges.len() {
        return fail("selection", "Use a whole selection for the entire mesh.");
    }
    let drop_faces = removed(&faces);
    let mut changes = consume_edges(graph, attrs, edges.len(), &drop_edges, &[]);
    let map = compact(&mut graph.faces, &drop_faces);
    attrs.faces.retain_mut(|f| {
        if let Some(j) = map[f.face] {
            f.face = j;
            true
        } else {
            false
        }
    });
    for (i, j) in map.iter().copied().enumerate() {
        if let Some(&f) = healed.get(&i) {
            changes.push(relation(ElementKind::Face, i, map[f].into_iter().collect()))
        } else if j != Some(i) {
            changes.push(relation(ElementKind::Face, i, j.into_iter().collect()))
        }
    }
    let mut used = vec![false; graph.points.len()];
    for &v in graph.edges.iter().flatten() {
        used[v] = true
    }
    let retired: Vec<_> = used
        .iter()
        .enumerate()
        .filter_map(|(i, &v)| (!v).then_some(i))
        .collect();
    let ids = compact(&mut graph.points, &retired);
    for v in graph
        .edges
        .iter_mut()
        .flatten()
        .chain(graph.faces.iter_mut().flatten().flatten())
    {
        *v = ids[*v].ok_or_else(|| {
            Failure::new(
                "selection",
                "Keep the entire boundary of each retained face.",
            )
        })?;
    }
    changes.extend(
        retired
            .into_iter()
            .map(|i| relation(ElementKind::Vertex, i, vec![])),
    );
    if !seams.is_empty() {
        // The remaining seam endpoints stay in use. Compose both permutations
        // against original rows so that a single history entry can be replayed.
        for edge in &mut seams {
            *edge -= drop_edges.partition_point(|i| *i < *edge);
        }
        let merged: HashMap<_, _> = dissolve(graph, attrs, &seams)?
            .into_iter()
            .map(|r| (r.source, r.targets))
            .collect();
        changes.retain(|r| r.source.kind == ElementKind::Vertex);
        for (kind, count, dropped) in [
            (ElementKind::Edge, edges.len(), drop_edges),
            (ElementKind::Face, faces.len(), drop_faces),
        ] {
            let mut skipped = 0;
            for i in 0..count {
                let current = i - skipped;
                if kind == ElementKind::Face && healed.contains_key(&i) {
                    let index = map[healed[&i]]
                        .ok_or_else(|| Failure::new("seam", "Missing healed face."))?;
                    let targets = merged
                        .get(&Element { kind, index })
                        .cloned()
                        .unwrap_or_else(|| vec![index]);
                    changes.push(relation(kind, i, targets));
                    skipped += usize::from(dropped.get(skipped) == Some(&i));
                } else if dropped.get(skipped) == Some(&i) {
                    changes.push(relation(kind, i, vec![]));
                    skipped += 1;
                } else if let Some(targets) = merged.get(&Element {
                    kind,
                    index: current,
                }) {
                    changes.push(relation(kind, i, targets.clone()));
                } else if skipped != 0 {
                    changes.push(relation(kind, i, vec![current]));
                }
            }
        }
    }
    Ok(changes)
}

/// Descending seam order keeps the remaining edge picks valid. Compose
/// every original face's successor, including the stationary merge target.
fn dissolve(
    graph: &mut MeshTopology,
    attrs: &mut MeshAttributes,
    seams: &[usize],
) -> Result<Vec<Relation>> {
    if let &[one] = seams {
        return merge_faces(graph, one, attrs);
    }
    let mut budget = 131_072;
    let mut faces: Vec<_> = (0..graph.faces.len()).collect();
    let mut changed = vec![false; faces.len()];
    let count = graph.edges.len();
    for &edge in seams.iter().rev() {
        super::charge(graph, &mut budget)?;
        let links = merge_faces(graph, edge, attrs)?;
        let redirects: HashMap<_, _> = links
            .iter()
            .filter(|r| r.source.kind == ElementKind::Face)
            .map(|r| (r.source.index, r.targets[0]))
            .collect();
        for (i, face) in faces.iter_mut().enumerate() {
            if let Some(&new) = redirects.get(face) {
                *face = new;
                changed[i] = true
            }
        }
    }
    let mut result = Vec::new();
    let mut skipped = 0;
    for e in 0..count {
        if seams.get(skipped) == Some(&e) {
            result.push(relation(ElementKind::Edge, e, vec![]));
            skipped += 1;
        } else if skipped != 0 {
            result.push(relation(ElementKind::Edge, e, vec![e - skipped]));
        }
    }
    for (i, face) in faces.into_iter().enumerate() {
        if changed[i] {
            result.push(relation(ElementKind::Face, i, vec![face]))
        }
    }
    Ok(result)
}
