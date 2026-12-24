// SPDX-License-Identifier: GPL-3.0-or-later
//! Intersect original edges once. Inside each planar face, sweep the line
//! through the outer loop and holes. No triangle diagonals, point welding,
//! nearest-endpoint stitching, or inference of a solid from an open graph.
use super::connectivity::Corners;
use crate::{
    model::{
        explicit, fail,
        geometry::{direction, Point},
        Result,
    },
    segment::crossing,
};
use formo_api::{
    CutContour, CutPlane, CutPoint, CutSegment, Element, ElementKind, Failure, MeshInstance,
    MeshTopology, PlaneCut, PlaneSection,
};
use sculta_core::math::Vec3;
use std::{cell::OnceCell, collections::HashSet};

pub(in crate::model) struct SectionBudget {
    pairs: usize,
    work: usize,
    records: usize,
}

impl Default for SectionBudget {
    fn default() -> Self {
        Self {
            pairs: 256,
            work: 1_048_576,
            records: 4096,
        }
    }
}

impl SectionBudget {
    pub(in crate::model) fn reserve(
        &mut self,
        targets: usize,
        planes: usize,
        tolerance: f64,
    ) -> Result<()> {
        if !(0.0..=1e9).contains(&tolerance) {
            return fail(
                "tolerance",
                "Use a finite, nonnegative plane tolerance in model range.",
            );
        }
        if !(1..=16).contains(&planes) || targets == 0 || targets > self.pairs / planes {
            return fail(
                "limit",
                "Use 1 to 16 planes per step and at most 256 placement-plane pairs per batch.",
            );
        }
        self.pairs -= planes * targets;
        Ok(())
    }

    pub(in crate::model) fn cut(
        &mut self,
        instances: &[MeshInstance],
        definitions: &[MeshTopology],
        planes: Vec<CutPlane>,
        scale: f64,
        tolerance: f64,
    ) -> Result<Vec<PlaneSection>> {
        let graphs = definitions
            .iter()
            .map(Graph::new)
            .collect::<Result<Vec<_>>>()?;
        for i in instances {
            let g = &graphs[i.definition];
            let cost = g.mesh.points.len() + 2 * g.mesh.edges.len() + g.corners.len();
            self.work = self.work.checked_sub(cost * planes.len()).ok_or_else(|| {
                Failure::new("limit", "Reduce the total plane and placement complexity.")
            })?;
        }
        planes
            .into_iter()
            .enumerate()
            .map(|(item, p)| {
                let origin = p.origin.map(|v| v * scale);
                let n = direction(p.normal)
                    .filter(|_| origin.iter().all(|v| v.is_finite() && v.abs() <= 1e9))
                    .ok_or_else(|| Failure {
                        item: Some(item),
                        ..Failure::new(
                            "plane",
                            "Use a finite world origin and nonzero plane normal.",
                        )
                    })?;
                let plane = CutPlane {
                    origin,
                    normal: n.to_array(),
                };
                let cuts = instances
                    .iter()
                    .map(|i| graphs[i.definition].cut(i, plane, tolerance, &mut self.records))
                    .collect::<Result<_>>()
                    .map_err(|mut e| {
                        e.item = Some(item);
                        e
                    })?;
                Ok(PlaneSection { plane, cuts })
            })
            .collect()
    }
}

struct Graph<'a> {
    mesh: &'a MeshTopology,
    corners: Corners,
    normals: Vec<OnceCell<Option<Vec3>>>,
}

fn charge(left: &mut usize, n: usize) -> Result<()> {
    *left = left.checked_sub(n).ok_or_else(|| {
        Failure::new(
            "limit",
            "Reduce the number of plane intersections to 4096 records per batch.",
        )
    })?;
    Ok(())
}

fn dot(a: Point, b: Point) -> f64 {
    Vec3::from_array(a).dot(Vec3::from_array(b))
}

fn local_direction(instance: &MeshInstance, world: Point) -> Point {
    instance.axes.transposed().apply(world)
}

/// Use local coordinates for predicates and ordering. Pull the plane
/// covector back by transpose, but measure lengths and areas in world space.
struct CrossingTable {
    sides: Vec<f64>,
    vertices: Vec<Option<usize>>,
    edges: Vec<Option<usize>>,
    local: Vec<Point>,
    normal: Vec3,
    parity: f64,
}

impl<'a> Graph<'a> {
    fn new(mesh: &'a MeshTopology) -> Result<Self> {
        Ok(Self {
            mesh,
            corners: Corners::new(mesh)?,
            normals: vec![OnceCell::new(); mesh.faces.len()],
        })
    }

    fn normal(&self, f: usize) -> Option<Vec3> {
        *self.normals[f].get_or_init(|| {
            let rings = &self.mesh.faces[f];
            let (anchor, n, _) = explicit::plane(&self.mesh.points, &rings[0]).ok()?;
            // An editable polygon may be slightly warped. A plane-line
            // sweep cannot certify an interior chord on such a surface.
            for &v in rings.iter().flatten() {
                let delta = Vec3::from_array(self.mesh.points[v]) - anchor;
                if delta.dot(n).abs() > 1e-9 + 64. * f64::EPSILON * delta.dot(delta).sqrt() {
                    return None;
                }
            }
            Some(n)
        })
    }

    fn cut(
        &self,
        instance: &MeshInstance,
        plane: CutPlane,
        tolerance: f64,
        left: &mut usize,
    ) -> Result<PlaneCut> {
        let mut out = PlaneCut::default();
        let points = &self.mesh.points;
        let offset = instance.object.translation.unwrap_or_default();
        let origin = instance.axes.inverse_axes().apply(
            std::array::from_fn(|i| plane.origin[i] - offset[i]),
        );
        let normal = local_direction(instance, plane.normal);
        let mut crossings = CrossingTable {
            sides: Vec::with_capacity(points.len()),
            vertices: vec![None; points.len()],
            edges: vec![None; self.mesh.edges.len()],
            local: Vec::new(),
            normal: Vec3::from_array(normal),
            parity: if instance.object.mirrored { -1. } else { 1. },
        };
        let mut add = |kind, index, point| {
            let id = crossings.local.len();
            crossings.local.push(point);
            out.points.push(CutPoint {
                source: Element { kind, index },
                point: instance.world_point(point),
            });
            id
        };
        for (i, &p) in points.iter().enumerate() {
            let distance = dot(std::array::from_fn(|j| p[j] - origin[j]), normal);
            if distance.abs() <= tolerance {
                charge(left, 1)?;
                crossings.vertices[i] = Some(add(ElementKind::Vertex, i, p));
                crossings.sides.push(0.);
            } else {
                crossings.sides.push(distance);
            }
        }
        for (i, &[a, b]) in self.mesh.edges.iter().enumerate() {
            let (da, db) = (crossings.sides[a], crossings.sides[b]);
            if let (Some(u), Some(v)) = (crossings.vertices[a], crossings.vertices[b]) {
                charge(left, 1)?;
                out.segments.push(CutSegment {
                    source: Element {
                        kind: ElementKind::Edge,
                        index: i,
                    },
                    endpoints: [u, v],
                });
            } else if (da < 0. && db > 0.) || (da > 0. && db < 0.) {
                charge(left, 1)?;
                let p = crossing(points[a], points[b], da, db);
                crossings.edges[i] = Some(add(ElementKind::Edge, i, p));
            }
        }
        if out.points.is_empty() {
            return Ok(out);
        }
        for f in 0..self.mesh.faces.len() {
            let start = out.segments.len();
            match self.chords(f, &crossings, &mut out.segments) {
                FaceCut::Coplanar => {
                    charge(left, 1)?;
                    out.coplanar_faces.push(f);
                }
                FaceCut::Ambiguous => {
                    out.segments.truncate(start);
                    charge(left, 1)?;
                    out.ambiguous_faces.push(f);
                }
                FaceCut::Resolved => charge(left, out.segments.len() - start)?,
            }
        }
        out.contours = crossings.contours(&out, instance.axes, plane.normal);
        Ok(out)
    }

    fn chords(&self, f: usize, cuts: &CrossingTable, segments: &mut Vec<CutSegment>) -> FaceCut {
        let rings = &self.mesh.faces[f];
        let mut events = Vec::new();
        let mut boundaries = HashSet::new();
        let mut coplanar = true;
        for u in self.corners.face(f) {
            let ring = &rings[u.ring];
            let a = ring[u.corner];
            if let Some(id) = cuts.vertices[a] {
                // Half-open crossing rule. Looking from one side of the
                // plane, a tangency contributes zero or two, never one.
                let prev = ring[(u.corner + ring.len() - 1) % ring.len()];
                let next = ring[(u.corner + 1) % ring.len()];
                events.push((id, (cuts.sides[prev] < 0.) != (cuts.sides[next] < 0.)));
                if let Some(end) = cuts.vertices[next] {
                    boundaries.insert(explicit::pair([id, end]));
                }
            } else {
                coplanar = false;
                if let Some(id) = cuts.edges[u.edge] {
                    events.push((id, true));
                }
            }
        }
        if coplanar {
            return FaceCut::Coplanar;
        }
        if events.len() < 2 {
            return FaceCut::Resolved;
        }
        let Some(normal) = self.normal(f) else {
            return FaceCut::Ambiguous;
        };
        let direction = cuts.normal.cross(normal) * cuts.parity;
        if direction.dot(direction) <= (64. * f64::EPSILON).powi(2) {
            return FaceCut::Ambiguous;
        }
        let reference = Vec3::from_array(cuts.local[events[0].0]);
        let position = |i: usize| (Vec3::from_array(cuts.local[i]) - reference).dot(direction);
        let ok = sweep(&mut events, boundaries, position, |endpoints, boundary| {
            // Never duplicate a shared original edge as a face chord.
            if !boundary {
                segments.push(CutSegment {
                    source: Element {
                        kind: ElementKind::Face,
                        index: f,
                    },
                    endpoints,
                });
            }
        });
        if ok {
            FaceCut::Resolved
        } else {
            FaceCut::Ambiguous
        }
    }
}

/// Order parity events along the cutting line. Isolated events are
/// contacts. Only visits intervals covered by a face or its boundary.
/// A failed sweep invalidates every emitted interval for this face.
pub(super) fn sweep(
    events: &mut [(usize, bool)],
    mut boundaries: HashSet<[usize; 2]>,
    position: impl Fn(usize) -> f64,
    mut emit: impl FnMut([usize; 2], bool),
) -> bool {
    events.sort_unstable_by(|a, b| position(a.0).total_cmp(&position(b.0)));
    let mut inside = false;
    for pair in events.windows(2) {
        let (a, toggle) = pair[0];
        let b = pair[1].0;
        if position(a) >= position(b) {
            return false;
        }
        inside ^= toggle;
        let boundary = boundaries.remove(&explicit::pair([a, b]));
        if boundary || inside {
            emit([a, b], boundary);
        }
    }
    inside == events.last().is_some_and(|p| p.1) && boundaries.is_empty()
}

enum FaceCut {
    Resolved,
    Coplanar,
    Ambiguous,
}

impl CrossingTable {
    fn contours(
        &self,
        out: &PlaneCut,
        axes: formo_api::Frame,
        normal: Point,
    ) -> Option<Vec<CutContour>> {
        if out.segments.is_empty()
            || out.segments.len() != self.local.len()
            || !out.coplanar_faces.is_empty()
            || !out.ambiguous_faces.is_empty()
        {
            return None;
        }
        let mut next = vec![None; self.local.len()];
        let mut entered = vec![false; self.local.len()];
        for (i, segment) in out.segments.iter().enumerate() {
            let [a, b] = segment.endpoints;
            if segment.source.kind != ElementKind::Face
                || entered[b]
                || next[a].replace(i).is_some()
            {
                return None;
            }
            entered[b] = true;
        }
        let p = |i: usize| Vec3::from_array(self.local[i]);
        // Transform displacements before adding the placement origin. Large
        // translations must not consume precision in a short contour edge.
        let world = |v: Vec3| Vec3::from_array(axes.apply(v.to_array()));
        let mut contours = Vec::new();
        for segment in &out.segments {
            let start = segment.endpoints[0];
            if next[start].is_none() {
                continue;
            }
            let mut a = start;
            let mut segments = Vec::new();
            let mut length_m = 0.;
            let mut area = Vec3::ZERO;
            loop {
                let i = next[a].take()?;
                segments.push(i);
                let b = out.segments[i].endpoints[1];
                let d = world(p(b) - p(a));
                length_m += d.dot(d).sqrt();
                area += world(p(a) - p(start)).cross(d);
                a = b;
                if a == start {
                    break;
                }
            }
            if segments.len() < 3 {
                return None;
            }
            // Chord traversal already accounts for reflection.
            let signed_area_m2 = area.dot(Vec3::from_array(normal)) * 0.5;
            if !length_m.is_finite() || !signed_area_m2.is_finite() {
                return None;
            }
            contours.push(CutContour {
                segments,
                length_m,
                signed_area_m2,
            });
        }
        Some(contours)
    }
}
