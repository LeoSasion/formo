// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.

use numpy::PyReadonlyArray2;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use std::collections::{HashMap, VecDeque};

type Key = [u64; 3];
type Segment = (Key, Key);

/// Outer-loop segment incidence for the erase cascade, in mesh face order.
#[pyclass]
pub struct SegmentFaces {
    buckets: HashMap<Segment, Vec<usize>>,
    scale: f64,
}

#[pymethods]
impl SegmentFaces {
    #[new]
    fn new(py: Python<'_>, corners: PyReadonlyArray2<'_, f32>, starts: Vec<usize>,
           decimals: u32) -> PyResult<Self> {
        let corners = corners.as_array();
        let scale = face_loop_scale(corners.dim(), &starts, decimals)?;
        Ok(py.detach(|| {
            let mut index = Self { buckets: HashMap::new(), scale };
            for (face, span) in starts.windows(2).enumerate() {
                index.add(face, (span[0]..span[1]).map(|i| {
                    [corners[[i, 0]], corners[[i, 1]], corners[[i, 2]]]
                }));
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

/// Resolve the saved outer loops in request order, taking matching faces in
/// mesh order. Geometrically identical loops consume separate occurrences.
#[pyfunction]
pub fn erase_face_rows(
    py: Python<'_>, corners: PyReadonlyArray2<'_, f32>, starts: Vec<usize>,
    requested: Vec<Vec<[f32; 3]>>, decimals: u32,
) -> PyResult<Vec<Option<usize>>> {
    let corners = corners.as_array();
    let scale = face_loop_scale(corners.dim(), &starts, decimals)?;
    Ok(py.detach(|| {
        let mut found = vec![None; requested.len()];
        let mut pending: HashMap<Vec<Key>, VecDeque<usize>> = HashMap::new();
        for (row, points) in requested.into_iter().enumerate() {
            if let Some(k) = loop_key(points.into_iter(), scale) {
                pending.entry(k).or_default().push_back(row);
            }
        }
        for (face, span) in starts.windows(2).enumerate() {
            if pending.is_empty() {
                break;
            }
            let points = (span[0]..span[1]).map(|i| {
                [corners[[i, 0]], corners[[i, 1]], corners[[i, 2]]]
            });
            if let Some(k) = loop_key(points, scale) {
                if let Some(rows) = pending.get_mut(&k) {
                    found[rows.pop_front().unwrap()] = Some(face);
                    if rows.is_empty() {
                        pending.remove(&k);
                    }
                }
            }
        }
        found
    }))
}

fn face_loop_scale((points, dims): (usize, usize), starts: &[usize], decimals: u32) -> PyResult<f64> {
    if dims != 3 || starts.first() != Some(&0) || starts.last() != Some(&points)
        || starts.windows(2).any(|p| p[0] > p[1]) || decimals > 8
    {
        return Err(PyValueError::new_err("invalid erase face loops or rounding"));
    }
    Ok(10u64.pow(decimals) as f64)
}

fn point_key(p: [f32; 3], scale: f64) -> Option<Key> {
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

fn segment(a: Option<Key>, b: Option<Key>) -> Option<Segment> {
    let (a, b) = (a?, b?);
    Some(if a <= b { (a, b) } else { (b, a) })
}
