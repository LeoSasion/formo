// SPDX-License-Identifier: GPL-3.0-or-later
//! Same projection and failure handling for both Manifold revisions.
use super::{invalid, Rows};
use numpy::ndarray::Array2;
use numpy::{IntoPyArray, PyReadonlyArray1, PyReadonlyArray2};
use pyo3::prelude::*;
use serde_json::json;

macro_rules! adapter {
    ($name:ident,$lib:ident) => {
        #[pyclass(frozen)]
        pub(super) struct $name {
            mesh: $lib::manifold::Manifold,
        }

        impl $name {
            fn checked(mesh: $lib::manifold::Manifold) -> PyResult<Self> {
                if mesh.status() != $lib::types::Error::NoError {
                    return Err(invalid(format!("status {:?}", mesh.status())));
                }
                Ok(Self { mesh })
            }
        }

        #[pymethods]
        impl $name {
            #[new]
            fn new(
                points: PyReadonlyArray2<'_, f64>,
                triangles: PyReadonlyArray2<'_, u32>,
                ids: PyReadonlyArray1<'_, u32>,
                source: u32,
            ) -> PyResult<Self> {
                let (xyz, triangles, ids) = (points.as_array(), triangles.as_array(), ids.as_array());
                if xyz.ncols()!=3 || triangles.ncols()!=3 || triangles.nrows()!=ids.len()
                    || !xyz.iter().all(|v|v.is_finite())
                    || triangles.iter().any(|&v|v as usize >= xyz.nrows()) {
                    return Err(invalid("invalid mesh rows"));
                }
                let mesh = $lib::types::MeshGL64 {
                    num_prop:3,
                    vert_properties:xyz.iter().copied().collect(),
                    tri_verts:triangles.iter().copied().map(u64::from).collect(),
                    face_id:ids.iter().copied().map(u64::from).collect(),
                    run_index:vec![0,triangles.len() as u64],
                    run_original_id:vec![source],
                    ..Default::default()
                };
                Self::checked($lib::manifold::Manifold::from_mesh_gl64(&mesh))
            }

            fn subtract(&self, cutter:&Self, check_overlap:bool) -> PyResult<Self> {
                use $lib::types::OpType;
                if check_overlap && Self::checked(self.mesh.boolean(&cutter.mesh,OpType::Intersect))?.mesh.is_empty() {
                    return Err(invalid("no overlap"));
                }
                Self::checked(self.mesh.boolean(&cutter.mesh,OpType::Subtract))
            }

            fn batch(&self,cutters:Vec<PyRef<'_, Self>>) -> PyResult<Self> {
                let args:Vec<_>=std::iter::once(self.mesh.clone())
                    .chain(cutters.iter().map(|v|v.mesh.clone())).collect();
                Self::checked($lib::manifold::Manifold::batch_boolean(&args,$lib::types::OpType::Subtract))
            }

            fn to_mesh64(&self,py:Python<'_>)->PyResult<Rows>{
                let mesh=self.mesh.get_mesh_gl64(-1);
                if mesh.num_prop!=3 || mesh.face_id.len()!=mesh.num_tri() {
                    return Err(invalid("lost source"));
                }
                let narrow=|rows:Vec<u64>| rows.into_iter().map(|v|u32::try_from(v)
                    .map_err(|_|invalid("index overflow"))).collect::<PyResult<Vec<_>>>();
                let points=Array2::from_shape_vec((mesh.num_vert(),3),mesh.vert_properties)
                    .map_err(|_|invalid("vertex layout"))?;
                let faces=Array2::from_shape_vec((mesh.face_id.len(),3),narrow(mesh.tri_verts)?)
                    .map_err(|_|invalid("triangle layout"))?;
                Ok(Rows{ vert_properties:points.into_pyarray(py).unbind(),
                    tri_verts:faces.into_pyarray(py).unbind(),
                    face_id:narrow(mesh.face_id)?.into_pyarray(py).unbind() })
            }

            fn audit(&self)->String {
                let mesh=self.mesh.get_mesh_gl64(-1);
                let mut sources=std::collections::BTreeMap::<u32,std::collections::BTreeSet<u64>>::new();
                for (&run,window) in mesh.run_original_id.iter().zip(mesh.run_index.windows(2)) {
                    let span=(window[0] as usize/3)..(window[1] as usize/3);
                    if let Some(ids)=mesh.face_id.get(span) {
                        sources.entry(run).or_default().extend(ids.iter().copied());
                    }
                }
                json!({"triangles":mesh.num_tri(), "source_faces":sources, "flags":mesh.run_flags,
                    "missing_source":mesh.num_tri().saturating_sub(mesh.face_id.len()),
                    "volume":self.mesh.volume()}).to_string()
            }
        }
    }
}

adapter!(Manifold16, mr16);
adapter!(Manifold19, mr19);
