// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.

use crate::facegeom::{length, normalized, Hypot, V3};
use crate::hypot_of;
use numpy::PyReadonlyArray1;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use rayon::prelude::*;

type Rings = Vec<Vec<[f64; 2]>>;
type ProjectedLine = [f64; 4];
type Interval = (f64, f64);
type Segment = ([f32; 3], [f32; 3]);
type Face = (usize, [f32; 3], f64, [f32; 3], [f32; 3], Rings);

fn intervals(rings: &Rings, [ox, oy, dx, dy]: ProjectedLine) -> Vec<f64> {
    let mut hits = Vec::new();
    let side = |[x, y]: [f64; 2]| (x - ox) * dy - (y - oy) * dx;
    let den = dx * dx + dy * dy;
    for ring in rings {
        let Some(&first) = ring.first() else { continue; };
        let mut prev = first;
        let mut sa = side(first);
        for next in ring[1..].iter().copied().chain([first]) {
            let sb = side(next);
            // A point on the line is on its positive side. This is the
            // half-open convention for vertices and coincident edges.
            if (sa >= 0.0) != (sb >= 0.0) {
                let k = sa / (sa - sb);
                let px = prev[0] + (next[0] - prev[0]) * k;
                let py = prev[1] + (next[1] - prev[1]) * k;
                hits.push(((px - ox) * dx + (py - oy) * dy) / den);
            }
            prev = next;
            sa = sb;
        }
    }
    hits.sort_by(|a, b| if a == b { std::cmp::Ordering::Equal } else { a.total_cmp(b) });
    hits
}

fn clip(a: &Rings, b: &Rings, pa: ProjectedLine, pb: ProjectedLine) -> Vec<Interval> {
    let xs = intervals(a, pa);
    let ys = intervals(b, pb);
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i + 1 < xs.len() && j + 1 < ys.len() {
        // Keep the first value at ties, including the sign of zero, like
        // Python's max/min on the two endpoint parameters.
        let lo = if ys[j] > xs[i] { ys[j] } else { xs[i] };
        let hi = if ys[j + 1] < xs[i + 1] { ys[j + 1] } else { xs[i + 1] };
        if hi > lo {
            out.push((lo, hi));
        }
        if xs[i + 1] < ys[j + 1] { i += 2; } else { j += 2; }
    }
    out
}

fn cross(a: &Face, b: &Face, h: Hypot, min_len: f64, out: &mut Vec<Segment>) {
    let (id_a, normal_a, d1, u_a, v_a, rings_a) = a;
    let (id_b, normal_b, d2, u_b, v_b, rings_b) = b;
    if id_a == id_b {
        return;
    }
    let to_v3 = |[x, y, z]: [f32; 3]| V3(x, y, z);
    let (n1, n2) = (to_v3(*normal_a), to_v3(*normal_b));
    let direction = n1.cross(n2, h);
    if (length(direction, h) as f64) < 1e-9 {
        return;
    }
    let direction = normalized(direction, h);
    let c = n1.dot(n2, h) as f64;
    let den = 1.0 - c * c;
    if den < 1e-12 {
        return;
    }
    let k1 = (d1 - d2 * c) / den;
    let k2 = (d2 - d1 * c) / den;
    let origin = n1.mul(k1 as f32).add(n2.mul(k2 as f32));
    let project = |u, v| {
        let (u, v) = (to_v3(u), to_v3(v));
        [origin.dot(u, h) as f64, origin.dot(v, h) as f64,
         direction.dot(u, h) as f64, direction.dot(v, h) as f64]
    };
    let to_array = |V3(x, y, z)| [x, y, z];
    for (t0, t1) in clip(rings_a, rings_b, project(*u_a, *v_a), project(*u_b, *v_b)) {
        let p = origin.add(direction.mul(t0 as f32));
        let q = origin.add(direction.mul(t1 as f32));
        if (length(q.sub(p), h) as f64) > min_len {
            out.push((to_array(p), to_array(q)));
        }
    }
}

/// Check candidate pairs in box-query order. Indexed chunks preserve
/// that order even when large batches run in parallel.
#[pyfunction]
#[pyo3(signature = (a, b, rows_a, rows_b, hypot, min_len))]
pub fn face_crossings(
    py: Python<'_>, a: Vec<Face>, b: Option<Vec<Face>>,
    rows_a: PyReadonlyArray1<'_, i64>, rows_b: PyReadonlyArray1<'_, i64>,
    hypot: &str, min_len: f64,
) -> PyResult<Vec<Segment>> {
    let b = b.as_deref().unwrap_or(&a);
    let ia = rows_a.as_slice()?;
    let ib = rows_b.as_slice()?;
    if ia.len() != ib.len() || ia.iter().any(|&i| i as usize >= a.len())
        || ib.iter().any(|&i| i as usize >= b.len())
    {
        return Err(PyValueError::new_err("Invalid face crossing rows"));
    }
    let h = hypot_of(hypot)?;
    Ok(py.detach(|| {
        let run = |left: &[i64], right: &[i64]| {
            let mut out = Vec::new();
            for (&i, &j) in left.iter().zip(right) {
                cross(&a[i as usize], &b[j as usize], h, min_len, &mut out);
            }
            out
        };
        if ia.len() < 1024 {
            return run(ia, ib);
        }
        ia.par_chunks(256).zip(ib.par_chunks(256))
            .map(|(left, right)| run(left, right)).collect::<Vec<_>>()
            .into_iter().flatten().collect()
    }))
}

/// When Qt's vector arithmetic is unrecognized, Qt supplies the
/// projected line. The same clipping kernel still handles both rings.
#[pyfunction]
pub fn clip_projected_crossings(
    py: Python<'_>, rings: Vec<Rings>, pairs: Vec<(usize, usize, ProjectedLine, ProjectedLine)>,
) -> PyResult<Vec<Vec<Interval>>> {
    if pairs.iter().any(|(i, j, _, _)| *i >= rings.len() || *j >= rings.len()) {
        return Err(PyValueError::new_err("Invalid projected crossing rows"));
    }
    Ok(py.detach(|| pairs.into_iter().map(|(a, b, pa, pb)| clip(&rings[a], &rings[b], pa, pb)).collect()))
}
