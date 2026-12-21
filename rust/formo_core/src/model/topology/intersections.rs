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

pub(super) fn collinear(segment: Span, point: Point) -> bool {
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
