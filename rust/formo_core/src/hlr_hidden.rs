// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.

use std::collections::hash_map::Entry;

use numpy::{PyArray1, PyArray2, PyArrayMethods, PyReadonlyArray1, PyReadonlyArray2};
use pyo3::{exceptions::PyValueError, prelude::*};

use crate::hlr::T_EPS;
use crate::hlr_merge::{cell_key, neighbours, LineMap};

type Span = [f64; 2];
type LineRuns<'py> = (Bound<'py, PyArray1<usize>>, Bound<'py, PyArray2<f64>>);

fn union(spans: &mut Vec<Span>) {
    spans.sort_unstable_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let mut kept = 0;
    for i in 0..spans.len() {
        let [lo, hi] = spans[i];
        if kept > 0 && lo <= spans[kept - 1][1] {
            spans[kept - 1][1] = spans[kept - 1][1].max(hi);
        } else {
            spans[kept] = [lo, hi];
            kept += 1;
        }
    }
    spans.truncate(kept);
}

/// Add a span to a sorted union, coalescing everything it touches.
fn insert(spans: &mut Vec<Span>, span: Span) {
    let [lo, hi] = span;
    let start = spans.partition_point(|s| s[1] < lo);
    let end = start + spans[start..].partition_point(|s| s[0] <= hi);
    if start == end {
        spans.insert(start, span);
    } else {
        spans[start] = [spans[start][0].min(lo), spans[end - 1][1].max(hi)];
        spans.drain(start + 1..end);
    }
}

struct Direction {
    ux: f64,
    uy: f64,
    angle: f64,
    valid: bool,
    forward: bool,
}

struct ProjectedLine {
    angle: f64,
    offset: f64,
    range: Span,
    valid: bool,
    forward: bool,
}

fn project_lines(py: Python<'_>, segments: &[[f64; 4]], tol: f64) -> PyResult<Vec<ProjectedLine>> {
    // Keep the writer's scalar arithmetic. Exact repeated directions can
    // share both Python math calls without changing projections at bin edges.
    let math = py.import("math")?;
    let hypot = math.getattr("hypot")?;
    let atan2 = math.getattr("atan2")?;
    let mut directions: LineMap<Direction> = LineMap::default();
    let mut lines = Vec::with_capacity(segments.len());
    let inv = 1.0 / if tol < 1e-12 { 1e-12 } else { tol };
    for &[x0, y0, x1, y1] in segments {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let dir = match directions.entry((dx.to_bits(), dy.to_bits())) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let length: f64 = hypot.call1((dx, dy))?.extract()?;
                let valid = !(length < 1e-15);
                let divisor = if valid { length } else { 1.0 };
                let (mut ux, mut uy) = (dx / divisor, dy / divisor);
                let vertical = ux.abs() <= 1e-12;
                let forward = ux > 1e-12 || (vertical && uy > 0.0);
                if ux < -1e-12 || (vertical && uy < 0.0) {
                    ux = -ux;
                    uy = -uy;
                }
                let angle: f64 = atan2.call1((uy, ux))?.extract()?;
                entry.insert(Direction {
                    ux, uy, angle: (angle / 1e-6).round_ties_even(), valid, forward,
                })
            }
        };
        let t0 = dir.ux * x0 + dir.uy * y0;
        let t1 = dir.ux * x1 + dir.uy * y1;
        lines.push(ProjectedLine {
            angle: dir.angle,
            offset: ((dir.ux * y0 - dir.uy * x0) * inv).round_ties_even(),
            range: [if t1 < t0 { t1 } else { t0 }, if t1 > t0 { t1 } else { t0 }],
            valid: dir.valid,
            forward: dir.forward,
        });
    }
    Ok(lines)
}

/// Return original rows and parameter intervals in drawing order. A NaN
/// interval denotes a verbatim copy. None leaves the whole drawing intact.
#[pyfunction]
pub fn hidden_line_runs<'py>(
    py: Python<'py>,
    segments: PyReadonlyArray2<'_, f64>,
    hidden: PyReadonlyArray1<'_, bool>,
    tol: f64,
) -> PyResult<Option<LineRuns<'py>>> {
    let hidden = hidden.as_slice()?;
    let n = hidden.len();
    if segments.as_array().shape() != [n, 4] {
        return Err(PyValueError::new_err("Invalid hidden-line coverage arrays"));
    }
    let lines = project_lines(py, segments.as_slice()?.as_chunks::<4>().0, tol)?;
    if !lines.iter().zip(hidden).any(|(line, &hidden)| line.valid && !hidden) {
        return Ok(None);
    }
    let (sources, spans) = py.detach(|| -> PyResult<_> {
        let mut coverage: LineMap<Vec<Span>> = LineMap::default();
        for (i, &ProjectedLine { angle, offset, range, valid, .. }) in lines.iter().enumerate() {
            if !valid {
                continue;
            }
            if !angle.is_finite() || !offset.is_finite() {
                return Err(PyValueError::new_err("Non-finite hidden-line projection"));
            }
            if !hidden[i] {
                coverage.entry((cell_key(angle), cell_key(offset))).or_default().push(range);
            }
        }
        for spans in coverage.values_mut() {
            union(spans);
        }

        let mut sources = Vec::with_capacity(n);
        let mut spans = Vec::with_capacity(n * 2);
        let mut cover = Vec::new();
        for (i, &ProjectedLine { angle, offset, range: [lo, hi], valid, forward })
            in lines.iter().enumerate()
        {
            let mut save = |t: Span| {
                sources.push(i);
                spans.extend_from_slice(&t);
            };
            if !hidden[i] {
                save([f64::NAN; 2]);
                continue;
            }
            if !valid {
                continue;
            }
            let width = hi - lo;
            let key = (cell_key(angle), cell_key(offset));
            let mut has_neighbours = false;
            cover.clear();
            for a in neighbours(angle).into_iter().flatten() {
                for o in neighbours(offset).into_iter().flatten() {
                    let Some(pieces) = coverage.get(&(a, o)) else { continue; };
                    has_neighbours = true;
                    if width >= 1e-15 {
                        let start = pieces.partition_point(|s| s[1] <= lo);
                        for &[a, b] in &pieces[start..] {
                            if a >= hi {
                                break;
                            }
                            cover.push([((a - lo) / width).max(0.0), ((b - lo) / width).min(1.0)]);
                        }
                    }
                }
            }
            if !has_neighbours {
                save([f64::NAN; 2]);
                insert(coverage.entry(key).or_default(), [lo, hi]);
                continue;
            }
            if width < 1e-15 {
                continue;
            }
            union(&mut cover);
            let mut keep = |t0: f64, t1: f64| {
                save(if forward { [t0, t1] } else { [1.0 - t1, 1.0 - t0] });
                insert(coverage.entry(key).or_default(), [lo + t0 * width, lo + t1 * width]);
            };
            let mut cursor = 0.0;
            for &[a, b] in &cover {
                if b <= cursor || a >= 1.0 {
                    continue;
                }
                if a - cursor > T_EPS {
                    keep(cursor, a);
                }
                cursor = cursor.max(b);
                if cursor >= 1.0 {
                    break;
                }
            }
            if 1.0 - cursor > T_EPS {
                keep(cursor, 1.0);
            }
        }
        Ok((sources, spans))
    })?;
    let count = sources.len();
    Ok(Some((PyArray1::from_vec(py, sources), PyArray1::from_vec(py, spans).reshape([count, 2])?)))
}
