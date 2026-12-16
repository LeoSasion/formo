// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Host-independent intersection predicate shared by the pick index and
//! model queries. Dot accumulation is fixed for new native requests.
//! Array callers keep their calibrated order and fused-operation settings.
const DET_MIN: f64 = 1e-6;
const T_MIN: f64 = 1e-6;
/// The orders of the three products, as `(i, j, k)`: `i` and `j` are summed
/// first, `k` last.
const PERMS: [[usize; 3]; 6] = [
    [0, 1, 2],
    [0, 2, 1],
    [1, 0, 2],
    [1, 2, 0],
    [2, 0, 1],
    [2, 1, 0],
];

/// The dot product of `a` and `b` summed as `mode` says: `mode % 24 / 4`
/// picks the order (`PERMS`), `mode % 4` the fusing — 0: `(pi + pj) + pk`;
/// 1: `fma(ak, bk, pi + pj)`; 2: `fma(aj, bj, pi) + pk`;
/// 3: `fma(ak, bk, fma(aj, bj, pi))`, with `pi = ai * bi` rounded — and
/// from 24 on the sum starts from +0 as a SIMD or BLAS accumulator does,
/// which only turns a -0 result into +0 (NumPy's einsum here, 19-11).
#[inline(always)]
pub(crate) fn dot3(a: [f64; 3], b: [f64; 3], mode: u8) -> f64 {
    let [i, j, k] = PERMS[(mode % 24 / 4) as usize];
    let s = match mode % 4 {
        0 => (a[i] * b[i] + a[j] * b[j]) + a[k] * b[k],
        1 => a[k].mul_add(b[k], a[i] * b[i] + a[j] * b[j]),
        2 => a[j].mul_add(b[j], a[i] * b[i]) + a[k] * b[k],
        _ => a[k].mul_add(b[k], a[j].mul_add(b[j], a[i] * b[i])),
    };
    if mode >= 24 {
        s + 0.0
    } else {
        s
    }
}

/// `np.cross` of two 3-vectors, as NumPy computes it (one multiply each,
/// then the subtraction: never fused).
#[inline(always)]
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Return distance and membership. Non-hit distances are also observable in
/// the workbench array interface. Keep that calculation in the same order.
#[inline(always)]
pub(crate) fn intersect(
    o: [f64; 3],
    d: [f64; 3],
    v0: [f64; 3],
    e1: [f64; 3],
    e2: [f64; 3],
    [es, mm, sq]: [u8; 3],
    dnorm: f64,
) -> (f64, bool) {
    let p = cross(d, e2);
    let det = dot3(e1, p, es);
    let mut ok = det.abs() > DET_MIN;
    if !ok && det != 0.0 {
        // The small-det reading of #1294: against the triangle's size.
        let c = cross(e1, e2);
        let scale = dot3(c, c, sq).sqrt() * dnorm;
        ok = det.abs() > DET_MIN * scale;
    }
    let inv = if ok { 1.0 / det } else { 0.0 };
    let s = [o[0] - v0[0], o[1] - v0[1], o[2] - v0[2]];
    let u = dot3(s, p, es) * inv;
    let q = cross(s, e1);
    let v = dot3(q, d, mm) * inv;
    let t = dot3(e2, q, es) * inv;
    let hit = ok && (0.0..=1.0).contains(&u) && v >= 0.0 && u + v <= 1.0 && t > T_MIN;
    (t, hit)
}
