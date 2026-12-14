// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.

use std::collections::HashMap;
use std::hash::BuildHasherDefault;

use numpy::{PyArray1, PyArray2, PyArrayMethods, PyReadonlyArray1, PyReadonlyArray2, PyReadonlyArray3};
use pyo3::{exceptions::PyValueError, prelude::*, types::PyDict};

use crate::weld::CellHasher;

pub(crate) type LineMap<V> = HashMap<(u64, u64), V, BuildHasherDefault<CellHasher>>;

pub(crate) fn cell_key(x: f64) -> u64 {
    if x == 0.0 { 0 } else { x.to_bits() }
}

pub(crate) fn neighbours(x: f64) -> [Option<u64>; 3] {
    let lo = x - 1.0;
    let hi = x + 1.0;
    // Above 2^53 some integer neighbours do not exist in the float input.
    [(x - lo == 1.0).then(|| cell_key(lo)), Some(cell_key(x)),
     (hi - x == 1.0).then(|| cell_key(hi))]
}

fn delta(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}

pub(crate) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] * b[0] + a[1] * b[1]) + a[2] * b[2]
}

pub(crate) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2],
     a[0] * b[1] - a[1] * b[0]]
}

struct Lines<'a> {
    screen: &'a [[f64; 2]],
    world: &'a [[f64; 3]],
    kinds: &'a [i8],
    tags: Option<&'a [i64]>,
    cells: LineMap<(usize, usize)>,
    next_in_cell: Vec<usize>,
    tol: f64,
    inv: f64,
}

impl Lines<'_> {
    fn cell(&self, index: usize) -> [f64; 2] {
        self.screen[index].map(|x| (x * self.inv).floor())
    }

    fn insert_endpoint(&mut self, x: f64, y: f64, index: usize) {
        let (_, last) = self.cells.entry((cell_key(x), cell_key(y))).or_insert((index, index));
        if *last != index {
            self.next_in_cell[*last] = index;
            *last = index;
        }
    }

    fn follow(&self, mut end: usize, dir: [f64; 3], seed: usize, used: &mut [bool]) -> usize {
        loop {
            let [x, y] = self.cell(end);
            let p = self.screen[end];
            let w = self.world[end];
            let mut next = None;
            'search: for x in neighbours(x).into_iter().flatten() {
                for y in neighbours(y).into_iter().flatten() {
                    let Some(&(first, _)) = self.cells.get(&(x, y)) else { continue; };
                    let candidates = std::iter::successors(Some(first), |&i| {
                        let next = self.next_in_cell[i];
                        (next != usize::MAX).then_some(next)
                    });
                    for candidate in candidates {
                        let row = candidate / 2;
                        if used[row] || self.kinds[row] != self.kinds[seed]
                            || self.tags.is_some_and(|t| t[row] != t[seed])
                        {
                            continue;
                        }
                        let q = self.screen[candidate];
                        if (q[0] - p[0]).abs() > self.tol || (q[1] - p[1]).abs() > self.tol {
                            continue;
                        }
                        let dw = delta(self.world[candidate], w);
                        if !dw.iter().any(|x| x.is_nan()) && dw.iter().any(|x| x.abs() > self.tol) {
                            continue;
                        }
                        let other = delta(self.world[candidate ^ 1], self.world[candidate]);
                        let length = dot(other, other).sqrt();
                        if length < 1e-15 {
                            continue;
                        }
                        let c = cross(dir, other.map(|x| x / length));
                        if dot(c, c) > 1e-14 || dot(dir, other) <= 0.0 {
                            continue;
                        }
                        next = Some(candidate);
                        break 'search;
                    }
                }
            }
            let Some(candidate) = next else { return end; };
            used[candidate / 2] = true;
            end = candidate ^ 1;
        }
    }
}

fn layer_ids(py: Python<'_>, tags: PyReadonlyArray1<'_, Py<PyAny>>) -> PyResult<Vec<i64>> {
    let ids = PyDict::new(py);
    let mut previous = std::ptr::null_mut();
    let mut id = 0;
    let tags = tags.as_array();
    let mut codes = Vec::with_capacity(tags.len());
    for tag in tags {
        if tag.as_ptr() != previous {
            let key = tag.bind(py);
            id = if let Some(value) = ids.get_item(key)? {
                value.extract()?
            } else {
                let index = ids.len() as i64;
                ids.set_item(key, index)?;
                index
            };
            previous = tag.as_ptr();
        }
        codes.push(id);
    }
    Ok(codes)
}

/// Rows [seed segment, first endpoint, last endpoint] of merged line runs.
/// Endpoint indices address the flattened input endpoints, so no coordinates
/// are recomputed. Cell order and insertion order break ties as in Python.
#[pyfunction(signature = (segments, world, kinds, tol, tags=None, progress=None))]
pub fn merge_collinear<'py>(
    py: Python<'py>,
    segments: PyReadonlyArray2<'_, f64>,
    world: PyReadonlyArray3<'_, f64>,
    kinds: PyReadonlyArray1<'_, i8>,
    tol: f64,
    tags: Option<PyReadonlyArray1<'_, Py<PyAny>>>,
    progress: Option<Py<PyAny>>,
) -> PyResult<Bound<'py, PyArray2<usize>>> {
    let kinds = kinds.as_slice()?;
    let n = kinds.len();
    let tags = tags.map(|a| layer_ids(py, a)).transpose()?;
    let tags = tags.as_deref();
    if segments.as_array().shape() != [n, 4] || world.as_array().shape() != [n, 2, 3]
        || tags.is_some_and(|a| a.len() != n) || !tol.is_finite() || tol <= 0.0
    {
        return Err(PyValueError::new_err("Invalid hidden-line segments"));
    }
    let screen = segments.as_slice()?.as_chunks::<2>().0;
    let world = world.as_slice()?.as_chunks::<3>().0;
    let report = |i| -> PyResult<()> {
        if i % 256 == 0 {
            if let Some(progress) = &progress {
                Python::attach(|py| progress.call0(py))?;
            }
        }
        Ok(())
    };
    let output = py.detach(|| -> PyResult<Vec<usize>> {
        let mut lines = Lines {
            screen, world, kinds, tags, cells: LineMap::with_capacity_and_hasher(n, Default::default()),
            next_in_cell: vec![usize::MAX; screen.len()],
            tol, inv: 1.0 / tol,
        };
        for i in 0..n {
            report(i)?;
            for j in [2 * i, 2 * i + 1] {
                let [x, y] = lines.cell(j);
                if !x.is_finite() || !y.is_finite() {
                    return Err(PyValueError::new_err("Non-finite hidden-line endpoint"));
                }
                lines.insert_endpoint(x, y, j);
            }
        }
        let mut used = vec![false; n];
        let mut out = Vec::with_capacity(3 * n);
        for i in 0..n {
            report(i)?;
            if used[i] {
                continue;
            }
            used[i] = true;
            let (mut a, mut b) = (2 * i, 2 * i + 1);
            let d = delta(world[b], world[a]);
            let length = dot(d, d).sqrt();
            if !(length < 1e-15) {
                let dir = d.map(|x| x / length);
                b = lines.follow(b, dir, i, &mut used);
                a = lines.follow(a, dir.map(|x| -x), i, &mut used);
            }
            out.extend_from_slice(&[i, a, b]);
        }
        Ok(out)
    })?;
    let rows = output.len() / 3;
    PyArray1::from_vec(py, output).reshape([rows, 3])
}
