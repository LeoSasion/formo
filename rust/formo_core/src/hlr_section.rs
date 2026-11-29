// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Section-plane clipping for vector drawings, in input and winding order.

use std::collections::HashMap;
use std::hash::BuildHasherDefault;

use numpy::{
    PyArray1, PyArray2, PyArray3, PyArrayMethods, PyReadonlyArray1, PyReadonlyArray2, PyReadonlyArray3,
    PyUntypedArrayMethods,
};
use pyo3::exceptions::{PyOverflowError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyDict;
use rayon::prelude::*;

use crate::hlr_merge::{cell_key, neighbours};
use crate::weld::CellHasher;

type Point = [f64; 3];
type GeometryRows<'py> = (Bound<'py, PyArray3<f64>>, Bound<'py, PyArray1<usize>>);
const EPS: f64 = 1e-9;
const CLIP_CHUNK: usize = 4096;

fn distance([x, y, z]: Point, [nx, ny, nz, offset]: [f64; 4]) -> f64 {
    x * nx + y * ny + z * nz - offset
}

fn crossing(a: Point, b: Point, da: f64, db: f64) -> Point {
    let t = da / (da - db);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

#[derive(Default)]
struct ClipRows {
    flat: Vec<f64>,
    rows: Vec<usize>,
}

impl ClipRows {
    fn clear(&mut self) {
        self.flat.clear();
        self.rows.clear();
    }

    fn append(&mut self, mut other: Self) {
        self.flat.append(&mut other.flat);
        self.rows.append(&mut other.rows);
    }

    fn into_python(self, py: Python<'_>, width: usize) -> PyResult<GeometryRows<'_>> {
        Ok((
            PyArray1::from_vec(py, self.flat).reshape([self.rows.len(), width, 3])?,
            PyArray1::from_vec(py, self.rows),
        ))
    }
}

fn clip_triangles<'a>(
    triangles: impl Iterator<Item = (usize, &'a [f64; 9])>,
    plane: [f64; 4],
    chords_only: bool,
    kept: &mut ClipRows,
    chords: &mut ClipRows,
) {
    for (row, triangle) in triangles {
        let points = triangle.as_chunks::<3>().0;
        let d = std::array::from_fn::<_, 3, _>(|i| distance(points[i], plane));
        let hidden = d.map(|depth| depth > EPS);
        match hidden {
            [false, false, false] => {
                if !chords_only {
                    kept.flat.extend_from_slice(triangle);
                    kept.rows.push(row);
                }
                continue;
            }
            [true, true, true] => continue,
            _ => {}
        }

        // A triangle clipped by one plane has at most four vertices.
        let mut polygon = [[0.0; 3]; 4];
        let mut n = 0;
        for i in 0..3 {
            let j = (i + 1) % 3;
            if !chords_only && d[i] <= EPS {
                polygon[n] = points[i];
                n += 1;
            }
            if hidden[i] != hidden[j] {
                let p = crossing(points[i], points[j], d[i], d[j]);
                chords.flat.extend(p);
                if !chords_only {
                    polygon[n] = p;
                    n += 1;
                }
            }
        }
        chords.rows.push(row);
        for i in 1..n.saturating_sub(1) {
            kept.flat.extend(polygon[0]);
            kept.flat.extend(polygon[i]);
            kept.flat.extend(polygon[i + 1]);
            kept.rows.push(row);
        }
    }
}

#[pyfunction]
pub(crate) fn clip_section_triangles<'py>(
    py: Python<'py>,
    triangles: PyReadonlyArray3<'py, f64>,
    plane: [f64; 4],
    chords_only: bool,
) -> PyResult<(GeometryRows<'py>, GeometryRows<'py>)> {
    if triangles.shape()[1..] != [3, 3] || !triangles.is_c_contiguous() {
        return Err(PyValueError::new_err("expected C-order (N, 3, 3) triangles"));
    }
    let triangles = triangles.as_slice()?.as_chunks::<9>().0;
    let (kept, chords) = py.detach(|| {
        let mut kept = ClipRows::default();
        let mut chords = ClipRows::default();
        clip_triangles(triangles.iter().enumerate(), plane, chords_only, &mut kept, &mut chords);
        (kept, chords)
    });
    Ok((kept.into_python(py, 3)?, chords.into_python(py, 2)?))
}

fn clip_triangle_chunk(
    triangles: &[[f64; 9]],
    start: usize,
    first: [f64; 4],
    rest: &[[f64; 4]],
) -> (ClipRows, Vec<ClipRows>) {
    let mut kept = ClipRows::default();
    let mut spare = ClipRows::default();
    let mut chords = Vec::with_capacity(rest.len() + 1);
    let mut cut = ClipRows::default();
    clip_triangles((start..).zip(triangles), first, false, &mut kept, &mut cut);
    chords.push(cut);
    for &plane in rest {
        let mut cut = ClipRows::default();
        spare.clear();
        let input = kept.rows.iter().copied().zip(kept.flat.as_chunks::<9>().0);
        clip_triangles(input, plane, false, &mut spare, &mut cut);
        chords.push(cut);
        std::mem::swap(&mut kept, &mut spare);
    }
    (kept, chords)
}

/// Keep each block in Rust through all planes. Chords are returned separately
/// for each plane, in the same order as a full pass over its input triangles.
#[pyfunction]
pub(crate) fn clip_section_triangle_planes<'py>(
    py: Python<'py>,
    triangles: PyReadonlyArray3<'py, f64>,
    planes: Vec<[f64; 4]>,
) -> PyResult<(GeometryRows<'py>, Vec<GeometryRows<'py>>)> {
    if triangles.shape()[1..] != [3, 3] || !triangles.is_c_contiguous() {
        return Err(PyValueError::new_err("expected C-order (N, 3, 3) triangles"));
    }
    let Some((&first, rest)) = planes.split_first() else {
        return Err(PyValueError::new_err("expected at least one cutting plane"));
    };
    let triangles = triangles.as_slice()?.as_chunks::<9>().0;
    let (kept, chords) = py.detach(|| {
        // A single pass needs no block buffers or output merge.
        if rest.is_empty() || triangles.len() <= CLIP_CHUNK {
            return clip_triangle_chunk(triangles, 0, first, rest);
        }
        let mut chunks = triangles
            .par_chunks(CLIP_CHUNK)
            .enumerate()
            .map(|(i, chunk)| clip_triangle_chunk(chunk, i * CLIP_CHUNK, first, rest))
            .collect::<Vec<_>>()
            .into_iter();
        let (mut kept, mut chords) = chunks.next().unwrap();
        for (rows, cuts) in chunks {
            kept.append(rows);
            for (out, set) in chords.iter_mut().zip(cuts) {
                out.append(set);
            }
        }
        (kept, chords)
    });
    let chords = chords
        .into_iter()
        .map(|cut| cut.into_python(py, 2))
        .collect::<PyResult<_>>()?;
    Ok((kept.into_python(py, 3)?, chords))
}

fn clip_edge_chunk(edges: &[[f64; 6]], start: usize, planes: &[[f64; 4]]) -> ClipRows {
    let mut kept = ClipRows::default();
    'edges: for (row, &[ax, ay, az, bx, by, bz]) in (start..).zip(edges) {
        let (mut a, mut b) = ([ax, ay, az], [bx, by, bz]);
        for &plane in planes {
            let (da, db) = (distance(a, plane), distance(b, plane));
            if da > EPS && db > EPS {
                continue 'edges;
            }
            if da <= EPS && db <= EPS {
                continue;
            }
            let p = crossing(a, b, da, db);
            if da <= EPS {
                b = p;
            } else {
                a = p;
            }
        }
        kept.flat.extend(a);
        kept.flat.extend(b);
        kept.rows.push(row);
    }
    kept
}

#[pyfunction]
pub(crate) fn clip_section_edges<'py>(
    py: Python<'py>,
    edges: PyReadonlyArray3<'py, f64>,
    plane: [f64; 4],
) -> PyResult<GeometryRows<'py>> {
    if edges.shape()[1..] != [2, 3] || !edges.is_c_contiguous() {
        return Err(PyValueError::new_err("expected C-order (N, 2, 3) edges"));
    }
    let edges = edges.as_slice()?.as_chunks::<6>().0;
    py.detach(|| clip_edge_chunk(edges, 0, &[plane])).into_python(py, 2)
}

#[pyfunction]
pub(crate) fn clip_section_edge_planes<'py>(
    py: Python<'py>,
    edges: PyReadonlyArray3<'py, f64>,
    planes: Vec<[f64; 4]>,
) -> PyResult<GeometryRows<'py>> {
    if edges.shape()[1..] != [2, 3] || !edges.is_c_contiguous() {
        return Err(PyValueError::new_err("expected C-order (N, 2, 3) edges"));
    }
    let edges = edges.as_slice()?.as_chunks::<6>().0;
    let kept = py.detach(|| {
        if planes.len() <= 1 || edges.len() <= CLIP_CHUNK {
            return clip_edge_chunk(edges, 0, &planes);
        }
        let mut chunks = edges
            .par_chunks(CLIP_CHUNK)
            .enumerate()
            .map(|(i, chunk)| clip_edge_chunk(chunk, i * CLIP_CHUNK, &planes))
            .collect::<Vec<_>>()
            .into_iter();
        let mut kept = chunks.next().unwrap();
        for rows in chunks {
            kept.append(rows);
        }
        kept
    });
    kept.into_python(py, 2)
}

type ClippedRings<'py> = (
    Bound<'py, PyArray2<f64>>,
    Bound<'py, PyArray1<i64>>,
    Bound<'py, PyArray1<usize>>,
);

/// Clip ordered rings by the kept side of one plane, using the caller's
/// signed distances. Return the surviving rings and their input rows.
#[pyfunction]
pub(crate) fn clip_section_rings<'py>(
    py: Python<'py>,
    points: PyReadonlyArray2<'py, f64>,
    offsets: PyReadonlyArray1<'py, i64>,
    distances: PyReadonlyArray1<'py, f64>,
) -> PyResult<ClippedRings<'py>> {
    let n = points.shape()[0];
    let offsets = offsets.as_slice()?;
    let distances = distances.as_slice()?;
    if points.shape()[1] != 3 || !points.is_c_contiguous() || distances.len() != n
        || offsets.first() != Some(&0) || offsets.last() != Some(&(n as i64))
        || offsets.windows(2).any(|p| p[0] > p[1])
    {
        return Err(PyValueError::new_err("invalid section ring arrays"));
    }
    let points = points.as_slice()?.as_chunks::<3>().0;
    let (flat, ends, kept) = py.detach(|| {
        let mut flat = Vec::new();
        let mut offsets_out = vec![0];
        let mut kept = Vec::new();
        for (ring, span) in offsets.windows(2).enumerate() {
            let (lo, hi) = (span[0] as usize, span[1] as usize);
            let start = flat.len();
            for i in lo..hi {
                let j = if i + 1 == hi { lo } else { i + 1 };
                let (da, db) = (distances[i], distances[j]);
                if da <= EPS {
                    flat.extend(points[i]);
                }
                if (da > EPS) != (db > EPS) {
                    flat.extend(crossing(points[i], points[j], da, db));
                }
            }
            if flat.len() - start >= 9 {
                kept.push(ring);
                offsets_out.push((flat.len() / 3) as i64);
            } else {
                flat.truncate(start);
            }
        }
        (flat, offsets_out, kept)
    });
    let n = flat.len() / 3;
    Ok((PyArray1::from_vec(py, flat).reshape([n, 3])?,
        PyArray1::from_vec(py, ends), PyArray1::from_vec(py, kept)))
}

type SectionCells = HashMap<(u64, u64, u64), Vec<usize>, BuildHasherDefault<CellHasher>>;
type SectionLoopRows<'py> = (
    Bound<'py, PyArray1<usize>>,
    Bound<'py, PyArray1<usize>>,
    Option<Bound<'py, PyArray1<usize>>>,
);

fn node_of(
    index: usize,
    points: &[Point],
    cells_of: &[Point],
    bounds: [Point; 2],
    tol: f64,
    cells: &mut SectionCells,
    nodes: &mut Vec<usize>,
) -> usize {
    let p = points[index];
    let cell = cells_of[index];
    // Bounding the neighbour cells is especially useful for axis-aligned cuts.
    let [xs, ys, zs] = std::array::from_fn(|axis| {
        let x = cell[axis];
        let mut keys = neighbours(x);
        if x == bounds[0][axis] {
            keys[0] = None;
        }
        if x == bounds[1][axis] {
            keys[2] = None;
        }
        keys
    });
    for x in xs.into_iter().flatten() {
        for y in ys.into_iter().flatten() {
            for z in zs.into_iter().flatten() {
                let Some(bucket) = cells.get(&(x, y, z)) else { continue; };
                for &node in bucket {
                    let q = points[nodes[node]];
                    if (0..3).all(|d| (q[d] - p[d]).abs() <= tol) {
                        return node;
                    }
                }
            }
        }
    }
    let node = nodes.len();
    nodes.push(index);
    let [x, y, z] = cell.map(cell_key);
    cells.entry((x, y, z)).or_default().push(node);
    node
}

/// Closed section rings as endpoint indices, in the original greedy walk
/// order. Offsets delimit both the rings and their source chord rows.
#[pyfunction]
pub(crate) fn section_loop_rows<'py>(
    py: Python<'py>,
    edges: PyReadonlyArray3<'py, f64>,
    tol: f64,
    inv: f64,
    with_members: bool,
) -> PyResult<SectionLoopRows<'py>> {
    if edges.shape()[1..] != [2, 3] || !edges.is_c_contiguous() {
        return Err(PyValueError::new_err("expected C-order (N, 2, 3) chords"));
    }
    let points = edges.as_slice()?.as_chunks::<3>().0;
    let (endpoints, offsets, members) = py.detach(|| {
        let mut cells_of = Vec::with_capacity(points.len());
        let mut bounds = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
        for &point in points {
            let cell = point.map(|x| (x * inv).floor());
            for (axis, x) in cell.into_iter().enumerate() {
                if x.is_nan() {
                    return Err(PyValueError::new_err("cannot convert float NaN to integer"));
                }
                if x.is_infinite() {
                    return Err(PyOverflowError::new_err("cannot convert float infinity to integer"));
                }
                bounds[0][axis] = bounds[0][axis].min(x);
                bounds[1][axis] = bounds[1][axis].max(x);
            }
            cells_of.push(cell);
        }
        let mut cells = SectionCells::with_capacity_and_hasher(points.len() / 2, Default::default());
        let mut nodes = Vec::new();
        let mut chords = Vec::with_capacity(points.len() / 2);
        let mut adjacency: Vec<Vec<usize>> = Vec::new();
        for row in 0..points.len() / 2 {
            let a = node_of(2 * row, points, &cells_of, bounds, tol, &mut cells, &mut nodes);
            let b = node_of(2 * row + 1, points, &cells_of, bounds, tol, &mut cells, &mut nodes);
            if a == b {
                continue;
            }
            adjacency.resize_with(nodes.len(), Vec::new);
            adjacency[a].push(chords.len());
            adjacency[b].push(chords.len());
            chords.push((a, b, row));
        }

        let mut used = vec![false; chords.len()];
        let mut heads = vec![0; adjacency.len()];
        let mut ring = Vec::new();
        let mut walked = Vec::new();
        let mut endpoints = Vec::new();
        let mut offsets = vec![0];
        let mut members = with_members.then(Vec::new);
        for (start, &(a, b, row)) in chords.iter().enumerate() {
            if used[start] {
                continue;
            }
            ring.clear();
            ring.extend([a, b]);
            walked.clear();
            if with_members {
                walked.push(row);
            }
            used[start] = true;
            let mut current = b;
            let closed = loop {
                let neighbours = &adjacency[current];
                let head = &mut heads[current];
                while *head < neighbours.len() && used[neighbours[*head]] {
                    *head += 1;
                }
                let Some(&edge) = neighbours.get(*head) else { break false; };
                used[edge] = true;
                let (x, y, row) = chords[edge];
                if with_members {
                    walked.push(row);
                }
                current = if x == current { y } else { x };
                if current == a {
                    break true;
                }
                ring.push(current);
            };
            if closed && ring.len() >= 3 {
                endpoints.extend(ring.iter().map(|&i| nodes[i]));
                offsets.push(endpoints.len());
                if let Some(members) = &mut members {
                    members.extend_from_slice(&walked);
                }
            }
        }
        Ok((endpoints, offsets, members))
    })?;
    Ok((
        PyArray1::from_vec(py, endpoints),
        PyArray1::from_vec(py, offsets),
        members.map(|rows| PyArray1::from_vec(py, rows)),
    ))
}

type LayerRows<'py> = (Option<Bound<'py, PyArray1<usize>>>, Vec<usize>);

/// Stable layer blocks in first-seen order. None means that the input
/// already has that order. Python's dictionary retains key equality.
#[pyfunction]
pub(crate) fn stable_layer_rows<'py>(
    py: Python<'py>,
    tags: PyReadonlyArray1<'py, Py<PyAny>>,
) -> PyResult<LayerRows<'py>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let ids = PyDict::new(py);
    let mut previous_ptr = std::ptr::null_mut();
    let mut previous = 0;
    let mut reordered = false;

    for (row, tag) in tags.as_array().iter().enumerate() {
        let ptr = tag.as_ptr();
        let group = if ptr == previous_ptr {
            previous
        } else {
            let tag = tag.bind(py);
            if let Some(group) = ids.get_item(tag)? {
                group.extract()?
            } else {
                let group = groups.len();
                ids.set_item(tag, group)?;
                groups.push(Vec::new());
                group
            }
        };
        reordered |= group < previous;
        groups[group].push(row);
        previous = group;
        previous_ptr = ptr;
    }

    let mut offsets = Vec::with_capacity(groups.len() + 1);
    offsets.push(0);
    for group in &groups {
        offsets.push(offsets.last().unwrap() + group.len());
    }
    let order = reordered.then(|| PyArray1::from_vec(py, groups.into_iter().flatten().collect()));
    Ok((order, offsets))
}
