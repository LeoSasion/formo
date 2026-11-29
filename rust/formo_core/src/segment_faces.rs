// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.

use numpy::PyReadonlyArray2;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use std::collections::HashMap;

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
        if corners.ncols() != 3 || starts.first() != Some(&0)
            || starts.last() != Some(&corners.nrows())
            || starts.windows(2).any(|p| p[0] > p[1]) || decimals > 8
        {
            return Err(PyValueError::new_err("invalid erase face loops or rounding"));
        }
        Ok(py.detach(|| {
            let mut index = Self { buckets: HashMap::new(), scale: 10u64.pow(decimals) as f64 };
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
        segment(self.key(a), self.key(b)).and_then(|k| self.buckets.get(&k))
            .cloned().unwrap_or_default()
    }
}

impl SegmentFaces {
    fn key(&self, p: [f32; 3]) -> Option<Key> {
        if p.iter().any(|x| x.is_nan()) {
            return None;
        }
        // The float32 coordinates times this decimal scale are exact in
        // f64. Integer bins reproduce Python round() equality, including
        // ties and signed zero, without limiting the coordinate magnitude.
        Some(p.map(|x| {
            let bin = (f64::from(x) * self.scale).round_ties_even();
            if bin == 0.0 { 0 } else { bin.to_bits() }
        }))
    }

    fn add(&mut self, face: usize, mut corners: impl Iterator<Item = [f32; 3]>) {
        let Some(first) = corners.next() else { return; };
        let first = self.key(first);
        let mut previous = first;
        for current in corners {
            let current = self.key(current);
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

fn segment(a: Option<Key>, b: Option<Key>) -> Option<Segment> {
    let (a, b) = (a?, b?);
    Some(if a <= b { (a, b) } else { (b, a) })
}
