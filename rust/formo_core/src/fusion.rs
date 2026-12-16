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
    rounded_corner(point, 10_000.)
}

fn rounded_corner(point: [f32; 3], scale: f64) -> Key {
    let [x, y, z] = point.map(|v| (f64::from(v) * scale).round_ties_even() / scale);
    (x, y, z)
}

/// Duplicate checks preserve every outer ring and multiplicity. Equal
/// coordinates keep their input order: the caller's repr distinguishes
/// +0.0 from -0.0 although they compare equal. Nonfinite coordinates
/// require Python's ordered comparisons instead of a Rust total order.
fn delivery_rings(
    loops: Vec<Vec<[f32; 3]>>,
    bounds: &mut Option<[[f32; 3]; 2]>,
) -> Option<Vec<Vec<Key>>> {
    use std::cmp::Ordering;

    let mut rings = Vec::with_capacity(loops.len());
    for points in loops {
        let mut ring = Vec::with_capacity(points.len());
        for p in points {
            if !p.iter().all(|v| v.is_finite()) {
                return None;
            }
            // The odd factor of 10^7 is 78125. At most 24 + 17 bits are
            // needed for the exact product of a stored f32 and the scale.
            // The report needs the unrounded outer span, in the original
            // loop order (including the sign of zero on ties).
            crate::include_position(bounds.get_or_insert([p; 2]), p);
            ring.push(rounded_corner(p, 10_000_000.));
        }
        ring.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
        rings.push(ring);
    }
    rings.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    Some(rings)
}

/// The report keys ordinary meshes and extension objects in the same
/// dictionary. Use Python's float spelling so the keys agree even for
/// exponent notation. Reuse only exact bit matches in the current key.
#[pyfunction]
pub(crate) fn delivery_signature(
    py: Python<'_>,
    loops: Vec<Vec<[f32; 3]>>,
) -> PyResult<Option<String>> {
    Ok(delivery_shape(py, loops)?.map(|(signature, _)| signature))
}

type DeliveryShape = (String, Option<[[f32; 3]; 2]>);

/// Reuse the same coordinates for duplicate detection and the room BVH.
#[pyfunction]
pub(crate) fn delivery_shape(
    py: Python<'_>,
    loops: Vec<Vec<[f32; 3]>>,
) -> PyResult<Option<DeliveryShape>> {
    let mut bounds = None;
    let Some(rings) = delivery_rings(loops, &mut bounds) else {
        return Ok(None);
    };
    use pyo3::types::{PyFloat, PyStringMethods};
    let mut recent = [(0u64, 0usize, 0usize); 64];
    let mut out = String::with_capacity(2 + 86 * rings.len());
    out.push('[');
    for (i, ring) in rings.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push('(');
        for (j, &(x, y, z)) in ring.iter().enumerate() {
            if j > 0 {
                out.push_str(", ");
            }
            out.push('(');
            for (axis, v) in [x, y, z].into_iter().enumerate() {
                if axis > 0 {
                    out.push_str(", ");
                }
                let bits = v.to_bits();
                let slot = &mut recent
                    [((bits ^ (bits >> 24) ^ (bits >> 48) ^ (bits >> 52)) & 63) as usize];
                let (stored, start, end) = *slot;
                if bits == stored && start < end {
                    out.extend_from_within(start..end);
                } else {
                    let start = out.len();
                    out.push_str(PyFloat::new(py, v).repr()?.to_str()?);
                    *slot = (bits, start, out.len());
                }
            }
            out.push(')');
        }
        if ring.len() == 1 {
            out.push(',');
        }
        out.push(')');
    }
    out.push(']');
    Ok(Some((out, bounds)))
}

/// Consume an extension's live coordinates one ring at a time without
/// casting them to f32 or delaying a comparison until the next ring.
#[pyfunction]
pub(crate) fn delivery_live_corners<'py>(
    py: Python<'py>,
    loops: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, pyo3::types::PyList>> {
    use pyo3::types::PyList;
    let out = PyList::empty(py);
    let sorted = py.import("builtins")?.getattr("sorted")?;
    for ring in loops.try_iter()? {
        let points = sorted.call1((ring?,))?.cast_into::<PyList>()?;
        out.append(points.to_tuple())?;
    }
    out.sort()?;
    Ok(out)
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

/// Preserve existing file and mesh order. The first edge of each ring used
/// to be selected by iterating a Python set of rounded, undirected keys.
/// Only seed ordering depends on the host. Numeric input, topology checks
/// and the walk itself stay in the kernel. Each key indexes an original
/// corner, including when several distinct positions round to that key.
#[pyfunction]
pub(crate) fn fusion_contours(
    py: Python<'_>,
    rings: Vec<Vec<i64>>,
    keys: &Bound<'_, pyo3::types::PyList>,
) -> PyResult<Vec<Vec<i64>>> {
    use crate::contours::{boundary_plan, trace_plan};
    use pyo3::types::{PyDict, PyFrozenSet, PySet};
    if keys.len() != rings.iter().map(Vec::len).sum::<usize>() {
        return Err(PyValueError::new_err("Expected one fusion key per corner."));
    }
    let edges = boundary_plan(&rings);
    if edges.is_empty() {
        return Ok(vec![]);
    }
    let seeds = PySet::empty(py)?;
    let positions = PyDict::new(py);
    for [i, j] in &edges {
        let left = keys.get_item(*i as usize)?;
        let right = keys.get_item(*j as usize)?;
        let edge = PyFrozenSet::new(py, [&left, &right])?;
        seeds.add(edge)?;
        positions.set_item(left, i)?;
        positions.set_item(right, j)?;
    }
    if seeds.len() != edges.len() {
        return Err(PyValueError::new_err(
            "Inconsistent fusion corner identities.",
        ));
    }
    let mut ordered = Vec::with_capacity(edges.len());
    for seed in seeds.iter() {
        let mut pair = seed.cast::<PyFrozenSet>()?.iter();
        let mut endpoint = || -> PyResult<i64> {
            let key = pair
                .next()
                .ok_or_else(|| PyValueError::new_err("Collapsed fusion edge."))?;
            positions
                .get_item(key)?
                .ok_or_else(|| PyValueError::new_err("Missing fusion position."))?
                .extract()
        };
        ordered.push([endpoint()?, endpoint()?]);
    }
    Ok(trace_plan(&ordered))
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
