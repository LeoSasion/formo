// SPDX-License-Identifier: GPL-3.0-or-later
//! Incidence by vertex identity and ordered volume of a tagged face set.
use crate::skin::incidence::{Components, Inspection};
use numpy::PyReadonlyArray3;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyList;
use std::collections::HashMap;

struct FaceSet<'py> {
    faces: Vec<Bound<'py, PyAny>>,
    rows: Vec<Vec<Vec<usize>>>,
}

fn on_skin(py: Python<'_>, face: &Bound<'_, PyAny>) -> PyResult<bool> {
    match face.getattr(pyo3::intern!(py, "interior")) {
        Ok(value) => Ok(!value.is_truthy()?),
        Err(error) if error.is_instance_of::<pyo3::exceptions::PyAttributeError>(py) => Ok(true),
        Err(error) => Err(error),
    }
}

type EdgeReport<'py> = (
    Vec<Bound<'py, PyAny>>,
    Vec<Bound<'py, PyAny>>,
    Vec<Bound<'py, PyAny>>,
    Option<Vec<usize>>,
    bool,
);

/// Restore the actual edge objects in mesh order. Skin valence excludes
/// partitions, but even a marked or foreign face counts for raw closure.
#[pyfunction]
pub fn inspector_edge_incidence<'py>(
    py: Python<'py>,
    faces: &Bound<'py, PyList>,
    edges: &Bound<'py, PyList>,
) -> PyResult<EdgeReport<'py>> {
    let mut scan = Inspection::new(faces.len());
    let mut rows = None;
    for (index, edge) in edges.iter().enumerate() {
        let linked = edge
            .getattr(pyo3::intern!(py, "faces"))?
            .cast_into::<PyList>()?;
        // Once we see an opening, no more face identities are needed.
        let labels = (scan.components.is_some() && linked.len() >= 2)
            .then(|| rows.get_or_insert_with(|| super::orientation::face_rows(faces)));
        scan.edge::<PyErr>(
            index,
            linked.iter().map(|face| {
                let row = labels
                    .as_ref()
                    .and_then(|map| map.get(&face.as_ptr()).copied());
                Ok((on_skin(py, &face)?, row))
            }),
        )?;
    }
    let original = |indices: Vec<usize>| {
        indices
            .into_iter()
            .map(|i| edges.get_item(i))
            .collect::<PyResult<_>>()
    };
    let closed = scan.issues.watertight(faces.len());
    Ok((
        original(scan.issues.loose)?,
        original(scan.issues.boundary)?,
        original(scan.issues.non_manifold)?,
        scan.components.map(Components::labels),
        closed,
    ))
}

/// Resolve object identity once in the Python host. Keep all selected
/// faces and their vertices alive until the ordered result is restored.
fn face_set<'py>(
    py: Python<'py>,
    faces: &Bound<'py, PyAny>,
    include_partitions: bool,
) -> PyResult<FaceSet<'py>> {
    fn vertices(ring: &Bound<'_, PyAny>) -> PyResult<Vec<usize>> {
        ring.try_iter()?
            .map(|value| Ok(value?.as_ptr() as usize))
            .collect()
    }

    let mut originals = Vec::new();
    let mut rows = Vec::new();
    for face in faces.try_iter()? {
        let face = face?;
        if !include_partitions && !on_skin(py, &face)? {
            continue;
        }
        let mut rings = vec![vertices(&face.getattr(pyo3::intern!(py, "loop"))?)?];
        for hole in face.getattr(pyo3::intern!(py, "hole_loops"))?.try_iter()? {
            rings.push(vertices(&hole?)?);
        }
        rows.push(rings);
        originals.push(face);
    }
    Ok(FaceSet {
        faces: originals,
        rows,
    })
}

#[pyfunction]
pub fn inspector_internal_faces<'py>(
    py: Python<'py>,
    faces: &Bound<'py, PyAny>,
) -> PyResult<Vec<Bound<'py, PyAny>>> {
    let FaceSet { faces, rows } = face_set(py, faces, false)?;
    let found = py.detach(|| crate::skin::from_loops(&rows));
    Ok(found.into_iter().map(|i| faces[i].clone()).collect())
}

type FacePair<'py> = (Bound<'py, PyAny>, Bound<'py, PyAny>);

/// Repairs consider marked partitions too. Return the actual objects,
/// in mesh order, so a caller can recheck one item or repair all copies.
#[pyfunction]
pub fn inspector_duplicate_faces<'py>(
    py: Python<'py>,
    faces: &Bound<'py, PyAny>,
) -> PyResult<Vec<FacePair<'py>>> {
    let FaceSet { faces, rows } = face_set(py, faces, true)?;
    let pairs = py.detach(|| {
        crate::skin::originals(&rows)
            .enumerate()
            .filter_map(|(i, original)| original.map(|first| (first, i)))
            .collect::<Vec<_>>()
    });
    Ok(pairs
        .into_iter()
        .map(|(a, b)| (faces[a].clone(), faces[b].clone()))
        .collect())
}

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

use crate::skin::volume::SignedVolume;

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
