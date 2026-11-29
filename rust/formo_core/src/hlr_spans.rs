// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Visible, hidden and section-cut spans in drawing order.

use numpy::{
    PyArray1, PyArray2, PyArrayMethods, PyReadonlyArray1, PyReadonlyArray2,
    PyUntypedArrayMethods,
};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

use crate::hlr::{interval_from_linear, T_EPS};

type Span = [f64; 2];
const WHOLE_EDGE: [Span; 1] = [[0.0, 1.0]];

// core.hlr.KIND_*
const EDGE: i8 = 0;
const PROFILE: i8 = 1;
const CUT: i8 = 2;
const HIDDEN: i8 = 3;

struct Cap<'a> {
    p: &'a [[f64; 2]],
    q: &'a [[f64; 2]],
    abg: [f64; 3],
    lower: [f64; 2],
    upper: [f64; 2],
}

impl Cap<'_> {
    fn cover(
        &self,
        a: [f64; 3],
        b: [f64; 3],
        eps: f64,
        bounds: &mut Vec<f64>,
        out: &mut Vec<Span>,
    ) {
        out.clear();
        if (0..2).any(|i| a[i].max(b[i]) < self.lower[i] || a[i].min(b[i]) > self.upper[i]) {
            return;
        }
        let [x, y, az] = a;
        let [dx, dy] = [b[0] - x, b[1] - y];
        let [alpha, beta, gamma] = self.abg;
        let Some((lo, hi)) = interval_from_linear(
            az - (alpha * x + beta * y + gamma) - eps,
            (b[2] - az) - (alpha * dx + beta * dy),
        ) else {
            return;
        };
        let (lo, hi) = (lo.max(0.0), hi.min(1.0));
        if hi - lo <= T_EPS {
            return;
        }

        // Ring crossings split the interval into pieces of constant parity.
        bounds.clear();
        bounds.push(lo);
        for (&[px, py], &[qx, qy]) in self.p.iter().zip(self.q) {
            let (ex, ey) = (qx - px, qy - py);
            let (wx, wy) = (px - x, py - y);
            let denom = dx * ey - dy * ex;
            if denom.abs() > 1e-15 {
                let t = (wx * ey - wy * ex) / denom;
                let s = (wx * dy - wy * dx) / denom;
                if (0.0..=1.0).contains(&s) && lo < t && t < hi {
                    bounds.push(t);
                }
            }
        }
        bounds[1..].sort_unstable_by(f64::total_cmp);
        bounds.push(hi);
        for bound in bounds.windows(2) {
            let (start, end) = (bound[0], bound[1]);
            if end - start <= T_EPS {
                continue;
            }
            let mid = (start + end) * 0.5;
            if self.contains(x + mid * dx, y + mid * dy) {
                if let Some(last) = out.last_mut().filter(|last| start - last[1] <= T_EPS) {
                    last[1] = end;
                } else {
                    out.push([start, end]);
                }
            }
        }
    }

    fn contains(&self, x: f64, y: f64) -> bool {
        let mut inside = false;
        for (&[px, py], &[qx, qy]) in self.p.iter().zip(self.q) {
            if (py > y) != (qy > y) {
                inside ^= px + (qx - px) * (y - py) / (qy - py) > x;
            }
        }
        inside
    }
}

fn subtract(spans: &[Span], cover: &[Span], out: &mut Vec<Span>) {
    out.clear();
    if cover.is_empty() {
        out.extend_from_slice(spans);
        return;
    }
    for &[lo, hi] in spans {
        let mut cur = lo;
        for &[start, end] in cover {
            if end <= cur || start >= hi {
                continue;
            }
            if start - cur > T_EPS {
                out.push([cur, start.min(hi)]);
            }
            cur = cur.max(end);
            if cur >= hi {
                break;
            }
        }
        if hi - cur > T_EPS {
            out.push([cur, hi]);
        }
    }
}

type CapArrays<'py> = (
    PyReadonlyArray2<'py, f64>,
    PyReadonlyArray2<'py, f64>,
    [f64; 3],
    [f64; 2],
    [f64; 2],
);

type DrawingSpans<'py> = (
    Bound<'py, PyArray1<usize>>,
    Bound<'py, PyArray2<f64>>,
    Bound<'py, PyArray1<i8>>,
);

/// Convert the occluder's visible intervals into ordered drawing spans.
/// Rows before `hard_end` can display hidden lines. Rows from `cut_start`
/// are section chords. Cap coverage is removed from both line styles.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
pub(crate) fn drawing_spans<'py>(
    py: Python<'py>,
    a: PyReadonlyArray2<'py, f64>,
    b: PyReadonlyArray2<'py, f64>,
    offsets: PyReadonlyArray1<'py, i64>,
    spans: PyReadonlyArray2<'py, f64>,
    hard_end: usize,
    cut_start: usize,
    hidden: bool,
    caps: Vec<CapArrays<'py>>,
    cap_eps: f64,
) -> PyResult<DrawingSpans<'py>> {
    let rows = a.shape()[0];
    if a.shape() != [rows, 3] || b.shape() != [rows, 3] || spans.shape()[1] != 2
        || hard_end > cut_start || cut_start > rows
    {
        return Err(PyValueError::new_err("invalid drawing edge or span shape"));
    }
    let a = a.as_slice()?.as_chunks::<3>().0;
    let b = b.as_slice()?.as_chunks::<3>().0;
    let spans = spans.as_slice()?.as_chunks::<2>().0;
    let offsets = offsets.as_slice()?;
    if offsets.len() != rows + 1 || offsets.first() != Some(&0)
        || offsets.last() != Some(&(spans.len() as i64))
        || !offsets.windows(2).all(|pair| pair[0] <= pair[1])
    {
        return Err(PyValueError::new_err("invalid visible span offsets"));
    }
    let caps = caps.iter().map(|(p, q, abg, lower, upper)| {
        if p.shape()[1] != 2 || p.shape() != q.shape() {
            return Err(PyValueError::new_err("invalid section cap edge shape"));
        }
        Ok(Cap {
            p: p.as_slice()?.as_chunks::<2>().0,
            q: q.as_slice()?.as_chunks::<2>().0,
            abg: *abg,
            lower: *lower,
            upper: *upper,
        })
    }).collect::<PyResult<Vec<_>>>()?;

    let (source, intervals, kinds) = py.detach(|| {
        let mut source = Vec::with_capacity(spans.len());
        let mut intervals = Vec::with_capacity(spans.len() * 2);
        let mut kinds = Vec::with_capacity(spans.len());
        let mut visible = Vec::new();
        let mut invisible = Vec::new();
        let mut cover = Vec::new();
        let mut bounds = Vec::new();
        let mut scratch = Vec::new();
        for i in 0..rows {
            let base = &spans[offsets[i] as usize..offsets[i + 1] as usize];
            invisible.clear();
            if hidden && i < hard_end {
                subtract(&WHOLE_EDGE, base, &mut invisible);
            }
            visible.clear();
            let mut ink = base;
            for cap in &caps {
                if ink.is_empty() && invisible.is_empty() {
                    break;
                }
                cap.cover(a[i], b[i], cap_eps, &mut bounds, &mut cover);
                if !cover.is_empty() {
                    subtract(ink, &cover, &mut scratch);
                    std::mem::swap(&mut scratch, &mut visible);
                    ink = &visible;
                    subtract(&invisible, &cover, &mut scratch);
                    std::mem::swap(&mut scratch, &mut invisible);
                }
            }
            let kind = if i >= cut_start { CUT } else if i >= hard_end { PROFILE } else { EDGE };
            for (list, kind) in [(&invisible[..], HIDDEN), (ink, kind)] {
                for &[start, end] in list {
                    if end - start < 1e-9 {
                        continue;
                    }
                    source.push(i);
                    intervals.extend([start, end]);
                    kinds.push(kind);
                }
            }
        }
        (source, intervals, kinds)
    });
    let count = source.len();
    Ok((
        PyArray1::from_vec(py, source),
        PyArray1::from_vec(py, intervals).reshape([count, 2])?,
        PyArray1::from_vec(py, kinds),
    ))
}
