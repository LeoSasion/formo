// SPDX-License-Identifier: GPL-3.0-or-later
//! Incidence by vertex identity and ordered volume of a tagged face set.
use numpy::PyReadonlyArray3;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use std::collections::HashMap;

/// Rings include hole boundaries. Keep the objects alive for the whole pass:
/// neither coordinate equality nor a custom vertex hash defines a shared edge.
#[pyfunction]
pub fn shell_closed(rings: Vec<Vec<Py<PyAny>>>) -> bool {
    // A closed shell visits each undirected edge twice. Use the same
    // pair hashing as the topology plan, with a full-width vertex key.
    let capacity = rings.iter().map(Vec::len).sum::<usize>() / 2;
    let mut counts = HashMap::with_capacity_and_hasher(
        capacity,
        std::hash::BuildHasherDefault::<crate::weld::CellHasher>::default(),
    );
    for ring in &rings {
        for i in 0..ring.len() {
            let a = ring[i].as_ptr() as usize as u64;
            let b = ring[(i + 1) % ring.len()].as_ptr() as usize as u64;
            let n = counts.entry((a.min(b), a.max(b))).or_insert(0u8);
            *n += 1;
            if *n > 2 {
                return false;
            }
        }
    }
    counts.values().all(|&n| n == 2)
}

#[derive(Default)]
struct SignedVolume {
    first: Option<[f64; 3]>,
    total: f64,
}

impl SignedVolume {
    fn push(&mut self, triangle: [[f64; 3]; 3]) {
        // Subtract the very first triangle's corner in double precision.
        // Dividing each term before summing also affects low bits far from 0.
        let [x, y, z] = *self.first.get_or_insert(triangle[0]);
        let [[ax, ay, az], [bx, by, bz], [cx, cy, cz]] =
            triangle.map(|[a, b, c]| [a - x, b - y, c - z]);
        self.total +=
            (ax * (by * cz - bz * cy) - ay * (bx * cz - bz * cx) + az * (bx * cy - by * cx)) / 6.0;
    }
}

#[pyfunction]
pub fn shell_volume(py: Python<'_>, triangles: PyReadonlyArray3<'_, f64>) -> PyResult<f64> {
    let tris = triangles.as_array();
    let (_, corners, axes) = tris.dim();
    if (corners, axes) != (3, 3) {
        return Err(PyValueError::new_err(
            "expected (n,3,3) triangle coordinates",
        ));
    }
    Ok(py.detach(|| {
        let mut volume = SignedVolume::default();
        for t in tris.outer_iter() {
            volume.push(std::array::from_fn(|i| [t[[i, 0]], t[[i, 1]], t[[i, 2]]]));
        }
        volume.total.abs()
    }))
}

/// Combine the gross outer areas and signed volume without round-tripping
/// the cut triangles. If Qt's vector operations could not be calibrated,
/// use its original plane coordinates and let Qt measure the raw normals.
pub(crate) type FaceShape = (Vec<[f32; 3]>, Vec<Vec<[f32; 3]>>);
type ShellTotals = (Vec<f64>, Vec<[f32; 3]>, Option<f64>);

#[pyfunction(signature = (faces, closed, hypot=None, projection=None))]
pub fn shell_totals(
    py: Python<'_>,
    faces: Vec<FaceShape>,
    closed: bool,
    hypot: Option<&str>,
    projection: Option<numpy::PyReadonlyArray2<'_, f64>>,
) -> PyResult<ShellTotals> {
    walk_shell(py, faces, closed, hypot, projection, |_, _| {})
}

/// Feed any secondary consumer in face order, while each triangulation
/// is still resident. No intermediate triangle buffers cross Python.
pub(crate) fn walk_shell(
    py: Python<'_>,
    faces: Vec<FaceShape>,
    closed: bool,
    hypot: Option<&str>,
    projection: Option<numpy::PyReadonlyArray2<'_, f64>>,
    mut emit: impl FnMut(usize, [[f64; 3]; 3]) + Send,
) -> PyResult<ShellTotals> {
    use crate::facegeom::{self, V3};

    let h = hypot.map(crate::hypot_of).transpose()?;
    let projected = projection.as_ref().map(|p| p.as_array());
    let n: usize = faces
        .iter()
        .map(|(o, holes)| o.len() + holes.iter().map(Vec::len).sum::<usize>())
        .sum();
    if n > u32::MAX as usize
        || (closed && h.is_none() && !projected.as_ref().is_some_and(|uv| uv.dim() == (n, 2)))
    {
        return Err(PyValueError::new_err(
            "invalid shell positions or projection",
        ));
    }
    Ok(py.detach(move || {
        let mut volume = SignedVolume::default();
        let mut areas = Vec::new();
        let mut normals = Vec::new();
        let mut points = Vec::new();
        let mut ids = Vec::new();
        let mut base = 0;
        for (face, (outer, holes)) in faces.into_iter().enumerate() {
            points.clear();
            points.extend(outer.iter().map(|&[x, y, z]| V3(x, y, z)));
            let raw = if points.len() >= 3 {
                facegeom::newell(points.iter().copied())
            } else {
                V3(0., 0., 0.)
            };
            let normal = if let Some(formula) = h {
                let length = facegeom::length(raw, formula);
                areas.push(0.5 * f64::from(length));
                Some((facegeom::mesh_normal_from_newell(raw, length), formula))
            } else {
                normals.push([raw.0, raw.1, raw.2]);
                None
            };
            if !closed {
                continue;
            }
            for ring in &holes {
                points.extend(ring.iter().map(|&[x, y, z]| V3(x, y, z)));
            }
            ids.extend(ids.len() as u32..points.len() as u32);
            let mut rings = vec![&ids[..outer.len()]];
            let mut start = outer.len();
            for ring in &holes {
                rings.push(&ids[start..start + ring.len()]);
                start += ring.len();
            }
            let cuts = if let Some((direction, formula)) = normal {
                facegeom::triangles(&points, &rings, direction, formula)
            } else {
                let uv = projected.as_ref().expect("projection checked above");
                facegeom::projected_triangles(&rings, |i| {
                    let j = base + i as usize;
                    (uv[[j, 0]], uv[[j, 1]])
                })
            };
            for triangle in cuts.as_slice() {
                let xyz = triangle.map(|i| {
                    let V3(x, y, z) = points[i as usize];
                    [f64::from(x), f64::from(y), f64::from(z)]
                });
                volume.push(xyz);
                emit(face, xyz);
            }
            base += points.len();
        }
        (areas, normals, closed.then(|| volume.total.abs()))
    }))
}

/// Accumulate two deliberately different quantities over the same triangles:
/// component winding uses Qt vectors relative to the origin, physical volume
/// uses the first triangle corner in f64 and the original global face order.
#[pyfunction(signature=(triangles,counts,labels,hypot=None,*,qt_vector=None))]
pub fn skin_moments(
    py: Python<'_>,
    triangles: PyReadonlyArray3<'_, f32>,
    counts: Vec<usize>,
    labels: Vec<usize>,
    hypot: Option<&str>,
    qt_vector: Option<&Bound<'_, PyAny>>,
) -> PyResult<(Vec<bool>, f64)> {
    use crate::facegeom::V3;
    let tris = triangles.as_array();
    let (n, corners, axes) = tris.dim();
    if (corners, axes) != (3, 3)
        || counts.len() != labels.len()
        || counts.iter().copied().try_fold(0usize, usize::checked_add) != Some(n)
        || labels.iter().any(|&k| k >= labels.len())
    {
        return Err(PyValueError::new_err("invalid component triangle rows"));
    }
    let moments = |term: &dyn Fn(V3, V3, V3) -> PyResult<f64>| -> PyResult<(Vec<bool>, f64)> {
        let mut totals = vec![0.; labels.iter().max().map_or(0, |x| x + 1)];
        let mut volume = SignedVolume::default();
        let mut offset = 0;
        for (count, label) in counts.into_iter().zip(labels) {
            for row in offset..offset + count {
                let t: [[f32; 3]; 3] =
                    std::array::from_fn(|i| std::array::from_fn(|j| tris[[row, i, j]]));
                volume.push(t.map(|p| p.map(f64::from)));
                let [a, b, c] = t.map(|[x, y, z]| V3(x, y, z));
                totals[label] += term(a, b, c)?;
            }
            offset += count;
        }
        Ok((
            totals.into_iter().map(|sum| sum / 6. <= 0.).collect(),
            volume.total.abs(),
        ))
    };
    if let Some(h) = hypot.map(crate::hypot_of).transpose()? {
        return py.detach(|| moments(&|a, b, c| Ok(f64::from(a.dot(b.cross(c, h), h)))));
    }
    let ty = qt_vector.ok_or_else(|| PyValueError::new_err("expected Qt vector arithmetic"))?;
    let dot = ty.getattr("dotProduct")?;
    let cross = ty.getattr("crossProduct")?;
    let point = |v: V3| ty.call1((v.0, v.1, v.2));
    moments(&|a, b, c| {
        dot.call1((point(a)?, cross.call1((point(b)?, point(c)?))?))?
            .extract()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_terms_in_triangle_order_and_local_frame() {
        let mut v = SignedVolume::default();
        let o = [6_000_000.0, -500_000.0, 2_000.0];
        v.push([o; 3]);
        let a = [o[0] + 0.25, o[1], o[2]];
        let b = [o[0], o[1] + 0.5, o[2]];
        let c = [o[0], o[1], o[2] + 3.0];
        v.push([a, b, c]);
        assert_eq!(v.total, 0.0625);
        v.push([a, c, b]);
        assert_eq!(v.total, 0.0);
    }
}
