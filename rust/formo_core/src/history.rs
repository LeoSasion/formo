// SPDX-License-Identifier: GPL-3.0-or-later
//! Compact history coordinates. The document retains the actual vertex objects.
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyType};

/// A snapshot never aliases a live QVector3D or stores Python references.
#[pyclass(frozen, module = "formo_core")]
pub(crate) struct PositionSnapshot(Vec<f32>);

impl PositionSnapshot {
    fn replay<'py>(
        &self,
        vertices: &Bound<'py, PyList>,
        vector: &Bound<'py, PyType>,
        mut write: impl FnMut(Bound<'py, PyAny>, Bound<'py, PyAny>) -> PyResult<()>,
    ) -> PyResult<()> {
        let mut rows = self.0.chunks_exact(3);
        for vertex in vertices.iter() {
            let p = rows.next().ok_or_else(|| {
                PyValueError::new_err("zip() argument 2 is shorter than argument 1")
            })?;
            write(vertex, vector.call1((p[0], p[1], p[2]))?)?;
        }
        if rows.next().is_some() {
            return Err(PyValueError::new_err(
                "zip() argument 2 is longer than argument 1",
            ));
        }
        Ok(())
    }
}

#[pymethods]
impl PositionSnapshot {
    #[new]
    fn new<'py>(
        py: Python<'py>,
        vertices: &Bound<'py, PyList>,
        vector: &Bound<'py, PyType>,
    ) -> PyResult<Self> {
        crate::mesh_plan::checkpoint_rows(py, vertices, vector).map(Self)
    }

    /// Each row already went through the same f32 conversion as QVector3D.
    /// Numeric equality treats opposite zeros equally and a NaN as unequal.
    fn __eq__(&self, other: &Self) -> bool {
        self.0.iter().eq(other.0.iter())
    }

    /// Assign each new vector immediately, with no list of coordinate triples.
    fn restore<'py>(
        &self,
        py: Python<'py>,
        vertices: &Bound<'py, PyList>,
        vector: &Bound<'py, PyType>,
    ) -> PyResult<()> {
        let position = pyo3::intern!(py, "position");
        self.replay(vertices, vector, |v, p| v.setattr(position, p))
    }

    /// A script requesting the public state owns editable position copies.
    fn mapping<'py>(
        &self,
        py: Python<'py>,
        vertices: &Bound<'py, PyList>,
        vector: &Bound<'py, PyType>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let result = PyDict::new(py);
        self.replay(vertices, vector, |v, p| result.set_item(v, p))?;
        Ok(result)
    }
}

/// Project an existing mutable host graph into one private definition.
/// Keep the original alive while its identities index the copy memo. No
/// positions are welded and no incidence is inferred from geometry.
#[pyfunction]
pub(crate) fn model_fork_mesh<'py>(
    py: Python<'py>,
    source: &Bound<'py, PyAny>,
    types: (
        Bound<'py, PyType>,
        Bound<'py, PyType>,
        Bound<'py, PyType>,
        Bound<'py, PyType>,
    ),
) -> PyResult<Bound<'py, PyAny>> {
    use pyo3::types::PySet;
    let (mesh, vertex, edge, face) = types;
    let old_vertices = source.getattr("vertices")?.cast_into::<PyList>()?;
    let old_edges = source.getattr("edges")?.cast_into::<PyList>()?;
    let old_faces = source.getattr("faces")?.cast_into::<PyList>()?;
    let memo = PyDict::new(py);
    let deepcopy = py.import("copy")?.getattr("deepcopy")?;
    let get = |value: &Bound<'py, PyAny>| {
        memo.get_item(value.as_ptr() as usize)?
            .ok_or_else(|| PyValueError::new_err("Topology references a missing mesh record."))
    };
    let map = |values: &Bound<'py, PyAny>| {
        values
            .cast::<PyList>()?
            .iter()
            .map(|v| get(&v))
            .collect::<PyResult<Vec<_>>>()
    };
    let vertices = PyList::empty(py);
    let edges = PyList::empty(py);
    let faces = PyList::empty(py);
    for v in old_vertices.iter() {
        let new = vertex.call1((v.getattr(pyo3::intern!(py, "position"))?,))?;
        memo.set_item(v.as_ptr() as usize, &new)?;
        vertices.append(new)?;
    }
    let mut pending = Vec::new();
    let attrs = pyo3::intern!(py, "attrs");
    let interior = pyo3::intern!(py, "interior");
    for f in old_faces.iter() {
        let ring = map(&f.getattr(pyo3::intern!(py, "loop"))?)?;
        let holes = f
            .getattr(pyo3::intern!(py, "hole_loops"))?
            .cast_into::<PyList>()?
            .iter()
            .map(|hole| map(&hole))
            .collect::<PyResult<Vec<_>>>()?;
        let new = face.call1((ring, holes))?;
        new.setattr(interior, f.getattr(interior)?)?;
        let data = f.getattr(attrs)?;
        if !data.cast::<PyDict>()?.is_empty() {
            pending.push((new.clone(), attrs, data));
        }
        memo.set_item(f.as_ptr() as usize, &new)?;
        faces.append(new)?;
    }
    let flags = [
        pyo3::intern!(py, "soft"),
        pyo3::intern!(py, "curve"),
        pyo3::intern!(py, "layer"),
        pyo3::intern!(py, "hidden"),
    ];
    let material = pyo3::intern!(py, "material");
    let radial = pyo3::intern!(py, "faces");
    for e in old_edges.iter() {
        let a = get(&e.getattr(pyo3::intern!(py, "v0"))?)?;
        let b = get(&e.getattr(pyo3::intern!(py, "v1"))?)?;
        let new = edge.call1((&a, &b))?;
        for v in [&a, &b] {
            v.getattr(pyo3::intern!(py, "edges"))?
                .cast::<PySet>()?
                .add(&new)?;
        }
        let linked = new.getattr(radial)?.cast_into::<PyList>()?;
        for f in e.getattr(radial)?.cast::<PyList>()?.iter() {
            linked.append(get(&f)?)?;
        }
        for name in flags {
            new.setattr(name, e.getattr(name)?)?;
        }
        let paint = e.getattr(material)?;
        if !paint.is_none() {
            pending.push((new.clone(), material, paint));
        }
        memo.set_item(e.as_ptr() as usize, &new)?;
        edges.append(new)?;
    }
    // Attribute records may refer to other objects in this definition.
    // Resolve them only once the identity map is complete.
    for (target, name, data) in pending {
        target.setattr(name, deepcopy.call1((data, &memo))?)?;
    }
    let registry = PyDict::new(py);
    for (key, v) in source.getattr("_registry")?.cast::<PyDict>()?.iter() {
        registry.set_item(key, get(&v)?)?;
    }
    let result = mesh.call0()?;
    result.call_method1("_replace_geometry", (vertices, edges, faces, registry))?;
    let displaced = source.getattr("_displaced")?;
    if !displaced.cast::<PyDict>()?.is_empty() {
        result.setattr("_displaced", deepcopy.call1((displaced, memo))?)?;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordered_float32_rows() {
        let one = PositionSnapshot(vec![1.0, -0.0, f32::INFINITY]);
        assert!(one.__eq__(&PositionSnapshot(vec![1.0, 0.0, f32::INFINITY])));
        assert!(!one.__eq__(&PositionSnapshot(vec![0.0, 1.0, f32::INFINITY])));
        assert!(!one.__eq__(&PositionSnapshot(Vec::new())));
        let nan = PositionSnapshot(vec![f32::NAN; 3]);
        assert!(!nan.__eq__(&nan));
    }
}
