// SPDX-License-Identifier: GPL-3.0-or-later
//! Directed incidences on the original graph, reusable across planes.
use crate::model::Result;
use formo_api::{EdgeUse, Element, ElementKind, Failure, MeshTopology, Neighborhood};
use std::collections::HashSet;

pub(super) struct Corners {
    rows: Vec<EdgeUse>,
    starts: Vec<usize>,
}
impl Corners {
    pub(super) fn new(mesh: &MeshTopology) -> Result<Self> {
        let mut rows = Vec::new();
        let mut starts = vec![0; mesh.faces.len() + 1];
        mesh.visit_edges(|u| {
            rows.push(u);
            starts[u.face + 1] = rows.len();
        })?;
        Ok(Self { rows, starts })
    }
    pub(super) fn face(&self, i: usize) -> &[EdgeUse] {
        &self.rows[self.starts[i]..self.starts[i + 1]]
    }
    pub(super) fn len(&self) -> usize {
        self.rows.len()
    }
}

fn unique(mut list: Vec<usize>) -> Vec<usize> {
    list.sort_unstable();
    list.dedup();
    list
}

pub(in crate::model) fn neighborhoods(
    mesh: &MeshTopology,
    seeds: Vec<Element>,
    remaining: &mut usize,
) -> Result<Vec<Neighborhood>> {
    use ElementKind::*;
    let corners = Corners::new(mesh)?;
    let mut incident = vec![Vec::new(); mesh.points.len()];
    let mut outgoing = vec![Vec::new(); mesh.points.len()];
    let mut uses = vec![Vec::new(); mesh.edges.len()];
    for (i, &[a, b]) in mesh.edges.iter().enumerate() {
        incident[a].push(i);
        incident[b].push(i);
    }
    for (i, u) in corners.rows.iter().enumerate() {
        uses[u.edge].push(i);
        outgoing[mesh.edges[u.edge][usize::from(u.reversed)]].push(i);
    }
    let mut seen = HashSet::new();
    seeds
        .into_iter()
        .enumerate()
        .map(|(item, source)| {
            let error = |code, msg| Failure {
                item: Some(item),
                ..Failure::new(code, msg)
            };
            let i = source.index;
            let count = match source.kind {
                Vertex => mesh.points.len(),
                Edge => mesh.edges.len(),
                Face => mesh.faces.len(),
            };
            if i >= count || !seen.insert(source) {
                return Err(error(
                    "element",
                    "Select each existing mesh element only once.",
                ));
            }
            let row = |&j: &usize| corners.rows[j];
            let (vertices, edges, faces, uses) = match source.kind {
                Vertex => {
                    let edges = &incident[i];
                    let adjacent = edges
                        .iter()
                        .map(|&e| {
                            let [a, b] = mesh.edges[e];
                            if a == i {
                                b
                            } else {
                                a
                            }
                        })
                        .collect();
                    let faces = outgoing[i].iter().map(|&j| corners.rows[j].face).collect();
                    (
                        unique(adjacent),
                        edges.clone(),
                        unique(faces),
                        outgoing[i].iter().map(row).collect(),
                    )
                }
                Edge => {
                    let [a, b] = mesh.edges[i];
                    let adjacent = incident[a]
                        .iter()
                        .chain(&incident[b])
                        .copied()
                        .filter(|&e| e != i)
                        .collect();
                    let faces = uses[i].iter().map(|&j| corners.rows[j].face).collect();
                    (
                        vec![a.min(b), a.max(b)],
                        unique(adjacent),
                        unique(faces),
                        uses[i].iter().map(row).collect(),
                    )
                }
                Face => {
                    let own = corners.face(i);
                    let edges = unique(own.iter().map(|u| u.edge).collect());
                    let mut faces = Vec::new();
                    for &e in &edges {
                        faces.extend(
                            uses[e]
                                .iter()
                                .map(|&j| corners.rows[j].face)
                                .filter(|&f| f != i),
                        );
                    }
                    let vertices = unique(mesh.faces[i].iter().flatten().copied().collect());
                    (vertices, edges, unique(faces), own.to_vec())
                }
            };
            let cost = vertices.len() + edges.len() + faces.len() + uses.len();
            *remaining = remaining.checked_sub(cost).ok_or_else(|| {
                error(
                    "limit",
                    "Request up to 8192 adjacency references including directed uses per batch.",
                )
            })?;
            Ok(Neighborhood {
                source,
                vertices,
                edges,
                faces,
                uses,
            })
        })
        .collect()
}
