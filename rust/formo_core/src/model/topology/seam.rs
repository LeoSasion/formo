// SPDX-License-Identifier: GPL-3.0-or-later
//! A movable partition is a chain of original coplanar seams. Recover
//! the opposite continuation at each crossing from the directed fan.
//! Never grow the selection by a proximity search or a rendered diagonal.
use super::{
    connectivity::{travel_rate, SurfaceGraph},
    opening::protected_vertices,
    pull::coplanar,
};
use crate::{
    model::{
        explicit::plane,
        geometry::{precise_point, Point},
        Result,
    },
    segment::Projection,
};
use formo_api::{EdgeUse, Failure, MeshAttributes, VertexPosition};
use sculta_core::math::Vec3;
use std::collections::{BTreeSet, HashSet};

mod sweep;
const TOL: f64 = 0.00005;
const GAP: f64 = 0.0001;

fn unsupported() -> Failure {
    Failure::new(
        "partition_edge",
        "Choose a continuous straight partition with visible coplanar supports.",
    )
}

fn precision() -> Failure {
    Failure::new(
        "precision",
        "Cannot preserve the partition and its supports at file precision.",
    )
}

#[derive(Debug)]
pub struct Divider {
    /// The same gesture may start on any segment of the line.
    /// Each segment carries its own pair of source faces for occlusion.
    pub edges: Vec<(usize, [usize; 2])>,
    pub ends: [usize; 2],
    pub direction: Point,
    pub travel: [Point; 2],
}

#[derive(Debug, Default)]
pub struct Dividers {
    pub available: Vec<Divider>,
    pub blocked: Vec<usize>,
}

struct Station {
    vertex: usize,
    /// The original side edges. An ordinary split in the line has no rails.
    rails: Option<[usize; 2]>,
}

/// A chain between two boundary or T contacts. Include authored splits,
/// a through crossing with one continuation, and no other incidences.
struct Chain {
    edges: Vec<usize>,
    stations: Vec<Station>,
}
struct Slide {
    chain: Chain,
    origin: Vec3,
    normal: Vec3,
    direction: Vec3,
    rates: Vec<Point>,
    faces: BTreeSet<usize>,
}

fn pair(g: &SurfaceGraph<'_>, edge: usize) -> Option<[EdgeUse; 2]> {
    let [i, _] = g.uses.get(edge)?.as_slice() else {
        return None;
    };
    let a = g.corners.at(*i);
    let b = g.twin(a)?;
    (a.ring == 0 && b.ring == 0).then_some([a, b])
}

fn next(g: &SurfaceGraph<'_>, edge: usize, v: usize) -> Option<(Station, Option<usize>)> {
    let [a, b] = pair(g, edge)?;
    let x = g.around(a, v)?;
    let y = g.around(b, v)?;
    let n = g.corners.degree(v);
    if x.edge == y.edge {
        return (n == 2 && g.twin(x)?.face == y.face).then_some((
            Station {
                vertex: v,
                rails: None,
            },
            Some(x.edge),
        ));
    }
    let station = Station {
        vertex: v,
        rails: Some([x.edge, y.edge]),
    };
    if n == 3 && g.uses[x.edge].len() == 1 && g.uses[y.edge].len() == 1 {
        return Some((station, None));
    }
    let u = g.twin(x)?;
    let w = g.twin(y)?;
    let left = g.around(u, v)?;
    let right = g.around(w, v)?;
    if n == 3 && u.face == w.face && left.edge == w.edge && right.edge == u.edge {
        return Some((station, None));
    }
    (n == 4 && left.edge == right.edge && u.face != w.face && g.twin(left)?.face == w.face)
        .then_some((station, Some(left.edge)))
}

impl Chain {
    fn trace(g: &SurfaceGraph<'_>, seed: usize, seen: &mut [bool]) -> Option<Self> {
        let ends = *g.mesh.edges.get(seed)?;
        if std::mem::replace(&mut seen[seed], true) {
            return None;
        }
        let mut edges = vec![seed];
        let mut stations = Vec::new();
        for (side, mut v) in ends.into_iter().enumerate() {
            if side == 1 {
                edges.reverse();
                stations.reverse();
            }
            let mut edge = seed;
            loop {
                let (station, more) = next(g, edge, v)?;
                stations.push(station);
                let Some(e) = more else { break };
                if std::mem::replace(&mut seen[e], true) {
                    return None;
                }
                edges.push(e);
                edge = e;
                v = other(g, e, v);
            }
        }
        // Orient the walk by the same stored endpoints for every seed.
        // Traversal order must not choose a different support plane.
        if stations[0].vertex > stations.last()?.vertex {
            edges.reverse();
            stations.reverse();
        }
        Some(Self { edges, stations })
    }
    fn ends(&self) -> [usize; 2] {
        [
            self.stations[0].vertex,
            self.stations[self.edges.len()].vertex,
        ]
    }

    fn prepare(
        self,
        g: &SurfaceGraph<'_>,
        protected: &HashSet<usize>,
        planes: &Planes,
    ) -> Option<Slide> {
        let m = g.mesh;
        let point = |v| Vec3::from_array(m.points[v]);
        let mut faces = BTreeSet::new();
        let supports = self
            .stations
            .iter()
            .flat_map(|s| s.rails.into_iter().flatten());
        for e in self.edges.iter().copied().chain(supports) {
            if !g.ordinary(e) {
                return None;
            }
            for &i in &g.uses[e] {
                let u = g.corners.at(i);
                faces.insert(u.face);
            }
        }
        let (origin, normal) = planes[*faces.first()?]?;
        for &f in &faces {
            let (q, n) = planes[f]?;
            if normal.dot(n) < 1. - 5e-11
                || normal.dot(q - origin).abs() >= TOL
                || m.faces[f]
                    .iter()
                    .any(|r| !coplanar(&m.points, origin, normal, r))
            {
                return None;
            }
        }
        let [first, last] = self.ends();
        let span = point(last) - point(first);
        let axis = span.normalized();
        if !axis.dot(axis).is_finite() {
            return None;
        }
        let direction = positive(normal.cross(axis).normalized(), span.dot(span).sqrt());
        let line = Projection::new(m.points[first], m.points[last]);
        let mut rates = Vec::with_capacity(self.stations.len());
        let mut previous = f64::NEG_INFINITY;
        for s in &self.stations {
            let p = point(s.vertex);
            let at = (p - point(first)).dot(axis);
            if protected.contains(&s.vertex)
                || at - previous <= GAP
                || line.off2(p.to_array()) >= TOL * TOL
            {
                return None;
            }
            previous = at;
            let rate = if let Some(edges) = s.rails {
                let [a, b] = edges.map(|e| point(other(g, e, s.vertex)));
                let track = Projection::new(a.to_array(), b.to_array());
                if track.off2(p.to_array()) >= TOL * TOL
                    || (a - p).dot(b - p) >= 0.
                    || (a - p).dot(direction) * (b - p).dot(direction) >= 0.
                {
                    return None;
                }
                travel_rate(b - a, direction)?
            } else {
                direction.to_array()
            };
            rates.push(rate);
        }
        Some(Slide {
            chain: self,
            origin,
            normal,
            direction,
            rates,
            faces,
        })
    }
}

fn other(g: &SurfaceGraph<'_>, edge: usize, v: usize) -> usize {
    let [a, b] = g.mesh.edges[edge];
    if a == v {
        b
    } else {
        a
    }
}

/// Define the sign in local coordinates, independent of authored winding,
/// edge order and where on the same chain a user started the gesture.
fn positive(v: Vec3, length: f64) -> Vec3 {
    // A nominal 45-degree edge may jump across a coordinate tie on
    // rounding either endpoint. Allow one file tolerance at both ends.
    let tie = (2. * TOL / length).clamp(1e-6, 1e-4);
    let a = v.to_array();
    let peak = a.iter().map(|x| x.abs()).fold(0., f64::max);
    let sign = a.into_iter().find(|x| x.abs() >= peak - tie).unwrap_or(1.);
    if sign < 0. {
        v * -1.
    } else {
        v
    }
}

type Planes = Vec<Option<(Vec3, Vec3)>>;
fn planes(g: &SurfaceGraph<'_>) -> Planes {
    let m = g.mesh;
    m.faces
        .iter()
        .map(|rings| {
            let (o, n, _) = plane(&m.points, &rings[0]).ok()?;
            Some((o, n))
        })
        .collect()
}

/// Resolve every candidate at most once when building viewport controls.
/// Unsupported straight seams remain blocked rather than dragging the object.
pub(super) fn hints(g: &SurfaceGraph<'_>, protected: &HashSet<usize>) -> Dividers {
    let mut result = Dividers::default();
    let planes = planes(g);
    let eligible = |e| {
        let [a, b] = pair(g, e)?;
        let (_, x) = planes[a.face]?;
        let (_, y) = planes[b.face]?;
        (x.dot(y) > 1. - 5e-11).then_some(())
    };
    let mut seen = vec![false; g.mesh.edges.len()];
    let mut valid = vec![false; seen.len()];
    for e in 0..seen.len() {
        if eligible(e).is_none() {
            continue;
        }
        if !seen[e] {
            if let Some(plan) =
                Chain::trace(g, e, &mut seen).and_then(|c| c.prepare(g, protected, &planes))
            {
                let ends = plan.chain.ends();
                let travel = [plan.rates[0], plan.rates[plan.rates.len() - 1]];
                let edges = plan
                    .chain
                    .edges
                    .into_iter()
                    .map(|i| {
                        valid[i] = true;
                        // Every link was certified by pair() during the walk.
                        let uses = &g.uses[i];
                        (i, [uses[0], uses[1]].map(|k| g.corners.at(k).face))
                    })
                    .collect();
                result.available.push(Divider {
                    edges,
                    ends,
                    direction: plan.direction.to_array(),
                    travel,
                });
            }
        }
        if !valid[e] {
            result.blocked.push(e);
        }
    }
    result
}

pub(super) fn shifted(
    g: &SurfaceGraph<'_>,
    edge: usize,
    distance: f64,
    attrs: &MeshAttributes,
) -> Result<(Vec<VertexPosition>, Point)> {
    if !distance.is_finite() || distance.abs() <= GAP || distance.abs() > 1e9 {
        return crate::model::fail("size", "Slide the divider by more than 0.1 mm.");
    }
    let plan = resolve(g, edge, attrs)?;
    for &face in &plan.faces {
        super::edit::visible_face(attrs, face)?;
    }
    let mut moved = plan
        .chain
        .stations
        .iter()
        .zip(&plan.rates)
        .map(|(s, &rate)| {
            let p = Vec3::from_array(g.mesh.points[s.vertex]) + Vec3::from_array(rate) * distance;
            VertexPosition {
                vertex: s.vertex,
                point: p.to_array(),
            }
        })
        .collect::<Vec<_>>();
    plan.check(g, distance, &moved)?;
    for p in &mut moved {
        p.point = precise_point(p.point, "Move the local origin closer to the partition.")?;
    }
    plan.check(g, distance, &moved)?;
    Ok((moved, plan.direction.to_array()))
}

fn resolve(g: &SurfaceGraph<'_>, edge: usize, attrs: &MeshAttributes) -> Result<Slide> {
    let protected = protected_vertices(g.mesh, Some(attrs));
    let mut seen = vec![false; g.mesh.edges.len()];
    let plan = Chain::trace(g, edge, &mut seen)
        .and_then(|c| c.prepare(g, &protected, &planes(g)))
        .ok_or_else(unsupported)?;
    Ok(plan)
}

pub(super) fn verify(
    g: &SurfaceGraph<'_>,
    edge: usize,
    direction: Point,
    attrs: &MeshAttributes,
) -> Result<()> {
    let next = resolve(g, edge, attrs)?;
    // Even if a near-tie lies on the cutoff, never accept a slide whose
    // stored result would reverse the next edit on the same line.
    if next.direction.dot(Vec3::from_array(direction)) < 1. - 1e-6 {
        return Err(precision());
    }
    Ok(())
}
