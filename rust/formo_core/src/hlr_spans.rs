// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Visible, hidden and section-cut spans in drawing order.

use std::collections::hash_map::Entry;

use numpy::{
    PyArray1, PyArray2, PyArray3, PyArrayMethods, PyReadonlyArray1, PyReadonlyArray2,
    PyReadonlyArray3, PyUntypedArrayMethods,
};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use rayon::prelude::*;

use crate::hlr::{interval_from_linear, T_EPS};
use crate::hlr_merge::LineMap;

type Span = [f64; 2];
const WHOLE_EDGE: [Span; 1] = [[0.0, 1.0]];
const ROWS_PER_CHUNK: usize = 2048;
const PARALLEL_CAP_WORK: usize = 8_000_000;

// core.hlr.KIND_*
const EDGE: i8 = 0;
const PROFILE: i8 = 1;
const CUT: i8 = 2;
const HIDDEN: i8 = 3;

struct CapEdge {
    px: f64,
    py: f64,
    qy: f64,
    ex: f64,
    ey: f64,
}

impl CapEdge {
    fn crosses_ray(&self, x: f64, y: f64) -> bool {
        (self.py > y) != (self.qy > y)
            && self.px + self.ex * (y - self.py) / self.ey > x
    }
}

struct YBins {
    lower: f64,
    scale: f64,
    cells: Vec<Vec<usize>>,
}

impl YBins {
    fn new(edges: &[CapEdge]) -> Option<Self> {
        let count = edges.len().div_ceil(16).min(64);
        if count < 2 || edges.iter().any(|e| !e.py.is_finite() || !e.qy.is_finite()) {
            return None;
        }
        let lower = edges.iter().fold(f64::INFINITY, |y, e| y.min(e.py.min(e.qy)));
        let upper = edges.iter().fold(f64::NEG_INFINITY, |y, e| y.max(e.py.max(e.qy)));
        let scale = count as f64 / (upper - lower);
        if !scale.is_finite() || scale <= 0.0 {
            return None;
        }
        let mut bins = Self { lower, scale, cells: vec![Vec::new(); count] };
        let mut entries_left = edges.len().saturating_mul(4);
        for (i, edge) in edges.iter().enumerate() {
            if edge.py != edge.qy {
                let lo = bins.cell(edge.py.min(edge.qy));
                let hi = bins.cell(edge.py.max(edge.qy));
                // Long edges in many buckets can cost more than scanning.
                entries_left = entries_left.checked_sub(hi - lo + 1)?;
                for cell in &mut bins.cells[lo..=hi] {
                    cell.push(i);
                }
            }
        }
        Some(bins)
    }

    fn cell(&self, y: f64) -> usize {
        (((y - self.lower) * self.scale) as usize).min(self.cells.len() - 1)
    }
}

struct Cap {
    edges: Vec<CapEdge>,
    bins: Option<YBins>,
    abg: [f64; 3],
    lower: [f64; 2],
    upper: [f64; 2],
}

impl Cap {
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
        for &CapEdge { px, py, ex, ey, .. } in &self.edges {
            let (wx, wy) = (px - x, py - y);
            let denom = dx * ey - dy * ex;
            if denom.abs() > 1e-15 {
                let s = (wx * dy - wy * dx) / denom;
                if (0.0..=1.0).contains(&s) {
                    let t = (wx * ey - wy * ex) / denom;
                    if lo < t && t < hi {
                        bounds.push(t);
                    }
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
        // A horizontal ray can only cross edges spanning its Y coordinate.
        if let Some(bins) = &self.bins {
            for &i in &bins.cells[bins.cell(y)] {
                inside ^= self.edges[i].crosses_ray(x, y);
            }
        } else {
            for edge in &self.edges {
                inside ^= edge.crosses_ray(x, y);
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
        let p = p.as_slice()?.as_chunks::<2>().0;
        let q = q.as_slice()?.as_chunks::<2>().0;
        let edges: Vec<_> = p.iter().zip(q).map(|(&[px, py], &[qx, qy])| {
            CapEdge { px, py, qy, ex: qx - px, ey: qy - py }
        }).collect();
        let bins = YBins::new(&edges);
        Ok(Cap { edges, bins, abg: *abg, lower: *lower, upper: *upper })
    }).collect::<PyResult<Vec<_>>>()?;

    let draw_rows = |first: usize, last: usize| {
        let expected = (offsets[last] - offsets[first]) as usize;
        let mut source = Vec::with_capacity(expected);
        let mut intervals = Vec::with_capacity(expected * 2);
        let mut kinds = Vec::with_capacity(expected);
        let mut visible = Vec::new();
        let mut invisible = Vec::new();
        let mut cover = Vec::new();
        let mut bounds = Vec::new();
        let mut scratch = Vec::new();
        for i in first..last {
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
    };

    let (source, intervals, kinds) = py.detach(|| {
        let ring_edges: usize = caps.iter().map(|cap| cap.edges.len()).sum();
        if rows < 4 * ROWS_PER_CHUNK || rows.saturating_mul(ring_edges) < PARALLEL_CAP_WORK
            || rayon::current_num_threads() == 1
        {
            return draw_rows(0, rows);
        }

        // Every row owns its intervals. Collect indexed chunks in row order.
        let chunks: Vec<_> = (0..rows.div_ceil(ROWS_PER_CHUNK))
            .into_par_iter()
            .map(|i| {
                let start = i * ROWS_PER_CHUNK;
                draw_rows(start, (start + ROWS_PER_CHUNK).min(rows))
            })
            .collect();
        let count = chunks.iter().map(|(source, _, _)| source.len()).sum();
        let mut source = Vec::with_capacity(count);
        let mut intervals = Vec::with_capacity(count * 2);
        let mut kinds = Vec::with_capacity(count);
        for (mut rows, mut spans, mut styles) in chunks {
            source.append(&mut rows);
            intervals.append(&mut spans);
            kinds.append(&mut styles);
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

type DrawingGeometry<'py> = (
    Bound<'py, PyArray2<f64>>,
    Bound<'py, PyArray3<f64>>,
    Bound<'py, PyArray1<usize>>,
    Bound<'py, PyArray1<i8>>,
);

type ProfileProbes<'py> = (
    Bound<'py, PyArray1<usize>>,
    Bound<'py, PyArray2<f64>>,
    Bound<'py, PyArray2<f64>>,
    Bound<'py, PyArray1<f64>>,
);

/// Interpolate kept spans in both coordinate spaces and pack profile probes.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
pub(crate) fn segment_geometry<'py>(
    py: Python<'py>,
    a: PyReadonlyArray2<'py, f64>,
    b: PyReadonlyArray2<'py, f64>,
    edges: PyReadonlyArray3<'py, f64>,
    rows: PyReadonlyArray1<'py, usize>,
    intervals: PyReadonlyArray2<'py, f64>,
    kinds: PyReadonlyArray1<'py, i8>,
    zero_len: f64,
    profile_delta: Option<f64>,
) -> PyResult<(DrawingGeometry<'py>, Option<ProfileProbes<'py>>)> {
    let count = a.shape()[0];
    let rows = rows.as_slice()?;
    let kinds = kinds.as_slice()?;
    let n = rows.len();
    if a.shape() != [count, 3] || b.shape() != [count, 3] || edges.shape() != [count, 2, 3]
        || intervals.shape() != [n, 2] || kinds.len() != n || rows.iter().any(|&row| row >= count)
    {
        return Err(PyValueError::new_err("invalid drawing geometry arrays"));
    }
    let a = a.as_slice()?.as_chunks::<3>().0;
    let b = b.as_slice()?.as_chunks::<3>().0;
    let edges = edges.as_slice()?.as_chunks::<6>().0;
    let intervals = intervals.as_slice()?.as_chunks::<2>().0;
    let mut segs = Vec::with_capacity(n * 4);
    let mut world = Vec::with_capacity(n * 6);
    let mut kept = Vec::with_capacity(n);
    let mut styles = Vec::with_capacity(n);
    let mut probes = Vec::new();
    let mut mid = Vec::new();
    let mut normal = Vec::new();
    let mut depth = Vec::new();
    let hypot = py.import("math")?.getattr("hypot")?;
    let mut lengths = LineMap::default();

    for ((&row, &[lo, hi]), &kind) in rows.iter().zip(intervals).zip(kinds) {
        let [ax, ay, az] = a[row];
        let [bx, by, bz] = b[row];
        let (vx, vy) = (bx - ax, by - ay);
        let (px, py) = (ax + lo * vx, ay + lo * vy);
        let (qx, qy) = (ax + hi * vx, ay + hi * vy);
        let (dx, dy) = (qx - px, qy - py);
        // Python's scalar length defines the short-line and outline cutoffs.
        let length: f64 = match lengths.entry((dx.to_bits(), dy.to_bits())) {
            Entry::Occupied(entry) => *entry.get(),
            Entry::Vacant(entry) => *entry.insert(hypot.call1((dx, dy))?.extract()?),
        };
        if length < zero_len {
            continue;
        }
        if let Some(delta) = profile_delta.filter(|_| kind == EDGE && length > 1e-12) {
            probes.push(kept.len());
            mid.extend([(px + qx) * 0.5, (py + qy) * 0.5]);
            normal.extend([(-dy / length) * delta, (dx / length) * delta]);
            depth.push(az + ((lo + hi) * 0.5) * (bz - az));
        }
        segs.extend([px, py, qx, qy]);
        let edge = &edges[row];
        for t in [lo, hi] {
            world.extend(std::array::from_fn::<_, 3, _>(|i| {
                edge[i] + t * (edge[i + 3] - edge[i])
            }));
        }
        kept.push(row);
        styles.push(kind);
    }

    let size = kept.len();
    let geometry = (
        PyArray1::from_vec(py, segs).reshape([size, 4])?,
        PyArray1::from_vec(py, world).reshape([size, 2, 3])?,
        PyArray1::from_vec(py, kept),
        PyArray1::from_vec(py, styles),
    );
    let size = probes.len();
    let probes = if size == 0 {
        None
    } else {
        Some((
            PyArray1::from_vec(py, probes),
            PyArray1::from_vec(py, mid).reshape([size, 2])?,
            PyArray1::from_vec(py, normal).reshape([size, 2])?,
            PyArray1::from_vec(py, depth),
        ))
    };
    Ok((geometry, probes))
}
