// SPDX-License-Identifier: GPL-3.0-or-later
//! Two complete, perpendicular disks gain a single shared diameter.
//! The seam is a real edge, with opposite uses in each disk.
mod phase;
use super::{
    conflict, edit, inherit, limit, local, pair, ElementKind, Mesh, MeshTopology, Object,
    Orientation, Plan, Result,
};
use crate::model::{
    geometry::{Point, Radial},
    linework::key,
};
use formo_api::{Frame, MeshAttributes, Relation};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(in crate::model) struct Crossing {
    rims: [Radial; 2],
    frame: Frame,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    guide: Option<u8>,
    /// Index of a reviewed circular wire. Its missing disk contributes
    /// neither faces nor an artificial edge across the other disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wire: Option<u8>,
}

impl Crossing {
    pub(in crate::model) fn has_diameter(&self) -> bool {
        self.wire.is_none()
    }

    fn axes(&self) -> [Frame; 2] {
        [Orientation::default().rows(), self.sweep_frame()]
    }

    fn span(&self, i: usize) -> std::ops::Range<usize> {
        let start = if i == 0 {
            0
        } else {
            self.rims[0].sides as usize
        };
        start..start + self.rims[i].sides as usize
    }

    fn initial(&self) -> Result<MeshTopology> {
        if self
            .rims
            .iter()
            .any(|r| !r.smooth || r.height != 0. || r.sides % 2 != 0)
            || self.rims[0].radius != self.rims[1].radius
            || self.off_station() && self.guide != Some(0)
            || self.frame.0[2][2] != 0.
            || Orientation::from_rows(self.frame).mirrored
        {
            return Err(conflict());
        }
        let mut graph = MeshTopology::default();
        let mut ids = HashMap::new();
        let mut common = Vec::new();
        let mut axes = self.axes();
        if self.oblique() {
            let target = self.meridian()?;
            axes[1] = if self.off_station() {
                target
            } else {
                self.frame
            };
        }
        for (rim, frame) in self.rims.into_iter().zip(axes) {
            let src = local(&Mesh::regular_profile(rim)?)?;
            let mut map = Vec::new();
            for q in src.points {
                let p = crate::model::geometry::precise_point(
                    frame.apply(q),
                    "Keep the meridian close to the local origin.",
                )?;
                let id = *ids
                    .entry(key(p))
                    .and_modify(|&mut i| common.push(i))
                    .or_insert_with(|| {
                        graph.points.push(p);
                        graph.points.len() - 1
                    });
                map.push(id);
            }
            graph
                .edges
                .extend(src.edges.into_iter().map(|e| e.map(|v| map[v])));
            graph
                .faces
                .push(vec![src.faces[0][0].iter().map(|&v| map[v]).collect()]);
        }
        let [a, b]: [usize; 2] = common.try_into().map_err(|_| conflict())?;
        if graph.points[a].map(|x| -x) != graph.points[b] {
            return Err(conflict());
        }
        if let Some(i) = self.wire {
            if i > 1 {
                return Err(conflict());
            }
            graph.faces.remove(usize::from(i));
            return Ok(graph);
        }
        graph.edges.push([a, b]);
        let disks = std::mem::take(&mut graph.faces);
        for disk in disks {
            let mut ring = disk.into_iter().next().ok_or_else(conflict)?;
            let i = ring.iter().position(|&v| v == a).ok_or_else(conflict)?;
            ring.rotate_left(i);
            let j = ring.len() / 2;
            if ring[j] != b {
                return Err(conflict());
            }
            graph.faces.push(vec![ring[..=j].to_vec()]);
            ring.push(a);
            graph.faces.push(vec![ring[j..].to_vec()]);
        }
        Ok(graph)
    }

    fn ring(&self, graph: &MeshTopology, i: usize) -> Vec<usize> {
        let mut ring = Vec::new();
        let split = i == 0 && self.guide.is_none() && self.off_station();
        for e in self.span(i) {
            let [a, b] = graph.edges[e];
            ring.push(a);
            if split
                && graph.edges[self.span(1).end..]
                    .iter()
                    .take(2)
                    .any(|row| row[0] == b)
            {
                ring.push(b);
            }
        }
        ring
    }

    // The selected path must be a complete, unmodified rim in this very
    // occurrence. Cyclic starts and reversed selection order are equivalent.
    pub(in crate::model) fn turn(
        &mut self,
        graph: &mut MeshTopology,
        attrs: &mut MeshAttributes,
        face: usize,
        path: &[Point],
        scale: f64,
    ) -> Result<Vec<Relation>> {
        if self.guide.is_some()
            || face >= graph.faces.len()
            || face / 2 > 1
            || attrs.edges.iter().any(|r| r.protected)
            || attrs
                .faces
                .iter()
                .any(|r| r.hidden || r.protected || r.texture.is_some() || r.back_texture.is_some())
        {
            return Err(conflict());
        }
        let guide = self.wire.map_or(1 - face / 2, usize::from);
        let section = 1 - guide;
        let consumed = if self.off_station() {
            0..2
        } else if self.has_diameter() {
            section * 2..section * 2 + 2
        } else {
            0..1
        };
        let rim = self.ring(graph, guide);
        let n = rim.len();
        if path.len() != n {
            return Err(conflict());
        }
        let matches = |i: usize, j: usize| {
            let p = path[i].map(|v| v * scale);
            let q = graph.points[rim[j % n]];
            super::distance(p, q) < (64. * f64::EPSILON * self.rims[guide].radius).min(1e-7)
        };
        let start = (0..n).find(|&j| matches(0, j)).ok_or_else(conflict)?;
        if !(0..n).all(|i| matches(i, start + i)) && !(0..n).all(|i| matches(i, start + n - i)) {
            return Err(conflict());
        }

        // Pairing is limited to the original automatic split. Different
        // finishes on its halves must not bleed across a user edit.
        let paint = |i: usize| {
            attrs
                .faces
                .iter()
                .find(|r| r.face == i)
                .cloned()
                .map(|mut r| {
                    r.face = 0;
                    r
                })
        };
        let profile = paint(consumed.start);
        if consumed.len() == 2 && profile != paint(consumed.start + 1) {
            return Err(formo_api::Failure::new(
                "section_finish",
                "Use the same finish and layer on both halves of the circular profile.",
            ));
        }
        let mut changes = vec![];
        let original_faces = graph.faces.len();
        let rim = if self.off_station() {
            changes = self.prepare_turn(graph, attrs)?;
            self.span(guide).map(|i| graph.edges[i][0]).collect()
        } else {
            rim
        };
        let frame = self.axes()[section];
        let stations = rim
            .iter()
            .map(|&v| frame.transposed().apply(graph.points[v]))
            .collect::<Vec<_>>();
        let mut shell = local(&Mesh::regular_profile(self.rims[section])?)?;
        let mut finish = MeshAttributes {
            faces: profile.into_iter().collect(),
            ..Default::default()
        };
        edit::follow::apply(
            &mut shell,
            &mut finish,
            0,
            &stations,
            edit::follow::Sweep::TurnCircle(self.rims[section]),
            1.,
            None,
        )?;

        // Reuse both stored rings. The straight edge along their
        // common diameter stays on the two stationary halves.
        let old_points = graph.points.len();
        let old_edges = graph.edges.len();
        let mut ids: HashMap<_, _> = graph
            .points
            .iter()
            .enumerate()
            .map(|(i, &p)| (key(p), i))
            .collect();
        let mut used = vec![false; old_points];
        let mut map = Vec::new();
        for p in shell.points {
            let q = frame.apply(p);
            let v = *ids.entry(key(q)).or_insert_with(|| {
                graph.points.push(q);
                graph.points.len() - 1
            });
            if v < old_points && std::mem::replace(&mut used[v], true) {
                return Err(conflict());
            }
            map.push(v);
        }
        if used.contains(&false) {
            return Err(conflict());
        }
        let mut slots: HashMap<_, _> = graph
            .edges
            .iter()
            .enumerate()
            .map(|(i, &e)| (pair(e), i))
            .collect();
        for (i, e) in shell.edges.into_iter().enumerate() {
            let edge = e.map(|j| map[j]);
            let dst = *slots.entry(pair(edge)).or_insert_with(|| {
                graph.edges.push(edge);
                graph.edges.len() - 1
            });
            if self.has_diameter() && dst == old_edges - 1 {
                return Err(conflict());
            }
            if (!self.has_diameter() || !self.span(guide).contains(&dst))
                && shell.soft.binary_search(&i).is_ok()
            {
                graph.soft.push(dst);
            }
        }
        graph.soft.sort_unstable();
        if self.off_station() {
            graph.faces.clear();
        } else {
            graph.faces.drain(consumed.clone());
        }
        let retained = graph.faces.len();
        for mut face in shell.faces {
            for v in face.iter_mut().flatten() {
                *v = map[*v];
            }
            graph.faces.push(face);
        }
        attrs.faces.retain_mut(|r| {
            if consumed.contains(&r.face) {
                return false;
            }
            if r.face >= consumed.end {
                r.face -= consumed.len();
            }
            true
        });
        attrs.faces.extend(finish.faces.into_iter().map(|mut r| {
            r.face += retained;
            r
        }));
        self.guide = Some(guide as u8);
        for i in 0..original_faces {
            if consumed.contains(&i) {
                changes.push(edit::relation(ElementKind::Face, i, vec![]));
            } else if i >= consumed.end {
                changes.push(edit::relation(
                    ElementKind::Face,
                    i,
                    vec![i - consumed.len()],
                ));
            }
        }
        Ok(changes)
    }

    fn verify_turn(
        &self,
        graph: &MeshTopology,
        initial: &MeshTopology,
        guide: usize,
    ) -> Result<()> {
        if guide > 1 || self.wire.is_some_and(|i| usize::from(i) != guide) {
            return Err(conflict());
        }
        let section = 1 - guide;
        // For incidence validation only, close the equator with one
        // virtual disk. A wire contributes no third use to the saved shell.
        let mut check = graph.clone();
        if self.has_diameter() {
            if !graph
                .faces
                .starts_with(&initial.faces[2 * guide..2 * guide + 2])
            {
                return Err(conflict());
            }
            let seam = initial.edges.len() - 1;
            if graph
                .soft
                .iter()
                .any(|&e| e == seam || self.span(guide).contains(&e))
            {
                return Err(conflict());
            }
            check.faces.drain(..2);
            check.edges.remove(seam);
        }
        check.faces.push(vec![self.ring(graph, guide)]);
        check.soft.clear();
        check.curved.clear();
        let to = self.axes()[section].transposed();
        for p in &mut check.points {
            *p = to.apply(*p);
        }
        let shared = super::equator::verify_at(
            &check,
            self.rims[section],
            self.rims[guide],
            self.span(section),
        )?;
        if shared.into_iter().ne(self.span(guide)) {
            return Err(conflict());
        }
        Ok(())
    }

    pub(in crate::model) fn roles(&self, graph: &MeshTopology) -> Result<Vec<u8>> {
        if self.off_station() && self.guide.is_none() {
            return self.check_split(graph);
        }
        let expected = self.initial()?;
        if !graph.points.starts_with(&expected.points)
            || !graph.edges.starts_with(&expected.edges)
            || !graph.hidden.is_empty()
        {
            return Err(conflict());
        }
        if let Some(guide) = self.guide {
            self.verify_turn(graph, &expected, usize::from(guide))?;
        } else {
            if graph.points.len() != expected.points.len()
                || graph.edges.len() != expected.edges.len()
                || graph.faces != expected.faces
                || !graph.soft.is_empty()
            {
                return Err(conflict());
            }
        }
        let mut roles = vec![0; graph.edges.len()];
        for i in 0..2 {
            roles[self.span(i)].fill(i as u8 + 1);
        }
        Ok(roles)
    }
}

pub(super) fn plan(
    (dst, base): (&Object, &Mesh),
    (src, incoming): (&Object, &Mesh),
    budget: &mut usize,
) -> Result<Option<Box<Plan>>> {
    let wire = match (base.wire_circle(), incoming.wire_circle()) {
        (Some(_), Some(_)) => return Ok(None),
        (Some(_), None) => Some(0),
        (None, Some(_)) => Some(1),
        _ => None,
    };
    let (Some(a), Some(b)) = (
        base.radial().or_else(|| base.wire_circle()),
        incoming.radial().or_else(|| incoming.wire_circle()),
    ) else {
        return Ok(None);
    };
    if !a.smooth
        || !b.smooth
        || a.height != 0.
        || b.height != 0.
        || dst.translation.unwrap_or_default() != src.translation.unwrap_or_default()
    {
        return Ok(None);
    }
    let to = Orientation::from(dst).rows().transposed();
    let frame = Frame(
        Orientation::from(src)
            .rows()
            .transposed()
            .0
            .map(|v| to.apply(v)),
    )
    .transposed();
    if frame.0[2][2] != 0. {
        return Ok(None);
    }
    *budget = budget
        .checked_sub(a.sides as usize + b.sides as usize)
        .ok_or_else(limit)?;
    let crossing = Crossing {
        rims: [a, b],
        frame,
        guide: None,
        wire,
    };
    let mut attrs = MeshAttributes::default();
    let per_face_paint = dst.material != src.material;
    for (i, (object, mesh)) in [(dst, base), (src, incoming)].into_iter().enumerate() {
        let mut rows = mesh.attributes().cloned().unwrap_or_default();
        if !super::editable(mesh) || crate::model::attributes::positioned(&rows) {
            return Err(conflict());
        }
        // A bare guide has no face to carry its inherited material.
        if per_face_paint && mesh.wire_circle().is_some() && object.material.is_some() {
            return Err(conflict());
        }
        if per_face_paint && mesh.wire_circle().is_none() {
            inherit(&mut rows, object, 1);
        }
        for mut row in rows.edges {
            row.edge += crossing.span(i).start;
            attrs.edges.push(row);
        }
        for mut row in rows.faces {
            if wire.is_some() && !crossing.off_station() {
                row.face = 0;
                attrs.faces.push(row);
                continue;
            }
            row.face = if wire.is_some() { 0 } else { i * 2 };
            attrs.faces.push(row.clone());
            row.face += 1;
            attrs.faces.push(row);
        }
    }
    let (graph, relations) = if crossing.off_station() {
        crossing.split_profile(&mut attrs)?
    } else {
        (
            crossing.initial()?,
            if wire.is_none() {
                vec![edit::relation(ElementKind::Face, 0, vec![0, 1])]
            } else {
                vec![]
            },
        )
    };
    Ok(Some(Box::new(Plan {
        incoming: None,
        disk: None,
        graph,
        attrs,
        per_face_paint,
        relations,
        wire_roles: None,
        controls: Default::default(),
        equator: None,
        crossing: Some(crossing),
    })))
}
