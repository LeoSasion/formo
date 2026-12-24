// SPDX-License-Identifier: GPL-3.0-or-later
//! Resolve only visible original path edges from a single picked occurrence.
use super::{Failure, PickSource, Result};
use crate::model::{explicit, geometry::Point, topology};
use sculta_core::math::Vec3;
use std::collections::{HashSet, VecDeque};

pub enum FollowRoute<'a> {
    Outline(usize),
    Selection(&'a [usize]),
    Trace(&'a [usize], bool),
}
pub struct FollowPreview {
    pub path: Vec<Point>,
    pub closed: bool,
    pub revolve: bool,
    pub crossed_disks: bool,
    pub off_station: bool,
    pub attached: bool,
    pub loops: Vec<Vec<Point>>,
}
fn invalid() -> Failure {
    Failure::new(
        "follow_path",
        "Choose one connected visible path without branches.",
    )
}
type Neighbors = Vec<Vec<usize>>;

fn order(adj: &Neighbors, count: usize) -> Result<Vec<usize>> {
    let mut ends = Vec::new();
    let mut start = None;
    for (i, row) in adj.iter().enumerate() {
        match row.len() {
            0 => continue,
            1 => ends.push(i),
            2 => {}
            _ => return Err(invalid()),
        }
        start.get_or_insert(i);
    }
    if !matches!(ends.len(), 0 | 2) {
        return Err(invalid());
    }
    let first = ends.first().copied().or(start).ok_or_else(invalid)?;
    let mut chain = vec![first];
    let mut prev = usize::MAX;
    let mut v = first;
    while let Some(&w) = adj[v].iter().find(|&&w| w != prev) {
        chain.push(w);
        if w == first {
            break;
        }
        prev = v;
        v = w;
    }
    if chain.len() != count + 1 {
        return Err(invalid());
    }
    Ok(chain)
}

// A fast pointer can skip intermediate rails. Search only visible neighbors
// and never bridge through the already traced part of the path.
fn extend(
    chain: &mut Vec<usize>,
    [a, b]: [usize; 2],
    adj: &Neighbors,
    work: &mut usize,
) -> Result<()> {
    let last = *chain.last().ok_or_else(invalid)?;
    if last == a || last == b {
        let other = if last == a { b } else { a };
        if chain.len() >= 2 && chain[chain.len() - 2] == other {
            chain.pop();
        } else if !chain.contains(&other) || other == chain[0] && chain.len() >= 3 {
            chain.push(other)
        }
        return Ok(());
    }
    if let (Some(i), Some(j)) = (
        chain.iter().position(|&v| v == a),
        chain.iter().position(|&v| v == b),
    ) {
        chain.truncate(i.max(j) + 1);
        return Ok(());
    }
    if chain.len() > 1 && last == chain[0] {
        return Ok(());
    }
    let mut prev = vec![usize::MAX; adj.len()];
    for &v in chain.iter() {
        prev[v] = v;
    }
    let mut queue = VecDeque::from([last]);
    for _ in 0..400 {
        let Some(v) = queue.pop_front() else { break };
        for &w in &adj[v] {
            *work = work.checked_sub(1).ok_or_else(invalid)?;
            if prev[w] != usize::MAX {
                continue;
            }
            prev[w] = v;
            if w == a || w == b {
                let other = if w == a { b } else { a };
                let mut route = vec![w];
                let mut at = w;
                while prev[at] != last {
                    at = prev[at];
                    route.push(at);
                }
                chain.extend(route.into_iter().rev());
                if !chain.contains(&other) {
                    chain.push(other)
                }
                return Ok(());
            }
            queue.push_back(w);
        }
    }
    // Crossing an unrelated wire while tracing must not poison the path.
    Ok(())
}

impl PickSource {
    pub fn can_trace_edge(&self, face: usize, ends: [Point; 2]) -> bool {
        let Some(outer) = self.wire.faces.get(face) else {
            return false;
        };
        let Ok((origin, normal, _)) = explicit::plane(&self.wire.points, outer) else {
            return false;
        };
        ends.iter().any(|&p| {
            (Vec3::from_array(self.placement.local_point(p)) - origin)
                .dot(normal)
                .abs()
                >= 1e-6
        })
    }

    pub fn follow_rings(&self, face: usize) -> Option<Vec<Vec<Point>>> {
        let outer = self.wire.faces.get(face)?;
        Some(
            std::iter::once(outer)
                .chain(self.wire.holes_at(face))
                .map(|ring| {
                    ring.iter()
                        .map(|&v| self.placement.transform_point(self.wire.points[v]))
                        .collect()
                })
                .collect(),
        )
    }

    /// Input and output stations use the profile's local frame in metres.
    /// The preview loops are world points for the workbench overlay.
    pub fn follow_preview(
        &self,
        face: usize,
        guide: &PickSource,
        route: FollowRoute<'_>,
    ) -> Result<FollowPreview> {
        let profile = self.wire.faces.get(face).ok_or_else(invalid)?;
        let (origin, normal, _) = explicit::plane(&self.wire.points, profile)?;
        let center = profile.iter().fold(Vec3::ZERO, |c, &i| {
            c + Vec3::from_array(self.wire.points[i])
        }) / profile.len() as f64;
        let p = |i: usize| {
            let local = guide.wire.points[i];
            Vec3::from_array(if self.placement == guide.placement {
                local
            } else {
                self.placement
                    .local_point(guide.placement.transform_point(local))
            })
        };
        let distance = |v: usize| (p(v) - origin).dot(normal);
        let manual = matches!(route, FollowRoute::Trace(..));
        let mut start = None;
        let mut chain = match route {
            FollowRoute::Outline(f) => {
                if guide.face_attributes(f).is_some_and(|a| a.hidden) {
                    return Err(invalid());
                }
                let mut ring = guide.wire.faces.get(f).ok_or_else(invalid)?.clone();
                ring.push(ring[0]);
                ring
            }
            FollowRoute::Selection(edges) | FollowRoute::Trace(edges, _) => {
                if edges.is_empty() || edges.len() > 1024 {
                    return Err(invalid());
                }
                let mut adj = vec![Vec::new(); guide.wire.points.len()];
                let mut seen = HashSet::new();
                let valid = |i: usize| {
                    guide.visible_edge_softness(i) == Some(false)
                        && (!manual
                            || guide.wire.edges[i]
                                .iter()
                                .any(|&v| distance(v).abs() >= 1e-6))
                };
                for (i, &[a, b]) in guide.wire.edges.iter().enumerate() {
                    if manual && valid(i) {
                        adj[a].push(b);
                        adj[b].push(a);
                    }
                }
                let mut chain = Vec::new();
                let mut work = 262144;
                for &i in edges {
                    if !valid(i) {
                        return Err(invalid());
                    }
                    let [a, b] = guide.wire.edges[i];
                    if let FollowRoute::Trace(_, toward_b) = route {
                        if chain.is_empty() {
                            let (da, db) = (distance(a), distance(b));
                            if da * db < -1e-12 {
                                start = Some(p(a) + (p(b) - p(a)) * (da / (da - db)));
                                chain.push(if toward_b { b } else { a });
                            } else if da.abs() <= db.abs() {
                                chain.extend([a, b])
                            } else {
                                chain.extend([b, a])
                            }
                        } else {
                            extend(&mut chain, [a, b], &adj, &mut work)?;
                        }
                        if chain.len() > 1025 {
                            return Err(invalid());
                        }
                    } else {
                        if !seen.insert(i) {
                            return Err(invalid());
                        }
                        adj[a].push(b);
                        adj[b].push(a);
                    }
                }
                if manual {
                    chain
                } else {
                    order(&adj, edges.len())?
                }
            }
        };
        let closed = start.is_none() && chain.len() >= 4 && chain.first() == chain.last();
        if closed {
            chain.pop();
        }
        if !manual {
            let d = |v: usize| {
                let vec = p(v) - center;
                vec.dot(vec)
            };
            if closed {
                let k = (0..chain.len())
                    .min_by(|&a, &b| d(chain[a]).total_cmp(&d(chain[b])))
                    .ok_or_else(invalid)?;
                chain.rotate_left(k);
                let aligned = |v: usize| (p(v) - p(chain[0])).normalized().dot(normal).abs();
                if aligned(chain[1]) + 1e-9 < aligned(chain[chain.len() - 1]) {
                    chain[1..].reverse();
                }
            } else if d(chain[0]) > d(chain[chain.len() - 1]) {
                chain.reverse()
            }
        }
        // Only an authored smooth circle or cylinder rim supplies an axis.
        // Keep a polygon or a free closed stroke on the miter path.
        let crossing = self
            .wire
            .explicit
            .as_ref()
            .and_then(|e| e.crossing.as_deref().copied());
        let revolve = crossing.is_some()
            || closed
                && (guide
                    .wire
                    .radial
                    .or_else(|| {
                        guide
                            .wire
                            .explicit
                            .as_ref()?
                            .wire_circle
                            .as_deref()
                            .copied()
                    })
                    .is_some_and(|r| r.smooth && r.sides as usize == chain.len())
                    || guide
                        .wire
                        .cylinder
                        .is_some_and(|c| c.segments as usize == chain.len()))
                && chain
                    .iter()
                    .all(|&i| guide.wire.points[i][2] == guide.wire.points[chain[0]][2])
                && topology::follow::radial_plane(origin, normal, chain.iter().copied().map(p));
        let path = start
            .into_iter()
            .chain(chain.into_iter().map(p))
            .map(|v| v.to_array())
            .collect::<Vec<_>>();
        let mut graph = topology::local_wire(&self.wire)?;
        let mut attrs = self.table.as_deref().cloned().unwrap_or_default();
        let mut roles = (self.wire.explicit.is_some() && !self.wire.edge_roles.is_empty())
            .then(|| self.wire.edge_roles.clone());
        if let Some(mut pair) = crossing {
            if !closed
                || !std::sync::Arc::ptr_eq(&self.wire, &guide.wire)
                || self.placement != guide.placement
            {
                return Err(invalid());
            }
            pair.turn(&mut graph, &mut attrs, face, &path, 1.)?;
            pair.roles(&graph)?;
        } else {
            topology::follow::apply(
                &mut graph,
                &mut attrs,
                face,
                &path,
                if revolve {
                    self.wire
                        .radial
                        .filter(|r| r.smooth && r.height == 0.)
                        .map_or(
                            topology::follow::Sweep::Revolve,
                            topology::follow::Sweep::TurnCircle,
                        )
                } else {
                    topology::follow::Sweep::Path(closed)
                },
                1.,
                roles.as_mut(),
            )?;
        }
        let attached = !closed && !revolve && self.wire.faces.len() > 1;
        let loops = graph
            .faces
            .iter()
            .enumerate()
            .filter(|(i, _)| !attached || *i == face || *i >= self.wire.faces.len())
            .flat_map(|(_, rings)| rings)
            .map(|r| {
                r.iter()
                    .map(|&v| self.placement.transform_point(graph.points[v]))
                    .collect()
            })
            .collect();
        Ok(FollowPreview {
            path,
            closed,
            revolve,
            crossed_disks: crossing.is_some_and(|p| p.has_diameter()),
            off_station: crossing.is_some_and(|p| p.off_station()),
            attached,
            loops,
        })
    }
}
