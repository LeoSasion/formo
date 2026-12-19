// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! One immutable drawing of a deferred mesh. Bind it to the mesh's plan,
//! not to a document revision. Paint, display state and handles belong
//! to individual replies. No borrowed NumPy storage escapes the call.

use crate::facegeom::Hypot;
use crate::mesh_plan::{check_placement_arrays, indexed_triangles};
use crate::workbench_geometry_json::gather_points;
use numpy::{PyReadonlyArray1, PyReadonlyArray2, PyUntypedArrayMethods};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};
use std::collections::HashMap;
use std::sync::Arc;

struct Input<'a> {
    xyz: &'a [[f64; 3]],
    pairs: &'a [[i64; 2]],
    corners: &'a [i64],
    sizes: &'a [i64],
    counts: &'a [i64],
    hypot: Hypot,
    min_area: f64,
}

pub(crate) struct Drawing {
    pub(crate) xyz: Box<[[f64; 3]]>,
    pub(crate) edges: Box<[[u32; 2]]>,
    pub(crate) triangles: Box<[[u32; 3]]>,
}

impl Drawing {
    pub(crate) fn point(&self, i: usize, delta: Option<[f32; 3]>) -> [f64; 3] {
        let p = self.xyz[i];
        if let Some(d) = delta {
            // Keep QMatrix4x4::map's single-precision translation, including
            // the rounding at 2^24. Unplaced drawings keep all f64 bits.
            shift(p.map(|x| x as f32), d).map(f64::from)
        } else {
            p
        }
    }

    fn points<'py>(
        &self,
        py: Python<'py>,
        delta: Option<[f32; 3]>,
    ) -> PyResult<(Bound<'py, PyList>, Bound<'py, PyList>)> {
        gather_points(
            py,
            (0..self.xyz.len()).map(|i| self.point(i, delta)),
            self.triangles.iter().map(|t| t.map(i64::from)),
            self.edges.iter().map(|e| e.map(i64::from)),
        )
    }
}

#[pyclass(frozen, module = "formo_core")]
pub(crate) struct PlacementSnapshot {
    pub(crate) drawing: Drawing,
    bounds: Option<[[f64; 3]; 2]>,
    // The original three index arrays share one allocation.
    rings: Box<[i64]>,
    layout: [usize; 2],
    hypot: Hypot,
    min_area: f64,
}

impl PlacementSnapshot {
    fn matches(&self, input: &Input<'_>) -> bool {
        self.hypot == input.hypot
            && self.min_area.to_bits() == input.min_area.to_bits()
            && self.layout == [input.corners.len(), input.sizes.len()]
            && self.drawing.xyz.len() == input.xyz.len()
            && self.drawing.edges.len() == input.pairs.len()
            && self
                .drawing
                .xyz
                .iter()
                .zip(input.xyz)
                .all(|(&old, &now)| old.map(f64::to_bits) == now.map(f64::to_bits))
            && self
                .drawing
                .edges
                .iter()
                .zip(input.pairs)
                .all(|(&old, &now)| old.map(i64::from) == now)
            && self
                .rings
                .iter()
                .eq(input.corners.iter().chain(input.sizes).chain(input.counts))
    }

    fn build(input: &Input<'_>) -> PyResult<Self> {
        let triangles = indexed_triangles(
            input.xyz,
            input.corners,
            input.sizes,
            input.counts,
            input.hypot,
            input.min_area,
        )
        .ok_or_else(|| PyValueError::new_err("invalid placement rings"))?;
        let valid = |v: i64| {
            u32::try_from(v)
                .ok()
                .filter(|&i| (i as usize) < input.xyz.len())
                .ok_or_else(|| PyValueError::new_err("invalid placement vertex"))
        };
        let mut edges = Vec::with_capacity(input.pairs.len());
        for &[a, b] in input.pairs {
            edges.push([valid(a)?, valid(b)?]);
        }
        let bounds = input.xyz.split_first().map(|(&first, rest)| {
            let mut bounds = [first; 2];
            for &p in rest {
                crate::include_position(&mut bounds, p);
            }
            bounds
        });
        Ok(Self {
            drawing: Drawing {
                xyz: input.xyz.into(),
                edges: edges.into_boxed_slice(),
                triangles: triangles.into_boxed_slice(),
            },
            bounds,
            rings: [input.corners, input.sizes, input.counts]
                .concat()
                .into_boxed_slice(),
            layout: [input.corners.len(), input.sizes.len()],
            hypot: input.hypot,
            min_area: input.min_area,
        })
    }
}

/// A drawing can replace the IGZ walk only if that walk would still
/// produce the same faces. Refuse changed geometry, custom arrays and
/// invalid incidence/attribute rows so the builder reports its own errors.
fn editable_rows(
    snapshot: &PlacementSnapshot,
    plan: &Bound<'_, PyDict>,
    face_attr: &Bound<'_, PyAny>,
    hypot: Hypot,
    min_area: f64,
    limit: f64,
) -> Option<bool> {
    use numpy::{PyArray1, PyArray2, PyArrayMethods};
    use pyo3::intern;

    let py = plan.py();
    macro_rules! column {
        ($name:literal) => {
            plan.get_item(intern!(py, $name)).ok()??
        };
        ($name:literal, $array:ty) => {{
            let value = column!($name);
            let array = value.cast_exact::<$array>().ok()?;
            if !array.is_c_contiguous() || !array.is_aligned() {
                return None;
            }
            array.try_readonly().ok()?
        }};
    }
    let pos = column!("pos", PyArray2<f64>);
    let edges = column!("edges", PyArray2<i64>);
    if pos.shape()[1] != 3 || edges.shape()[1] != 2 {
        return None;
    }
    let corners = column!("corners", PyArray1<i64>);
    let sizes = column!("ring_sizes", PyArray1<i64>);
    let counts = column!("ring_counts", PyArray1<i64>);
    let input = Input {
        xyz: pos.as_slice().ok()?.as_chunks::<3>().0,
        pairs: edges.as_slice().ok()?.as_chunks::<2>().0,
        corners: corners.as_slice().ok()?,
        sizes: sizes.as_slice().ok()?,
        counts: counts.as_slice().ok()?,
        hypot,
        min_area,
    };
    if !snapshot.matches(&input)
        || !input
            .xyz
            .iter()
            .flatten()
            .all(|&x| stored(x) && x.abs() < limit)
    {
        return None;
    }
    let n = input.pairs.len();
    let faces = input.counts.len();
    let incidents = column!("ef_face", PyArray1<i64>);
    if column!("ef_start")
        .cast_exact::<PyArray1<i64>>()
        .ok()?
        .len()
        != n + 1
        || incidents
            .as_slice()
            .ok()?
            .iter()
            .any(|&i| i < 0 || i as usize >= faces)
        || column!("soft").cast_exact::<PyArray1<bool>>().ok()?.len() != n
        || column!("hidden").cast_exact::<PyArray1<bool>>().ok()?.len() != n
        || column!("curve").cast_exact::<PyList>().ok()?.len() != n
        || column!("layer").cast_exact::<PyList>().ok()?.len() != n
    {
        return None;
    }
    // Editable faces zip the counts with the attribute vector. Even an
    // empty table is not enough if the vector is short or contains an id.
    let plain = |a: &[i64]| a.len() == faces && a.iter().all(|&i| i < 0);
    if let Ok(ids) = face_attr.cast_exact::<PyArray1<i64>>() {
        Some(plain(ids.try_readonly().ok()?.as_slice().ok()?))
    } else {
        let ids = face_attr
            .cast_exact::<PyArray1<i32>>()
            .ok()?
            .try_readonly()
            .ok()?;
        let rows = ids.as_slice().ok()?;
        Some(rows.len() == faces && rows.iter().all(|&i| i < 0))
    }
}

#[pymethods]
impl PlacementSnapshot {
    fn bounds(&self) -> Option<[[f64; 3]; 2]> {
        self.bounds
    }

    #[getter]
    fn triangle_count(&self) -> usize {
        self.drawing.triangles.len()
    }

    #[getter]
    fn edge_count(&self) -> usize {
        self.drawing.edges.len()
    }

    /// Check the actual buffers again immediately before an export.
    fn fits_mesh(
        &self,
        plan: &Bound<'_, PyDict>,
        face_attr: &Bound<'_, PyAny>,
        hypot: &str,
        min_area: f64,
        limit: f64,
    ) -> PyResult<bool> {
        let h = crate::hypot_of(hypot)?;
        Ok(editable_rows(self, plan, face_attr, h, min_area, limit) == Some(true))
    }

    /// Copy only retained face coordinates, in placement order. No edge
    /// objects or mutable views of the current workbench reply are needed.
    #[staticmethod]
    fn triangle_positions<'py>(
        py: Python<'py>,
        drawings: Vec<Py<PlacementSnapshot>>,
    ) -> PyResult<Bound<'py, numpy::PyArray3<f32>>> {
        use numpy::{PyArray1, PyArrayMethods};
        let rows = py.detach(|| {
            let n = drawings
                .iter()
                .map(|item| item.get().triangle_count())
                .sum();
            let mut positions = Vec::with_capacity(n);
            for snapshot in &drawings {
                let drawing = &snapshot.get().drawing;
                for tri in &drawing.triangles {
                    positions.push(tri.map(|i| drawing.xyz[i as usize].map(|c| c as f32)));
                }
            }
            positions
        });
        let count = rows.len();
        let flat = rows.into_flattened().into_flattened();
        PyArray1::from_vec(py, flat).reshape([count, 3, 3])
    }

    /// Public document snapshots need ordinary, independently editable lists.
    fn points<'py>(&self, py: Python<'py>) -> PyResult<(Bound<'py, PyList>, Bound<'py, PyList>)> {
        self.drawing.points(py, None)
    }
}

fn stored(x: f64) -> bool {
    x.is_finite() && f64::from(x as f32) == x
}

/// Qt can use either the identity or general multiply for identical
/// matrix values. They disagree about a negative zero input vertex.
pub(crate) fn local_point(p: [f64; 3]) -> Option<[f32; 3]> {
    p.iter()
        .all(|&x| stored(x) && x.to_bits() != (-0_f64).to_bits())
        .then(|| p.map(|x| x as f32))
}

pub(crate) fn shift(p: [f32; 3], delta: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| p[i] + delta[i])
}

pub(crate) fn translation(pose: &[f64]) -> Option<[f32; 3]> {
    const AXES: [f64; 12] = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.];
    if pose.len() != 16
        || pose[..12] != AXES
        || pose[15] != 1.
        || !pose[12..15].iter().copied().all(stored)
    {
        return None;
    }
    Some([pose[12] as f32, pose[13] as f32, pose[14] as f32])
}

/// Bounds for sibling placements that only translate one vertex table.
/// The drawing path uses single precision. Selection bounds instead keep the
/// local doubles and add the exact stored offset in double precision.
#[pyfunction]
pub(crate) fn repeated_bounds(
    py: Python<'_>,
    points: PyReadonlyArray2<'_, f64>,
    matrices: &Bound<'_, PyAny>,
) -> PyResult<Option<[[f64; 3]; 2]>> {
    if points.shape()[1] != 3 || !points.is_c_contiguous() || !points.is_aligned() {
        return Ok(None);
    }
    let xyz = points.as_slice()?.as_chunks::<3>().0;
    let Some(local) = py.detach(|| {
        let first = *xyz.first()?;
        let mut local = [first; 2];
        for &point in xyz {
            // A negative zero in the local table may change sign when
            // multiplied by a full matrix. Leave that to the caller.
            local_point(point)?;
            crate::include_position(&mut local, point);
        }
        Some(local)
    }) else {
        return Ok(None);
    };
    drop(points);
    // Stop consuming Qt matrices at the first rotation, scale or mirror.
    // No bounds are published if the general transform is needed.
    let mut bounds = None;
    for pose in matrices.try_iter()? {
        let entries: Vec<f64> = pose?.extract()?;
        let Some(delta) = translation(&entries) else {
            return Ok(None);
        };
        // A pure translation preserves the order in each coordinate.
        // Include hidden siblings too, just like placement_points.
        for p in local {
            let moved = std::array::from_fn(|k| p[k] + f64::from(delta[k]));
            crate::include_position(bounds.get_or_insert([moved; 2]), moved);
        }
    }
    Ok(bounds)
}

/// Visible, already triangulated geometry of a shared mesh, local to one
/// reply. Each placement holds a reference to it and its own exact delta.
#[pyclass(frozen, module = "formo_core")]
pub(crate) struct TranslatedDrawing {
    pub(crate) drawing: Arc<Drawing>,
    pub(crate) delta: [f32; 3],
}

/// Both the section clipper and the encoder read the same placed points.
pub(crate) fn drawing_data<'a>(
    item: &'a Bound<'_, PyAny>,
) -> Option<(&'a Drawing, Option<[f32; 3]>)> {
    if let Ok(saved) = item.cast::<PlacementSnapshot>() {
        Some((&saved.get().drawing, None))
    } else {
        let placed = item.cast::<TranslatedDrawing>().ok()?.get();
        Some((placed.drawing.as_ref(), Some(placed.delta)))
    }
}

#[pymethods]
impl TranslatedDrawing {
    #[staticmethod]
    fn from_rows(triangles: Vec<[[f64; 3]; 3]>, edges: Vec<[[f64; 3]; 2]>) -> Option<Self> {
        let mut xyz = Vec::new();
        let mut index = HashMap::new();
        let mut vertex = |p: [f64; 3]| -> Option<u32> {
            let key = local_point(p)?.map(f32::to_bits);
            let next = u32::try_from(xyz.len()).ok()?;
            Some(*index.entry(key).or_insert_with(|| {
                xyz.push(p);
                next
            }))
        };
        let mut tris = Vec::with_capacity(triangles.len());
        for [a, b, c] in triangles {
            tris.push([vertex(a)?, vertex(b)?, vertex(c)?]);
        }
        let mut lines = Vec::with_capacity(edges.len());
        for [a, b] in edges {
            lines.push([vertex(a)?, vertex(b)?]);
        }
        Some(Self {
            drawing: Arc::new(Drawing {
                xyz: xyz.into_boxed_slice(),
                edges: lines.into_boxed_slice(),
                triangles: tris.into_boxed_slice(),
            }),
            delta: [0.; 3],
        })
    }

    fn at(&self, pose: Vec<f64>) -> Option<Self> {
        Some(Self {
            drawing: self.drawing.clone(),
            delta: translation(&pose)?,
        })
    }

    #[getter]
    fn triangle_count(&self) -> usize {
        self.drawing.triangles.len()
    }

    #[getter]
    fn edge_count(&self) -> usize {
        self.drawing.edges.len()
    }

    fn points<'py>(&self, py: Python<'py>) -> PyResult<(Bound<'py, PyList>, Bound<'py, PyList>)> {
        self.drawing.points(py, Some(self.delta))
    }
}

#[pyfunction(signature = (pos, edges, corners, ring_sizes, ring_counts, hypot, min_area, previous=None))]
#[expect(
    clippy::too_many_arguments,
    reason = "borrow five arrays and compare against the previous drawing"
)]
pub(crate) fn placement_snapshot(
    py: Python<'_>,
    pos: PyReadonlyArray2<'_, f64>,
    edges: PyReadonlyArray2<'_, i64>,
    corners: PyReadonlyArray1<'_, i64>,
    ring_sizes: PyReadonlyArray1<'_, i64>,
    ring_counts: PyReadonlyArray1<'_, i64>,
    hypot: &str,
    min_area: f64,
    previous: Option<Py<PlacementSnapshot>>,
) -> PyResult<Py<PlacementSnapshot>> {
    let hypot = crate::hypot_of(hypot)?;
    check_placement_arrays(&pos, &corners, &ring_sizes, &ring_counts)?;
    if edges.shape()[1] != 2 || !edges.is_c_contiguous() || !edges.is_aligned() {
        return Err(PyValueError::new_err(
            "expected packed, aligned placement pairs",
        ));
    }
    let input = Input {
        xyz: pos.as_slice()?.as_chunks::<3>().0,
        pairs: edges.as_slice()?.as_chunks::<2>().0,
        corners: corners.as_slice()?,
        sizes: ring_sizes.as_slice()?,
        counts: ring_counts.as_slice()?,
        hypot,
        min_area,
    };
    if let Some(snapshot) = previous {
        if snapshot.get().matches(&input) {
            return Ok(snapshot);
        }
    }
    let build = || PlacementSnapshot::build(&input);
    let snapshot = if input.corners.len() < 256 && input.pairs.len() < 256 {
        build()?
    } else {
        py.detach(build)?
    };
    Py::new(py, snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_translations() -> Option<()> {
        let p = [0., 1., 2.];
        let q = [1., 1., 2.];
        let r = [2., 3., 4.];
        let base = TranslatedDrawing::from_rows(vec![[p, q, r], [p, r, q]], vec![[q, p], [p, q]])?;
        assert_eq!(base.drawing.xyz.len(), 3);
        assert_eq!(&*base.drawing.triangles, &[[0, 1, 2], [0, 2, 1]]);
        assert_eq!(&*base.drawing.edges, &[[1, 0], [0, 1]]);
        let mut pose = vec![
            1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 16777216., -1., -2., 1.,
        ];
        let shifted = base.at(pose.clone())?;
        assert!(Arc::ptr_eq(&base.drawing, &shifted.drawing));
        assert_eq!(
            shifted.drawing.point(1, Some(shifted.delta)),
            [16777216., 0., 0.]
        );
        assert_eq!(base.drawing.point(1, None), q);
        pose[0] = -1.;
        assert!(base.at(pose).is_none());
        assert!(TranslatedDrawing::from_rows(vec![], vec![[[-0., 1., 2.], p]]).is_none());
        Some(())
    }

    #[test]
    fn translations_share_indices_and_round_once() {
        assert!(check_translations().is_some());
    }

    #[test]
    fn signed_zero_and_winding_are_part_of_the_identity() -> PyResult<()> {
        let mut input = Input {
            xyz: &[[-0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            pairs: &[[0, 1]],
            corners: &[0, 1, 2],
            sizes: &[3],
            counts: &[1],
            hypot: Hypot::Msvc,
            min_area: 0.,
        };
        let data = PlacementSnapshot::build(&input)?;
        assert!(data.matches(&input));
        assert_eq!(&*data.drawing.triangles, &[[0, 1, 2]]);
        assert!(data.bounds.is_some_and(|bb| bb[0][0].is_sign_negative()));
        input.corners = &[2, 1, 0];
        assert!(!data.matches(&input));
        input.corners = &[0, 1, 2];
        input.xyz = &[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
        assert!(!data.matches(&input));
        Ok(())
    }
}
