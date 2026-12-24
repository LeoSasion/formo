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

pub(crate) fn spans(offsets: &[i64], len: usize) -> bool {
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
    fn sign(&self, cache: &mut [Option<HashSet<[i64; 2]>>], edge: [i64; 2],
            a: usize, b: usize) -> i8 {
        let mut along = |f: usize| {
            // Scanning one triangle or quad costs less than constructing
            // and retaining a hash table for a handful of queries.
            let first = self.face_offset[f] as usize;
            if self.face_offset[f + 1] as usize == first + 1 {
                let ring = self.ring(first);
                if ring.len() <= 8 {
                    return ring.iter().zip(ring.iter().cycle().skip(1))
                        .any(|(&a, &b)| [a, b] == edge);
                }
            }
            cache[f].get_or_insert_with(|| self.directed_edges(f)).contains(&edge)
        };
        if along(a) == along(b) { -1 } else { 1 }
    }
}

pub(crate) type MeshWindingRows = (Vec<i64>, Vec<i64>, Vec<(i64, i64)>, String);

/// A mesh visitor supplies local face pairs in the order of the soft
/// edges. A boundary or non-manifold edge has no second winding to test.
pub(crate) fn mesh_signs(
    positions: &[[f64; 3]], corners: &[i32], edges: &[i32], rows: MeshWindingRows,
) -> PyResult<Vec<i8>> {
    let (rings, faces, pairs, name) = rows;
    let hypot = Some(crate::hypot_of(&name)?);
    if !spans(&rings, corners.len()) || !spans(&faces, rings.len() - 1)
        || faces.windows(2).any(|p| p[0] == p[1])
        || pairs.len() * 2 != edges.len()
    {
        return Err(PyValueError::new_err("invalid mesh winding rows"));
    }
    // The caller supplies first-use indices into the positions it owns.
    let points: Vec<_> = positions.iter().map(|p| p.map(|x| x as f32)).collect();
    let corners: Vec<_> = corners.iter().copied().map(i64::from).collect();
    let windings = Windings { points: &points, corners: &corners, ring_offset: &rings,
        face_offset: &faces, hypot, qt_reverse: None };
    let mut cache = vec![None; faces.len() - 1];
    pairs.into_iter().zip(edges.chunks_exact(2)).map(|((a, b), e)| {
        if a as usize >= cache.len() || (b != -1 && b as usize >= cache.len()) {
            return Err(PyValueError::new_err("mesh winding face out of range"));
        }
        Ok(if b < 0 { 1 } else {
            windings.sign(&mut cache, [e[0].into(), e[1].into()], a as usize, b as usize)
        })
    }).collect()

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
                windings.sign(&mut cached, endpoints[row], a as usize, b as usize)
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
