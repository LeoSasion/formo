// SPDX-License-Identifier: GPL-3.0-or-later
//! Insert a constrained plan stroke into a proven terrain disk. Each new
//! vertex splits every incident triangle. Only the traced intervals harden.
use super::{inherit_face, relation, split_edge_row};
use crate::model::{
    explicit::{boundary, pair},
    fail,
    geometry::{precise_point, Point},
    terrain::{check_plan, length, side},
    Result,
};
use formo_api::{ElementKind, Failure, MeshAttributes, MeshTopology, Relation};
use std::collections::HashSet;

pub(in crate::model) struct Cut {
    pub segments: Vec<[Point; 2]>,
    pub stamp: Option<(f64, f64)>,
}

const EPS: f64 = 1e-8;
fn conflict() -> Failure {
    Failure::new(
        "terrain",
        "Keep each projected segment entirely on the ground and clear of near-coincident corners.",
    )
}
fn limit() -> Failure {
    Failure::new(
        "limit",
        "Use fewer projected segments or a coarser terrain.",
    )
}
fn along(a: Point, b: Point, p: Point) -> f64 {
    let d = length(a, b);
    ((b[0] - a[0]) * (p[0] - a[0]) + (b[1] - a[1]) * (p[1] - a[1])) / d
}
fn mix(a: Point, b: Point, t: f64) -> Point {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

struct Cutter<'a> {
    g: &'a mut MeshTopology,
    attrs: &'a mut MeshAttributes,
    faces: Vec<usize>,
    edges: Vec<Option<usize>>,
    left: usize,
}
impl Cutter<'_> {
    fn charge(&mut self) -> Result<()> {
        self.left = self
            .left
            .checked_sub(self.g.edges.len() + self.g.faces.len())
            .ok_or_else(limit)?;
        if self.g.edges.len() > crate::model::linework::MAX_ITEMS {
            return Err(limit());
        }
        Ok(())
    }
    fn spoke(&mut self, v: usize, w: usize) {
        self.g.soft.push(self.g.edges.len());
        self.g.edges.push([v, w]);
        self.edges.push(None);
    }
    fn append(&mut self, face: usize, t: [usize; 3]) {
        inherit_face(self.attrs, face, self.g.faces.len());
        self.g.faces.push(vec![t.to_vec()]);
        self.faces.push(self.faces[face]);
    }
    fn add(&mut self, p: Point) -> Result<usize> {
        precise_point(p, "The projected point loses precision.")?;
        if self.g.points.iter().any(|&q| length(p, q) < 0.0001) {
            return Err(conflict());
        }
        let v = self.g.points.len();
        self.g.points.push(p);
        Ok(v)
    }
    fn on_edge(&mut self, e: usize, t: f64) -> Result<usize> {
        self.charge()?;
        let ends = self.g.edges[e];
        let [a, b] = ends.map(|k| self.g.points[k]);
        let v = self.add(mix(a, b, t))?;
        split_edge_row(self.g, e, v, self.attrs);
        self.edges.push(self.edges[e]);
        let mut count = 0;
        for f in 0..self.g.faces.len() {
            let ring = &self.g.faces[f][0];
            let Some(i) = boundary(ring).position(|edge| pair(edge) == pair(ends)) else {
                continue;
            };
            let (u, w, r) = (ring[i], ring[(i + 1) % 3], ring[(i + 2) % 3]);
            self.g.faces[f][0] = vec![u, v, r];
            self.append(f, [v, w, r]);
            self.spoke(v, r);
            count += 1;
        }
        if !(1..=2).contains(&count) {
            return Err(conflict());
        }
        Ok(v)
    }
    fn endpoint(&mut self, p: Point) -> Result<usize> {
        self.charge()?;
        if let Some(v) = self.g.points.iter().position(|&q| length(q, p) <= EPS) {
            return Ok(v);
        }
        for e in 0..self.g.edges.len() {
            let [a, b] = self.g.edges[e].map(|i| self.g.points[i]);
            let d = length(a, b);
            let t = along(a, b, p) / d;
            if t > 0. && t < 1. && side(a, b, p).abs() <= d * EPS {
                return self.on_edge(e, t);
            }
        }
        for f in 0..self.g.faces.len() {
            let ring = &self.g.faces[f][0];
            let [i, j, k] = [ring[0], ring[1], ring[2]];
            let [a, b, c] = [i, j, k].map(|v| self.g.points[v]);
            let weights = [side(b, c, p), side(c, a, p), side(a, b, p)];
            if weights.iter().all(|&x| x > 0.) {
                let z = (weights[0] * a[2] + weights[1] * b[2] + weights[2] * c[2]) / side(a, b, c);
                let v = self.add([p[0], p[1], z])?;
                self.g.faces[f][0] = vec![i, j, v];
                self.append(f, [j, k, v]);
                self.append(f, [k, i, v]);
                for r in [i, j, k] {
                    self.spoke(v, r);
                }
                return Ok(v);
            }
        }
        Err(conflict())
    }
    fn stroke(&mut self, [a, b]: [Point; 2]) -> Result<()> {
        let d = length(a, b);
        if d < 0.0001 {
            return Err(conflict());
        }
        let start = self.endpoint(a)?;
        let end = self.endpoint(b)?;
        // Once both endpoints are vertices, every new spoke has one end
        // on the line. It cannot introduce another transverse crossing.
        for e in 0..self.g.edges.len() {
            let [u, v] = self.g.edges[e].map(|i| self.g.points[i]);
            let (s, t) = (side(a, b, u) / d, side(a, b, v) / d);
            if s.abs() <= EPS || t.abs() <= EPS || s.signum() == t.signum() {
                continue;
            }
            let ratio = s / (s - t);
            let x = along(a, b, mix(u, v, ratio));
            if x > EPS && x < d - EPS {
                self.on_edge(e, ratio)?;
            }
        }
        let mut path = vec![];
        for (i, &p) in self.g.points.iter().enumerate() {
            let x = along(a, b, p);
            if x >= -EPS && x <= d + EPS && side(a, b, p).abs() <= EPS * d {
                path.push((x, i));
            }
        }
        path.sort_by(|a, b| a.0.total_cmp(&b.0));
        if path.first().map(|p| p.1) != Some(start) || path.last().map(|p| p.1) != Some(end) {
            return Err(conflict());
        }
        let mut intervals = path
            .windows(2)
            .map(|w| pair([w[0].1, w[1].1]))
            .collect::<HashSet<_>>();
        let mut hard = HashSet::new();
        for (i, &e) in self.g.edges.iter().enumerate() {
            if intervals.remove(&pair(e)) {
                hard.insert(i);
            }
        }
        if !intervals.is_empty() {
            return Err(conflict());
        }
        self.g.soft.retain(|i| !hard.contains(i));
        Ok(())
    }
}

impl Cut {
    pub(in crate::model) fn apply(
        self,
        g: &mut MeshTopology,
        attrs: &mut MeshAttributes,
    ) -> Result<Vec<Relation>> {
        if self.segments.is_empty() || self.segments.len() > 512 {
            return Err(limit());
        }
        if attrs.edges.iter().any(|e| e.protected)
            || attrs
                .faces
                .iter()
                .any(|f| f.protected || f.hidden || f.texture.is_some() || f.back_texture.is_some())
        {
            return fail(
                "protected_mesh",
                "Keep protected, hidden and textured terrain faces intact.",
            );
        }
        let (nf, ne, ns) = (g.faces.len(), g.edges.len(), g.soft.len());
        let mut cutter = Cutter {
            faces: (0..nf).collect(),
            edges: (0..ne).map(Some).collect(),
            g,
            attrs,
            left: 12_000_000,
        };
        for &segment in &self.segments {
            cutter.stroke(segment)?;
        }
        cutter.charge()?;
        let mut relations = vec![];
        for (kind, n, origins) in [
            (ElementKind::Edge, ne, cutter.edges),
            (
                ElementKind::Face,
                nf,
                cutter.faces.into_iter().map(Some).collect(),
            ),
        ] {
            let mut targets = vec![Vec::new(); n];
            for (slot, id) in origins.into_iter().enumerate() {
                if let Some(id) = id {
                    targets[id].push(slot);
                }
            }
            for (id, children) in targets.into_iter().enumerate() {
                if children.len() > 32 {
                    return Err(limit());
                }
                if children.len() > 1 {
                    relations.push(relation(kind, id, children));
                }
            }
        }
        check_plan(g)?;
        let mut changed = g.edges.len() != ne || g.soft.len() != ns;
        if let Some((height, slope)) = self.stamp {
            let ring = self
                .segments
                .iter()
                .map(|[a, _]| [a[0], a[1]])
                .collect::<Vec<_>>();
            for p in &mut g.points {
                let mut distance = f64::INFINITY;
                for &[a, b] in &self.segments {
                    let t = (along(a, b, *p) / length(a, b)).clamp(0., 1.);
                    distance = distance.min(length(*p, mix(a, b, t)));
                }
                let z = if distance <= EPS
                    || crate::planar::inside::<Failure>(&ring, [p[0], p[1]], |_, _| Ok(false))?
                {
                    height
                } else if distance < slope {
                    height + (p[2] - height) * (distance / slope)
                } else {
                    p[2]
                };
                changed |= p[2] != z;
                p[2] = z;
            }
        }
        if !changed {
            return fail(
                "unchanged",
                "The projected edges or heights are already present.",
            );
        }
        for p in &mut g.points {
            *p = precise_point(*p, "The terrain stroke loses precision.")?;
        }
        check_plan(g)?;
        Ok(relations)
    }
}
