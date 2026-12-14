// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.

use numpy::{PyArrayMethods, PyReadonlyArray2, PyUntypedArrayMethods};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use std::collections::{HashMap, HashSet};

pub(crate) type Key = [u64; 3];
pub(crate) type Segment = (Key, Key);

/// Outer-loop segment incidence for the erase cascade, in mesh face order.
#[pyclass]
pub struct SegmentFaces {
    buckets: HashMap<Segment, Vec<usize>>,
    scale: f64,
}

#[pymethods]
impl SegmentFaces {
    #[new]
    #[pyo3(signature = (corners, starts, decimals, *, removed=None))]
    fn new(py: Python<'_>, corners: PyReadonlyArray2<'_, f32>, starts: Vec<usize>,
           decimals: u32, removed: Option<Vec<usize>>) -> PyResult<Self> {
        let corners = aligned(corners)?;
        let corners = corners.as_array();
        validate_loops(corners.dim(), &starts)?;
        let scale = decimal_scale(decimals)?;
        // Apply the same stable compaction as Mesh.remove_face_rows. Reuse
        // the original corner matrix, including its original loop offsets.
        let mut skip = Vec::new();
        let mut retained = corners.nrows();
        if let Some(rows) = removed {
            skip.resize(starts.len() - 1, false);
            for row in rows {
                let flag = skip.get_mut(row)
                    .ok_or_else(|| PyValueError::new_err("invalid removed face row"))?;
                if !*flag {
                    retained -= starts[row + 1] - starts[row];
                    *flag = true;
                }
            }
        }
        Ok(py.detach(|| {
            // Most interior segments are visited by two faces.
            let mut index = Self { buckets: HashMap::with_capacity(retained / 2), scale };
            let mut face = 0;
            for (row, span) in starts.windows(2).enumerate() {
                if skip.get(row) == Some(&true) {
                    continue;
                }
                index.add(face, (span[0]..span[1]).map(|i| {
                    [corners[[i, 0]], corners[[i, 1]], corners[[i, 2]]]
                }));
                face += 1;
            }
            index
        }))
    }

    fn insert(&mut self, face: usize, corners: Vec<[f32; 3]>) {
        self.add(face, corners.into_iter());
    }

    fn faces(&self, a: [f32; 3], b: [f32; 3]) -> Vec<usize> {
        segment(point_key(a, self.scale), point_key(b, self.scale)).and_then(|k| self.buckets.get(&k))
            .cloned().unwrap_or_default()
    }
}

impl SegmentFaces {
    fn add(&mut self, face: usize, mut corners: impl Iterator<Item = [f32; 3]>) {
        let Some(first) = corners.next() else { return; };
        let first = point_key(first, self.scale);
        let mut previous = first;
        for current in corners {
            let current = point_key(current, self.scale);
            if let Some(edge) = segment(previous, current) {
                self.buckets.entry(edge).or_default().push(face);
            }
            previous = current;
        }
        if let Some(edge) = segment(previous, first) {
            self.buckets.entry(edge).or_default().push(face);
        }
    }
}

/// A saved selection lives through undo and redo. Equal loop keys consume
/// distinct mesh occurrences, in request order, on each resolution.
#[pyclass(frozen)]
pub struct EraseFaceQuery {
    first: HashMap<Vec<Key>, usize>,
    next: Vec<usize>,
    scale: f64,
}

#[pymethods]
impl EraseFaceQuery {
    #[new]
    fn new(py: Python<'_>, requested: Vec<Vec<[f32; 3]>>, decimals: u32) -> PyResult<Self> {
        let scale = decimal_scale(decimals)?;
        Ok(py.detach(|| Self::build(requested, scale)))
    }

    fn resolve(&self, py: Python<'_>, corners: PyReadonlyArray2<'_, f32>, starts: Vec<usize>)
        -> PyResult<Vec<Option<usize>>> {
        let corners = aligned(corners)?;
        let corners = corners.as_array();
        validate_loops(corners.dim(), &starts)?;
        Ok(py.detach(|| self.match_rows(corners, &starts)))
    }
}

impl EraseFaceQuery {
    fn build(requested: Vec<Vec<[f32; 3]>>, scale: f64) -> Self {
        let n = requested.len();
        let mut first = HashMap::with_capacity(n);
        // The request count is the end of each list. Reverse insertion
        // makes the earliest requested occurrence the head of its list.
        let mut next = vec![n; n];
        for (row, points) in requested.into_iter().enumerate().rev() {
            if let Some(old) = loop_key(points.into_iter(), scale).and_then(|k| first.insert(k, row)) {
                next[row] = old;
            }
        }
        Self { first, next, scale }
    }

    fn match_rows(&self, corners: numpy::ndarray::ArrayView2<'_, f32>, starts: &[usize])
        -> Vec<Option<usize>> {
        let n = self.next.len();
        let mut found = vec![None; n];
        let mut cursor: Vec<_> = (0..n).collect();
        let mut open = self.first.len();
        for (face, span) in starts.windows(2).enumerate() {
            if open == 0 {
                break;
            }
            let points = (span[0]..span[1]).map(|i| {
                [corners[[i, 0]], corners[[i, 1]], corners[[i, 2]]]
            });
            let Some(&head) = loop_key(points, self.scale).and_then(|k| self.first.get(&k)) else {
                continue;
            };
            let row = cursor[head];
            if row != n {
                found[row] = Some(face);
                cursor[head] = self.next[row];
                if cursor[head] == n {
                    open -= 1;
                }
            }
        }
        found
    }
}

/// One-shot interface for callers without a command history.
#[pyfunction]
pub fn erase_face_rows(
    py: Python<'_>, corners: PyReadonlyArray2<'_, f32>, starts: Vec<usize>,
    requested: Vec<Vec<[f32; 3]>>, decimals: u32,
) -> PyResult<Vec<Option<usize>>> {
    let corners = aligned(corners)?;
    let corners = corners.as_array();
    validate_loops(corners.dim(), &starts)?;
    let scale = decimal_scale(decimals)?;
    Ok(py.detach(|| EraseFaceQuery::build(requested, scale).match_rows(corners, &starts)))
}

fn aligned(corners: PyReadonlyArray2<'_, f32>) -> PyResult<PyReadonlyArray2<'_, f32>> {
    if corners.is_aligned() {
        Ok(corners)
    } else {
        Ok(corners.cast_array::<f32>(false)?.readonly())
    }
}

fn validate_loops((points, dims): (usize, usize), starts: &[usize]) -> PyResult<()> {
    if dims != 3 || starts.first() != Some(&0) || starts.last() != Some(&points)
        || starts.windows(2).any(|p| p[0] > p[1])
    {
        return Err(PyValueError::new_err("invalid erase face loops or rounding"));
    }
    Ok(())
}

pub(crate) fn decimal_scale(decimals: u32) -> PyResult<f64> {
    if decimals > 8 {
        return Err(PyValueError::new_err("invalid erase face loops or rounding"));
    }
    Ok(10u64.pow(decimals) as f64)
}

pub(crate) fn point_key(p: [f32; 3], scale: f64) -> Option<Key> {
    if p.iter().any(|x| x.is_nan()) {
        return None;
    }
    // The float32 coordinates times this decimal scale are exact in f64.
    // Integer bins reproduce Python round() equality without limiting the
    // coordinate magnitude, including ties and signed zero.
    Some(p.map(|x| {
        let bin = (f64::from(x) * scale).round_ties_even();
        if bin == 0.0 { 0 } else { bin.to_bits() }
    }))
}

fn loop_key(points: impl Iterator<Item = [f32; 3]>, scale: f64) -> Option<Vec<Key>> {
    let mut key: Vec<_> = points.map(|p| point_key(p, scale)).collect::<Option<_>>()?;
    key.sort_unstable();
    key.dedup();
    Some(key)
}

pub(crate) fn segment(a: Option<Key>, b: Option<Key>) -> Option<Segment> {
    let (a, b) = (a?, b?);
    Some(if a <= b { (a, b) } else { (b, a) })
}

/// Grouping differs from erasing. One selected loop removes *every* matching
/// face. Only then can a free edge be removed by either its own key or two
/// endpoints in the grouped corners (including any holes).
#[pyclass(frozen)]
pub struct GroupCutQuery {
    scale: f64,
    loops: HashSet<Vec<Key>>,
    grouped: HashSet<Key>,
    explicit: HashSet<Segment>,
}

#[pymethods]
impl GroupCutQuery {
    #[new]
    fn new(
        py: Python<'_>,
        outer: Vec<Vec<[f32; 3]>>,
        holes: Vec<[f32; 3]>,
        edges: Vec<[[f32; 3]; 2]>,
        decimals: u32,
    ) -> PyResult<Self> {
        let scale = decimal_scale(decimals)?;
        Ok(py.detach(move || {
            let grouped = outer
                .iter()
                .flatten()
                .chain(&holes)
                .filter_map(|&p| point_key(p, scale))
                .collect();
            let loops = outer
                .into_iter()
                .filter_map(|ring| loop_key(ring.into_iter(), scale))
                .collect();
            let explicit = edges
                .into_iter()
                .filter_map(|[a, b]| segment(point_key(a, scale), point_key(b, scale)))
                .collect();
            Self {
                scale,
                loops,
                grouped,
                explicit,
            }
        }))
    }

    /// Resolve from the current mesh, in mesh order, on do and every redo.
    fn faces(
        &self,
        py: Python<'_>,
        corners: PyReadonlyArray2<'_, f32>,
        starts: Vec<usize>,
    ) -> PyResult<Vec<usize>> {
        let corners = aligned(corners)?;
        let corners = corners.as_array();
        validate_loops(corners.dim(), &starts)?;
        Ok(py.detach(|| {
            let mut rows = Vec::new();
            for (i, span) in starts.windows(2).enumerate() {
                let points =
                    (span[0]..span[1]).map(|j| [corners[[j, 0]], corners[[j, 1]], corners[[j, 2]]]);
                if loop_key(points, self.scale).is_some_and(|k| self.loops.contains(&k)) {
                    rows.push(i);
                }
            }
            rows
        }))
    }

    fn free_edges(&self, py: Python<'_>, edges: Vec<[[f32; 3]; 2]>) -> Vec<usize> {
        py.detach(|| {
            let mut rows = Vec::new();
            for (i, [a, b]) in edges.into_iter().enumerate() {
                let edge = segment(point_key(a, self.scale), point_key(b, self.scale));
                if edge.is_some_and(|(u, v)| {
                    self.explicit.contains(&(u, v))
                        || self.grouped.contains(&u) && self.grouped.contains(&v)
                }) {
                    rows.push(i);
                }
            }
            rows
        })
    }
}
