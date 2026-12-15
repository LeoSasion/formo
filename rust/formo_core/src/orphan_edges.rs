// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Select loose collinear edges, then return the stretches to reinsert.
//! No graph mutation occurs while scanning. Original mesh order decides
//! which loose line survives and which nearby corner wins a distance tie.

use crate::boxes::Box3;
use crate::facegeom::{self, Hypot, V3};
use crate::instances::PlaceBvh;
use numpy::{PyReadonlyArray2, PyUntypedArrayMethods};
use pyo3::exceptions::{PyIndexError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyList;
use std::cmp::Ordering;
use std::collections::HashSet;

/// Python's min and max keep their *first* operand on ties and unordered
/// comparisons. This matters for a NaN on one side of the pair.
fn space_meets((al, ah): Box3, (bl, bh): Box3) -> bool {
    (0..3).all(|k| {
        let upper = if bh[k] < ah[k] { bh[k] } else { ah[k] };
        let lower = if bl[k] > al[k] { bl[k] } else { al[k] };
        upper - lower > 1e-6
    })
}

#[pyclass(frozen)]
pub(crate) struct MeetingBoxes {
    bounds: Vec<Box3>,
    index: PlaceBvh,
}

impl MeetingBoxes {
    fn build(bounds: Vec<Box3>) -> PyResult<Self> {
        if bounds.len() > u32::MAX as usize {
            return Err(PyValueError::new_err("Too many boxes"));
        }
        let index =
            PlaceBvh::from_boxes(bounds.iter().enumerate().map(|(i, &(lo, hi))| (i, lo, hi)));
        Ok(Self { bounds, index })
    }

    fn find(&self, i: usize, rows: &mut Vec<usize>) {
        let (low, high) = self.bounds[i];
        let touches =
            |lo: [f64; 3], hi: [f64; 3]| (0..3).all(|k| hi[k] >= low[k] && lo[k] <= high[k]);
        rows.clear();
        self.index.visit(touches, |j| {
            let (lo, hi) = self.bounds[j];
            if touches(lo, hi) {
                rows.push(j);
            }
            true
        });
        rows.sort_unstable();
    }
}

#[pymethods]
impl MeetingBoxes {
    #[new]
    fn new(low: PyReadonlyArray2<'_, f64>, high: PyReadonlyArray2<'_, f64>) -> PyResult<Self> {
        if !low.is_aligned() || !high.is_aligned() {
            return Err(PyValueError::new_err("Expected aligned 3D boxes"));
        }
        let (a, b) = (low.as_array(), high.as_array());
        if a.ncols() != 3 || a.dim() != b.dim() {
            return Err(PyValueError::new_err("Expected matching 3D boxes"));
        }
        Self::build(
            a.outer_iter()
                .zip(b.outer_iter())
                .map(|(a, b)| ([a[0], a[1], a[2]], [b[0], b[1], b[2]]))
                .collect(),
        )
    }

    /// Build the same placement tree over consecutive outer-loop corners.
    /// First-operand ties and NaNs must match the per-room bounds reader.
    #[staticmethod]
    fn from_outer_rows(points: PyReadonlyArray2<'_, f32>, ends: Vec<usize>) -> PyResult<Self> {
        if points.shape()[1] != 3 || !points.is_aligned() || !points.is_c_contiguous() {
            return Err(PyValueError::new_err("Expected packed XYZ rows"));
        }
        let (values, _) = points.as_slice()?.as_chunks::<3>();
        let mut boxes = Vec::with_capacity(ends.len());
        let mut start = 0;
        for end in ends {
            if end <= start || end > values.len() {
                return Err(PyValueError::new_err("Expected non-empty room ranges"));
            }
            let mut bounds = [values[start].map(f64::from); 2];
            for &point in &values[start + 1..end] {
                crate::include_position(&mut bounds, point.map(f64::from));
            }
            boxes.push((bounds[0], bounds[1]));
            start = end;
        }
        if start != values.len() {
            return Err(PyValueError::new_err("Expected all room corners"));
        }
        Self::build(boxes)
    }

    /// Stable report order, with at most one room's candidates in memory.
    fn rooms_after(&self, i: usize) -> PyResult<Vec<usize>> {
        let Some(&a) = self.bounds.get(i) else {
            return Err(PyIndexError::new_err("list index out of range"));
        };
        let mut rows = Vec::new();
        self.index.visit(
            |lo, hi| space_meets(a, (lo, hi)),
            |j| {
                if j > i && space_meets(a, self.bounds[j]) {
                    rows.push(j);
                }
                true
            },
        );
        rows.sort_unstable();
        Ok(rows)
    }

    /// Preserve custom numbers, comparison direction and exceptions when
    /// the two boxes were read from a live extension rather than a snapshot.
    #[staticmethod]
    fn room_pair(
        first: (Bound<'_, PyAny>, Bound<'_, PyAny>),
        second: (Bound<'_, PyAny>, Bound<'_, PyAny>),
    ) -> PyResult<bool> {
        let (al, ah) = first;
        let (bl, bh) = second;
        for k in 0..3 {
            let (a, b) = (ah.get_item(k)?, bh.get_item(k)?);
            let upper = if b.lt(&a)? { b } else { a };
            let (a, b) = (al.get_item(k)?, bl.get_item(k)?);
            let lower = if b.gt(&a)? { b } else { a };
            if !upper.sub(lower)?.gt(1e-6)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn __call__(&self, i: isize) -> PyResult<Vec<usize>> {
        let i = if i < 0 {
            self.bounds.len() as isize + i
        } else {
            i
        };
        if i < 0 || i as usize >= self.bounds.len() {
            return Err(PyIndexError::new_err("list index out of range"));
        }
        let mut out = Vec::new();
        self.find(i as usize, &mut out);
        Ok(out)
    }
}

type Point = (f32, f32, f32);
type Line = (V3, V3);
type Segment = (Point, Point);
type Trim = (usize, Vec<Segment>);

fn coords(V3(x, y, z): V3) -> Point {
    (x, y, z)
}
fn vector((x, y, z): Point) -> V3 {
    V3(x, y, z)
}

/// Unknown Qt builds supply only platform-specific arithmetic. Candidate
/// ordering, thresholds, merging and endpoint retention are always native.
enum Metric<'a, 'py> {
    Known(Hypot),
    Qt(&'a Bound<'py, PyAny>),
}

impl Metric<'_, '_> {
    fn length(&self, v: V3) -> PyResult<f32> {
        match self {
            Self::Known(h) => Ok(facegeom::length(v, *h)),
            Self::Qt(ty) => ty.call1(coords(v))?.call_method0("length")?.extract(),
        }
    }
    fn unit(&self, v: V3, len: f32) -> PyResult<V3> {
        match self {
            Self::Known(_) => Ok(facegeom::normalized_with_length(v, len)),
            Self::Qt(ty) => ty
                .call1(coords(v))?
                .call_method0("normalized")?
                .call_method0("toTuple")?
                .extract()
                .map(vector),
        }
    }
    fn dot(&self, a: V3, b: V3) -> PyResult<f32> {
        match self {
            Self::Known(h) => Ok(a.dot(b, *h)),
            Self::Qt(ty) => ty
                .call_method1("dotProduct", (ty.call1(coords(a))?, ty.call1(coords(b))?))?
                .extract(),
        }
    }
    fn cross(&self, a: V3, b: V3) -> PyResult<V3> {
        match self {
            Self::Known(h) => Ok(a.cross(b, *h)),
            Self::Qt(ty) => ty
                .call_method1("crossProduct", (ty.call1(coords(a))?, ty.call1(coords(b))?))?
                .call_method0("toTuple")?
                .extract()
                .map(vector),
        }
    }
    fn squared(&self, v: V3) -> PyResult<f32> {
        match self {
            Self::Known(h) => Ok(v.dot(v, *h)),
            Self::Qt(ty) => ty
                .call1(coords(v))?
                .call_method0("lengthSquared")?
                .extract(),
        }
    }
}

/// QVector3D stores and projects in f32. Python subtracts the returned
/// projections and compares them to the design tolerances in f64.
fn overlapping((a, b): Line, (c, d): Line, tol: f64, q: &Metric<'_, '_>) -> PyResult<bool> {
    let d1 = b.sub(a);
    let d2 = d.sub(c);
    let l1 = q.length(d1)?;
    let l2 = q.length(d2)?;
    if f64::from(l1) < 1e-9 || f64::from(l2) < 1e-9 {
        return Ok(false);
    }
    let u = q.unit(d2, l2)?;
    let cross = q.cross(q.unit(d1, l1)?, u)?;
    if f64::from(q.length(cross)?) > 1e-4 {
        return Ok(false);
    }
    let rel = a.sub(c);
    let ta = q.dot(rel, u)?;
    if f64::from(q.length(rel.sub(u.mul(ta)))?) > tol {
        return Ok(false);
    }
    let tb = q.dot(b.sub(c), u)?;
    let (lo, hi) = if tb < ta { (tb, ta) } else { (ta, tb) };
    Ok(f64::from(if l2 < hi { l2 } else { hi }) - f64::from(if lo < 0. { 0. } else { lo }) > 1e-4)
}

fn bare((a, b): Line, cover: &[Line], tol: f64, q: &Metric<'_, '_>) -> PyResult<Vec<Segment>> {
    let delta = b.sub(a);
    let length = q.length(delta)?;
    let u = delta.div(length);
    let mut spans = Vec::with_capacity(cover.len());
    for &(c, d) in cover {
        let s = q.dot(c.sub(a), u)?;
        let t = q.dot(d.sub(a), u)?;
        spans.push(if t < s { (t, s) } else { (s, t) });
    }
    // Float comparisons on equal starts defer to the ends. Preserve the
    // first occurrence on ties as in Python's stable list sort.
    spans.sort_by(|x, y| x.partial_cmp(y).unwrap_or(Ordering::Equal));
    let point = |t: f32| -> PyResult<V3> {
        let p = a.add(u.mul(t));
        let mut best = None;
        for &corner in cover.iter().flat_map(|(c, d)| [c, d]) {
            let squared = q.squared(corner.sub(p))?;
            if best.is_none_or(|(distance, _)| squared < distance) {
                best = Some((squared, corner));
            }
        }
        if let Some((_, corner)) = best {
            if f64::from(q.length(corner.sub(p))?) <= tol {
                return Ok(corner);
            }
        }
        Ok(p)
    };
    let mut out = Vec::new();
    let mut at = 0_f32;
    for (lo, hi) in spans.into_iter().chain([(length, length)]) {
        if f64::from(lo) - f64::from(at) > tol {
            let p = if at <= 0. { a } else { point(at)? };
            let end = if lo >= length { b } else { point(lo)? };
            if f64::from(q.length(end.sub(p))?) > tol {
                out.push((coords(p), coords(end)))
            }
        }
        if hi > at {
            at = hi;
        }
    }
    Ok(out)
}

fn bounds((a, b): Line, tol: f64) -> Box3 {
    let mut low = [0.; 3];
    let mut high = [0.; 3];
    for (k, (x, y)) in [(a.0, b.0), (a.1, b.1), (a.2, b.2)].into_iter().enumerate() {
        if x.is_nan() || y.is_nan() {
            low[k] = f64::NAN;
            high[k] = f64::NAN;
        } else {
            low[k] = f64::from(x.min(y)) - tol;
            high[k] = f64::from(x.max(y)) + tol;
        }
    }
    (low, high)
}

fn plan(
    lines: &[Line],
    ids: &[usize],
    loose: &[usize],
    tol: f64,
    metric: &Metric<'_, '_>,
) -> PyResult<Vec<Trim>> {
    let index = MeetingBoxes::build(lines.iter().map(|&e| bounds(e, tol)).collect())?;
    let mut gone = HashSet::new();
    let mut candidates = Vec::new();
    let mut cover = Vec::new();
    let mut out = Vec::new();
    for &i in loose {
        cover.clear();
        index.find(i, &mut candidates);
        for &j in &candidates {
            if ids[j] != ids[i]
                && !gone.contains(&ids[j])
                && overlapping(lines[i], lines[j], tol, metric)?
            {
                cover.push(lines[j])
            }
        }
        if !cover.is_empty() {
            out.push((i, bare(lines[i], &cover, tol, metric)?));
            gone.insert(ids[i]);
        }
    }
    Ok(out)
}

#[pyfunction(signature=(segments, owners, loose, tol, hypot=None, *, qt_vector=None, check_extremes=None))]
#[expect(
    clippy::too_many_arguments,
    reason = "separate immutable inputs and host arithmetic callbacks"
)]
pub(crate) fn orphan_trims(
    py: Python<'_>,
    segments: Vec<Segment>,
    owners: &Bound<'_, PyList>,
    loose: Vec<usize>,
    tol: f64,
    hypot: Option<&str>,
    qt_vector: Option<&Bound<'_, PyAny>>,
    check_extremes: Option<&Bound<'_, PyAny>>,
) -> PyResult<Vec<Trim>> {
    if owners.len() != segments.len() || loose.iter().any(|&i| i >= segments.len()) {
        return Err(PyValueError::new_err(
            "Expected an identity per edge and valid loose indices",
        ));
    }
    if !tol.is_finite() || tol < 0. {
        return Err(PyValueError::new_err(
            "Expected a finite nonnegative tolerance",
        ));
    }
    if let Some(check) = check_extremes {
        let limit = (1_u64 << 63) as f64 * 1e-6 - tol;
        let within = |(x, y, z): Point| [x, y, z].iter().all(|&c| f64::from(c).abs() < limit);
        if segments.iter().any(|&(a, b)| !within(a) || !within(b)) {
            check.call1((segments.clone(),))?;
        }
    }
    // The caller owns the list throughout the query. Only integer identities
    // pass into the detached computation, never Python object references.
    let ids: Vec<_> = owners.iter().map(|e| e.as_ptr() as usize).collect();
    let lines: Vec<_> = segments
        .into_iter()
        .map(|(a, b)| (vector(a), vector(b)))
        .collect();
    if let Some(h) = hypot.map(crate::hypot_of).transpose()? {
        return py.detach(|| plan(&lines, &ids, &loose, tol, &Metric::Known(h)));
    }
    let ty = qt_vector.ok_or_else(|| PyValueError::new_err("Expected Qt vector arithmetic"))?;
    plan(&lines, &ids, &loose, tol, &Metric::Qt(ty))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32) -> V3 {
        V3(x, 0., 0.)
    }

    #[test]
    fn flags_follow_only_uncovered_segments_and_order_matters() -> PyResult<()> {
        let edges = [(at(10.), at(0.)), (at(8.), at(5.)), (at(4.), at(1.))];
        for h in [Hypot::Msvc, Hypot::LibStdCxx, Hypot::LibCxx] {
            let pieces = plan(&edges, &[0, 1, 2], &[0, 1, 2], 1e-3, &Metric::Known(h))?;
            assert_eq!(
                pieces,
                vec![(
                    0,
                    vec![
                        ((10., 0., 0.), (8., 0., 0.)),
                        ((5., 0., 0.), (4., 0., 0.)),
                        ((1., 0., 0.), (0., 0., 0.))
                    ]
                )]
            );
        }
        let repeated = [(at(1.), at(0.)); 2];
        let q = Metric::Known(Hypot::Msvc);
        assert!(plan(&repeated, &[2, 2], &[0, 1], 1e-3, &q)?.is_empty());
        assert_eq!(
            plan(&repeated, &[2, 3], &[0, 1], 1e-3, &q)?,
            vec![(0, vec![])]
        );
        Ok(())
    }

    #[test]
    fn candidates_are_in_document_order_with_exact_boundary_contacts() -> PyResult<()> {
        let mut boxes = vec![([0.; 3], [1.; 3]), ([1.; 3], [3.; 3]), ([4.; 3], [5.; 3])];
        boxes.extend((0..100).map(|i| ([i as f64; 3], [i as f64 + 0.5; 3])));
        let index = MeetingBoxes::build(boxes)?;
        assert_eq!(index.__call__(0)?, vec![0, 1, 3, 4]);
        assert_eq!(index.__call__(-1)?, vec![102]);
        Ok(())
    }
}
