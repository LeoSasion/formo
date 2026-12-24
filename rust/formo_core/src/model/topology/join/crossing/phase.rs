// SPDX-License-Identifier: GPL-3.0-or-later
//! A vertical profile can meet a bare path between two stations.
//! Before turning, each piercing is an actual vertex of the split diameter.
use super::{
    conflict, edit, local, Crossing, ElementKind, Frame, Mesh, MeshAttributes, MeshTopology,
    Orientation, Relation, Result,
};
use crate::model::{geometry::precise_point, topology::SnapLine};
use crate::segment::Projection;
use sculta_core::math::Vec3;

impl Crossing {
    pub(super) fn oblique(&self) -> bool {
        self.frame.signed().is_none()
    }
    pub(in crate::model) fn off_station(&self) -> bool {
        // Only arithmetic roundoff in constructing a station is tolerated
        // here. The on-station path must still match the original endpoints
        // exactly at storage precision without moving the section.
        self.oblique()
            && self.meridian().is_ok_and(|aligned| {
                self.frame
                    .0
                    .iter()
                    .flatten()
                    .zip(aligned.0.iter().flatten())
                    .any(|(a, b)| (a - b).abs() > 128. * f64::EPSILON)
            })
    }

    pub(in crate::model) fn mesh_version(&self) -> u8 {
        if self.oblique() {
            10
        } else if self.has_diameter() {
            5
        } else {
            7
        }
    }

    /// The path is the original owner. Its plane and its first vertex set
    /// the coordinate system for the entire sweep, including the tie case.
    pub(super) fn meridian(&self) -> Result<Frame> {
        let [u, v, _] = self.frame.transposed().0;
        let n = self.rims[0].sides;
        if self.wire != Some(0)
            || n < 4
            || n % 2 != 0
            || self.rims[1].sides % 4 != 0
            || v[2].abs() != 1.
            || v[0] != 0.
            || v[1] != 0.
            || u[2] != 0.
            || self.frame.0[2][2] != 0.
            || !Orientation::proper_frame(self.frame)
        {
            return Err(conflict());
        }
        let step = 360. / f64::from(n);
        let a = u[1].atan2(u[0]).to_degrees() / step;
        // Choose the lower station on an exact half step, independently
        // of where traversal began and in which direction it ran.
        let k = if a - a.floor() <= 0.5 + 64. * f64::EPSILON * (1. + a.abs()) {
            a.floor()
        } else {
            a.ceil()
        };
        Ok(Orientation::turn(formo_api::Axis::Z, k * step)
            .after(Orientation::from_rows(self.sweep_frame()))
            .rows())
    }

    pub(super) fn sweep_frame(&self) -> Frame {
        if !self.oblique() {
            return self.frame;
        }
        let s = self.frame.0[2][1];
        Frame([[1., 0., 0.], [0., 0., -s], [0., s, 0.]])
    }

    // Build in original vertex order for the document's first-use map.
    // Edges 0..n and n..n+m keep their rows. Two new tails follow both
    // rings, then the three shared intervals along the split diameter.
    pub(super) fn split_profile(
        &self,
        attrs: &mut MeshAttributes,
    ) -> Result<(MeshTopology, Vec<Relation>)> {
        self.meridian()?;
        if self.rims.iter().any(|r| !r.smooth || r.height != 0.)
            || self.rims[0].radius != self.rims[1].radius
        {
            return Err(conflict());
        }
        let mut graph = local(&Mesh::regular_profile(self.rims[0])?)?;
        let profile = local(&Mesh::regular_profile(self.rims[1])?)?;
        let n = graph.edges.len();
        let m = profile.edges.len();
        graph.faces.clear();
        graph.curved.clear();
        let [u, _, normal] = self.frame.transposed().0;
        let direction = Vec3::from_array(u);
        let exact = profile
            .points
            .into_iter()
            .map(|p| self.frame.apply(p))
            .collect::<Vec<_>>();
        for &q in &exact {
            let stored = precise_point(q, "Keep the profile close to its drawing origin.")?;
            if super::super::distance(stored, q) >= 0.00005 {
                return Err(conflict());
            }
            graph.points.push(stored);
        }
        graph
            .edges
            .extend(profile.edges.iter().map(|e| e.map(|v| n + v)));
        let mut changes = vec![];
        let mut cuts = [None, None];
        for i in 0..n {
            let segment = graph.edges[i].map(|v| graph.points[v]);
            let d = segment.map(|p| Vec3::from_array(p).dot(Vec3::from_array(normal)));
            if d.iter().any(|x| x.abs() <= 0.0001) {
                return Err(conflict());
            }
            if d[0].signum() == d[1].signum() {
                continue;
            }
            let p = SnapLine::Edge(segment)
                .plane_crossing([0.; 3], normal)
                .ok_or_else(conflict)?;
            let side = usize::from(Vec3::from_array(p).dot(direction) < 0.);
            let tip = side * m / 2;
            let end = graph.points[n + tip];
            let id = graph.points.len();
            if cuts[side].replace(id).is_some() {
                return Err(conflict());
            }
            let (link, stored) = edit::split_at(&mut graph, i, p, attrs)?;
            // Both the requested and stored cut must lie strictly inside
            // the convex diameter, separated from its endpoint and poles.
            for (q, points) in [(p, exact.as_slice()), (stored, &graph.points[n..n + m])] {
                let tip_point = points[tip];
                let gap = Vec3::from_array(tip_point) - Vec3::from_array(q);
                if Projection::new(segment[0], segment[1]).off2(tip_point) <= 1e-8
                    || profile
                        .edges
                        .iter()
                        .any(|&[i, j]| Projection::new(points[i], points[j]).off2(q) <= 1e-8)
                {
                    return Err(conflict());
                }
                if gap.dot(direction).abs() <= 0.0001
                    || gap.dot(Vec3::from_array(end)) <= 0.
                    || Vec3::from_array(q).dot(Vec3::from_array(end)) <= 0.
                    || gap.dot(Vec3::from_array(normal)).abs() >= 0.00005
                    || segment
                        .iter()
                        .any(|&a| super::super::distance(a, q) <= 0.0001)
                {
                    return Err(conflict());
                }
            }
            if super::super::distance(p, stored) >= 0.00005
                || segment
                    .iter()
                    .any(|&a| Projection::new(a, stored).off2(end) <= 1e-8)
            {
                return Err(conflict());
            }
            graph.points[id] = stored;
            changes.push(link);
        }
        let [Some(a), Some(b)] = cuts else {
            return Err(conflict());
        };
        let other = n + m / 2;
        graph.edges.extend([[n, a], [a, b], [b, other]]);
        graph.faces.push(vec![(n..=other).chain([b, a]).collect()]);
        graph
            .faces
            .push(vec![(other..n + m).chain([n, a, b]).collect()]);
        Ok((graph, changes))
    }
    // On turn the two parts of each path chord regain the original row.
    // Retire the cuts and the two profile tips absorbed by path vertices.
    // A live dimension on a retired vertex blocks the transaction.
    pub(super) fn prepare_turn(
        &self,
        graph: &mut MeshTopology,
        attrs: &mut MeshAttributes,
    ) -> Result<Vec<Relation>> {
        let n = self.rims[0].sides as usize;
        let m = self.rims[1].sides as usize;
        let tails = n + m;
        let mut changes = Vec::new();
        if graph.edges.len() != tails + 5
            || graph.faces.len() != 2
            || attrs.edges.iter().any(|r| r.edge >= tails + 2)
        {
            return Err(conflict());
        }
        for i in tails..tails + 2 {
            let [cut, end] = graph.edges[i];
            let original = graph.edges[..n]
                .iter()
                .position(|e| e[1] == cut)
                .ok_or_else(conflict)?;
            let get = |edge| {
                attrs
                    .edges
                    .iter()
                    .find(|r| r.edge == edge)
                    .cloned()
                    .map(|mut r| {
                        r.edge = original;
                        r
                    })
            };
            if get(i) != get(original) {
                return Err(conflict());
            }
            graph.edges[original][1] = end;
            changes.push(edit::relation(ElementKind::Edge, i, vec![original]));
            changes.push(edit::relation(ElementKind::Vertex, cut, vec![]));
        }
        attrs.edges.retain(|r| r.edge < tails);
        for i in tails + 2..tails + 5 {
            changes.push(edit::relation(ElementKind::Edge, i, vec![]));
        }
        for i in [n, n + m / 2] {
            changes.push(edit::relation(
                ElementKind::Vertex,
                graph.edges[i][0],
                vec![],
            ));
        }
        let mut solved = *self;
        solved.guide = Some(0);
        let aligned = solved.initial()?;
        for i in 0..n {
            if graph.edges[i].map(|v| graph.points[v])
                != aligned.edges[i].map(|v| aligned.points[v])
            {
                return Err(conflict());
            }
        }
        *graph = aligned;
        Ok(changes)
    }

    pub(super) fn check_split(&self, graph: &MeshTopology) -> Result<Vec<u8>> {
        let (source, _) = self.split_profile(&mut MeshAttributes::default())?;
        let expected = local(&Mesh::explicit(source, 1., &mut Vec::new())?)?;
        if graph.points != expected.points
            || graph.edges != expected.edges
            || graph.faces != expected.faces
            || !graph.hidden.is_empty()
            || !graph.soft.is_empty()
        {
            return Err(conflict());
        }
        let mut slots = vec![0; graph.edges.len()];
        slots[self.span(0)].fill(1);
        slots[self.span(1)].fill(2);
        let tails = self.span(1).end;
        slots[tails..tails + 2].fill(1);
        Ok(slots)
    }
}
