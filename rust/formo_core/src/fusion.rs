// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Geometry shared by triangle-soup fusion, contour tracing and DAE imports.

use std::collections::HashMap;
use std::hash::BuildHasherDefault;

use crate::{facegeom::region_area, weld::CellHasher};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

type Key = (f64, f64, f64);

/// Match round(stored_coordinate, 4), including signed zero. The input is
/// already single precision. Multiplication by 10^4 needs at most 34 bits
/// (24 plus the 10-bit odd factor 625), so the scaled value is exact in f64.
/// This does not apply to the double-precision UV coefficients.
#[pyfunction]
pub fn fusion_key(point: [f32; 3]) -> Key {
    let [x, y, z] = point.map(|v| (f64::from(v) * 10_000.).round_ties_even() / 10_000.);
    (x, y, z)
}

/// Use the original corners as stitch seeds, before neighbouring cells weld.
#[pyfunction]
pub fn fusion_keys(py: Python<'_>, points: Vec<[f32; 3]>) -> Vec<Key> {
    py.detach(move || points.into_iter().map(fusion_key).collect())
}

#[pyfunction]
pub fn fusion_area(points: Vec<[f32; 3]>) -> [f32; 3] {
    region_area(&points)
}

/// Round each corner once for duplicate, neighbour and boundary lookups.
/// Normals must use the original coordinates, even for nearly welded points.
#[pyfunction]
pub fn fusion_shapes(py: Python<'_>, loops: Vec<Vec<[f32; 3]>>) -> Vec<([f32; 3], Vec<Key>)> {
    py.detach(move || {
        loops
            .into_iter()
            .map(|points| {
                let area = region_area(&points);
                (area, points.into_iter().map(fusion_key).collect())
            })
            .collect()
    })
}

type Rounded = [u64; 3];

fn rounded(point: [f32; 3]) -> Option<Rounded> {
    if point.iter().any(|x| x.is_nan()) {
        return None;
    }
    let key: [f64; 3] = fusion_key(point).into();
    Some(key.map(|x| if x == 0.0 { 0 } else { x.to_bits() }))
}

fn flag_key(
    points: &[Option<Rounded>],
    [a, b]: [i64; 2],
) -> Result<Option<(Rounded, Rounded)>, &'static str> {
    let get = |i| {
        usize::try_from(i)
            .ok()
            .and_then(|index| points.get(index))
            .ok_or("invalid endpoint")
    };
    Ok(match (get(a)?, get(b)?) {
        (Some(x), Some(y)) => Some((*x.min(y), *x.max(y))),
        _ => None,
    })
}

/// Match the last source edge with the same unordered, rounded endpoints.
/// A single coordinate key can name several vertices in the original mesh.
#[pyfunction]
pub fn fusion_edge_sources(
    py: Python<'_>,
    before: Vec<[f32; 3]>,
    old: Vec<[i64; 2]>,
    after: Vec<[f32; 3]>,
    new: Vec<[i64; 2]>,
) -> PyResult<Vec<i64>> {
    py.detach(move || {
        let mut sources = HashMap::with_capacity_and_hasher(
            old.len(),
            BuildHasherDefault::<CellHasher>::default(),
        );
        let original: Vec<_> = before.into_iter().map(rounded).collect();
        for (i, ends) in old.into_iter().enumerate() {
            if let Some(key) = flag_key(&original, ends)? {
                sources.insert(key, i as i64);
            }
        }
        let rebuilt: Vec<_> = after.into_iter().map(rounded).collect();
        new.into_iter()
            .map(|pair| {
                let key = flag_key(&rebuilt, pair)?;
                Ok(key.and_then(|k| sources.get(&k).copied()).unwrap_or(-1))
            })
            .collect::<Result<_, &'static str>>()
    })
    .map_err(PyValueError::new_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_use_unordered_coordinates_and_never_match_nan() {
        let xyz = [
            rounded([-0., 0., 0.]),
            rounded([1., 0., 0.]),
            rounded([0.00004, 0., -0.]),
            rounded([f32::NAN, 0., 0.]),
        ];
        assert_eq!(flag_key(&xyz, [0, 1]), flag_key(&xyz, [1, 2]));
        assert_eq!(flag_key(&xyz, [0, 2]), flag_key(&xyz, [0, 0]));
        assert_eq!(flag_key(&xyz, [1, 3]), Ok(None));
        assert_eq!(flag_key(&xyz, [3, -1]), Err("invalid endpoint"));
    }

    #[test]
    fn decimal_midpoints_and_extremes() {
        assert_eq!(
            fusion_key([0.03125, -0.09375, 0.03125_f32.next_up()]),
            (0.0312, -0.0938, 0.0313)
        );
        let (x, y, z) = fusion_key([-0.00001, f32::MAX, f32::from_bits(1)]);
        assert_eq!(x.to_bits(), (-0_f64).to_bits());
        assert_eq!(y, f64::from(f32::MAX));
        assert_eq!(z.to_bits(), 0);
    }

    #[test]
    fn rounded_keys_leave_area_unrounded() {
        let ring = vec![[0., 0., 0.], [0.00004, 0., 0.], [0., 1., 0.]];
        assert_eq!(fusion_key(ring[0]), fusion_key(ring[1]));
        assert_eq!(fusion_area(ring), [0., 0., 0.00004]);
    }
}
