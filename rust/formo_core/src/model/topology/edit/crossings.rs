// SPDX-License-Identifier: GPL-3.0-or-later
//! Join only the loose wires touched by a particular face division. The
//! explicit graph builder never invokes this operation.
use super::{boundary, fail, pair, split_at, MeshTopology, Point, Relation, Result};
use crate::model::topology::intersections::finite_segments;
use formo_api::{Failure, MeshAttributes, PairIntersection};
use sculta_core::math::Vec3;
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Contacts {
    through: Vec<(usize, Point)>,
    corners: BTreeSet<usize>,
    reused: BTreeSet<[usize; 2]>,
}

fn uncertain() -> Failure {
    Failure::new(
        "crossing",
        "Keep the seam clear of attached, hidden, overlapping or ambiguous edges.",
    )
}

/// A stored joint can leave the mathematical carrier of the seam or the
/// original edge. Check the resulting local segments, including hidden wires.
/// Straight splits retain exactly the original support and need no rescan.
fn check_bends(mesh: &MeshTopology, changes: &[Relation], mut bent: Vec<usize>) -> Result<()> {
    use crate::model::topology::intersections::collinear;
    // Before the face row is appended, these are the directed splits.
    // A crossing wire can have two joints, including one on the closing side.
    for change in changes {
        let pieces = &change.targets;
        let [start, _] = mesh.edges[*pieces.first().ok_or_else(uncertain)?];
        let [_, end] = mesh.edges[*pieces.last().ok_or_else(uncertain)?];
        let line = [mesh.points[start], mesh.points[end]];
        let along = crate::segment::Projection::new(line[0], line[1]);
        if pieces.iter().any(|&i| {
            let [a, b] = mesh.edges[i];
            along.parameter(mesh.points[a]) >= along.parameter(mesh.points[b])
        }) {
            return Err(uncertain());
        }
        if pieces
            .iter()
            .any(|&i| !collinear(line, mesh.points[mesh.edges[i][1]]))
        {
            bent.extend_from_slice(pieces);
        }
    }
    for i in bent {
        let edge = mesh.edges[i];
        let segment = edge.map(|v| mesh.points[v]);
        for (j, &other) in mesh.edges.iter().enumerate() {
            if i == j {
                continue;
            }
            match finite_segments(segment, other.map(|v| mesh.points[v]))? {
                PairIntersection::Disjoint => continue,
                PairIntersection::Linear { points, segments }
                    if segments.is_empty()
                        && points.len() == 1
                        && edge
                            .iter()
                            .any(|&v| other.contains(&v) && mesh.points[v] == points[0]) =>
                {
                    continue;
                }
                _ => {
                    return fail(
                        "precision",
                        "Rounding a split creates an unconnected edge contact.",
                    )
                }
            }
        }
    }
    Ok(())
}

impl Contacts {
    /// Test loose edges against the one original chord. Interpolating a
    /// seam point first can make an exactly coplanar wire skew even in f64.
    /// Attribute each resulting contact to its containing subsegment.
    pub(super) fn find_stroke(
        mesh: &MeshTopology,
        joints: &[usize],
        join: bool,
        anchor: Vec3,
        normal: Vec3,
        original: usize,
    ) -> Result<Vec<Self>> {
        let ends = [joints[0], joints[joints.len() - 1]];
        if joints.len() == 2 {
            return Self::find_all(mesh, &[ends], join, anchor, normal);
        }
        let all = Self::collect(mesh, &[ends], join, anchor, normal, |v, p| {
            // Only newly split seam edges may have rounded away
            // from the line. Never use this to snap a nearby wire.
            joints[1..joints.len() - 1].contains(&v)
                && (mesh.points[v] == p
                    || (v >= original
                        && (0..3).all(|i| (mesh.points[v][i] - p[i]).abs() < 0.00005)))
        })?
        .remove(0);
        let axis = crate::segment::Projection::new(mesh.points[ends[0]], mesh.points[ends[1]]);
        let mut parts: Vec<_> = joints.windows(2).map(|_| Self::default()).collect();
        let slots = joints
            .iter()
            .map(|&v| axis.parameter(mesh.points[v]))
            .collect::<Vec<_>>();
        let slot = |p| {
            let t = axis.parameter(p);
            let i = slots.partition_point(|&x| x < t);
            if i == 0 || i >= slots.len() || t == slots[i] {
                return Err(uncertain());
            }
            Ok(i - 1)
        };
        for (edge, p) in all.through {
            parts[slot(p)?].through.push((edge, p));
        }
        for v in all.corners {
            parts[slot(mesh.points[v])?].corners.insert(v);
        }
        for edge in all.reused {
            let [a, b] = edge.map(|i| slot(mesh.points[i]));
            let at = a?;
            if at != b? {
                return Err(uncertain());
            }
            parts[at].reused.insert(edge);
        }
        Ok(parts)
    }

    /// Each side is tested against the unmodified source. Count the
    /// contacts across the entire edit, including repeat hits on a wire.
    pub(super) fn find_all(
        mesh: &MeshTopology,
        sides: &[[usize; 2]],
        join: bool,
        anchor: Vec3,
        normal: Vec3,
    ) -> Result<Vec<Self>> {
        Self::collect(mesh, sides, join, anchor, normal, |_, _| false)
    }

    fn collect(
        mesh: &MeshTopology,
        sides: &[[usize; 2]],
        join: bool,
        anchor: Vec3,
        normal: Vec3,
        known: impl Fn(usize, Point) -> bool,
    ) -> Result<Vec<Self>> {
        let mut planned = Vec::with_capacity(sides.len());
        let mut touched = BTreeSet::new();
        let mut remaining = 64;
        for &ends in sides {
            let chord = ends.map(|v| mesh.points[v]);
            let mut contacts = Self::default();
            for (edge, &indices) in mesh.edges.iter().enumerate() {
                let line = indices.map(|v| mesh.points[v]);
                let PairIntersection::Linear { points, segments } = finite_segments(chord, line)?
                else {
                    continue;
                };
                // Sharing a real endpoint is already correct, even at a junction
                // with several faces. A collinear overlap is checked separately.
                if let [point] = points.as_slice() {
                    if indices
                        .iter()
                        .any(|&v| ends.contains(&v) && mesh.points[v] == *point || known(v, *point))
                    {
                        continue;
                    }
                }
                // A short wire can cross the sheet at a steep angle even
                // when both endpoints lie inside the weld tolerance.
                let [p, q] = line.map(Vec3::from_array);
                let direction = q - p;
                if !join
                    || direction.dot(normal).abs() > 1e-5 * direction.dot(direction).sqrt()
                    || [p, q]
                        .iter()
                        .any(|&v| (v - anchor).dot(normal).abs() >= 0.00005)
                    || mesh.hidden.contains(&edge)
                    || mesh.soft.contains(&edge)
                    || mesh.curved.contains(&edge)
                {
                    return Err(uncertain());
                }
                if remaining == 0 {
                    return fail("limit", "Join at most 64 loose edges in one face division.");
                }
                remaining -= 1;
                touched.insert(pair(indices));
                match (points.as_slice(), segments.as_slice()) {
                    ([p], []) if !chord.contains(p) => {
                        if let Some(i) = line.iter().position(|q| q == p) {
                            contacts.corners.insert(indices[i]);
                        } else {
                            contacts.through.push((edge, *p));
                        }
                    }
                    ([], [span]) if line.iter().all(|p| span.contains(p)) => {
                        // Only reuse an entire edge. A partial overlap would need
                        // a second split outside the selected face.
                        contacts.corners.extend(indices);
                        contacts.reused.insert(pair(indices));
                    }
                    _ => return Err(uncertain()),
                }
            }
            planned.push(contacts);
        }
        if !touched.is_empty()
            && mesh
                .faces
                .iter()
                .flatten()
                .any(|ring| boundary(ring).any(|e| touched.contains(&pair(e))))
        {
            return Err(uncertain());
        }
        Ok(planned)
    }

    pub(super) fn check_gaps(strokes: &[Self], mesh: &MeshTopology) -> Result<()> {
        let mut checked = Vec::new();
        for &(_, p) in strokes.iter().flat_map(|hits| &hits.through) {
            super::check_gap(p, mesh.points.iter().chain(&checked))?;
            checked.push(p);
        }
        Ok(())
    }

    pub(super) fn confirm(&self, stored: &Self) -> Result<()> {
        if self.corners != stored.corners
            || self.reused != stored.reused
            || self.through.len() != stored.through.len()
            || self
                .through
                .iter()
                .zip(&stored.through)
                .any(|((a, p), (b, q))| {
                    a != b
                        || p.iter().zip(q).any(|(x, y)| {
                            (x - y).abs() >= 0.00005 || (x - f64::from(*y as f32)).abs() >= 0.00005
                        })
                })
        {
            return fail("precision", "The wire contacts change at file precision.");
        }
        Ok(())
    }

    /// Resolve every contact on the original graph. A closed stroke can cut
    /// the same wire twice. Work from the far end of each directed wire back
    /// to its start, so the first child retains the original edge number.
    fn split_wires(
        mesh: &mut MeshTopology,
        strokes: &mut [Contacts],
        attrs: &mut MeshAttributes,
        changes: &mut Vec<Relation>,
    ) -> Result<()> {
        use crate::segment::Projection;
        let mut jobs = Vec::new();
        for (stroke, contacts) in strokes.iter_mut().enumerate() {
            for (edge, p) in contacts.through.drain(..) {
                let [a, b] = mesh.edges[edge].map(|i| mesh.points[i]);
                let t = Projection::new(a, b).parameter(p);
                if !(0. < t && t < 1.) {
                    return Err(uncertain());
                }
                jobs.push((edge, t, stroke, p));
            }
        }
        jobs.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.total_cmp(&a.1)));
        let mut rounded = Vec::with_capacity(jobs.len());
        let mut prior = None;
        for (edge, _, stroke, p) in jobs {
            let v = mesh.points.len();
            let (relation, stored) = split_at(mesh, edge, p, attrs)?;
            if prior == Some(edge) {
                let row = changes.last_mut().ok_or_else(uncertain)?;
                if row.targets.len() != 2 {
                    return fail("limit", "Divide a wire at most twice per edit.");
                }
                row.targets.insert(1, relation.targets[1]);
            } else {
                changes.push(relation);
            }
            prior = Some(edge);
            strokes[stroke].corners.insert(v);
            rounded.push((v, stored));
        }
        // Check the original coordinates together before replacing any of them.
        for (v, p) in rounded {
            mesh.points[v] = p;
        }
        Ok(())
    }

    /// Resolve one chord or an entire ring with a common contact and
    /// provenance budget. Return the ordered intermediate vertices per side.
    pub(super) fn connect_all(
        mesh: &mut MeshTopology,
        ends: &[[usize; 2]],
        mut strokes: Vec<Contacts>,
        attrs: &mut MeshAttributes,
        changes: &mut Vec<Relation>,
    ) -> Result<Vec<Vec<usize>>> {
        Self::split_wires(mesh, &mut strokes, attrs, changes)?;
        let mut bent = Vec::new();
        let start = mesh.edges.len();
        let paths = ends
            .iter()
            .zip(strokes)
            .map(|(&side, stroke)| stroke.segments(mesh, side, &mut bent))
            .collect::<Result<_>>()?;
        // Every subsegment was planned on the original chord. Recheck
        // actual inserted segments if a stored joint breaks that support.
        if ends.len() > 1 && ends[0][0] != ends[ends.len() - 1][1] {
            let chord = [
                mesh.points[ends[0][0]],
                mesh.points[ends[ends.len() - 1][1]],
            ];
            if ends.iter().skip(1).any(|e| {
                !crate::model::topology::intersections::collinear(chord, mesh.points[e[0]])
            }) {
                bent.clear();
                bent.extend(start..mesh.edges.len());
            }
        }
        check_bends(mesh, changes, bent)?;
        Ok(paths)
    }

    fn segments(
        self,
        mesh: &mut MeshTopology,
        ends: [usize; 2],
        bent: &mut Vec<usize>,
    ) -> Result<Vec<usize>> {
        let [a, b] = ends.map(|v| Vec3::from_array(mesh.points[v]));
        let mut path = Vec::from(ends);
        path.extend(self.corners);
        let along = |v: usize| (Vec3::from_array(mesh.points[v]) - a).dot(b - a);
        path.sort_unstable_by(|&i, &j| along(i).total_cmp(&along(j)));
        path.dedup();
        let mut reused = self.reused;
        if path.first() != Some(&ends[0]) || path.last() != Some(&ends[1]) {
            return Err(uncertain());
        }
        let first_segment = mesh.edges.len();
        for segment in path.windows(2) {
            let edge = [segment[0], segment[1]];
            if along(edge[0]) >= along(edge[1]) {
                return Err(uncertain());
            }
            if !reused.remove(&pair(edge)) {
                mesh.edges.push(edge);
            }
        }
        if !reused.is_empty() {
            return Err(uncertain());
        }
        let chord = ends.map(|v| mesh.points[v]);
        if path[1..path.len() - 1]
            .iter()
            .any(|&i| !crate::model::topology::intersections::collinear(chord, mesh.points[i]))
        {
            bent.extend(first_segment..mesh.edges.len());
        }
        Ok(path[1..path.len() - 1].to_vec())
    }
}
