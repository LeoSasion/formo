// SPDX-License-Identifier: GPL-3.0-or-later
//! World-space queries on the original graph. An edge crossing is not
//! necessarily a vertex, and a curve group still has its stored segments.
use super::{edges, fail, geometry::Point, RequestControl, Result};
use crate::segment::Projection;
use formo_api::{
    EdgeInfo, Failure, MeshHandle, MeshInstance, MeshTopology, Outcome, SnapFeature, SnapHit,
};
use sculta_core::{
    bvh4::Bvh4,
    math::{Aabb, Vec3},
};

type Part = (String, Vec<Segment>);

/// Only data that participates in snapping. In particular, no incidence
/// reconstruction is needed when a caller also requests graph handles.
pub(super) struct Segment {
    index: usize,
    vertices: [usize; 2],
    start: Point,
    end: Point,
    soft: bool,
    hidden: bool,
    curved: bool,
}

impl From<EdgeInfo> for Segment {
    fn from(e: EdgeInfo) -> Self {
        Self {
            index: e.index,
            vertices: e.vertices,
            start: e.start,
            end: e.end,
            soft: e.soft,
            hidden: e.hidden,
            curved: e.curved,
        }
    }
}

pub(super) fn charge_edges(left: &mut usize, count: usize) -> Result<()> {
    *left = left.checked_sub(count).ok_or_else(|| {
        Failure::new(
            "limit",
            "Snap to at most 32768 edges per batch, including hidden edges.",
        )
    })?;
    Ok(())
}

pub(super) struct Probes {
    points: Vec<Point>,
    tolerance: f64,
    feature: Option<SnapFeature>,
}

impl Probes {
    pub(super) fn new(
        mut points: Vec<Point>,
        tolerance: f64,
        feature: Option<SnapFeature>,
        scale: f64,
    ) -> Result<Self> {
        if !tolerance.is_finite() || tolerance < 0.0 {
            return fail("range", "Use a finite, nonnegative snap tolerance.");
        }
        let tolerance = tolerance * scale;
        for (i, point) in points.iter_mut().enumerate() {
            *point = point.map(|v| v * scale);
            if point.iter().any(|v| !v.is_finite() || v.abs() > 1e9) {
                let mut error = Failure::new(
                    "range",
                    "Use finite probe coordinates within one billion metres.",
                );
                error.item = Some(i);
                return Err(error);
            }
        }
        Ok(Self {
            points,
            tolerance,
            feature,
        })
    }

    /// Project the very graph used for the stamp. Never request a second
    /// page of edges from the host or rely on tessellated vertex ordinals.
    pub(super) fn snap_graphs(
        self,
        instances: Vec<MeshInstance>,
        definitions: &[MeshTopology],
        include_hidden: bool,
        left: &mut usize,
        control: &RequestControl,
    ) -> Result<Outcome> {
        let flags: Vec<_> = definitions
            .iter()
            .map(|graph| {
                let mut flags = vec![0u8; graph.edges.len()];
                for (mask, selection) in [(1, &graph.soft), (2, &graph.hidden), (4, &graph.curved)]
                {
                    for &i in selection {
                        flags[i] |= mask;
                    }
                }
                flags
            })
            .collect();
        let mut targets = Vec::with_capacity(instances.len());
        let mut parts = Vec::with_capacity(instances.len());
        for (slot, instance) in instances.into_iter().enumerate() {
            control.check()?;
            let graph = &definitions[instance.definition];
            let mut project = || -> Result<Vec<Segment>> {
                charge_edges(left, graph.edges.len())?;
                let mut lines = Vec::with_capacity(graph.edges.len());
                for (index, &vertices) in graph.edges.iter().enumerate() {
                    let [start, end] = vertices.map(|i| instance.world_point(graph.points[i]));
                    edges::validate_segment(vertices, start, end)?;
                    let flag = flags[instance.definition][index];
                    let hidden = flag & 2 != 0;
                    if include_hidden || !hidden {
                        lines.push(Segment {
                            index,
                            vertices,
                            start,
                            end,
                            soft: flag & 1 != 0,
                            hidden,
                            curved: flag & 4 != 0,
                        });
                    }
                }
                Ok(lines)
            };
            let lines = project().map_err(|mut error| {
                error.item = Some(slot);
                error
            })?;
            targets.push(instance.handle);
            parts.push((instance.object.id, lines));
        }
        self.snap(&parts, targets, control)
    }

    pub(super) fn snap(
        self,
        parts: &[Part],
        targets: Vec<MeshHandle>,
        control: &RequestControl,
    ) -> Result<Outcome> {
        let mut probes: Vec<_> = self
            .points
            .into_iter()
            .map(|point| Probe {
                point,
                radius: self.tolerance,
                tolerance: self.tolerance,
                edges_in_range: 0,
                best: None,
            })
            .collect();
        let count: usize = parts.iter().map(|(_, edges)| edges.len()).sum();
        if count >= 96 && probes.len() >= 32 {
            // A probe cannot reach a segment outside the joint search box.
            // Account for inclusive distance and subtraction at the largest
            // allowed coordinates. Only the exact test can admit a hit.
            let radius = self.tolerance.min(4e9);
            let pad = radius + radius.max(1e9) * (16. * f64::EPSILON);
            let mut region = Aabb::empty();
            for probe in &probes {
                region.include(Vec3::from_array(probe.point));
            }
            let mut lines = Vec::with_capacity(count);
            for (owner, (_, rows)) in parts.iter().enumerate() {
                for row in rows {
                    let mut bb = Aabb::empty();
                    bb.include(Vec3::from_array(row.start));
                    bb.include(Vec3::from_array(row.end));
                    if bb.overlaps(&region, pad) {
                        lines.push(Line::new(owner, row));
                    }
                }
            }
            indexed(&lines, &mut probes, self.feature, pad, control)?;
        } else {
            for (owner, (_, rows)) in parts.iter().enumerate() {
                control.check()?;
                for row in rows {
                    let line = Line::new(owner, row);
                    for probe in &mut probes {
                        probe.test(&line, self.feature);
                    }
                }
            }
        }
        Ok(Outcome::Snaps {
            items: probes
                .into_iter()
                .map(|p| p.finish(parts, !targets.is_empty()))
                .collect(),
            targets,
        })
    }
}

/// Query conservative bounds, then use the same f64 test and total order
/// as the short linear scan. No hierarchy survives the request.
fn indexed<'a>(
    lines: &[Line<'a>],
    probes: &mut [Probe<'a>],
    feature: Option<SnapFeature>,
    pad: f64,
    control: &RequestControl,
) -> Result<()> {
    const BLOCK: usize = 4;
    let boxes: Vec<_> = lines
        .chunks(BLOCK)
        .map(|chunk| {
            let mut bb = Aabb::empty();
            for line in chunk {
                bb.include(Vec3::from_array(line.edge.start));
                bb.include(Vec3::from_array(line.edge.end));
            }
            bb
        })
        .collect();
    let tree = Bvh4::build(boxes.len(), |i| boxes[i], |i| boxes[i].center());
    for probe in probes {
        control.check()?;
        let mut query = Aabb::empty();
        query.include(Vec3::from_array(probe.point));
        tree.for_each_aabb_overlap(&query, pad, |leaf| {
            for &slot in leaf {
                let first = BLOCK * slot as usize;
                for line in &lines[first..(first + BLOCK).min(lines.len())] {
                    probe.test(line, feature);
                }
            }
        });
    }
    Ok(())
}

struct Line<'a> {
    owner: usize,
    edge: &'a Segment,
    projection: Projection,
    middle: Point,
}

impl<'a> Line<'a> {
    fn new(owner: usize, edge: &'a Segment) -> Self {
        let projection = Projection::new(edge.start, edge.end);
        let middle = std::array::from_fn(|i| (edge.start[i] + edge.end[i]) * 0.5);
        Self {
            owner,
            edge,
            projection,
            middle,
        }
    }

    fn point(&self, t: f64) -> Point {
        let (a, b) = (self.edge.start, self.edge.end);
        // Keep original endpoints exactly, even when a + (b - a) != b.
        if t == 0. {
            return a;
        }
        if t == 1. {
            return b;
        }
        if t == 0.5 {
            return self.middle;
        }
        std::array::from_fn(|i| {
            let delta = b[i] - a[i];
            if t < 0.5 {
                a[i] + t * delta
            } else {
                b[i] - (1. - t) * delta
            }
        })
    }
}

struct Best<'a> {
    owner: usize,
    edge: &'a Segment,
    feature: SnapFeature,
    parameter: f64,
    point: Point,
}

struct Probe<'a> {
    point: Point,
    radius: f64,
    tolerance: f64,
    edges_in_range: u8,
    best: Option<Best<'a>>,
}

impl<'a> Probe<'a> {
    fn test(&mut self, line: &Line<'a>, feature: Option<SnapFeature>) {
        use SnapFeature::{Edge, Midpoint, Vertex};
        if feature.is_none() || feature == Some(Vertex) {
            self.consider(line, Vertex, 0., line.edge.start);
            self.consider(line, Vertex, 1., line.edge.end);
        }
        if feature.is_none() || feature == Some(Midpoint) {
            self.consider(line, Midpoint, 0.5, line.middle);
        }
        if feature.is_none() || feature == Some(Edge) {
            let t = line.projection.parameter(self.point);
            self.consider(line, Edge, t, line.point(t));
        }
    }

    fn consider(&mut self, line: &Line<'a>, feature: SnapFeature, parameter: f64, point: Point) {
        let [x, y, z] = std::array::from_fn(|i| self.point[i] - point[i]);
        let sum = x * x + y * y + z * z;
        let distance = if sum < f64::MIN_POSITIVE {
            x.hypot(y).hypot(z)
        } else {
            sum.sqrt()
        };
        // The ordering radius shrinks. Keep the original query radius
        // for ambiguity, otherwise the first hit can hide a second one.
        if feature == SnapFeature::Edge && distance <= self.tolerance {
            self.edges_in_range = self.edges_in_range.saturating_add(1);
        }
        if distance > self.radius {
            return;
        }
        if distance == self.radius
            && self.best.as_ref().is_some_and(|last| {
                (last.feature, last.owner, last.edge.index, last.parameter)
                    <= (feature, line.owner, line.edge.index, parameter)
            })
        {
            return;
        }
        self.radius = distance;
        self.best = Some(Best {
            owner: line.owner,
            edge: line.edge,
            feature,
            parameter,
            point,
        });
    }

    fn finish(self, parts: &[Part], handles: bool) -> Option<SnapHit> {
        let Best {
            owner,
            edge,
            feature,
            parameter,
            point,
        } = self.best?;
        Some(SnapHit {
            id: parts[owner].0.clone(),
            target: handles.then_some(owner),
            edge: edge.index,
            vertex: (feature == SnapFeature::Vertex).then(|| edge.vertices[parameter as usize]),
            feature,
            parameter,
            point,
            distance_m: self.radius,
            multiple_edges: feature == SnapFeature::Edge && self.edges_in_range > 1,
            soft: edge.soft,
            hidden: edge.hidden,
            curved: edge.curved,
        })
    }
}
