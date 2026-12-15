// SPDX-License-Identifier: GPL-3.0-or-later
//! Temporary live scene adapter. Pass records directly via PyO3, never a
//! serialized duplicate of the scene. The host publishes one prepared patch.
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
