// SPDX-License-Identifier: GPL-3.0-or-later
//! Resolve two snapped points against the directed outer loop of a face.
//! A shared vertex can have been reported on an edge of a neighboring face.
use crate::{BoundaryPoint, Element, ElementKind, Failure, MeshHandle, Outcome, Step};
use serde::{Deserialize, Serialize};

/// A pair of original elements on one observed occurrence. Keep it local to
/// the invoking session and base revision. Resolve against the adjacency
/// returned by the same document before issuing a stroke.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct BoundaryPair {
    handle: MeshHandle,
    points: [BoundaryPoint; 2],
    seeds: [Element; 2],
}

fn invalid() -> Failure {
    Failure::new(
        "boundary",
        "Pick the outer edges of the indicated visible faces.",
    )
}

impl BoundaryPair {
    /// The inputs are the results of `BoundaryPoint::snap_steps`.
    pub fn from_snaps(outcomes: &[Outcome]) -> Result<Self, Failure> {
        let (handle, hits) = BoundaryPoint::snap_hits::<2>(outcomes)?;
        Self::located(handle, hits, hits.map(|h| h.vertex))
    }

    fn located(
        handle: &MeshHandle,
        hits: [&crate::SnapHit; 2],
        vertices: [Option<usize>; 2],
    ) -> Result<Self, Failure> {
        // Two edges can legitimately meet at a verified corner. This is
        // a vertex pick, never permission to choose one of the two edges.
        if (0..2).any(|i| hits[i].multiple_edges && vertices[i].is_none()) {
            return Err(Failure::new("snap", "Pick a single visible edge."));
        }
        let points = hits.map(BoundaryPoint::at);
        let seeds = [0, 1].map(|i| match vertices[i] {
            Some(vertex) => Element {
                kind: ElementKind::Vertex,
                index: vertex,
            },
            None => Element {
                kind: ElementKind::Edge,
                index: hits[i].edge,
            },
        });
        if seeds[0] == seeds[1] {
            return Err(invalid());
        }
        Ok(Self {
            handle: handle.clone(),
            points,
            seeds,
        })
    }

    /// A nominal measurement may fall just inside an edge rather than on its
    /// stored endpoint. Fetch the placement and both probes in a single read.
    pub fn world_steps(target: crate::Target, points_m: [[f64; 3]; 2]) -> Vec<Step> {
        vec![
            BoundaryPoint::snap_step(target.clone(), points_m.to_vec(), None),
            BoundaryPoint::snap_step(
                target.clone(),
                points_m.to_vec(),
                Some(crate::SnapFeature::Vertex),
            ),
            Step::Get { target },
        ]
    }

    /// Recover only a sub-micron rounding difference, with an exact match
    /// to the stored local position. Resolve still checks edge incidence.
    pub fn from_world_snaps(
        points_m: [[f64; 3]; 2],
        outcomes: &[Outcome],
    ) -> Result<Self, Failure> {
        let [nearest, Outcome::Snaps { targets, items }, Outcome::Object { object }] = outcomes
        else {
            return Err(invalid());
        };
        let (handle, hits) = BoundaryPoint::snap_hits::<2>(std::slice::from_ref(nearest))?;
        if targets.as_slice() != std::slice::from_ref(handle)
            || items.len() != 2
            || handle.path.last() != Some(&object.id)
        {
            return Err(invalid());
        }
        let origin = object.translation.ok_or_else(invalid)?;
        // Vertices are rounded in the unscaled definition, before placement.
        // In the compact encoding signed quarter turns only permute the
        // world axes of the scale. Signs commute with f32 rounding.
        let mut scale = object.instance_scale.as_deref().copied().unwrap_or([1.; 3]);
        let mut frame = object.frame;
        let oblique = frame.is_some_and(|f| f.signed().is_none());
        if let Some(frame) = &mut frame {
            for row in &mut frame.0 {
                *row = std::array::from_fn(|i| row[i] * scale[i]);
            }
        } else if matches!(object.rotation_z, 90 | 270) {
            scale.swap(0, 1);
        }
        let mut vertices = hits.map(|h| h.vertex);
        for (i, probe) in items.iter().enumerate() {
            let Some(hit) = probe else {
                continue;
            };
            if vertices[i].is_some() {
                continue;
            }
            // Only signed axes commute with coordinate rounding. Reconstruct
            // the point from its actual definition coordinates for an oblique
            // occurrence, keeping the same vertex and incidence checks.
            let matches = if let Some(frame) = frame {
                let placement = crate::Placement { origin, frame };
                let local = placement
                    .local_point(points_m[i])
                    .map(|x| f64::from(x as f32));
                let projected = placement.transform_point(local);
                // Inverting a rotated nominal corner can leave a tiny
                // nonzero component on a zero local coordinate. One
                // picometre covers rounding each input to 1e-9 mm.
                // Keep signed frames exact and retain the vertex proof.
                projected == hit.point
                    || (oblique && (0..3).all(|k| (projected[k] - hit.point[k]).abs() <= 1e-12))
            } else {
                hit.point
                    == std::array::from_fn(|k| {
                        let local = (points_m[i][k] - origin[k]) / scale[k];
                        origin[k] + f64::from(local as f32) * scale[k]
                    })
            };
            if hit.target == Some(0)
                && hit.id == object.id
                && !hit.hidden
                && (0. ..1e-6).contains(&hit.distance_m)
                && matches
            {
                vertices[i] = Some(hit.vertex.ok_or_else(invalid)?);
            }
        }
        Self::located(handle, hits, vertices)
    }

    pub fn handle(&self) -> &MeshHandle {
        &self.handle
    }

    /// Read only the two incidence lists. No geometry or attributes needed.
    pub fn adjacency(&self) -> Result<Step, Failure> {
        Ok(Step::Adjacency {
            target: self.handle.target()?,
            expected: Some(self.handle.clone()),
            elements: self.seeds.to_vec(),
            with_attributes: false,
            with_placement: false,
        })
    }

    /// Intersect both original outer loops with the host's visible faces or
    /// the caller's explicit face. No guess when multiple candidates remain.
    /// Geometry, ownership and the current revision are checked on commit.
    pub fn resolve(
        &self,
        outcomes: &[Outcome],
        candidates: &[usize],
    ) -> Result<(usize, [BoundaryPoint; 2]), Failure> {
        let [a, b] = self.observed(outcomes)?;
        let faces = candidates
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        let outer = |u: &&crate::EdgeUse| u.ring == 0 && faces.contains(&u.face);
        let mut first = std::collections::BTreeMap::new();
        for u in a.uses.iter().filter(outer) {
            if first.insert(u.face, u).is_some() {
                return Err(invalid());
            }
        }
        let mut found = None;
        for v in b.uses.iter().filter(outer) {
            let Some(&u) = first.get(&v.face) else {
                continue;
            };
            if found.replace([u, v]).is_some() {
                return Err(invalid());
            }
        }
        let pair = found.ok_or_else(invalid)?;
        Ok((pair[0].face, self.endpoints([a, b], pair)?))
    }

    fn observed<'a>(
        &self,
        outcomes: &'a [Outcome],
    ) -> Result<[&'a crate::Neighborhood; 2], Failure> {
        let [Outcome::Adjacency { handle, items, .. }] = outcomes else {
            return Err(invalid());
        };
        if *handle != self.handle {
            return Err(Failure::new("conflict", "Refresh the selected occurrence."));
        }
        let [a, b] = items.as_slice() else {
            return Err(invalid());
        };
        if [a.source, b.source] != self.seeds {
            return Err(invalid());
        }
        Ok([a, b])
    }

    fn endpoints(
        &self,
        items: [&crate::Neighborhood; 2],
        pair: [&crate::EdgeUse; 2],
    ) -> Result<[BoundaryPoint; 2], Failure> {
        let mut ends = self.points;
        for (i, usage) in pair.iter().enumerate() {
            if self.seeds[i].kind == ElementKind::Vertex {
                if !items[i].edges.contains(&self.points[i].edge) {
                    return Err(invalid());
                }
                // Vertex neighborhoods report the outgoing corner.
                ends[i] = BoundaryPoint {
                    edge: usage.edge,
                    parameter: if usage.reversed { 1. } else { 0. },
                };
            } else if self.seeds[i].kind != ElementKind::Edge || ends[i].edge != usage.edge {
                return Err(invalid());
            }
        }
        Ok(ends)
    }

    /// Resolve only the first and last incident outer edges. The kernel
    /// checks every intervening face and seam on preview and commit. One
    /// face keeps the strict single-face edit. Never infer an unseen path.
    pub fn stroke(
        &self,
        outcomes: &[Outcome],
        faces: &[usize],
        join_crossings: bool,
    ) -> Result<([BoundaryPoint; 2], crate::TopologyEdit), Failure> {
        if let [face] = faces {
            let (_, ends) = self.resolve(outcomes, faces)?;
            return Ok((
                ends,
                crate::TopologyEdit::CutFace {
                    face: *face,
                    ends,
                    join_crossings,
                },
            ));
        }
        if !(2..=64).contains(&faces.len()) {
            return Err(Failure::new("limit", "Choose 1 to 64 consecutive faces."));
        }
        let items = self.observed(outcomes)?;
        let [first, last] = [faces[0], faces[faces.len() - 1]];
        let outer = |i: usize, face: usize| {
            let mut uses = items[i]
                .uses
                .iter()
                .filter(|u| u.face == face && u.ring == 0);
            let hit = uses.next().ok_or_else(invalid)?;
            if uses.next().is_some() {
                return Err(invalid());
            }
            Ok(hit)
        };
        let ends = self.endpoints(items, [outer(0, first)?, outer(1, last)?])?;
        Ok((
            ends,
            crate::TopologyEdit::CutAcross {
                faces: faces.to_vec(),
                ends,
                join_crossings,
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EdgeUse, Neighborhood};

    #[test]
    fn nominal_vertex_recovery_rounds_before_instance_scaling() {
        let handle = MeshHandle {
            path: vec!["copy".into()],
            owner: "definition".into(),
            stamp: "current".into(),
        };
        let stored = f64::from(1.2_f32) * 3.;
        for (rotation_z, frame, axis) in [
            (0, None, 0),
            (90, None, 1),
            (
                0,
                Some(crate::Frame::from([[0, 0, -1], [0, 1, 0], [1, 0, 0]])),
                2,
            ),
        ] {
            let mut object: crate::Object = serde_json::from_value(serde_json::json!({
                "id":"copy","name":"Copy","translation":[0,0,0],"editable":true,
                "instance_scale":[3,2,1],"rotation_z":rotation_z
            }))
            .unwrap();
            object.frame = frame;
            let point = |x| std::array::from_fn(|i| if i == axis { x } else { 0. });
            let edge = crate::SnapHit {
                id: "copy".into(),
                target: Some(0),
                edge: 0,
                vertex: None,
                feature: crate::SnapFeature::Edge,
                multiple_edges: true,
                parameter: 3.6 / stored,
                point: point(3.6),
                distance_m: 0.,
                soft: false,
                hidden: false,
                curved: false,
            };
            let vertex = crate::SnapHit {
                feature: crate::SnapFeature::Vertex,
                vertex: Some(1),
                point: point(stored),
                distance_m: stored - 3.6,
                parameter: 1.,
                ..edge.clone()
            };
            let other = crate::SnapHit {
                vertex: Some(0),
                parameter: 0.,
                point: [0.; 3],
                distance_m: 0.,
                ..vertex.clone()
            };
            let snaps = |first| Outcome::Snaps {
                targets: vec![handle.clone()],
                items: vec![Some(first), Some(other.clone())],
            };
            let outcomes = [snaps(edge), snaps(vertex), Outcome::Object { object }];
            let resolve = |x| BoundaryPair::from_world_snaps([point(x), [0.; 3]], &outcomes);
            assert_eq!(resolve(3.6).unwrap().seeds[0].index, 1);
            assert_eq!(resolve(3.5999995).unwrap_err().code, "snap");
        }
    }

    #[test]
    fn only_one_common_outer_loop_of_the_observed_occurrence_can_resolve() {
        let vertex = Element {
            kind: ElementKind::Vertex,
            index: 12,
        };
        let edge = Element {
            kind: ElementKind::Edge,
            index: 1,
        };
        let handle = MeshHandle {
            path: vec!["root".into(), "leaf".into()],
            owner: "definition".into(),
            stamp: "v1".into(),
        };
        let picks = BoundaryPair {
            handle: handle.clone(),
            points: [
                BoundaryPoint {
                    edge: 0,
                    parameter: 0.,
                },
                BoundaryPoint {
                    edge: 1,
                    parameter: 0.75,
                },
            ],
            seeds: [vertex, edge],
        };
        let Step::Adjacency {
            target,
            expected,
            elements,
            ..
        } = picks.adjacency().unwrap()
        else {
            panic!("adjacency")
        };
        assert!(
            matches!(target,crate::Target::Member{root_id,path} if root_id=="root" && path==["leaf"])
        );
        assert_eq!(expected, Some(handle.clone()));
        assert_eq!(elements, [vertex, edge]);
        let use_at = |edge, face, ring, reversed| EdgeUse {
            face,
            ring,
            corner: 0,
            edge,
            reversed,
        };
        let row = |source, uses| Neighborhood {
            source,
            uses,
            edges: vec![],
            vertices: vec![],
            faces: vec![],
        };
        let mut first = row(
            vertex,
            vec![
                use_at(13, 3, 0, true),
                use_at(14, 7, 0, false),
                use_at(15, 8, 1, false),
            ],
        );
        first.edges = vec![0, 13, 14, 15];
        let last = row(
            edge,
            vec![
                use_at(1, 7, 0, true),
                use_at(1, 8, 0, false),
                use_at(1, 3, 0, true),
            ],
        );
        let answer = |handle, items| {
            [Outcome::Adjacency {
                handle,
                items,
                placement: None,
                attributes: None,
            }]
        };
        let ok = answer(handle.clone(), vec![first.clone(), last.clone()]);
        let (face, ends) = picks.resolve(&ok, &[8, 3]).unwrap();
        assert_eq!(face, 3);
        assert_eq!(
            ends[0],
            BoundaryPoint {
                edge: 13,
                parameter: 1.
            }
        );
        assert_eq!(ends[1], picks.points[1]);
        for visible in [&[][..], &[3, 7], &[8], &[0]] {
            assert!(picks.resolve(&ok, visible).is_err());
        }
        let wrong = answer(handle.clone(), vec![last.clone(), first.clone()]);
        assert!(picks.resolve(&wrong, &[7]).is_err());
        let stale = answer(
            MeshHandle {
                stamp: "v2".into(),
                ..handle
            },
            vec![first, last],
        );
        assert_eq!(picks.resolve(&stale, &[3]).unwrap_err().code, "conflict");
    }
}
