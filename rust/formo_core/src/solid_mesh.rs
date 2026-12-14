// SPDX-License-Identifier: GPL-3.0-or-later
//! Build the exact, first-use corner index expected by Manifold3D.
use numpy::{PyArray1, PyArray2, PyArrayMethods};
use pyo3::{exceptions::PyValueError, prelude::*};
use std::collections::HashMap;

type Position = [f64; 3];
type InputRows<'py> = (
    Bound<'py, PyArray2<f64>>,
    Bound<'py, PyArray2<u32>>,
    Bound<'py, PyArray1<u32>>,
);

#[derive(Default)]
struct IndexedTriangles {
    keys: HashMap<(u64, u64, u64), u32, std::hash::BuildHasherDefault<crate::weld::CellHasher>>,
    positions: Vec<f64>,
    indices: Vec<u32>,
    faces: Vec<u32>,
}

impl IndexedTriangles {
    fn push(&mut self, triangle: [Position; 3], face: u32) {
        for p in triangle {
            let next = (self.positions.len() / 3) as u32;
            // Fresh NaNs never match. Zeros compare equal, but the sign of
            // the first vertex is part of the coordinates passed to Mesh64.
            let id = if p.iter().any(|x| x.is_nan()) {
                next
            } else {
                let [x, y, z] = p.map(|x| if x == 0. { 0 } else { x.to_bits() });
                *self.keys.entry((x, y, z)).or_insert(next)
            };
            if id == next {
                self.positions.extend(p);
            }
            self.indices.push(id);
        }
        self.faces.push(face);
    }

    fn into_python(self, py: Python<'_>) -> PyResult<InputRows<'_>> {
        let n = self.positions.len() / 3;
        let nt = self.faces.len();
        Ok((
            PyArray1::from_vec(py, self.positions).reshape([n, 3])?,
            PyArray1::from_vec(py, self.indices).reshape([nt, 3])?,
            PyArray1::from_vec(py, self.faces),
        ))
    }
}

fn check_range(base: u32, count: usize) -> PyResult<()> {
    if count as u64 > u64::from(u32::MAX - base) + 1 {
        return Err(PyValueError::new_err("face id out of range"));
    }
    Ok(())
}

#[pyfunction]
pub(crate) fn solid_triangles(
    py: Python<'_>,
    faces: Vec<Vec<[Position; 3]>>,
    base: u32,
) -> PyResult<InputRows<'_>> {
    check_range(base, faces.len())?;
    if faces.iter().map(Vec::len).sum::<usize>() > u32::MAX as usize / 3 {
        return Err(PyValueError::new_err("too many triangle corners"));
    }
    let out = py.detach(move || {
        let mut out = IndexedTriangles::default();
        for (offset, face) in faces.into_iter().enumerate() {
            for tri in face {
                out.push(tri, base + offset as u32)
            }
        }
        out
    });
    out.into_python(py)
}

/// Validate volume using the very triangles to be indexed for the boolean.
#[pyfunction(signature = (faces, base, hypot=None, projection=None))]
pub(crate) fn solid_shell<'py>(
    py: Python<'py>,
    faces: Vec<crate::shell::FaceShape>,
    base: u32,
    hypot: Option<&str>,
    projection: Option<numpy::PyReadonlyArray2<'py, f64>>,
) -> PyResult<(Option<f64>, InputRows<'py>)> {
    check_range(base, faces.len())?;
    let mut indexed = IndexedTriangles::default();
    let (_, _, volume) =
        crate::shell::walk_shell(py, faces, true, hypot, projection, |face, tri| {
            indexed.push(tri, base + face as u32)
        })?;
    Ok((volume, indexed.into_python(py)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_position_preserves_the_sign_of_zero() {
        let mut out = IndexedTriangles::default();
        out.push([[-0., 1., 2.], [0., 1., 2.], [f64::NAN, 1., 2.]], 4);
        out.push([[0., 1., 2.], [f64::NAN, 1., 2.], [0., 1., 2.]], 6);
        assert_eq!(out.indices, [0, 0, 1, 0, 2, 0]);
        assert!(out.positions[0].is_sign_negative());
        assert_eq!(out.faces, [4, 6]);
    }
}

type Vertex = [f32; 3];

fn is_straight([cross, left, right, dot]: [f64; 4], tol: f64) -> bool {
    let product = left * right;
    let scale = if product < 1e-12 { 1e-12 } else { product };
    cross <= tol * scale * 1e3 && dot > 0.
}

fn measures(a: Vertex, b: Vertex, c: Vertex, h: crate::facegeom::Hypot) -> [f64; 4] {
    use crate::facegeom::{length, V3};
    let v = |[x, y, z]: Vertex| V3(x, y, z);
    let left = v(b).sub(v(a));
    let right = v(c).sub(v(b));
    [
        length(left.cross(right, h), h),
        length(left, h),
        length(right, h),
        left.dot(right, h),
    ]
    .map(f64::from)
}

/// Remove a corner only if every ring through its rounded location goes
/// straight on, and every edited ring retains at least three vertices.
#[pyfunction(signature = (rings, tol, hypot=None, metrics=None))]
pub(crate) fn solid_ring_edits(
    py: Python<'_>,
    rings: Vec<Vec<Vertex>>,
    tol: f64,
    hypot: Option<&str>,
    metrics: Option<Vec<[f64; 4]>>,
) -> PyResult<Vec<(usize, Vec<usize>)>> {
    use crate::segment_faces::point_key;
    let formula = hypot.map(crate::hypot_of).transpose()?;
    let count = rings.iter().map(Vec::len).sum::<usize>();
    if formula.is_none() && !metrics.as_ref().is_some_and(|rows| rows.len() == count) {
        return Err(PyValueError::new_err("expected corner measurements"));
    }
    Ok(py.detach(move || {
        let mut locked = std::collections::HashSet::with_capacity(count);
        let mut keys = Vec::with_capacity(count);
        let mut supplied = metrics.unwrap_or_default().into_iter();
        for ring in &rings {
            let n = ring.len();
            for (i, &p) in ring.iter().enumerate() {
                let values = match formula {
                    Some(h) => measures(
                        ring[if i == 0 { n - 1 } else { i - 1 }],
                        p,
                        ring[(i + 1) % n],
                        h,
                    ),
                    None => supplied.next().expect("checked metric count"),
                };
                let key = point_key(p, 1e7);
                if !is_straight(values, tol) {
                    locked.insert(key);
                }
                keys.push(key);
            }
        }
        let mut out = Vec::new();
        let mut pos = 0;
        for (i, ring) in rings.iter().enumerate() {
            let row = &keys[pos..pos + ring.len()];
            pos += ring.len();
            if row.len() <= 3 {
                continue;
            }
            let keep: Vec<_> = row
                .iter()
                .enumerate()
                .filter_map(|(k, key)| (key.is_none() || locked.contains(key)).then_some(k))
                .collect();
            if keep.len() >= 3 && keep.len() != row.len() {
                out.push((i, keep));
            }
        }
        out
    }))
}
