// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounded queries over original elements and world-space construction
//! lines. No implicit snapping, welding, or mutation of the source mesh.
mod area;
mod faces;
mod linear;
mod stroke;
pub use stroke::StrokeSight;

use crate::model::{fail, geometry::Point, Result};
use faces::Face;
use formo_api::{
    Failure, IntersectionIssue as Issue, IntersectionOperand as Input, MeshInstance, MeshTopology,
    PairIntersection as Hit,
};
use linear::Line;
use std::{collections::HashMap, rc::Rc};

type Span = [Point; 2];
type Contact<T = Hit> = std::result::Result<T, Issue>;

/// Adaptive projected sign shared by segment, seam and junction checks.
pub(super) fn projected_side(line: Span, p: Point, axis: usize) -> f64 {
    linear::side(line, p, axis)
}

pub(in crate::model) fn collinear(segment: Span, point: Point) -> bool {
    (0..3).all(|axis| linear::side(segment, point, axis) == 0.)
}

/// The same bounded segment predicate used for pair queries, also available
/// to local edits. Exclude separated bounds before testing the carriers.
pub(super) fn finite_segments(a: Span, b: Span) -> Result<Hit> {
    if (0..3).any(|axis| {
        a[0][axis].max(a[1][axis]) < b[0][axis].min(b[1][axis])
            || b[0][axis].max(b[1][axis]) < a[0][axis].min(a[1][axis])
    }) {
        return Ok(Hit::Disjoint);
    }
    let finite = |p| Line { p, finite: true };
    finite(a).intersect(finite(b)).map_err(|_| {
        Failure::new(
            "precision",
            "Cannot resolve a segment intersection at this scale.",
        )
    })
}

/// A finite source edge or an infinite straight guide in world metres.
/// The guide direction need not have unit length.
#[derive(Clone, Copy)]
pub enum SnapLine {
    Edge(Span),
    Guide { point: Point, direction: Point },
}

impl SnapLine {
    fn carrier(self) -> Option<Line> {
        let mut p = match self {
            Self::Edge(ends) => ends,
            Self::Guide { point, direction } => {
                [point, std::array::from_fn(|i| point[i] + direction[i])]
            }
        };
        if p.iter().flatten().any(|&x| !(x as f32).is_finite()) {
            return None;
        }
        if p[1] < p[0] {
            p.swap(0, 1);
        }
        Some(Line {
            p,
            finite: matches!(self, Self::Edge(_)),
        })
    }

    /// A unique world-space point on a support plane. The caller must
    /// still check the visible face boundary. Coplanar lines have no
    /// distinguished crossing.
    pub fn plane_crossing(self, origin: Point, normal: Point) -> Option<Point> {
        use sculta_core::math::Vec3;
        let line = self.carrier()?;
        if !origin
            .iter()
            .chain(&normal)
            .all(|&v| (v as f32).is_finite())
        {
            return None;
        }
        let n = crate::model::geometry::direction(normal)?;
        if line.direction().ok()?.dot(n).abs() <= linear::EPS {
            return None;
        }
        let origin = Vec3::from_array(origin);
        let heights = line.p.map(|p| (Vec3::from_array(p) - origin).dot(n));
        if line.outside(heights) {
            return None;
        }
        let point = line.at(heights).ok()?;
        point
            .iter()
            .all(|&v| (v as f32).is_finite())
            .then_some(point)
    }

    /// A unique crossing supplies a location only. A shared vertex belongs
    /// to endpoint inference. Reject overlaps, skew and unresolved precision.
    pub fn crossing(self, other: Self) -> Option<Point> {
        let (mut a, mut b) = (self.carrier()?, other.carrier()?);
        // Interpolate from the same carrier in both drawing and pick orders.
        if (b.finite, b.p) < (a.finite, a.p) {
            std::mem::swap(&mut a, &mut b);
        }
        let hit = if a.finite && b.finite {
            if a.p.iter().any(|p| b.p.contains(p)) {
                return None;
            }
            finite_segments(a.p, b.p).ok()?
        } else {
            a.intersect(b).ok()?
        };
        match hit {
            Hit::Linear { points, segments } if points.len() == 1 && segments.is_empty() => {
                Some(points[0])
            }
            _ => None,
        }
    }
}

/// Intersect an original directed edge with a chord in their validated
/// common plane. Use the same adaptive signs and interpolation as line
/// queries, but retain the actual 3-D position on the original seam.
pub(super) fn projected_join(edge: Span, stroke: Span, axis: usize) -> Result<Option<Point>> {
    let span = Line {
        p: edge,
        finite: true,
    };
    let line = Line {
        p: stroke,
        finite: true,
    };
    let a = edge.map(|p| linear::side(stroke, p, axis));
    let b = stroke.map(|p| linear::side(edge, p, axis));
    if span.outside(a) || line.outside(b) {
        return Ok(None);
    }
    if a == [0.; 2] {
        // Collinear overlap cannot supply a unique joint. Check the
        // projected bounds so a remote, disjoint seam is immaterial.
        if (0..3).filter(|&i| i != axis).any(|i| {
            edge[0][i].max(edge[1][i]) < stroke[0][i].min(stroke[1][i])
                || stroke[0][i].max(stroke[1][i]) < edge[0][i].min(edge[1][i])
        }) {
            return Ok(None);
        }
        return fail("diagonal", "Do not draw along an existing partition.");
    }
    span.at(a).map(Some).map_err(|_| {
        Failure::new(
            "precision",
            "Cannot locate a unique joint on the partition.",
        )
    })
}

/// Resolve every interval on the unchanged sheet before splitting a
/// single face. Touching a boundary is not permission to jump a gap.
pub(super) fn divide_sheet(
    mesh: &mut MeshTopology,
    path: &[usize],
    requested: &[Point],
    exact_joints: &HashMap<[u64; 3], Point>,
    attrs: &mut formo_api::MeshAttributes,
    changes: &mut Vec<formo_api::Relation>,
    budget: &mut usize,
) -> Result<()> {
    let conflict = || Failure::new("arc_partition", "Cross each visible coplanar panel once.");
    if requested.len() != path.len() {
        return Err(conflict());
    }
    let boundary: std::collections::HashSet<_> =
        mesh.faces.iter().flat_map(|f| &f[0]).copied().collect();
    let mut seen = std::collections::HashSet::new();
    let mut sections = Vec::new();
    let mut first = 0;
    for (end, &v) in path.iter().enumerate().skip(1) {
        if !boundary.contains(&v) {
            continue;
        }
        let face = curve_support(
            mesh,
            &path[first..=end],
            &requested[first..=end],
            exact_joints,
            budget,
        )?;
        if !seen.insert(face) {
            return Err(conflict());
        }
        sections.push((face, first..=end));
        first = end;
    }
    if first + 1 != path.len() {
        return Err(conflict());
    }
    if sections.len() > 1 {
        let g = super::connectivity::SurfaceGraph::read(mesh)?;
        for pair in sections.windows(2) {
            let v = path[*pair[1].1.start()];
            super::edit::arc_disk(&g, v, [pair[0].0, pair[1].0])?;
        }
    }
    for (face, span) in sections {
        super::edit::visible_face(attrs, face)?;
        super::edit::partition_curve(mesh, face, &path[span], attrs, changes)?;
    }
    Ok(())
}

/// Check every finite span of one section, including
/// the unsnapped local projection, against the actual outer loop and holes.
fn curve_support(
    mesh: &MeshTopology,
    path: &[usize],
    requested: &[Point],
    exact_joints: &HashMap<[u64; 3], Point>,
    budget: &mut usize,
) -> Result<usize> {
    let conflict = || {
        Failure::new(
            "arc_partition",
            "Keep each section of the arc on one visible face.",
        )
    };
    let mut found = None;
    for (i, rings) in mesh.faces.iter().enumerate() {
        charge(budget, rings[0].len())?;
        if !rings[0].contains(&path[0]) || !rings[0].contains(path.last().unwrap()) {
            continue;
        }
        let face = Face::mapped(mesh, rings, |p| p).map_err(|_| conflict())?;
        charge(budget, 2 * path.len() * face.points.len())?;
        // An unrounded crossing is a vertex of the original support too.
        // Keep it explicit so clipping never has to reconstruct its last bit.
        let source = if exact_joints.is_empty() {
            None
        } else {
            Some(
                Face::mapped(mesh, rings, |p| {
                    exact_joints
                        .get(&crate::model::linework::key(p))
                        .copied()
                        .unwrap_or(p)
                })
                .map_err(|_| conflict())?,
            )
        };
        let covered = |face: &Face, p: Span| -> Result<bool> {
            Ok(
                matches!(face.line(Line{p, finite:true}).map_err(|_| conflict())?,
                Hit::Linear { points,segments } if points.is_empty() && segments.len()==1
                    && (segments[0]==p || segments[0]==[p[1],p[0]])),
            )
        };
        let mut fits = true;
        for (ids, pair) in path.windows(2).zip(requested.windows(2)) {
            let p = [mesh.points[ids[0]], mesh.points[ids[1]]];
            if !covered(&face, p)?
                || !covered(source.as_ref().unwrap_or(&face), [pair[0], pair[1]])?
            {
                fits = false;
                break;
            }
        }
        if fits && found.replace(i).is_some() {
            return Err(conflict());
        }
    }
    found.ok_or_else(conflict)
}

/// After boundary splitting, every contact of a new edge with a face
/// must be accounted for by an incident vertex or a shared boundary.
pub(super) fn check_seams(
    mesh: &MeshTopology,
    faces: std::ops::Range<usize>,
    edges: &[usize],
    budget: &mut usize,
) -> Result<()> {
    use crate::model::explicit::{boundary, pair};
    let conflict = || Failure::new("join_conflict", "The new geometry crosses a face interior.");
    for i in faces {
        let rings = &mesh.faces[i];
        let face = Face::mapped(mesh, rings, |p| p).map_err(|issue| match issue {
            Issue::NonPlanar => Failure::new(
                "precision",
                "The stored corners no longer share an exact plane.",
            ),
            _ => conflict(),
        })?;
        charge(budget, edges.len().saturating_mul(face.points.len()))?;
        let rim: std::collections::HashSet<_> =
            rings.iter().flat_map(|r| boundary(r).map(pair)).collect();
        for &edge in edges {
            let ids = mesh.edges[edge];
            if rim.contains(&pair(ids)) {
                continue;
            }
            let p = ids.map(|v| mesh.points[v]);
            match face
                .line(Line { p, finite: true })
                .map_err(|_| conflict())?
            {
                Hit::Disjoint => (),
                Hit::Linear { points, segments }
                    if segments.is_empty()
                        && points.iter().all(|v| {
                            ids.iter().any(|&id| {
                                mesh.points[id] == *v && rings.iter().any(|r| r.contains(&id))
                            })
                        }) =>
                {
                    ()
                }
                _ => return Err(conflict()),
            }
        }
    }
    Ok(())
}

pub(in crate::model) struct IntersectionBudget {
    pairs: usize,
    corners: usize,
    overlap: usize,
    output: usize,
}

impl Default for IntersectionBudget {
    fn default() -> Self {
        Self {
            pairs: 256,
            corners: 1_048_576,
            overlap: 4_194_304,
            output: 4096,
        }
    }
}

fn charge(left: &mut usize, n: usize) -> Result<()> {
    *left = left.checked_sub(n).ok_or_else(|| {
        Failure::new(
            "limit",
            "Reduce intersection pairs, face complexity or output size.",
        )
    })?;
    Ok(())
}

impl IntersectionBudget {
    pub(in crate::model) fn reserve(&mut self, n: usize) -> Result<()> {
        if n == 0 {
            return fail("limit", "Intersect 1 to 256 pairs per batch.");
        }
        charge(&mut self.pairs, n)
    }

    pub(in crate::model) fn run(
        &mut self,
        instances: &[MeshInstance],
        definitions: &[MeshTopology],
        pairs: Vec<[Input; 2]>,
        unit: formo_api::Unit,
    ) -> Result<Vec<Hit>> {
        // A decimal conversion of each guide endpoint to metres can move
        // an oblique line off an exact corner. Use a common numerator for
        // mixed pairs, and keep mesh-only pairs entirely in stored metres.
        let (num, den) = unit.metres_ratio();
        let mut faces = HashMap::new();
        let mut resolve = |input, factor: f64| {
            use Input::*;
            let (target, index) = match input {
                Segment { points } | Line { points } => {
                    let p = points.map(|p| p.map(|v| v * f64::from(num)));
                    if !p
                        .iter()
                        .flatten()
                        .all(|v| v.is_finite() && v.abs() <= 1e9 * factor)
                        || p[0] == p[1]
                    {
                        return fail(
                            "line",
                            "Use two distinct finite world points in model range.",
                        );
                    }
                    return Ok(Operand::Line(linear::Line {
                        p,
                        finite: matches!(input, Segment { .. }),
                    }));
                }
                Face { target, index } | Edge { target, index } => (target, index),
            };
            let bad = || {
                Failure::new(
                    "element",
                    "Use an existing target and original edge or face.",
                )
            };
            let i = instances.get(target).ok_or_else(bad)?;
            let mesh = &definitions[i.definition];
            if matches!(input, Edge { .. }) {
                let pair = mesh.edges.get(index).ok_or_else(bad)?;
                let p = pair.map(|v| i.world_point(mesh.points[v]).map(|x| x * factor));
                return Ok(Operand::Line(linear::Line { p, finite: true }));
            }
            let rings = mesh.faces.get(index).ok_or_else(bad)?;
            charge(&mut self.corners, rings.iter().map(Vec::len).sum())?;
            let face = faces
                .entry((target, index, factor == 1.))
                .or_insert_with(|| faces::Face::new(i, mesh, rings, factor).map(Rc::new));
            Ok(Operand::Face(face.clone()))
        };
        pairs
            .into_iter()
            .enumerate()
            .map(|(item, [a, b])| {
                let mut compute = || {
                    let mixed = [a, b]
                        .iter()
                        .any(|e| matches!(e, Input::Segment { .. } | Input::Line { .. }));
                    let factor = if mixed { f64::from(den) } else { 1. };
                    let first = resolve(a, factor)?;
                    let second = resolve(b, factor)?;
                    let mut row = match (&first, &second) {
                        (Operand::Line(a), Operand::Line(b)) => a.intersect(*b),
                        (Operand::Face(Err(e)), _) | (_, Operand::Face(Err(e))) => Err(*e),
                        (Operand::Line(l), Operand::Face(Ok(f)))
                        | (Operand::Face(Ok(f)), Operand::Line(l)) => f.line(*l),
                        (Operand::Face(Ok(a)), Operand::Face(Ok(b))) => {
                            a.intersect(b, &mut self.overlap, self.output)?
                        }
                    }
                    .unwrap_or_else(|reason| Hit::Indeterminate { reason });
                    if let Hit::Linear { points, segments } = &mut row {
                        for coord in points
                            .iter_mut()
                            .chain(segments.iter_mut().flatten())
                            .flatten()
                        {
                            *coord /= factor;
                            if !coord.is_finite() || coord.abs() > 1e9 {
                                return Ok(Hit::Indeterminate {
                                    reason: Issue::Precision,
                                });
                            }
                        }
                    }
                    let count = match &row {
                        Hit::Linear { points, segments } => points.len() + 2 * segments.len(),
                        Hit::PlanarOverlap { regions, .. } => {
                            regions.iter().flatten().map(Vec::len).sum()
                        }
                        _ => 1,
                    };
                    charge(&mut self.output, count)?;
                    Ok(row)
                };
                compute().map_err(|e: Failure| Failure {
                    item: Some(item),
                    ..e
                })
            })
            .collect()
    }
}

enum Operand {
    Line(Line),
    Face(Contact<Rc<Face>>),
}
