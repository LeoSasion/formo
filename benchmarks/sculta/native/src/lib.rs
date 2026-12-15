// SPDX-License-Identifier: GPL-3.0-or-later
//! Audit-only adapter. Never imported by FORMO. Use the same float64,
//! uint32 triangle and source-face arrays as core.solids._to_manifold.
mod manifold;
use numpy::ndarray::Array2;
use numpy::{IntoPyArray, PyArray1, PyArray2, PyReadonlyArray1, PyReadonlyArray2};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use sculta_core::boolean::{boolean_batch, boolean_op, with_tool_nudge_report, BoolOp, ToolNudge};
use sculta_core::math::Vec3;
use sculta_core::{features, spatial, FaceSelector, MeshInvariants, PolyMesh};
use serde_json::json;

#[pyclass(frozen)]
struct Probe {
    mesh: PolyMesh,
    nudges: Vec<ToolNudge>,
}

#[pyclass]
struct Rows {
    #[pyo3(get)]
    vert_properties: Py<PyArray2<f64>>,
    #[pyo3(get)]
    tri_verts: Py<PyArray2<u32>>,
    #[pyo3(get)]
    face_id: Py<PyArray1<u32>>,
}

fn invalid(s: impl Into<String>) -> PyErr {
    PyValueError::new_err(s.into())
}

#[pymethods]
impl Probe {
    #[new]
    fn new(
        points: PyReadonlyArray2<'_, f64>,
        triangles: PyReadonlyArray2<'_, u32>,
        ids: PyReadonlyArray1<'_, u32>,
    ) -> PyResult<Self> {
        let (points, triangles, ids) = (points.as_array(), triangles.as_array(), ids.as_array());
        if points.ncols() != 3 || triangles.ncols() != 3 || ids.len() != triangles.nrows() {
            return Err(invalid("invalid triangle rows"));
        }
        let mut mesh = PolyMesh::new();
        mesh.verts.reserve(points.nrows());
        mesh.faces.reserve(triangles.nrows());
        for p in points.rows() {
            if p.iter().any(|v| !v.is_finite()) {
                return Err(invalid("nonfinite point"));
            }
            mesh.add_vert(Vec3::new(p[0], p[1], p[2]));
        }
        for (t, &source) in triangles.rows().into_iter().zip(ids.iter()) {
            let indices = [t[0] as usize, t[1] as usize, t[2] as usize];
            if indices.iter().any(|&i| i >= mesh.verts.len()) {
                return Err(invalid("invalid triangle index"));
            }
            let i = mesh.add_face(indices.to_vec(), 0, Some(&format!("src_{source}")));
            mesh.faces[i].lineage = u64::from(source) + 1;
        }
        Ok(Self {
            mesh,
            nudges: vec![],
        })
    }

    fn subtract(&self, cutter: &Self, check_overlap: bool) -> PyResult<Self> {
        let (mesh, nudges) = with_tool_nudge_report(|| {
            if check_overlap
                && boolean_op(&self.mesh, &cutter.mesh, BoolOp::Intersect, None, 1)?
                    .faces
                    .is_empty()
            {
                return Err("no overlap".to_string());
            }
            boolean_op(&self.mesh, &cutter.mesh, BoolOp::Difference, None, 2)
        })
        .map_err(invalid)?;
        Ok(Self { mesh, nudges })
    }

    fn batch(&self, cutters: Vec<PyRef<'_, Self>>) -> PyResult<Self> {
        let tools: Vec<_> = cutters.iter().map(|p| p.mesh.clone()).collect();
        let (mesh, nudges) = with_tool_nudge_report(|| {
            boolean_batch(&self.mesh, &tools, BoolOp::Difference, None, 3)
        })
        .map_err(invalid)?;
        Ok(Self { mesh, nudges })
    }

    fn audit(&self) -> String {
        let events: Vec<_> = self
            .nudges
            .iter()
            .map(|n| {
                json!({
                    "kind":format!("{:?}",n.kind),"distance":n.displacement,
                    "step":n.op_id,"attempt":n.attempt,"approximate":n.kind.perturbs_result()
                })
            })
            .collect();
        let mut missing_source = 0;
        let mut mismatch = 0;
        for f in &self.mesh.faces {
            let source = f
                .tags
                .iter()
                .find_map(|tag| tag.as_str().strip_prefix("src_")?.parse::<u64>().ok());
            if source.is_none() {
                missing_source += 1;
            } else if source.map(|v| v + 1) != Some(f.lineage) {
                mismatch += 1;
            }
        }
        json!({"nudges":events, "missing_source":missing_source,
               "lineage_mismatch":mismatch,"geometry":MeshInvariants::compute(&self.mesh)})
        .to_string()
    }

    fn to_mesh64(&self, py: Python<'_>) -> PyResult<Rows> {
        let verts: Vec<_> = self.mesh.verts.iter().flat_map(|v| v.to_array()).collect();
        let mut tris = vec![];
        let mut ids = vec![];
        for (i, face) in self.mesh.faces.iter().enumerate() {
            let id = face
                .tags
                .iter()
                .find_map(|tag| tag.as_str().strip_prefix("src_")?.parse::<u32>().ok())
                .unwrap_or(u32::MAX);
            for tri in self.mesh.triangulate_face(i) {
                tris.extend(tri.map(|v| v as u32));
                ids.push(id);
            }
        }
        Ok(Rows {
            vert_properties: Array2::from_shape_vec((self.mesh.verts.len(), 3), verts)
                .unwrap()
                .into_pyarray(py)
                .unbind(),
            tri_verts: Array2::from_shape_vec((ids.len(), 3), tris)
                .unwrap()
                .into_pyarray(py)
                .unbind(),
            face_id: ids.into_pyarray(py).unbind(),
        })
    }

    fn invariants(&self) -> (bool, usize, usize, usize, f64) {
        let inv = MeshInvariants::compute(&self.mesh);
        (
            inv.watertight,
            inv.boundary_edges,
            inv.non_manifold_edges,
            inv.non_manifold_verts,
            inv.volume,
        )
    }

    fn features(&self) -> String {
        json!(features::extract_features(&self.mesh)).to_string()
    }

    fn section(&self, z: f64) -> String {
        json!(spatial::section_z(&self.mesh, z)).to_string()
    }

    fn clearance(&self, other: &Self) -> String {
        json!(spatial::clearance(&self.mesh, &other.mesh)).to_string()
    }

    fn contact(&self, other: &Self, tolerance: f64) -> (String, f64) {
        let (kind, distance) =
            spatial::classify_contact(&self.mesh, &other.mesh, 0.0, Some(tolerance));
        (kind.as_str().into(), distance)
    }

    fn selector(&self) -> Vec<usize> {
        FaceSelector::Top.select(&self.mesh)
    }
}

#[pymodule]
fn sculta_probe(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<manifold::Manifold16>()?;
    module.add_class::<manifold::Manifold19>()?;
    module.add_class::<Probe>()
}
