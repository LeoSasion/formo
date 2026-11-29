// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Draw edges from welded placement arrays without creating editable faces.

use std::collections::HashSet;

use numpy::{PyArray1, PyArray2, PyArrayMethods, PyReadonlyArray1, PyReadonlyArray2,
            PyUntypedArrayMethods};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

use crate::facegeom::{self, Hypot, V3};

type RingArrays<'py> = (
    PyReadonlyArray1<'py, i64>, // corners
    PyReadonlyArray1<'py, i64>, // ring → corners
    PyReadonlyArray1<'py, i64>, // face → rings
);
type EdgeArrays<'py> = (
    PyReadonlyArray2<'py, i64>, // endpoints
    PyReadonlyArray1<'py, i64>, // edge → incident faces
    PyReadonlyArray1<'py, i64>, // incident faces in radial order
    PyReadonlyArray1<'py, bool>, // soft
    PyReadonlyArray1<'py, bool>, // hidden
);
type DrawingEdges<'py> = (
    Bound<'py, PyArray1<usize>>,
    Bound<'py, PyArray1<usize>>,
    Bound<'py, PyArray2<i64>>,
    Bound<'py, PyArray1<i8>>,
);

fn spans(offsets: &[i64], len: usize) -> bool {
    offsets.first() == Some(&0) && offsets.last() == Some(&(len as i64))
        && offsets.windows(2).all(|pair| pair[0] <= pair[1])
}

struct Windings<'a> {
    points: &'a [[f32; 3]],
    corners: &'a [i64],
    ring_offset: &'a [i64],
    face_offset: &'a [i64],
    hypot: Option<Hypot>,
    qt_reverse: Option<&'a [bool]>,
}

impl Windings<'_> {
    fn ring(&self, row: usize) -> &[i64] {
        &self.corners[self.ring_offset[row] as usize..self.ring_offset[row + 1] as usize]
    }

    fn normal(&self, row: usize, h: Hypot) -> V3 {
        let ring = self.ring(row);
        if ring.len() < 3 {
            return V3(0.0, 0.0, 1.0);
        }
        let normal = facegeom::newell(ring.iter().map(|&i| {
            let [x, y, z] = self.points[i as usize];
            V3(x, y, z)
        }));
        facegeom::mesh_normal_from_newell(normal, facegeom::length(normal, h))
    }

    fn directed_edges(&self, face: usize) -> HashSet<[i64; 2]> {
        let first = self.face_offset[face] as usize;
        let last = self.face_offset[face + 1] as usize;
        let normal = self.hypot.filter(|_| last - first > 1).map(|h| self.normal(first, h));
        let mut out = HashSet::new();
        for r in first..last {
            let ring = self.ring(r);
            let reversed = if r == first {
                false
            } else if let (Some(h), Some(n)) = (self.hypot, normal) {
                self.normal(r, h).dot(n, h) > 0.0
            } else {
                self.qt_reverse.expect("Qt ring windings were validated")[r]
            };
            for (&a, &b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                out.insert(if reversed { [b, a] } else { [a, b] });
            }
        }
        out
    }
}

/// Hard and soft edge rows, their first two visible incident faces, and
/// the original silhouette sign for each second face.
#[pyfunction]
pub(crate) fn drawing_edge_rows<'py>(
    py: Python<'py>,
    points: PyReadonlyArray2<'py, f32>,
    rings: RingArrays<'py>,
    edges: EdgeArrays<'py>,
    visible: PyReadonlyArray1<'py, bool>,
    hypot: Option<&str>,
    qt_reverse: Option<PyReadonlyArray1<'py, bool>>,
) -> PyResult<DrawingEdges<'py>> {
    let hypot = hypot.map(crate::hypot_of).transpose()?;
    let qt_reverse = qt_reverse.as_ref().map(|a| a.as_slice()).transpose()?;
    let (corners, ring_offset, face_offset) = &rings;
    let (endpoints, offsets, incidents, soft, hidden) = &edges;
    let corners = corners.as_slice()?;
    let ring_offset = ring_offset.as_slice()?;
    let face_offset = face_offset.as_slice()?;
    let offsets = offsets.as_slice()?;
    let incidents = incidents.as_slice()?;
    let visible = visible.as_slice()?;
    let soft = soft.as_slice()?;
    let hidden = hidden.as_slice()?;
    let edge_count = endpoints.shape()[0];
    let face_count = visible.len();
    let vertex_count = points.shape()[0];
    let index = |i: i64, len: usize| i >= 0 && (i as usize) < len;
    if points.shape()[1] != 3 || !points.is_c_contiguous()
        || endpoints.shape()[1] != 2 || !endpoints.is_c_contiguous()
        || offsets.len() != edge_count + 1 || !spans(offsets, incidents.len())
        || soft.len() != edge_count || hidden.len() != edge_count
        || !spans(ring_offset, corners.len())
        || face_offset.len() != face_count + 1
        || !spans(face_offset, ring_offset.len() - 1)
        || face_offset.windows(2).any(|p| p[0] == p[1])
        || (hypot.is_none() && face_offset.windows(2).any(|p| p[1] - p[0] > 1)
            && !qt_reverse.is_some_and(|r| r.len() == ring_offset.len() - 1))
    {
        return Err(PyValueError::new_err("invalid drawing topology arrays"));
    }
    let endpoints = endpoints.as_slice()?.as_chunks::<2>().0;
    let points = points.as_slice()?.as_chunks::<3>().0;
    let windings = Windings { points, corners, ring_offset, face_offset, hypot, qt_reverse };
    let (hard_rows, soft_rows, adjacent, signs) = py.detach(|| {
        if corners.iter().any(|&c| !index(c, vertex_count))
            || incidents.iter().any(|&f| !index(f, face_count))
        {
            return Err("drawing topology index out of range");
        }
        let mut hard_rows = Vec::new();
        let mut soft_rows = Vec::new();
        let mut adjacent = Vec::new();
        let mut signs = Vec::new();
        let mut cached = vec![None; face_count];
        for row in 0..edge_count {
            if hidden[row] {
                continue;
            }
            if !soft[row] {
                hard_rows.push(row);
                continue;
            }
            let faces = &incidents[offsets[row] as usize..offsets[row + 1] as usize];
            let mut drawable = faces.iter().copied().filter(|&f| visible[f as usize]);
            let Some(a) = drawable.next() else { continue; };
            let b = drawable.next().unwrap_or(-1);
            let sign = if faces.len() == 2 && b >= 0 {
                let mut along = |f: i64| {
                    cached[f as usize].get_or_insert_with(|| windings.directed_edges(f as usize))
                        .contains(&endpoints[row])
                };
                if along(a) == along(b) { -1i8 } else { 1 }
            } else {
                1
            };
            soft_rows.push(row);
            adjacent.extend([a, b]);
            signs.push(sign);
        }
        Ok((hard_rows, soft_rows, adjacent, signs))
    }).map_err(PyValueError::new_err)?;
    let count = soft_rows.len();
    Ok((
        PyArray1::from_vec(py, hard_rows),
        PyArray1::from_vec(py, soft_rows),
        PyArray1::from_vec(py, adjacent).reshape([count, 2])?,
        PyArray1::from_vec(py, signs),
    ))
}
