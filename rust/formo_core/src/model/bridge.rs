// SPDX-License-Identifier: GPL-3.0-or-later
//! Temporary live scene adapter. Pass records directly via PyO3, never a
//! serialized duplicate of the scene. The host publishes one prepared patch.
use super::analysis::Surface;
use super::{Access, Context, Host, Patch, Result};
use formo_api::{Action, Changes, Failure, Material, Measurement, Object};
use pyo3::prelude::*;
use pythonize::{depythonize, pythonize};
use serde::de::DeserializeOwned;

struct Live<'py> {
    scene: Bound<'py, PyAny>,
    ctx: Context,
}

fn invalid_scene() -> Failure {
    Failure::new(
        "document",
        "The live document could not supply this record.",
    )
}

fn read<T: DeserializeOwned>(value: PyResult<Bound<'_, PyAny>>) -> Result<T> {
    let data = value.map_err(|_| invalid_scene())?;
    depythonize(&data).map_err(|_| invalid_scene())
}

impl Host for Live<'_> {
    fn context(&self) -> &Context {
        &self.ctx
    }

    fn object(&self, id: &str) -> Result<Option<Object>> {
        read(self.scene.call_method1("object", (id,)))
    }

    fn objects(&self, offset: usize, limit: usize) -> Result<(usize, Vec<Object>)> {
        read(self.scene.call_method1("objects", (offset, limit)))
    }

    fn material(&self, name: &str) -> Result<Option<Material>> {
        read(self.scene.call_method1("material", (name,)))
    }

    fn materials(&self, offset: usize, limit: usize) -> Result<(usize, Vec<Material>)> {
        read(self.scene.call_method1("materials", (offset, limit)))
    }

    fn local_measurement(&self, id: &str) -> Result<Measurement> {
        let summary: Option<Measurement> =
            read(self.scene.call_method1("local_measurement", (id,)))?;
        summary.ok_or_else(|| Failure::new("geometry", "Measure a nonempty, unrotated leaf mesh."))
    }

    fn surface(&self, id: &str) -> Result<Surface> {
        let record = self
            .scene
            .call_method1("surface", (id,))
            .map_err(|_| invalid_scene())?;
        if record.is_instance_of::<pyo3::types::PyString>() {
            return Err(Failure::new(
                "placement",
                "Inspect an unrotated mesh without children, images or managed openings.",
            ));
        }
        if record.is_none() {
            return Err(Failure::new(
                "limit",
                "Select a nonempty mesh within the analysis budget.",
            ));
        }
        project(&record).ok_or_else(|| {
            Failure::new(
                "geometry",
                "Cannot inspect this mesh without changing its face boundaries.",
            )
        })
    }

    fn commit(&mut self, patch: Patch) -> Result<()> {
        let py = self.scene.py();
        let data = pythonize(py, &patch).map_err(|_| invalid_scene())?;
        let changes = pythonize(py, &patch.changes()).map_err(|_| invalid_scene())?;
        self.scene
            .call_method1("commit", (data, changes))
            .map_err(|_| {
                Failure::new("commit", "The workbench could not commit the model batch.")
            })?;
        self.ctx.generation += 1;
        Ok(())
    }

    fn history(&mut self, action: Action) -> Result<Changes> {
        let undo = action == Action::Undo;
        let changes: Option<Changes> = read(self.scene.call_method1("history", (undo,)))?;
        let changes = changes.ok_or_else(|| {
            Failure::new(
                "history",
                "The next history entry is not an available model batch.",
            )
        })?;
        self.ctx.generation += 1;
        Ok(if undo { changes.inverse() } else { changes })
    }
}

#[pyfunction]
pub(crate) fn model_request<'py>(
    scene: Bound<'py, PyAny>,
    request: &[u8],
    allow_edit: bool,
) -> PyResult<Bound<'py, PyAny>> {
    let py = scene.py();
    let ctx = depythonize(&scene.call_method0("context")?)?;
    let access = if allow_edit {
        Access::OWNER
    } else {
        Access::READ
    };
    let reply = super::execute_json(&mut Live { scene, ctx }, access, request);
    Ok(pythonize(py, &reply)?)
}

#[pyfunction]
pub(crate) fn model_schema(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
    Ok(pythonize(py, &formo_api::request_schema())?)
}

/// Existing FORMO ring projection handles holes. A holed face must retain
/// every boundary edge exactly once. Reject incomplete triangulations.
fn project(record: &Bound<'_, PyAny>) -> Option<Surface> {
    use crate::facegeom::{self, V3};
    use crate::mesh_plan::partition_rows;
    use numpy::{PyReadonlyArray1, PyReadonlyArray2, PyUntypedArrayMethods};
    use sculta_core::{math::Vec3, PolyMesh};
    type Buffers<'py> = (
        PyReadonlyArray2<'py, f64>,
        PyReadonlyArray1<'py, i64>,
        PyReadonlyArray1<'py, i64>,
        PyReadonlyArray1<'py, i64>,
        usize,
        Option<String>,
        Bound<'py, PyAny>,
    );
    let (points, corners, sizes, counts, loose, hypot, source): Buffers<'_> =
        record.extract().ok()?;
    if points.shape()[1] != 3
        || points.shape()[0] > 8192
        || counts.len() > 8192
        || corners.len() > 32768
    {
        return None;
    }
    let points = points.as_slice().ok()?.as_chunks::<3>().0;
    let mut mesh = PolyMesh::new();
    let origin = Vec3::from_array(*points.first()?);
    for &p in points {
        if p.iter().any(|v| !v.is_finite() || v.abs() > 1e9) {
            return None;
        }
        mesh.add_vert(Vec3::from_array(p) - origin);
    }
    let mut ids = Vec::with_capacity(corners.len());
    for &index in corners.as_slice().ok()? {
        let index = u32::try_from(index).ok()?;
        if index as usize >= points.len() {
            return None;
        }
        ids.push(index);
    }
    let rings = partition_rows(&ids, sizes.as_slice().ok()?, 3)?;
    let faces = partition_rows(&rings, counts.as_slice().ok()?, 1)?;
    let has_holes = rings.len() > faces.len();
    let xyz = if has_holes {
        points
            .iter()
            .map(|&[x, y, z]| V3(x as f32, y as f32, z as f32))
            .collect::<Vec<_>>()
    } else {
        vec![]
    };
    let mut holed = std::collections::HashMap::new();
    let mut triangles = 0_usize;
    let mut seen = vec![0; points.len()];
    for (index, face) in faces.iter().enumerate() {
        let source = (index + 1) as u32;
        let count: usize = face.iter().map(|r| r.len()).sum();
        triangles += count + 2 * (face.len() - 1) - 2;
        if count > 2048 || triangles > 8192 {
            return None;
        }
        for &ring in *face {
            for &v in ring {
                if seen[v as usize] == source {
                    return None;
                }
                seen[v as usize] = source;
            }
        }
        if face.len() == 1 {
            mesh.add_face(
                face[0].iter().map(|&i| i as usize).collect::<Vec<_>>(),
                source,
                None,
            );
        } else {
            let h = crate::hypot_of(hypot.as_ref()?).ok()?;
            let n = facegeom::loop_normal(face[0].iter().map(|&i| xyz[i as usize]), h);
            let pieces = facegeom::triangles(&xyz, face, n, h);
            if !intact(face, pieces.as_slice()) {
                return None;
            }
            let center = face[0]
                .iter()
                .fold(Vec3::ZERO, |sum, &i| sum + mesh.verts[i as usize])
                / face[0].len() as f64;
            holed.insert(
                source,
                super::analysis::HoledFace {
                    center,
                    pieces: pieces.as_slice().len(),
                    holes: face.len() - 1,
                },
            );
            for tri in pieces.as_slice() {
                mesh.add_face(
                    tri.iter().map(|&i| i as usize).collect::<Vec<_>>(),
                    source,
                    None,
                );
            }
        }
    }
    Some(Surface::new(
        mesh,
        origin,
        loose,
        holed,
        depythonize(&source).ok(),
    ))
}

fn intact(rings: &[&[u32]], triangles: &[[u32; 3]]) -> bool {
    use std::collections::HashMap;
    let key = |a: u32, b: u32| (a.min(b), a.max(b));
    let mut edges = HashMap::<_, usize>::new();
    for &[a, b, c] in triangles {
        for pair in [key(a, b), key(b, c), key(c, a)] {
            *edges.entry(pair).or_default() += 1;
        }
    }
    for &ring in rings {
        for (&a, &b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            if edges.remove(&key(a, b)) != Some(1) {
                return false;
            }
        }
    }
    edges.values().all(|&n| n == 2)
}
