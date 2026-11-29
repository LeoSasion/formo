// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.

use std::collections::HashMap;

use numpy::{PyArray1, PyArray2, PyArrayMethods, PyReadonlyArray1, PyReadonlyArray2};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

struct Edge {
    ends: [i64; 2],
    uses: usize,
    curve: i64,
    layer: i64,
    flags: u8,
}

impl Edge {
    fn new(ends: [i64; 2]) -> Self {
        Self { ends, uses: 0, curve: -1, layer: -1, flags: 0 }
    }
}

fn edge_key([a, b]: [i64; 2]) -> [i64; 2] {
    [a.min(b), a.max(b)]
}

type Topology<'py> = (
    Bound<'py, PyArray2<i64>>,
    Bound<'py, PyArray1<bool>>,
    Bound<'py, PyArray1<bool>>,
    Option<Vec<Option<i64>>>,
    Option<Vec<Option<i64>>>,
    Bound<'py, PyArray1<i64>>,
    Bound<'py, PyArray1<i64>>,
    Bound<'py, PyArray1<i64>>,
);

/// Construct a deferred mesh's edge list and its face incidences in the
/// order the editable mesh would build them, using the welded vertex IDs.
#[pyfunction]
pub fn planned_topology<'py>(
    py: Python<'py>,
    inverse: PyReadonlyArray1<'py, i64>,
    edges: PyReadonlyArray2<'py, i64>,
    rings: PyReadonlyArray1<'py, i64>,
    sizes: PyReadonlyArray1<'py, i64>,
    counts: PyReadonlyArray1<'py, i64>,
    flags: Option<PyReadonlyArray1<'py, u8>>,
    curves: Option<PyReadonlyArray1<'py, i64>>,
    layers: Option<PyReadonlyArray1<'py, i64>>,
) -> PyResult<Topology<'py>> {
    let inverse = inverse.as_slice()?;
    let edges = edges.as_array();
    let rings = rings.as_slice()?;
    let sizes = sizes.as_slice()?;
    let counts = counts.as_slice()?;
    let flags = flags.as_ref().map(|a| a.as_slice()).transpose()?;
    let curves = curves.as_ref().map(|a| a.as_slice()).transpose()?;
    let layers = layers.as_ref().map(|a| a.as_slice()).transpose()?;
    let n = edges.nrows();
    if edges.ncols() != 2 || flags.is_some_and(|a| a.len() != n)
        || curves.is_some_and(|a| a.len() != n) || layers.is_some_and(|a| a.len() != n)
    {
        return Err(PyValueError::new_err("Invalid deferred mesh edge arrays"));
    }

    let (ends, soft, hidden, curve, layer, corners, offsets, incidents) = py.detach(|| {
        let vertex = |row: i64| inverse.get(row as usize).copied().ok_or("Invalid vertex index");
        let mut rows = Vec::with_capacity(n);
        let mut edge_of = HashMap::with_capacity(n);
        for (i, e) in edges.rows().into_iter().enumerate() {
            let pair = [vertex(e[0])?, vertex(e[1])?];
            if pair[0] == pair[1] {
                continue;
            }
            let slot = *edge_of.entry(edge_key(pair)).or_insert_with(|| {
                let slot = rows.len();
                rows.push(Edge::new(pair));
                slot
            });
            if let Some(flags) = flags {
                let row = &mut rows[slot];
                row.flags |= flags[i];
                if let Some(c) = curves.map(|a| a[i]).filter(|&c| c >= 0) {
                    row.curve = c;
                }
                if let Some(l) = layers.map(|a| a[i]).filter(|&l| l >= 0) {
                    row.layer = l;
                }
            }
        }
        let corners = rings.iter().copied().map(vertex).collect::<Result<Vec<_>, _>>()?;
        let mut corner_at = 0usize;
        let mut remaining_sizes = sizes.iter();
        let mut segments = Vec::with_capacity(corners.len());
        for (face, &count) in counts.iter().enumerate() {
            if count < 1 {
                return Err("Invalid deferred mesh ring count");
            }
            for _ in 0..count {
                let size = *remaining_sizes.next().ok_or("Missing deferred mesh ring")?;
                let end = corner_at.checked_add(size as usize).filter(|&e| e <= corners.len());
                let Some(end) = end.filter(|_| size > 0) else { return Err("Invalid deferred mesh ring size"); };
                let ring = &corners[corner_at..end];
                for (&a, &b) in ring.iter().zip(ring[1..].iter().chain(&ring[..1])) {
                    let pair = [a, b];
                    let edge = *edge_of.entry(edge_key(pair)).or_insert_with(|| {
                        let slot = rows.len();
                        rows.push(Edge::new(pair));
                        slot
                    });
                    rows[edge].uses += 1;
                    segments.push((edge, face as i64));
                }
                corner_at = end;
            }
        }
        if corner_at != corners.len() || remaining_sizes.next().is_some() {
            return Err("Extra deferred mesh ring data");
        }

        let mut offsets = Vec::with_capacity(rows.len() + 1);
        let mut heads = Vec::with_capacity(rows.len());
        offsets.push(0);
        let mut total = 0;
        for row in &rows {
            heads.push(total);
            total += row.uses;
            offsets.push(total as i64);
        }
        let mut incidents = vec![0; total];
        for (edge, face) in segments {
            incidents[heads[edge]] = face;
            heads[edge] += 1;
        }
        let ends: Vec<_> = rows.iter().flat_map(|e| e.ends).collect();
        let soft = rows.iter().map(|e| e.flags & 1 != 0).collect();
        let hidden = rows.iter().map(|e| e.flags & 2 != 0).collect();
        // Unlabelled meshes need no per-edge Python metadata conversion.
        let curve = (flags.is_some() && curves.is_some()).then(|| {
            rows.iter().map(|e| (e.curve >= 0).then_some(e.curve)).collect()
        });
        let layer = (flags.is_some() && layers.is_some()).then(|| {
            rows.iter().map(|e| (e.layer >= 0).then_some(e.layer)).collect()
        });
        Ok((ends, soft, hidden, curve, layer, corners, offsets, incidents))
    }).map_err(PyValueError::new_err)?;

    let edge_count = ends.len() / 2;
    Ok((
        PyArray1::from_vec(py, ends).reshape([edge_count, 2])?,
        PyArray1::from_vec(py, soft),
        PyArray1::from_vec(py, hidden),
        curve,
        layer,
        PyArray1::from_vec(py, corners),
        PyArray1::from_vec(py, offsets),
        PyArray1::from_vec(py, incidents),
    ))
}

/// First occurrence of each point ID, and the corresponding on-disk index
/// of every corner. An editable mesh supplies sparse object identities. A
/// deferred mesh supplies numbered vertices, permitting direct addressing.
#[pyfunction]
pub fn first_use_indices<'py>(
    py: Python<'py>, ids: PyReadonlyArray1<'py, i64>, vertex_count: Option<usize>,
) -> PyResult<(Bound<'py, PyArray1<i64>>, Bound<'py, PyArray1<i32>>)> {
    let ids = ids.as_slice()?;
    let (first, indices) = py.detach(|| {
        let mut first = Vec::new();
        let mut indices = Vec::with_capacity(ids.len());
        let mut allocate = |i: usize| {
            let index = i32::try_from(first.len()).map_err(|_| "Too many IGZ vertices")?;
            first.push(i as i64);
            Ok::<_, &'static str>(index)
        };
        if let Some(n) = vertex_count.filter(|&n| n <= ids.len()) {
            let mut ranks = vec![-1i32; n];
            for (i, &id) in ids.iter().enumerate() {
                let rank = ranks.get_mut(id as usize).ok_or("Invalid IGZ vertex index")?;
                if *rank < 0 {
                    *rank = allocate(i)?;
                }
                indices.push(*rank);
            }
        } else {
            let mut ranks = HashMap::new();
            for (i, &id) in ids.iter().enumerate() {
                use std::collections::hash_map::Entry;
                if vertex_count.is_some_and(|n| id as usize >= n) {
                    return Err("Invalid IGZ vertex index");
                }
                let rank = match ranks.entry(id) {
                    Entry::Occupied(e) => *e.get(),
                    Entry::Vacant(e) => *e.insert(allocate(i)?),
                };
                indices.push(rank);
            }
        }
        Ok((first, indices))
    }).map_err(PyValueError::new_err)?;
    Ok((PyArray1::from_vec(py, first), PyArray1::from_vec(py, indices)))
}

struct HoleBounds {
    area: f64,
    lo: [f64; 3],
    hi: [f64; 3],
}

/// Faces that might have a nested hole, in face order. The exact containment
/// test still uses the same rules as the editable mesh writer.
#[pyfunction]
pub fn nested_hole_faces(
    py: Python<'_>, pos: PyReadonlyArray2<'_, f64>, corners: PyReadonlyArray1<'_, i64>,
    sizes: PyReadonlyArray1<'_, i64>, counts: PyReadonlyArray1<'_, i64>,
) -> PyResult<Vec<usize>> {
    let p = pos.as_array();
    let corners = corners.as_slice()?;
    let sizes = sizes.as_slice()?;
    let counts = counts.as_slice()?;
    if p.ncols() != 3 {
        return Err(PyValueError::new_err("Invalid hole coordinates"));
    }
    py.detach(|| {
        let mut holes = Vec::new();
        let mut result = Vec::new();
        let mut ring = 0usize;
        let mut corner = 0usize;
        let point = |id: i64| {
            let i = id as usize;
            p.get((i, 0)).map(|&x| [x, p[(i, 1)], p[(i, 2)]])
                .ok_or("Invalid hole vertex")
        };
        for (face, &count) in counts.iter().enumerate() {
            let next = ring.checked_add(count as usize).filter(|&i| i <= sizes.len());
            let next = next.filter(|_| count > 0).ok_or("Invalid hole counts")?;
            holes.clear();
            let mut max_coord: f64 = 0.0;
            let mut short_hole = false;
            for (i, &size) in sizes[ring..next].iter().enumerate() {
                let end = corner.checked_add(size as usize).filter(|&i| i <= corners.len());
                let end = end.filter(|_| size > 0).ok_or("Invalid hole size")?;
                if count > 2 && i != 0 {
                    short_hole |= size < 3;
                    let (first_id, ids) = corners[corner..end].split_first().ok_or("Empty hole")?;
                    let first = point(*first_id)?;
                    let mut lo = first;
                    let mut hi = first;
                    let mut area = 0.0;
                    let mut prev = first;
                    for p in ids.iter().copied().map(point).chain(std::iter::once(Ok(first))) {
                        let p = p?;
                        area += prev[0] * p[1];
                        area -= p[0] * prev[1];
                        for axis in 0..3 {
                            lo[axis] = lo[axis].min(p[axis]);
                            hi[axis] = hi[axis].max(p[axis]);
                            max_coord = max_coord.max(p[axis].abs());
                        }
                        prev = p;
                    }
                    holes.push(HoleBounds { area: area.abs() / 2.0, lo, hi });
                }
                corner = end;
            }
            ring = next;
            if short_hole {
                result.push(face);
                continue;
            }
            if holes.is_empty() {
                continue;
            }
            let min = holes.iter().map(|h| h.area).fold(f64::INFINITY, f64::min);
            let max = holes.iter().map(|h| h.area).fold(0.0, f64::max);
            if max <= min + 1e-6 {
                continue;
            }
            // In a common axis plane the projection cannot bring either box
            // nearer. Use the same margin as _HolesApart, and leave general
            // or extreme coordinates to the exact test.
            let aligned = max_coord < 1e15 && (0..3).any(|k| {
                let at = holes[0].lo[k];
                holes.iter().all(|h| h.lo[k] == at && h.hi[k] == at)
            });
            let gap = 1e-3 + 1e-5 * max_coord;
            if !aligned || holes.iter().any(|h| holes.iter().any(|outer| {
                outer.area > h.area + 1e-6 && (0..3).all(|k| {
                    outer.lo[k] <= h.hi[k] + gap && outer.hi[k] >= h.lo[k] - gap
                })
            })) {
                result.push(face);
            }
        }
        if ring != sizes.len() || corner != corners.len() {
            return Err("Extra hole data");
        }
        Ok(result)
    }).map_err(PyValueError::new_err)
}
