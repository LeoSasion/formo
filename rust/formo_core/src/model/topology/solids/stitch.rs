// SPDX-License-Identifier: GPL-3.0-or-later
//! Reconcile independent face overlays before rounding. Include a corner
//! introduced by any neighbor in every incident interval.
use super::*;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Builder {
    mesh: MeshTopology,
    attrs: MeshAttributes,
    corners: usize,
}

fn along(p: Vec3, a: Vec3, b: Vec3) -> Option<f64> {
    let d = b - a;
    let h = (p - a).dot(d) / d.dot(d);
    let error = p - (a + d * h);
    (error.dot(error) <= 1e-18).then_some(h)
}

impl Builder {
    pub fn len(&self) -> usize {
        self.mesh.faces.len()
    }
    fn vertex(&mut self, p: Point) -> Result<usize> {
        let mut found = None;
        for (i, &q) in self.mesh.points.iter().enumerate() {
            let d = point(p) - point(q);
            let d2 = d.dot(d);
            if d2 <= 1e-18 {
                if found.replace(i).is_some() {
                    return Err(precision());
                }
            } else if d2 < 1e-8 {
                return Err(precision());
            }
        }
        if let Some(i) = found {
            return Ok(i);
        }
        let i = self.mesh.points.len();
        if i >= 8192 {
            return Err(limit());
        }
        self.mesh.points.push(p);
        Ok(i)
    }

    pub fn add(&mut self, rings: Vec<Vec<Point>>, attr: Option<&FaceAttributes>) -> Result<()> {
        self.corners += rings.iter().map(Vec::len).sum::<usize>();
        if self.corners > 16384 {
            return Err(limit());
        }
        let mut face = Vec::new();
        for points in rings {
            face.push(
                points
                    .into_iter()
                    .map(|p| self.vertex(p))
                    .collect::<Result<Vec<_>>>()?,
            );
        }
        if let Some(row) = attr {
            self.attrs.faces.push(FaceAttributes {
                face: self.mesh.faces.len(),
                ..row.clone()
            });
        }
        self.mesh.faces.push(face);
        Ok(())
    }

    pub fn finish(mut self, sources: &[&Solid], work: &mut usize) -> Result<Option<Solid>> {
        if self.mesh.faces.is_empty() {
            return Ok(None);
        }
        // A planar overlay may simplify an exactly straight run. A mark
        // on one original interval must not disappear or extend past it.
        for s in sources {
            let g = &s.graph;
            let marked = g
                .soft
                .iter()
                .chain(&g.hidden)
                .copied()
                .chain(s.attrs.edges.iter().map(|r| r.edge));
            for e in marked {
                *work = work.checked_sub(self.corners).ok_or_else(limit)?;
                let ends = g.edges[e].map(|v| point(g.points[v]));
                let mut restore = [false; 2];
                for [i, j] in self
                    .mesh
                    .faces
                    .iter()
                    .flatten()
                    .flat_map(|ring| boundary(ring))
                {
                    let [a, b] = [i, j].map(|v| point(self.mesh.points[v]));
                    if let [Some(u), Some(v)] = ends.map(|p| along(p, a, b)) {
                        if u > 0. && u < 1. {
                            restore[0] = true
                        }
                        if v > 0. && v < 1. {
                            restore[1] = true
                        }
                    }
                }
                for k in 0..2 {
                    if restore[k] {
                        self.vertex(ends[k].to_array())?;
                    }
                }
            }
        }
        let pts = &self.mesh.points;
        let mut edges = BTreeMap::new();
        for ring in self.mesh.faces.iter_mut().flatten() {
            let mut split = Vec::new();
            for [a, b] in boundary(ring) {
                split.push(a);
                *work = work.checked_sub(pts.len()).ok_or_else(limit)?;
                let mut middle = Vec::new();
                for (i, &p) in pts.iter().enumerate() {
                    if i == a || i == b {
                        continue;
                    }
                    if let Some(h) = along(point(p), point(pts[a]), point(pts[b])) {
                        if h > 0. && h < 1. {
                            middle.push((h, i));
                        }
                    }
                }
                middle.sort_by(|a, b| a.0.total_cmp(&b.0));
                split.extend(middle.into_iter().map(|(_, i)| i));
                if split.len() > 8192 {
                    return Err(limit());
                }
            }
            *ring = split;
            for edge in boundary(ring) {
                if let std::collections::btree_map::Entry::Vacant(slot) = edges.entry(pair(edge)) {
                    if self.mesh.edges.len() >= 8192 {
                        return Err(limit());
                    }
                    slot.insert(self.mesh.edges.len());
                    self.mesh.edges.push(edge);
                }
            }
        }
        for (i, &[a, b]) in self.mesh.edges.iter().enumerate() {
            let mut mark = None;
            for s in sources {
                let g = &s.graph;
                if s.attrs.edges.is_empty() && g.soft.is_empty() && g.hidden.is_empty() {
                    continue;
                }
                *work = work.checked_sub(g.edges.len()).ok_or_else(limit)?;
                for (e, &[u, v]) in g.edges.iter().enumerate() {
                    let has = |p: usize| {
                        along(point(pts[p]), point(g.points[u]), point(g.points[v]))
                            .is_some_and(|t| (-1e-10..=1. + 1e-10).contains(&t))
                    };
                    if !has(a) || !has(b) {
                        continue;
                    }
                    let attr = s
                        .attrs
                        .edges
                        .binary_search_by_key(&e, |r| r.edge)
                        .ok()
                        .map(|j| {
                            let mut r = s.attrs.edges[j].clone();
                            r.edge = i;
                            r
                        });
                    let row = (
                        g.soft.binary_search(&e).is_ok(),
                        g.hidden.binary_search(&e).is_ok(),
                        attr,
                    );
                    if mark.as_ref().is_some_and(|m| *m != row) {
                        return Err(precision());
                    }
                    mark = Some(row);
                }
            }
            if let Some((soft, hidden, attr)) = mark {
                if soft {
                    self.mesh.soft.push(i);
                }
                if hidden {
                    self.mesh.hidden.push(i);
                }
                if let Some(row) = attr {
                    self.attrs.edges.push(row);
                }
            }
        }
        shell::check(&self.mesh, &self.mesh.points)?.outward()?;
        Ok(Some(Solid {
            graph: self.mesh,
            attrs: self.attrs,
        }))
    }
}

pub(super) fn outer(s: Solid, work: &mut usize) -> Result<Solid> {
    let shells = shell::check(&s.graph, &s.graph.points)?;
    if shells.external.iter().all(|&x| x) {
        return Ok(s);
    }
    let mut out = Builder::default();
    for (f, rings) in s.graph.faces.iter().enumerate() {
        if shells.external[f] {
            let attr = s
                .attrs
                .faces
                .binary_search_by_key(&f, |r| r.face)
                .ok()
                .map(|i| &s.attrs.faces[i]);
            out.add(
                rings
                    .iter()
                    .map(|r| r.iter().map(|&v| s.graph.points[v]).collect())
                    .collect(),
                attr,
            )?;
        }
    }
    out.finish(&[&s], work)?.ok_or_else(empty)
}
