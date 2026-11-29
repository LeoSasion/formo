// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.

use std::collections::HashMap;

use numpy::{PyArray1, PyArray2, PyArrayMethods, PyReadonlyArray1, PyReadonlyArray2};
use pyo3::{exceptions::PyValueError, prelude::*};

use crate::hlr::T_EPS;
use crate::hlr_merge::{cell_key, neighbours};

type Span = [f64; 2];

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

/// Return original rows and parameter intervals in drawing order. A NaN
/// interval denotes a verbatim copy, including when a line has no cover
/// bucket at all. Line keys and projections use the writer's float arithmetic.
#[pyfunction]
pub fn hidden_line_runs<'py>(
    py: Python<'py>,
    lines: PyReadonlyArray2<'_, f64>,
    hidden: PyReadonlyArray1<'_, bool>,
    valid: PyReadonlyArray1<'_, bool>,
    forward: PyReadonlyArray1<'_, bool>,
) -> PyResult<(Bound<'py, PyArray1<usize>>, Bound<'py, PyArray2<f64>>)> {
    let hidden = hidden.as_slice()?;
    let valid = valid.as_slice()?;
    let forward = forward.as_slice()?;
    let n = hidden.len();
    if lines.as_array().shape() != [n, 4] || valid.len() != n || forward.len() != n {
        return Err(PyValueError::new_err("Invalid hidden-line coverage arrays"));
    }
    let lines = lines.as_slice()?.as_chunks::<4>().0;
    let (sources, spans) = py.detach(|| -> PyResult<_> {
        let mut coverage: HashMap<[u64; 2], Vec<Span>> = HashMap::new();
        for (i, &[angle, offset, lo, hi]) in lines.iter().enumerate() {
            if !valid[i] {
                continue;
            }
            if !angle.is_finite() || !offset.is_finite() {
                return Err(PyValueError::new_err("Non-finite hidden-line projection"));
            }
            if !hidden[i] {
                coverage.entry([cell_key(angle), cell_key(offset)]).or_default().push([lo, hi]);
            }
        }
        for spans in coverage.values_mut() {
            union(spans);
        }

        let mut sources = Vec::with_capacity(n);
        let mut spans = Vec::with_capacity(n * 2);
        let mut cover = Vec::new();
        for (i, &[angle, offset, lo, hi]) in lines.iter().enumerate() {
            let mut save = |t: Span| {
                sources.push(i);
                spans.extend_from_slice(&t);
            };
            if !hidden[i] {
                save([f64::NAN; 2]);
                continue;
            }
            if !valid[i] {
                continue;
            }
            let width = hi - lo;
            let key = [cell_key(angle), cell_key(offset)];
            let mut has_neighbours = false;
            cover.clear();
            for a in neighbours(angle).into_iter().flatten() {
                for o in neighbours(offset).into_iter().flatten() {
                    let Some(pieces) = coverage.get(&[a, o]) else { continue; };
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
                save(if forward[i] { [t0, t1] } else { [1.0 - t1, 1.0 - t0] });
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
    Ok((PyArray1::from_vec(py, sources), PyArray1::from_vec(py, spans).reshape([count, 2])?))
}
