// SPDX-License-Identifier: GPL-3.0-or-later
//! Directed incidences on the original graph, reusable across planes.
use crate::model::Result;
use formo_api::{EdgeUse, Element, ElementKind, Failure, MeshTopology, Neighborhood};
use sculta_core::math::Vec3;
use std::collections::HashSet;
mod strip;

/// Endpoint travel along an original support line per unit of
/// perpendicular motion. Avoid amplifying a near-parallel intersection.
pub(super) fn travel_rate(tangent: Vec3, direction: Vec3) -> Option<[f64; 3]> {
    let width = tangent.dot(direction);
    if width.abs() <= 1e-8 * tangent.dot(tangent).sqrt() {
        return None;
    }
    Some((tangent / width).to_array())
}

pub(super) use strip::{translation, Strip};

pub(super) struct Corners {
    rows: Vec<EdgeUse>,
    starts: Vec<usize>,
    // visit_edges counts loose wires as well as authored boundaries.
    degrees: Vec<u32>,
}
impl Corners {
    pub(super) fn new(mesh: &MeshTopology) -> Result<Self> {
        let mut rows = Vec::new();
        let mut starts = vec![0; mesh.faces.len() + 1];
        let degrees = mesh.visit_edges(|u| {
            rows.push(u);
            starts[u.face + 1] = rows.len();
        })?;
        Ok(Self {
            rows,
            starts,
            degrees,
        })
    }
    pub(super) fn degree(&self, vertex: usize) -> u32 {
        self.degrees[vertex]
    }
    pub(super) fn by_edge(&self, count: usize) -> Vec<Vec<usize>> {
        let mut uses = vec![Vec::new(); count];
        for (i, u) in self.rows.iter().enumerate() {
            uses[u.edge].push(i);
        }
        uses
    }
    pub(super) fn at(&self, i: usize) -> EdgeUse {
        self.rows[i]
    }
    pub(super) fn face(&self, i: usize) -> &[EdgeUse] {
        &self.rows[self.starts[i]..self.starts[i + 1]]
    }
    pub(super) fn len(&self) -> usize {
        self.rows.len()
    }
}

/// One read-only incidence index per drawing definition or local edit.
pub(super) struct SurfaceGraph<'m> {
    pub(super) mesh: &'m MeshTopology,
    pub(super) corners: Corners,
    pub(super) uses: Vec<Vec<usize>>,
    components: std::cell::OnceCell<Vec<usize>>,
    pub(super) junctions: super::pull::Junctions,
    spokes: std::cell::OnceCell<Vec<Vec<usize>>>,
}

impl<'m> SurfaceGraph<'m> {
    pub(super) fn read(mesh: &'m MeshTopology) -> Result<Self> {
        let corners = Corners::new(mesh)?;
        let uses = corners.by_edge(mesh.edges.len());
        Ok(Self {
            mesh,
            corners,
            uses,
            components: Default::default(),
            spokes: Default::default(),
            junctions: Default::default(),
        })
    }
    /// A per-graph index of all original edges at a vertex, including
    /// loose wires. Build it only for edits that follow complete junctions.
    pub(super) fn spokes(&self, vertex: usize) -> &[usize] {
        &self.spokes.get_or_init(|| {
            let mut rows = vec![Vec::new(); self.mesh.points.len()];
            for (e, &[a, b]) in self.mesh.edges.iter().enumerate() {
                rows[a].push(e);
                rows[b].push(e);
            }
            rows
        })[vertex]
    }

    pub(super) fn adjacent(&self, u: EdgeUse) -> impl Iterator<Item = EdgeUse> + '_ {
        self.uses[u.edge]
            .iter()
            .map(|&i| self.corners.at(i))
            .filter(move |v| v.face != u.face)
    }
    // A shared edge needs one oppositely-directed partner on this face.
    // Open boundaries and additional incidences at a floor remain legal.
    pub(super) fn oriented(&self, i: usize) -> bool {
        self.corners.face(i).iter().all(|&u| {
            self.uses[u.edge].len() == 1 || self.adjacent(u).any(|n| n.reversed != u.reversed)
        })
    }

    pub(super) fn connected(&self, from: usize, to: usize) -> bool {
        let parts = self.components();
        parts[from] == parts[to]
    }

    pub(super) fn components(&self) -> &[usize] {
        // Union each incidence once, even at high-valence floor junctions.
        // Every candidate cap on this graph uses the same labels.
        self.components.get_or_init(|| {
            let mut groups = crate::skin::incidence::Components::new(self.mesh.faces.len());
            for row in &self.uses {
                let mut first = None;
                for &i in row {
                    groups.connect(&mut first, self.corners.at(i).face);
                }
            }
            groups.labels()
        })
    }
    /// Enter a single quad across an edge. The far pair corresponds to
    /// the directed endpoints on the face we came from.
    pub(super) fn across_quad(&self, wall: EdgeUse) -> Option<([usize; 2], EdgeUse)> {
        let [ring] = self.mesh.faces[wall.face].as_slice() else {
            return None;
        };
        if ring.len() != 4 {
            return None;
        }
        let i = (wall.corner + 2) % 4;
        Some((
            [ring[i], ring[(i + 1) % 4]],
            self.corners.face(wall.face)[i],
        ))
    }

    /// Return the other boundary edge at this corner of an outer loop.
    /// The directed incidence order is independent of stored edge order.
    pub(super) fn around(&self, u: EdgeUse, v: usize) -> Option<EdgeUse> {
        if u.ring != 0 {
            return None;
        }
        let ring = &self.mesh.faces[u.face][0];
        let next = (u.corner + 1) % ring.len();
        let corner = if ring[u.corner] == v {
            (u.corner + ring.len() - 1) % ring.len()
        } else if ring[next] == v {
            next
        } else {
            return None;
        };
        Some(self.corners.face(u.face)[corner])
    }

    /// Flags are stored in ascending edge order by local_wire. A split
    /// appends its new, higher index while the edit is being planned.
    pub(super) fn ordinary(&self, edge: usize) -> bool {
        let m = self.mesh;
        [&m.hidden, &m.soft, &m.curved]
            .iter()
            .all(|flags| flags.binary_search(&edge).is_err())
    }

    pub(super) fn twin(&self, u: EdgeUse) -> Option<EdgeUse> {
        if self.uses[u.edge].len() != 2 {
            return None;
        }
        self.adjacent(u).find(|v| v.reversed != u.reversed)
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
    let uses = corners.by_edge(mesh.edges.len());
    for (i, &[a, b]) in mesh.edges.iter().enumerate() {
        incident[a].push(i);
        incident[b].push(i);
    }
    for (i, u) in corners.rows.iter().enumerate() {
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn many_faces_on_one_seam_share_a_single_component_index() {
        let mut m = MeshTopology::default();
        let n = 6000;
        m.points.extend([[0., 0., 0.], [1., 0., 0.]]);
        m.edges.push([1, 0]);
        for i in 0..n {
            m.points.push([0., 1., i as f64]);
            m.edges.extend([[1, i + 2], [i + 2, 0]]);
            m.faces.push(vec![vec![0, 1, i + 2]]);
        }
        m.points.extend([[2., 0., 0.], [3., 0., 0.], [2., 1., 0.]]);
        m.edges
            .extend([[n + 2, n + 3], [n + 3, n + 4], [n + 4, n + 2]]);
        m.faces.push(vec![vec![n + 2, n + 3, n + 4]]);
        let graph = SurfaceGraph::read(&m).unwrap();
        assert!(graph.components.get().is_none());
        assert!(graph.connected(0, n - 1));
        let labels = graph.components.get().unwrap();
        for i in 0..n {
            assert!(!graph.connected(i, n));
            assert!(graph.connected(i, 0));
            assert!(std::ptr::eq(labels, graph.components.get().unwrap()));
        }
    }
}
