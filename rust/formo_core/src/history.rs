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
