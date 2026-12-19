// SPDX-License-Identifier: GPL-3.0-or-later
//! Snapshot ordinary selectable lines without constructing a list and a
//! dictionary per segment. A snapshot owns only immutable coordinates and IDs.

use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyFloat, PyList, PyString, PyTuple, PyType};

pub(crate) struct Line {
    pub(crate) points: [Py<PyTuple>; 2],
    pub(crate) owner: Option<Py<PyString>>,
    pub(crate) id: Py<PyString>,
}

#[pyclass(frozen, module = "formo_core")]
pub(crate) struct ActiveEdges(pub(crate) Vec<Line>);

/// The active mesh already owns all positions and mesh_point uses id(position)
/// to share their exact Python tuples across triangles, outlines and lines.
/// Leave a free endpoint to the normal reader at its original visit position.
fn point(
    vertex: Bound<'_, PyAny>,
    vertex_type: &Bound<'_, PyType>,
    coordinates: &Bound<'_, PyDict>,
) -> PyResult<Option<Py<PyTuple>>> {
    if !vertex.get_type().is(vertex_type) {
        return Ok(None);
    }
    let pos = vertex.getattr(pyo3::intern!(vertex.py(), "position"))?;
    let Some(item) = coordinates.get_item(pos.as_ptr() as usize)? else {
        return Ok(None);
    };
    let Ok(tuple) = item.cast_into_exact::<PyTuple>() else {
        return Ok(None);
    };
    Ok(
        (tuple.len() == 3 && tuple.iter().all(|v| v.is_exact_instance_of::<PyFloat>()))
            .then(|| tuple.unbind()),
    )
}

#[pymethods]
impl ActiveEdges {
    #[staticmethod]
    fn capture<'py>(
        edges: &Bound<'py, PyList>,
        ids: &Bound<'py, PyDict>,
        editable: &Bound<'py, PyDict>,
        coordinates: &Bound<'py, PyDict>,
        types: (Bound<'py, PyType>, Bound<'py, PyType>, Bound<'py, PyType>),
    ) -> PyResult<Option<Self>> {
        let (edge_type, vertex_type, face_type) = types;
        if edges.is_empty()
            || edges.len() != ids.len()
            || ids.iter().any(|(k, _)| !k.get_type().is(&edge_type))
            || editable.iter().any(|(k, _)| !k.get_type().is(&face_type))
        {
            return Ok(None);
        }
        let py = edges.py();
        let mut rows = Vec::with_capacity(edges.len());
        for edge in edges.iter() {
            if !edge.get_type().is(&edge_type)
                || !edge.getattr(pyo3::intern!(py, "curve"))?.is_none()
                || !edge
                    .getattr(pyo3::intern!(py, "soft"))?
                    .is(PyBool::new(py, false))
                || !edge
                    .getattr(pyo3::intern!(py, "hidden"))?
                    .is(PyBool::new(py, false))
            {
                return Ok(None);
            }
            let Some(id) = ids.get_item(&edge)? else {
                return Ok(None);
            };
            let Ok(id) = id.cast_into_exact::<PyString>() else {
                return Ok(None);
            };
            let faces = edge.getattr(pyo3::intern!(py, "faces"))?;
            let Ok(faces) = faces.cast_exact::<PyList>() else {
                return Ok(None);
            };
            // The radial order is independent of the order of editable faces.
            let mut owner = None;
            for face in faces.iter() {
                if !face.get_type().is(&face_type) {
                    return Ok(None);
                }
                if let Some(value) = editable.get_item(face)? {
                    let Ok(value) = value.cast_into_exact::<PyString>() else {
                        return Ok(None);
                    };
                    owner = Some(value.unbind());
                    break;
                }
            }
            let Some(a) = point(
                edge.getattr(pyo3::intern!(py, "v0"))?,
                &vertex_type,
                coordinates,
            )?
            else {
                return Ok(None);
            };
            let Some(b) = point(
                edge.getattr(pyo3::intern!(py, "v1"))?,
                &vertex_type,
                coordinates,
            )?
            else {
                return Ok(None);
            };
            rows.push(Line {
                points: [a, b],
                owner,
                id: id.unbind(),
            });
        }
        Ok(Some(Self(rows)))
    }

    fn rows<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyList>> {
        let result = PyList::empty(py);
        for line in &self.0 {
            let row = PyDict::new(py);
            row.set_item("points", PyList::new(py, &line.points)?)?;
            row.set_item("object", line.owner.as_ref())?;
            row.set_item("id", &line.id)?;
            result.append(row)?;
        }
        Ok(result)
    }
}
