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
use pyo3::types::PyList;

struct Input<'a> {
    xyz: &'a [[f64; 3]],
    pairs: &'a [[i64; 2]],
    corners: &'a [i64],
    sizes: &'a [i64],
    counts: &'a [i64],
    hypot: Hypot,
    min_area: f64,
}

#[pyclass(frozen, module = "formo_core")]
pub(crate) struct PlacementSnapshot {
    pub(crate) xyz: Box<[[f64; 3]]>,
    pub(crate) edges: Box<[[u32; 2]]>,
    pub(crate) triangles: Box<[[u32; 3]]>,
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
            && self.xyz.len() == input.xyz.len()
            && self.edges.len() == input.pairs.len()
            && self
                .xyz
                .iter()
                .zip(input.xyz)
                .all(|(&old, &now)| old.map(f64::to_bits) == now.map(f64::to_bits))
            && self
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
            xyz: input.xyz.into(),
            edges: edges.into_boxed_slice(),
            triangles: triangles.into_boxed_slice(),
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

#[pymethods]
impl PlacementSnapshot {
    fn bounds(&self) -> Option<[[f64; 3]; 2]> {
        self.bounds
    }

    #[getter]
    fn triangle_count(&self) -> usize {
        self.triangles.len()
    }

    #[getter]
    fn edge_count(&self) -> usize {
        self.edges.len()
    }

    /// Public document snapshots need ordinary, independently editable lists.
    fn points<'py>(&self, py: Python<'py>) -> PyResult<(Bound<'py, PyList>, Bound<'py, PyList>)> {
        gather_points(
            py,
            &self.xyz,
            self.triangles.iter().map(|t| t.map(i64::from)),
            self.edges.iter().map(|e| e.map(i64::from)),
        )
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
        assert_eq!(&*data.triangles, &[[0, 1, 2]]);
        assert!(data.bounds.is_some_and(|bb| bb[0][0].is_sign_negative()));
        input.corners = &[2, 1, 0];
        assert!(!data.matches(&input));
        input.corners = &[0, 1, 2];
        input.xyz = &[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
        assert!(!data.matches(&input));
        Ok(())
    }
}
