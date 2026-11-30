// SPDX-License-Identifier: GPL-3.0-or-later
//! Segment splitting and graph assembly for the planar arrangement.

use std::collections::{HashMap, HashSet};

use pyo3::exceptions::{PyOverflowError, PyValueError};
use pyo3::prelude::*;

type Point = (f64, f64);
type Piece = (Point, Point);
type Split = (f64, Point);
type GraphRow = (Point, Point, Vec<usize>);
const PARALLEL_EPS: f64 = 1e-9;

struct Segment {
    a: Point,
    b: Point,
    dx: f64,
    dy: f64,
    length2: f64,
}

impl Segment {
    fn new((a, b): Piece) -> Self {
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        Self { a, b, dx, dy, length2: dx * dx + dy * dy }
    }

    fn at(&self, t: f64) -> Point {
        (self.a.0 + t * self.dx, self.a.1 + t * self.dy)
    }

    fn parameter(&self, point: Point, distance2: f64, eps: f64) -> Option<f64> {
        if self.length2 < 1e-12 {
            return None;
        }
        let t = ((point.0 - self.a.0) * self.dx
            + (point.1 - self.a.1) * self.dy) / self.length2;
        let (px, py) = self.at(t);
        let x = point.0 - px;
        let y = point.1 - py;
        if x * x + y * y > distance2 || t < -eps || t > 1.0 + eps {
            return None;
        }
        Some(0.0_f64.max(t).min(1.0))
    }

    fn append_splits(&self, other: &Self, distance2: f64, eps: f64, out: &mut Vec<Split>) {
        let cross = self.dx * other.dy - self.dy * other.dx;
        let x = other.a.0 - self.a.0;
        let y = other.a.1 - self.a.1;
        let offset_cross = x * self.dy - y * self.dx;
        if cross.abs() > PARALLEL_EPS {
            let t = (x * other.dy - y * other.dx) / cross;
            let u = offset_cross / cross;
            let range = -eps..=1.0 + eps;
            if range.contains(&t) && range.contains(&u) {
                let point = self.at(t);
                if let Some(key) = self.parameter(point, distance2, eps) {
                    out.push((key, point));
                }
            }
        } else if offset_cross.abs() < PARALLEL_EPS {
            for point in [other.a, other.b] {
                if let Some(key) = self.parameter(point, distance2, eps) {
                    out.push((key, point));
                }
            }
            for point in [self.a, self.b] {
                if other.parameter(point, distance2, eps).is_some() {
                    if let Some(key) = self.parameter(point, distance2, eps) {
                        out.push((key, point));
                    }
                }
            }
        }
    }
}

fn box_neighbours(segments: &[Segment], on_seg: f64, eps: f64) -> Vec<Vec<usize>> {
    let mut longest = 0.0_f64;
    let boxes: Vec<_> = segments.iter().map(|s| {
        let x0 = s.a.0.min(s.b.0);
        let x1 = s.a.0.max(s.b.0);
        let y0 = s.a.1.min(s.b.1);
        let y1 = s.a.1.max(s.b.1);
        longest = longest.max(x1 - x0).max(y1 - y0);
        (x0, x1, y0, y1)
    }).collect();
    // Pad both boxes to keep all tolerant crossings, including near endpoints.
    let reach = 4.0 * (on_seg + 2.0 * eps * longest) + PARALLEL_EPS;
    let mut order: Vec<_> = (0..segments.len()).collect();
    order.sort_by(|&i, &j| boxes[i].0.partial_cmp(&boxes[j].0).unwrap());
    let mut near = vec![Vec::new(); segments.len()];
    for (pos, &i) in order.iter().enumerate() {
        let (_, x1, y0, y1) = boxes[i];
        for &j in &order[pos + 1..] {
            let (bx0, _, by0, by1) = boxes[j];
            if bx0 > x1 + reach {
                break;
            }
            if by0 <= y1 + reach && y0 <= by1 + reach {
                near[i].push(j);
                near[j].push(i);
            }
        }
    }
    // Stable split sorting keeps the first coordinates in each welded cell.
    for row in &mut near {
        row.sort_unstable();
    }
    near
}

#[pyfunction]
pub(crate) fn arrangement_graph_rows(
    py: Python<'_>, segments: Vec<Piece>, grid: f64, on_seg: f64, eps: f64,
) -> PyResult<Vec<GraphRow>> {
    for (a, b) in &segments {
        for value in [a.0, a.1, b.0, b.1] {
            if value.is_nan() {
                return Err(PyValueError::new_err("cannot convert float NaN to integer"));
            }
            if value.is_infinite() {
                return Err(PyOverflowError::new_err("cannot convert float infinity to integer"));
            }
        }
    }
    py.detach(|| {
        let segments: Vec<_> = segments.into_iter().map(Segment::new).collect();
        let near = box_neighbours(&segments, on_seg, eps);
        let distance2 = on_seg * on_seg;
        let mut vertices = HashMap::with_capacity(segments.len());
        let mut edges = HashSet::with_capacity(segments.len());
        let mut rows: Vec<GraphRow> = Vec::with_capacity(segments.len());
        for (s, neighbours) in segments.iter().zip(near) {
            let mut splits = vec![
                (s.parameter(s.a, distance2, eps).unwrap_or(0.0), s.a),
                (s.parameter(s.b, distance2, eps).unwrap_or(0.0), s.b),
            ];
            for j in neighbours {
                s.append_splits(&segments[j], distance2, eps, &mut splits);
            }
            splits.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            // Repeated hits at one endpoint weld to the same vertex.
            splits.dedup_by(|a, b| a.1 == b.1);
            let mut previous: Option<usize> = None;
            for (_, point) in splits {
                // Rounded floats represent every integer key that the float
                // division can produce, including keys beyond i64.
                let rounded = ((point.0 / grid).round_ties_even() + 0.0,
                               (point.1 / grid).round_ties_even() + 0.0);
                if !rounded.0.is_finite() || !rounded.1.is_finite() {
                    return Err(PyOverflowError::new_err("cannot convert float infinity to integer"));
                }
                let index = *vertices.entry((rounded.0.to_bits(), rounded.1.to_bits()))
                    .or_insert_with(|| {
                        let index = rows.len();
                        rows.push((rounded, point, Vec::new()));
                        index
                    });
                if let Some(from) = previous {
                    if from != index && edges.insert((from.min(index), from.max(index))) {
                        rows[from].2.push(index);
                        rows[index].2.push(from);
                    }
                }
                previous = Some(index);
            }
        }
        Ok(rows)
    })
}
