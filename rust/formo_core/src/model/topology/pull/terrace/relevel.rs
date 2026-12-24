// SPDX-License-Identifier: GPL-3.0-or-later
//! Retile only the affected intervals when a cap leaves, reaches or passes a
//! neighboring height. All foot, ledge and shoulder identities come from
//! the same verified fan as the swept-volume check.
use super::{
    level::{lost, Column},
    Attach, Contact, Height, MeshAttributes, Region, Result, SurfaceGraph,
};
use crate::model::{
    explicit::{boundary, pair},
    fail, profile,
    topology::edit::{compact, consume_edges, ensure_reversible, relation},
};
use formo_api::{ElementKind, MeshTopology, Relation};
use std::collections::{HashMap, HashSet};

pub(in crate::model::topology::pull) struct Relevel {
    feet: Vec<usize>,
    current: f64,
    sides: Vec<Side>,
}

#[derive(Clone, Copy)]
struct Side {
    wall: usize,
    shared: Option<Seam>,
}

#[derive(Clone, Copy)]
struct Seam {
    contact: Contact,
    ledge: [usize; 2],
    before: Height,
    after: Height,
}

impl Relevel {
    pub(in crate::model::topology::pull) fn prepare(
        graph: &SurfaceGraph<'_>,
        face: usize,
        region: &Region,
        joins: &[Attach],
    ) -> Result<Option<Self>> {
        let (Some(ext), Some(patch)) = (&region.extension, &region.patch) else {
            return Ok(None);
        };
        if !patch
            .joins
            .iter()
            .zip(joins)
            .any(|(s, j)| s.previous() != j.height)
        {
            return Ok(None);
        }
        let [rim] = ext.rims.as_slice() else {
            return Err(lost());
        };
        let mut contacts = vec![None; rim.len()];
        for (s, j) in patch.joins.iter().zip(joins) {
            for (i, &contact) in s.contacts.iter().enumerate() {
                let ledge = [s.ledge[i], s.ledge[i + 1]];
                contacts[(s.at + i) % rim.len()] = Some(Seam {
                    contact,
                    ledge,
                    before: s.previous(),
                    after: j.height,
                });
            }
        }
        let mut sides = Vec::with_capacity(rim.len());
        for &u in graph.corners.face(face) {
            let shared = contacts[u.corner];
            let wall = match shared {
                Some(s) => s.contact.wall,
                None => graph.twin(u).ok_or_else(lost)?.face,
            };
            sides.push(Side { wall, shared });
        }
        Ok(Some(Self {
            feet: rim.clone(),
            current: ext.level,
            sides,
        }))
    }
}

mod intervals;
use intervals::{Intervals, Path};

fn conflict<T>() -> Result<T> {
    fail(
        "attribute_conflict",
        "A disappearing step or edge has its own attributes.",
    )
}

// Reorient an existing wall without reapplying the extrusion rule for
// painting a fresh cap. A single finish may be on either physical side.
fn reverse_wall(row: &mut formo_api::FaceAttributes, has_owner_paint: bool) -> Result<()> {
    ensure_reversible(row, has_owner_paint)?;
    if !row.double_sided {
        std::mem::swap(&mut row.material, &mut row.back_material);
    }
    Ok(())
}

struct Rows<'a> {
    mesh: &'a mut MeshTopology,
    attrs: &'a mut MeshAttributes,
    has_owner_paint: bool,
    ids: HashMap<[usize; 2], usize>,
    remove_edges: Vec<usize>,
    splits: Vec<Relation>,
    remove_faces: Vec<usize>,
    split_faces: Vec<(usize, usize)>,
}

impl Relevel {
    pub(in crate::model::topology::pull) fn apply(
        self,
        mesh: &mut MeshTopology,
        attrs: &mut MeshAttributes,
        face: usize,
        cap: &[[f64; 3]],
        joins: &[Attach],
        has_owner_paint: bool,
    ) -> Result<Vec<Relation>> {
        let old = mesh.faces[face][0].clone();
        let n = old.len();
        let columns = Attach::columns(joins, n)?;
        let ids = mesh
            .edges
            .iter()
            .enumerate()
            .map(|(i, &e)| (pair(e), i))
            .collect();
        let original = mesh.faces.len();
        let mut rows = Rows {
            mesh,
            attrs,
            has_owner_paint,
            ids,
            remove_edges: Vec::new(),
            splits: Vec::new(),
            remove_faces: Vec::new(),
            split_faces: Vec::new(),
        };
        let mut intervals = Intervals::default();
        let mut paths = Vec::with_capacity(n);
        for i in 0..n {
            paths.push(rows.relocate(
                &mut intervals,
                &columns[i],
                self.feet[i],
                old[i],
                self.current,
                cap[i],
            )?);
        }
        let mut moving = HashSet::from([face]);
        for (i, s) in self.sides.iter().enumerate() {
            let at = [i, (i + 1) % n];
            let from = at.map(|j| old[j]);
            let to = at.map(|j| paths[j].tip);
            let base = at.map(|j| self.feet[j]);
            if !moving.insert(s.wall) {
                return Err(lost());
            }
            if let Some(upper) = s.shared.and_then(|seam| seam.contact.step) {
                if !moving.insert(upper) {
                    return Err(lost());
                }
            }
            rows.rim(from, to, s.shared)?;
            rows.walls(face, *s, base, to, at.map(|j| &paths[j]))?;
        }
        for (i, rings) in rows.mesh.faces[..original].iter_mut().enumerate() {
            if !moving.contains(&i) {
                for ring in rings {
                    intervals.stitch(ring)?;
                }
            }
        }
        rows.mesh.faces[face][0] = paths.iter().map(|p| p.tip).collect();
        rows.finish(original, intervals.retired)
    }
}

impl Rows<'_> {
    fn edge(&self, ends: [usize; 2]) -> Result<usize> {
        self.ids.get(&pair(ends)).copied().ok_or_else(lost)
    }

    fn rim(&mut self, from: [usize; 2], to: [usize; 2], shared: Option<Seam>) -> Result<()> {
        if shared.is_some_and(|s| s.before == Height::Flush) {
            // The old edge remains part of the stationary panel.
            return Ok(());
        }
        let edge = self.edge(from)?;
        if shared.is_some_and(|s| s.after == Height::Flush) {
            let other = self.edge(to)?;
            let paint = |id| {
                self.attrs
                    .edges
                    .binary_search_by_key(&id, |e| e.edge)
                    .ok()
                    .map(|i| {
                        let mut row = self.attrs.edges[i].clone();
                        row.edge = other;
                        row
                    })
            };
            if paint(edge) != paint(other) {
                return conflict();
            }
            self.remove_edges.push(edge);
            self.splits
                .push(relation(ElementKind::Edge, edge, vec![other]));
        } else {
            self.mesh.edges[edge] = if self.mesh.edges[edge] == from {
                to
            } else {
                [to[1], to[0]]
            };
        }
        Ok(())
    }

    fn walls(
        &mut self,
        face: usize,
        side: Side,
        base: [usize; 2],
        to: [usize; 2],
        paths: [&Path; 2],
    ) -> Result<()> {
        let low = side
            .shared
            .filter(|s| s.after == Height::Above)
            .map_or(to, |s| s.ledge);
        let ring = |bottom: [usize; 2], top: [usize; 2], reverse: bool| -> Result<Vec<usize>> {
            let mut vertices = bottom.to_vec();
            vertices.extend(paths[1].inside(bottom[1], top[1])?);
            vertices.extend([top[1], top[0]]);
            vertices.extend(paths[0].inside(bottom[0], top[0])?.iter().rev());
            if reverse {
                vertices.reverse();
            }
            Ok(vertices)
        };
        let wall = side.wall;
        let direction = boundary(&self.mesh.faces[wall][0])
            .find(|&e| pair(e) == pair(base))
            .ok_or_else(lost)?;
        let back = direction != base;
        self.mesh.faces[wall][0] = ring(base, low, back)?;
        let Some(seam) = side.shared else {
            return Ok(());
        };
        let paint = |id| self.attrs.faces.binary_search_by_key(&id, |f| f.face).ok();
        if seam.after == Height::Flush {
            if let Some(upper) = seam.contact.step {
                // A vanished shoulder cannot silently lose a different
                // double-sided finish or layer. Compare in the same winding.
                if let Some(i) = paint(upper) {
                    let mut row = self.attrs.faces[i].clone();
                    if back != (seam.before == Height::Below) {
                        reverse_wall(&mut row, self.has_owner_paint)?;
                    }
                    row.face = wall;
                    if paint(wall).map(|k| &self.attrs.faces[k]) != Some(&row) {
                        return conflict();
                    }
                }
                self.remove_faces.push(upper);
            }
            return Ok(());
        }
        let reverse = seam.after == Height::Below;
        let high = if reverse { seam.ledge } else { to };
        let next = ring(low, high, reverse)?;
        if let Some(upper) = seam.contact.step {
            if seam.before != seam.after {
                if let Some(i) = paint(upper) {
                    reverse_wall(&mut self.attrs.faces[i], self.has_owner_paint)?;
                }
            }
            self.mesh.faces[upper][0] = next;
        } else {
            let fresh = self.mesh.faces.len();
            self.mesh.faces.push(vec![next]);
            if reverse {
                self.split_faces.push((wall, fresh));
                if let Some(index) = paint(wall) {
                    let mut row = self.attrs.faces[index].clone();
                    if seam.contact.flip {
                        profile::flip_base_paint(&mut row);
                    }
                    row.face = fresh;
                    self.attrs.faces.push(row);
                }
            } else if let Some(row) =
                paint(face).and_then(|i| profile::wall_paint(&self.attrs.faces[i], fresh))
            {
                self.attrs.faces.push(row);
            }
        }
        Ok(())
    }

    fn finish(self, old_faces: usize, retired: Vec<usize>) -> Result<Vec<Relation>> {
        let mut changes = consume_edges(
            self.mesh,
            self.attrs,
            self.ids.len(),
            &self.remove_edges,
            &self.splits,
        );
        let faces = compact(&mut self.mesh.faces, &self.remove_faces);
        self.attrs.faces.retain_mut(|f| match faces[f.face] {
            Some(i) => {
                f.face = i;
                true
            }
            None => false,
        });
        for (i, slot) in faces.iter().enumerate().take(old_faces) {
            if let Some(&(_, extra)) = self.split_faces.iter().find(|r| r.0 == i) {
                changes.push(relation(
                    ElementKind::Face,
                    i,
                    vec![slot.ok_or_else(lost)?, faces[extra].ok_or_else(lost)?],
                ));
            } else if *slot != Some(i) {
                changes.push(relation(
                    ElementKind::Face,
                    i,
                    slot.iter().copied().collect(),
                ));
            }
        }
        if !retired.is_empty() {
            let ids = compact(&mut self.mesh.points, &retired);
            for v in self
                .mesh
                .edges
                .iter_mut()
                .flatten()
                .chain(self.mesh.faces.iter_mut().flatten().flatten())
            {
                *v = ids[*v].ok_or_else(lost)?;
            }
            // Lineage combines ordered compaction and storage order.
            changes.extend(
                retired
                    .into_iter()
                    .map(|i| relation(ElementKind::Vertex, i, Vec::new())),
            );
        }
        Ok(changes)
    }
}
