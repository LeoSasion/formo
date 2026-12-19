// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Gather consecutive world-space drawing plans before one triangulation.
//! Keep loop coordinates in float32, and ink endpoints in float64.

use numpy::{
    Element, PyArray1, PyArray2, PyArray3, PyArrayMethods, PyReadonlyArray, PyReadonlyArray1,
    PyReadonlyArray2, PyUntypedArrayMethods,
};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

type Topology<'py> = (
    PyReadonlyArray1<'py, i64>,
    PyReadonlyArray1<'py, i64>,
    PyReadonlyArray1<'py, i64>,
);
type EdgeRows<'py> = (
    PyReadonlyArray1<'py, usize>,
    PyReadonlyArray1<'py, usize>,
    PyReadonlyArray2<'py, i64>,
    PyReadonlyArray1<'py, i8>,
);
type Drawing<'py> = (
    Bound<'py, PyArray2<f32>>,
    Vec<i64>,
    Vec<i64>,
    Bound<'py, PyArray3<f64>>,
    Bound<'py, PyArray3<f64>>,
    Bound<'py, PyArray2<i64>>,
    Bound<'py, PyArray1<i8>>,
);

type MeshRows<'py> = (
    Bound<'py, PyArray2<f32>>,
    Bound<'py, PyArray3<f64>>,
    Bound<'py, PyArray3<f64>>,
    Bound<'py, PyArray1<i8>>,
);

type MeshPointTypes<'py> = (Bound<'py, pyo3::types::PyType>, Bound<'py, pyo3::types::PyType>);
type DistinctPoints = (Vec<[f64; 3]>, Vec<i32>);
type StoredPoints<'py> = (Bound<'py, PyArray2<f64>>, Bound<'py, PyArray1<i32>>);

/// Read each first-use vertex once without building a Python list of
/// coordinate tuples. Keep the vertices alive while assigning their ids.
/// When plain types are requested, inspect only first occurrences and
/// leave nonstandard objects to their ordered reader.
fn distinct_points<'py>(
    py: Python<'py>,
    vertices: &Bound<'py, pyo3::types::PyList>,
    plain_types: Option<MeshPointTypes<'py>>,
) -> PyResult<Option<DistinctPoints>> {
    let ids: Vec<_> = vertices
        .iter()
        .map(|v| v.as_ptr() as usize as i64)
        .collect();
    let (first, order) = crate::mesh_plan::first_rows(&ids, None).map_err(PyValueError::new_err)?;
    let position = pyo3::intern!(py, "position");
    let tuple = pyo3::intern!(py, "toTuple");
    let mut xyz = Vec::with_capacity(first.len());
    for i in first {
        let vertex = vertices.get_item(i as usize)?;
        if let Some((kind, _)) = &plain_types {
            if !vertex.get_type().is(kind) {
                return Ok(None);
            }
        }
        let p = vertex.getattr(position)?;
        if let Some((_, vector)) = &plain_types {
            if !p.get_type().is(vector) || p.getattr(pyo3::intern!(py, "__dict__"))?.is_truthy()? {
                return Ok(None);
            }
        }
        let (x, y, z): (f64, f64, f64) = p.call_method0(tuple)?.extract()?;
        xyz.push([x, y, z]);
    }
    Ok(Some((xyz, order)))
}

/// Return the same first-use table without expanding repeated corners.
/// Mesh writers keep the indices and only need each distinct point once.
#[pyfunction]
pub(crate) fn unique_vertex_rows<'py>(
    py: Python<'py>,
    vertices: &Bound<'py, pyo3::types::PyList>,
    plain_types: MeshPointTypes<'py>,
) -> PyResult<Option<StoredPoints<'py>>> {
    let Some((xyz, order)) = distinct_points(py, vertices, Some(plain_types))? else {
        return Ok(None);
    };
    let n = xyz.len();
    Ok(Some((
        PyArray1::from_vec(py, xyz.into_flattened()).reshape([n, 3])?,
        PyArray1::from_vec(py, order),
    )))
}

#[pyfunction(signature = (vertices, start, end, winding=None, *, plain_types=None))]
pub(crate) fn drawing_mesh_rows<'py>(
    py: Python<'py>,
    vertices: &Bound<'py, pyo3::types::PyList>,
    start: usize,
    end: usize,
    winding: Option<crate::hlr_mesh::MeshWindingRows>,
    plain_types: Option<MeshPointTypes<'py>>,
) -> PyResult<Option<MeshRows<'py>>> {
    let n = vertices.len();
    if start > end || end > n || (end - start) % 2 != 0 || (n - end) % 2 != 0 {
        return Err(PyValueError::new_err("invalid drawing edge ranges"));
    }
    let Some((xyz, order)) = distinct_points(py, vertices, plain_types)? else {
        return Ok(None);
    };
    let signs = match winding {
        Some(rows) => crate::hlr_mesh::mesh_signs(&xyz, &order[..start], &order[end..], rows)?,
        None => Vec::new(),
    };
    let points = order[..start]
        .iter()
        .flat_map(|&i| xyz[i as usize].map(|x| x as f32))
        .collect();
    let edges = |rows: &[i32]| {
        let data = rows.iter().flat_map(|&i| xyz[i as usize]).collect();
        PyArray1::from_vec(py, data).reshape([rows.len() / 2, 2, 3])
    };
    Ok(Some((
        PyArray1::from_vec(py, points).reshape([start, 3])?,
        edges(&order[start..end])?,
        edges(&order[end..])?,
        PyArray1::from_vec(py, signs),
    )))
}

fn packed<'a, T: Element, D: numpy::ndarray::Dimension>(
    a: &'a PyReadonlyArray<'_, T, D>,
) -> PyResult<&'a [T]> {
    if !a.is_c_contiguous() || !a.is_aligned() {
        return Err(PyValueError::new_err("expected packed drawing arrays"));
    }
    Ok(a.as_slice()?)
}

fn valid_bases(bases: [i64; 3], counts: [usize; 3]) -> bool {
    bases
        .into_iter()
        .zip(counts)
        .all(|(base, n)| base >= 0 && base.checked_add(n as i64).is_some())
}

/// Offset one placement's visible rings and incident faces into the
/// combined drawing. A short outer loop still belongs to its face.
fn layout(
    mut corners: &[i64],
    mut sizes: &[i64],
    counts: &[i64],
    visible: &[u8],
    adjacent: &[i64],
    [mut point, mut ring, mut face]: [i64; 3],
) -> Option<[Vec<i64>; 4]> {
    if !valid_bases(
        [point, ring, face],
        [corners.len(), sizes.len(), counts.len()],
    ) {
        return None;
    }
    if visible.len() != counts.len() {
        return None;
    }
    let mut picked = Vec::new();
    let mut ring_ends = Vec::new();
    let mut face_ends = Vec::new();
    let mut remap = Vec::with_capacity(counts.len());
    for (&count, &flag) in counts.iter().zip(visible) {
        let draw = flag != 0;
        if count < 1 {
            return None;
        }
        let (loops, rest) = sizes.split_at_checked(usize::try_from(count).ok()?)?;
        sizes = rest;
        for (i, &size) in loops.iter().enumerate() {
            let (indices, rest) = corners.split_at_checked(usize::try_from(size).ok()?)?;
            corners = rest;
            if draw && (i == 0 || size >= 3) {
                picked.extend_from_slice(indices);
                point += size;
                ring_ends.push(point);
                ring += 1;
            }
        }
        if draw {
            face_ends.push(ring);
            face += 1;
        }
        remap.push(face - 1);
    }
    if !sizes.is_empty() || !corners.is_empty() {
        return None;
    }
    let mut pairs = Vec::with_capacity(adjacent.len());
    for &i in adjacent {
        pairs.push(if i == -1 {
            -1
        } else {
            *remap.get(usize::try_from(i).ok()?)?
        });
    }
    Some([picked, ring_ends, face_ends, pairs])
}

#[derive(Default)]
#[pyclass(module = "formo_core")]
pub(crate) struct HlrPlanBatch {
    base: [i64; 3],
    points: Vec<f32>,
    rings: Vec<i64>,
    faces: Vec<i64>,
    hard: Vec<f64>,
    soft: Vec<f64>,
    adjacent: Vec<i64>,
    signs: Vec<i8>,
}

#[pymethods]
impl HlrPlanBatch {
    #[new]
    fn new(points: i64, rings: i64, faces: i64) -> Self {
        Self {
            base: [points, rings, faces],
            ..Self::default()
        }
    }

    /// The caller owns the edge cache and performs any progress callbacks
    /// before this call. Reuse its visibility bytes directly. A NumPy
    /// true byte need not be 1, so read it as a byte, never as &bool.
    /// Do not retain Python references across placements.
    fn append(
        &mut self,
        pos: PyReadonlyArray2<'_, f64>,
        topology: Topology<'_>,
        edges: PyReadonlyArray2<'_, i64>,
        visible: &[u8],
        rows: Option<EdgeRows<'_>>,
    ) -> PyResult<()> {
        let (corners, sizes, counts) = topology;
        let shape_error = || PyValueError::new_err("invalid drawing row shape");
        let bad_index = || PyValueError::new_err("drawing row index out of range");
        if pos.shape()[1] != 3 || edges.shape()[1] != 2 {
            return Err(shape_error());
        }
        let xyz = packed(&pos)?.as_chunks::<3>().0;
        let endpoints = packed(&edges)?.as_chunks::<2>().0;
        let corners = packed(&corners)?;
        let bad_vertex = |&i: &i64| i < 0 || i as usize >= xyz.len();
        if corners.iter().any(bad_vertex) {
            return Err(bad_index());
        }
        // A plan with neither flag needs no separate row, incidence or
        // sign buffers. Check all inputs before committing any component.
        let (filtered, adjacent, signs) = if let Some((hard, soft, adjacent, signs)) = &rows {
            if adjacent.shape() != [soft.len(), 2] || signs.len() != soft.len() {
                return Err(shape_error());
            }
            let (hard, soft) = (packed(hard)?, packed(soft)?);
            if hard
                .iter()
                .chain(soft)
                .any(|&e| e >= endpoints.len() || endpoints[e].iter().any(bad_vertex))
            {
                return Err(bad_index());
            }
            (Some((hard, soft)), packed(adjacent)?, packed(signs)?)
        } else {
            if endpoints.iter().flatten().any(bad_vertex) {
                return Err(bad_index());
            }
            (None, &[][..], &[][..])
        };
        let [indices, rings, faces, pairs] = layout(
            corners,
            packed(&sizes)?,
            packed(&counts)?,
            visible,
            adjacent,
            self.base,
        )
        .ok_or_else(|| PyValueError::new_err("invalid drawing plan layout"))?;
        self.base[0] += indices.len() as i64;
        self.base[1] += rings.len() as i64;
        self.base[2] += faces.len() as i64;
        self.points.extend(
            indices
                .into_iter()
                .flat_map(|i| xyz[i as usize].map(|x| x as f32)),
        );
        self.rings.extend(rings);
        self.faces.extend(faces);
        if let Some((hard, soft)) = filtered {
            for (rows, target) in [(hard, &mut self.hard), (soft, &mut self.soft)] {
                target.extend(
                    rows.iter()
                        .flat_map(|&e| endpoints[e])
                        .flat_map(|i| xyz[i as usize]),
                );
            }
        } else {
            self.hard
                .extend(endpoints.iter().flatten().flat_map(|&i| xyz[i as usize]));
        }
        self.adjacent.extend(pairs);
        self.signs.extend_from_slice(signs);
        Ok(())
    }

    fn take<'py>(&mut self, py: Python<'py>) -> PyResult<Drawing<'py>> {
        use std::mem::take;
        let n = self.points.len() / 3;
        let h = self.hard.len() / 6;
        let s = self.soft.len() / 6;
        Ok((
            PyArray1::from_vec(py, take(&mut self.points)).reshape([n, 3])?,
            take(&mut self.rings),
            take(&mut self.faces),
            PyArray1::from_vec(py, take(&mut self.hard)).reshape([h, 2, 3])?,
            PyArray1::from_vec(py, take(&mut self.soft)).reshape([s, 2, 3])?,
            PyArray1::from_vec(py, take(&mut self.adjacent)).reshape([s, 2])?,
            PyArray1::from_vec(py, take(&mut self.signs)),
        ))
    }
}

/// Local vertices of a small component drawn more than once. A translation
/// may weld previously distinct vertices. Only the input rows are shared.
#[pyclass(frozen, module = "formo_core")]
pub(crate) struct HlrPart {
    xyz: Vec<[f32; 3]>,
    corners: Vec<usize>,
    sizes: Vec<i64>,
    bound_edges: bool,
    edges: Vec<[usize; 2]>,
}

#[pymethods]
impl HlrPart {
    #[staticmethod]
    fn from_rows(
        points: Vec<[f64; 3]>,
        corners: Vec<usize>,
        sizes: Vec<i64>,
        edges: Vec<[usize; 2]>,
    ) -> Option<Self> {
        let mut remaining = corners.len();
        for &n in &sizes {
            if n < 1 {
                return None;
            }
            remaining = remaining.checked_sub(usize::try_from(n).ok()?)?;
        }
        if remaining != 0
            || corners
                .iter()
                .chain(edges.iter().flatten())
                .any(|&i| i >= points.len())
        {
            return None;
        }
        let mut used = vec![false; points.len()];
        for &v in &corners {
            used[v] = true;
        }
        let bound_edges = edges.iter().flatten().all(|&i| used[i]);
        let xyz = points
            .into_iter()
            .map(crate::placement_snapshot::local_point)
            .collect::<Option<_>>()?;
        Some(Self {
            xyz,
            corners,
            sizes,
            bound_edges,
            edges,
        })
    }

    /// Return the number of hard edges. A refused placement leaves no
    /// offsets or other partial rows for the next drawing source.
    #[pyo3(signature = (batch, pose, scale, tol2, *, include_edges = true))]
    fn append(
        &self,
        batch: &mut HlrPlanBatch,
        pose: Vec<f64>,
        scale: f64,
        tol2: f64,
        include_edges: bool,
    ) -> PyResult<Option<usize>> {
        let Some(delta) = crate::placement_snapshot::translation(&pose) else {
            return Ok(None);
        };
        let world: Vec<_> = self
            .xyz
            .iter()
            .map(|&p| crate::placement_snapshot::shift(p, delta))
            .collect();
        let points = self.corners.iter().map(|&i| world[i]).collect::<Vec<_>>();
        let (corners, hard) = if include_edges {
            let edges = self
                .edges
                .iter()
                .map(|e| e.map(|i| world[i]))
                .collect::<Vec<_>>();
            let Some(rows) =
                crate::mesh_plan::placed_part(&points, &self.sizes, &edges, scale, tol2)?
            else {
                return Ok(None);
            };
            rows
        } else {
            // A face-only consumer needs the same face-first weld, but
            // no boundary index, radial incidence or edge coordinate rows.
            // Leave free endpoints to the ordinary copy.
            if !self.bound_edges
                || !crate::mesh_plan::weldable(&points, scale, tol2)
                    .map_err(PyValueError::new_err)?
            {
                return Ok(None);
            }
            let corners = if crate::weld::isolated_corners(&points, scale) {
                points
            } else {
                let (xyz, ids, _) = crate::weld::weld(&points, scale, tol2, true);
                ids.into_iter().map(|i| xyz[i as usize]).collect()
            };
            (corners, Vec::new())
        };
        let counts = [corners.len(), self.sizes.len(), self.sizes.len()];
        if !valid_bases(batch.base, counts) {
            return Err(PyValueError::new_err("invalid drawing plan layout"));
        }
        let n = hard.len();
        for &size in &self.sizes {
            batch.base[0] += size;
            batch.base[1] += 1;
            batch.rings.push(batch.base[0]);
            batch.faces.push(batch.base[1]);
        }
        batch.base[2] += self.sizes.len() as i64;
        batch.points.extend(corners.into_flattened());
        batch.hard.extend(hard.into_flattened().into_flattened());
        Ok(Some(n))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_skip_hidden_faces_and_short_holes() {
        let output = layout(
            &[2, 3, 4, 5, 6, 7, 8, 9],
            &[2, 1, 3, 2, 0],
            &[3, 1, 1],
            &[1, 0, 255],
            &[0, 2, 2, -1],
            [15, 4, 2],
        );
        assert_eq!(
            output,
            Some([
                vec![2, 3, 5, 6, 7],
                vec![17, 20, 20],
                vec![6, 7],
                vec![2, 3, 3, -1]
            ])
        );
        assert_eq!(
            layout(&[], &[], &[], &[], &[-1], [1, 2, 3]),
            Some([vec![], vec![], vec![], vec![-1]])
        );
    }
    #[test]
    fn invalid_spans_and_adjacency_have_no_layout() {
        let one = |s: &[i64], n: &[i64], a: &[i64]| layout(&[1], s, n, &[1], a, [0; 3]);
        assert!(one(&[1], &[1], &[1]).is_none());
        assert!(one(&[1], &[1], &[-2]).is_none());
        assert!(one(&[1], &[i64::MAX], &[]).is_none());
        assert!(one(&[1], &[0], &[]).is_none());
        assert!(one(&[-1], &[1], &[]).is_none());
        assert!(one(&[2], &[1], &[]).is_none());
        assert!(one(&[0], &[1], &[]).is_none());
        assert!(one(&[1, 0], &[1], &[]).is_none());
        assert!(one(&[1], &[], &[]).is_none());
    }
    #[test]
    fn bases_are_existing_non_negative_row_counts() {
        for base in [[-1, 0, 0], [0, i64::MAX, 0], [1, 2, i64::MAX]] {
            assert!(layout(&[], &[0], &[1], &[1], &[], base).is_none());
        }
        let base = i64::from(u32::MAX);
        assert_eq!(
            layout(&[1], &[1], &[1], &[1], &[0, -1], [base; 3]),
            Some([vec![1], vec![base + 1], vec![base + 1], vec![base, -1]])
        );
    }
}
