// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.

//! Ordered GLB attributes for one material, with a shared index for each
//! distinct combination of position, normal and texture coordinates.
use crate::segment_faces::{point_key, Key};
use pyo3::exceptions::{PyOverflowError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyBytes;
use std::collections::HashMap;

type V = [f32; 3];

// Key equality for CPython round(x, 6) on binary64 UVs. Below 2^33 the
// spacing between adjacent decimal bins exceeds one binary64 ulp, so
// two distinct bins never round back to the same float. Above the
// boundary, rounding has no effect. The bit pattern of a large finite
// value cannot collide with the small integer bin representation.
pub(crate) fn uv_key(x: f64) -> u64 {
    let bits = x.to_bits();
    if x.abs() >= (1_u64 << 33) as f64 || !x.is_finite() {
        return bits;
    }
    let exp = (bits >> 52) & 2047;
    let shift = 1023 + 52 - 6 - exp;
    if shift >= 68 {
        return 0;
    }
    // Multiply the 53-bit mantissa by 5^6, then round after shifting by
    // the remaining power of two. Multiplying directly by 1e6 in f64
    // could manufacture a tie.
    let scaled = u128::from((bits & ((1 << 52) - 1)) | (1 << 52)) * 15625;
    let whole = scaled >> shift;
    let tail = scaled - (whole << shift);
    let half = 1u128 << (shift - 1);
    let bin = (whole + u128::from(tail > half || (tail == half && whole & 1 != 0))) as u64;
    if bin == 0 {
        0
    } else {
        bin | (bits & (1 << 63))
    }
}

fn yup([x, y, z]: V) -> V {
    [x, z, -y]
}

fn packed_float(v: f64) -> Result<f32, &'static str> {
    let out = v as f32;
    if out.is_infinite() && v.is_finite() {
        return Err("float too large to pack with f format");
    }
    Ok(out)
}

type CornerKey = (Key, Key, [u64; 2]);

#[derive(Default)]
struct Primitive {
    seen: HashMap<CornerKey, u32>,
    lo: V,
    hi: V,
    positions: Vec<u8>,
    normals: Vec<u8>,
    uvs: Vec<u8>,
    indices: Vec<u8>,
}

impl Primitive {
    fn put(&mut self, p: V, n: V, uv: Option<[f64; 2]>) -> Result<(), &'static str> {
        let p = yup(p);
        let n = yup(n);
        let [u, v] = uv.unwrap_or([0.; 2]);
        let next = u32::try_from(self.positions.len() / 12).map_err(|_| "too many GLB vertices")?;
        let index = if let (Some(a), Some(b), false) = (
            point_key(p, 1e6),
            point_key(n, 1e4),
            u.is_nan() || v.is_nan(),
        ) {
            *self
                .seen
                .entry((a, b, [uv_key(u), uv_key(v)]))
                .or_insert(next)
        } else {
            next
        };
        self.indices.extend_from_slice(&index.to_le_bytes());
        if index != next {
            return Ok(());
        }
        if index == 0 {
            self.lo = p;
            self.hi = p;
        }
        for (i, x) in p.into_iter().enumerate() {
            if x < self.lo[i] {
                self.lo[i] = x;
            }
            if x > self.hi[i] {
                self.hi[i] = x;
            }
            self.positions.extend_from_slice(&x.to_le_bytes());
            self.normals.extend_from_slice(&n[i].to_le_bytes());
        }
        if let Some([x, y]) = uv {
            for q in [x, 1. - y] {
                self.uvs.extend_from_slice(&packed_float(q)?.to_le_bytes());
            }
        }
        Ok(())
    }
}

type Corner = (V, V, Option<[f64; 2]>);
/// Delay scalar conversion until the GLB writer consumes a block.
/// A producer can still update a UV or return mutable coordinate rows.
type CornerObjects = [Py<PyAny>; 3];

#[pyclass(frozen, module = "formo_core")]
pub(crate) struct GltfCorners {
    rows: Vec<CornerObjects>,
}

type LastNormal<'py> = Option<(Bound<'py, PyAny>, Bound<'py, PyAny>)>;

#[pymethods]
impl GltfCorners {
    /// Read through the end of a triangle, keeping the previous normal
    /// across blocks. A source can reuse a point and move it on next().
    #[staticmethod]
    #[pyo3(signature = (source, textured, previous, unpack, compact=false))]
    fn read<'py>(
        py: Python<'py>,
        source: &Bound<'py, pyo3::types::PyIterator>,
        textured: bool,
        mut previous: LastNormal<'py>,
        unpack: &Bound<'py, PyAny>,
        compact: bool,
    ) -> PyResult<(Self, LastNormal<'py>, bool)> {
        use pyo3::types::PyTuple;
        let record = |item: Bound<'py, PyAny>, count: usize| -> PyResult<Bound<'py, PyTuple>> {
            // The exporter supplies tuples. Use Python's own unpacking
            // for other iterables and its diagnostics on malformed rows.
            if let Ok(t) = item.cast_exact::<PyTuple>() {
                if t.len() == count {
                    return Ok(t.clone());
                }
            }
            Ok(unpack.call1((item, count))?.cast_into::<PyTuple>()?)
        };
        let tuple = pyo3::intern!(py, "toTuple");
        let mut rows = Vec::new();
        let mut exhausted = true;
        let mut direction = |normal: Bound<'py, PyAny>| -> PyResult<Bound<'py, PyAny>> {
            if let Some((last, xyz)) = &previous {
                if last.is(&normal) {
                    return Ok(xyz.clone());
                }
            }
            let xyz = normal.call_method0(tuple)?;
            previous = Some((normal, xyz.clone()));
            Ok(xyz)
        };
        for tri in source {
            let tri = tri?;
            let flat = tri
                .cast_exact::<PyTuple>()
                .ok()
                .filter(|t| compact && t.len() == 4);
            if let Some(t) = flat {
                let xyz = direction(t.get_item(0)?)?;
                for i in 1..4 {
                    let p = t.get_item(i)?.call_method0(tuple)?;
                    rows.push([p.unbind(), xyz.clone().unbind(), py.None()]);
                }
            } else {
                let vertices = record(tri, 2)?.get_item(1)?;
                for corner in vertices.try_iter()? {
                    let corner = record(corner?, 3)?;
                    let xyz = direction(corner.get_item(2)?)?;
                    let point = corner.get_item(0)?.call_method0(tuple)?;
                    let uv = if textured {
                        corner.get_item(1)?.unbind()
                    } else {
                        py.None()
                    };
                    rows.push([point.unbind(), xyz.unbind(), uv]);
                }
            }
            if rows.len() >= 4096 * 3 {
                exhausted = false;
                break;
            }
        }
        Ok((Self { rows }, previous, exhausted))
    }

    fn __len__(&self) -> usize {
        self.rows.len()
    }
}

type Packed<'py> = (
    Bound<'py, PyBytes>,
    Bound<'py, PyBytes>,
    Bound<'py, PyBytes>,
    Bound<'py, PyBytes>,
    V,
    V,
);

/// Accept bounded blocks, sharing the vertex map across block boundaries.
/// Bounds are taken from the unrounded, first-occurrence positions.
#[pyfunction]
pub(crate) fn gltf_primitive<'py>(
    py: Python<'py>,
    batches: &Bound<'py, PyAny>,
    textured: bool,
) -> PyResult<Option<Packed<'py>>> {
    let mut prim = Primitive::default();
    for item in batches.try_iter()? {
        let item = item?;
        let rows: Vec<Corner> = if let Ok(block) = item.cast::<GltfCorners>() {
            block
                .get()
                .rows
                .iter()
                .map(|[p, n, uv]| Ok((p.extract(py)?, n.extract(py)?, uv.extract(py)?)))
                .collect::<PyResult<_>>()?
        } else {
            item.extract()?
        };
        if !rows.len().is_multiple_of(3) {
            return Err(PyValueError::new_err("expected complete GLB triangles"));
        }
        py.detach(|| -> PyResult<()> {
            for (p, n, uv) in rows {
                if textured != uv.is_some() {
                    return Err(PyValueError::new_err(
                        "inconsistent GLB texture coordinates",
                    ));
                }
                prim.put(p, n, uv).map_err(PyOverflowError::new_err)?;
            }
            Ok(())
        })?;
    }
    if prim.positions.is_empty() {
        return Ok(None);
    }
    drop(prim.seen);
    Ok(Some((
        PyBytes::new(py, &prim.positions),
        PyBytes::new(py, &prim.normals),
        PyBytes::new(py, &prim.uvs),
        PyBytes::new(py, &prim.indices),
        prim.lo,
        prim.hi,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn textured_seams_and_vertex_bounds() {
        let mut prim = Primitive::default();
        let p = [1., -0., 3.];
        let n = [0., 1., 0.];
        for uv in [[0., 0.], [0., 1.], [0., 1.0000001]] {
            assert!(prim.put(p, n, Some(uv)).is_ok());
        }
        assert_eq!(prim.lo, [1., 3., 0.]);
        assert_eq!(prim.lo[2].to_bits(), 0);
        assert_eq!(prim.positions.len(), 24);
        assert_eq!(prim.uvs.len(), 16);
        assert_eq!(prim.indices, [0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0]);
    }

    #[test]
    fn do_not_round_through_a_scaled_float() {
        assert_eq!(uv_key(0.0000005), uv_key(-0.0));
        assert_ne!(uv_key(0.0000005f64.next_up()), uv_key(0.0));
        assert_eq!(uv_key(0.0000015), uv_key(0.000002));
        assert_ne!(uv_key(0.0000025), uv_key(0.000002));
        assert_eq!(uv_key(0.0078125), uv_key(0.007812));
        assert_eq!(uv_key(0.0234375), uv_key(0.023438));
        let cutoff = (1_u64 << 33) as f64;
        assert_ne!(uv_key(cutoff), uv_key(cutoff.next_down()));
    }
}
