// SPDX-License-Identifier: GPL-3.0-or-later
//! A headless document owns its resources, stable identities and history.
//! A batch only retains the records it changed, not a clone of the document.
use super::{fail, Context, Creation, Host, Patch, Result};
use formo_api::{Action, Changes, Failure, Material, Measurement, Object};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use uuid::Uuid;

const HISTORY_LIMIT: usize = 200;

pub struct Document {
    ctx: Context,
    objects: Vec<Creation>,
    index: HashMap<String, usize>,
    materials: Vec<Material>,
    undo: VecDeque<Patch>,
    redo: Vec<Patch>,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            ctx: Context {
                document_id: Uuid::new_v4().simple().to_string(),
                generation: 0,
                active_layer: None,
                can_draw: true,
                editing_group: false,
            },
            objects: Vec::new(),
            index: HashMap::new(),
            materials: Vec::new(),
            undo: VecDeque::new(),
            redo: Vec::new(),
        }
    }
}

impl Document {
    pub fn status(&self) -> formo_api::Reply {
        self.ctx.reply()
    }

    pub fn execute(
        &mut self,
        access: super::Access,
        request: formo_api::Request,
    ) -> formo_api::Reply {
        super::execute(self, access, request)
    }

    pub fn execute_json(&mut self, access: super::Access, request: &[u8]) -> formo_api::Reply {
        super::execute_json(self, access, request)
    }

    fn forward(&mut self, patch: &Patch) {
        self.materials.extend_from_slice(&patch.materials);
        for edit in &patch.edited {
            self.objects[self.index[&edit.before.id]].object = edit.after.clone();
        }
        for c in &patch.created {
            self.index.insert(c.object.id.clone(), self.objects.len());
            self.objects.push(c.clone());
        }
        self.ctx.generation += 1;
    }

    fn backward(&mut self, patch: &Patch) {
        // Inserts always append, and only the top transaction can be undone.
        for c in &patch.created {
            self.index.remove(&c.object.id);
        }
        self.objects
            .truncate(self.objects.len() - patch.created.len());
        for edit in &patch.edited {
            self.objects[self.index[&edit.before.id]].object = edit.before.clone();
        }
        self.materials
            .truncate(self.materials.len() - patch.materials.len());
        self.ctx.generation += 1;
    }

    /// New, attachment-free documents use FORMO's existing plain IGZ format.
    /// Never use this export to rewrite an imported file with unknown fields.
    pub fn export_fm(&self) -> Vec<u8> {
        let mut groups = Vec::with_capacity(self.objects.len());
        let mut protos = Vec::with_capacity(self.objects.len());
        for Creation { object, mesh } in &self.objects {
            let [x, y, z] = object.translation.unwrap_or_default();
            let mut group = json!({
                "uid": object.id, "name": object.name, "component": false, "proto": protos.len(),
                "xform": [1,0,0,0, 0,1,0,0, 0,0,1,0, x,y,z,1]
            });
            if let Some(name) = &object.material {
                let mut attrs = json!({"mat": name});
                if let Some(material) = self.materials.iter().find(|m| &m.name == name) {
                    attrs["color"] = color(material);
                }
                group["material"] = attrs;
            }
            let mesh = mesh.wire();
            if let Some(params) = mesh.cylinder {
                group["ext"] = json!({"formo.cylinder.v1":params});
            }
            groups.push(group);
            let edges: Vec<_> = mesh
                .edges
                .iter()
                .enumerate()
                .map(|(index, &[a, b])| {
                    let mut edge = json!({"a":mesh.points[a],"b":mesh.points[b]});
                    match mesh.edge_roles.get(index) {
                        Some(0) => edge["soft"] = json!(true),
                        Some(&role) => edge["curve"] = json!(2 * protos.len() + role as usize),
                        None => {}
                    }
                    edge
                })
                .collect();
            let faces: Vec<_> = mesh
                .faces
                .iter()
                .map(|face| {
                    json!({
                        "vertices": face.iter().map(|&i| mesh.points[i]).collect::<Vec<_>>()
                    })
                })
                .collect();
            protos.push(json!({"edges": edges, "faces": faces}));
        }
        let materials: Vec<_> = self
            .materials
            .iter()
            .map(|m| {
                json!({
                    "name": m.name, "color": color(m)
                })
            })
            .collect();
        let doc = json!({
            "igz_format": 1, "app_version": env!("CARGO_PKG_VERSION"),
            "scene": {
                "ifc_namespace": self.ctx.document_id,
                "edges": [], "faces": [], "groups": groups, "protos": protos,
                "materials": materials
            }
        });
        serde_json::to_vec(&doc).expect("finite native geometry")
    }
}

fn color(m: &Material) -> Value {
    json!(m.rgb.map(|rgb| rgb.map(|v| f64::from(v) / 255.)))
}

impl Host for Document {
    fn context(&self) -> &Context {
        &self.ctx
    }

    fn object(&self, id: &str) -> Result<Option<Object>> {
        Ok(self.index.get(id).map(|&i| self.objects[i].object.clone()))
    }

    fn objects(&self, offset: usize, limit: usize) -> Result<(usize, Vec<Object>)> {
        Ok((
            self.objects.len(),
            self.objects
                .iter()
                .skip(offset)
                .take(limit)
                .map(|c| c.object.clone())
                .collect(),
        ))
    }

    fn material(&self, name: &str) -> Result<Option<Material>> {
        Ok(self.materials.iter().find(|m| m.name == name).cloned())
    }

    fn materials(&self, offset: usize, limit: usize) -> Result<(usize, Vec<Material>)> {
        Ok((
            self.materials.len(),
            self.materials
                .iter()
                .skip(offset)
                .take(limit)
                .cloned()
                .collect(),
        ))
    }

    fn local_measurement(&self, id: &str) -> Result<Measurement> {
        let &i = self
            .index
            .get(id)
            .ok_or_else(|| Failure::new("not_found", "No such object."))?;
        Ok(self.objects[i].mesh.local())
    }

    fn surface(&self, id: &str) -> Result<super::analysis::Surface> {
        let &i = self
            .index
            .get(id)
            .ok_or_else(|| Failure::new("not_found", "No such object."))?;
        Ok(super::analysis::Surface::primitive(&self.objects[i].mesh))
    }

    fn commit(&mut self, patch: Patch) -> Result<()> {
        if patch
            .created
            .iter()
            .any(|c| self.index.contains_key(&c.object.id))
        {
            return fail("duplicate_id", "A group with this ID already exists.");
        }
        self.forward(&patch);
        self.undo.push_back(patch);
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.pop_front();
        }
        self.redo.clear();
        Ok(())
    }

    fn history(&mut self, action: Action) -> Result<Changes> {
        match action {
            Action::Undo => {
                let patch = self
                    .undo
                    .pop_back()
                    .ok_or_else(|| Failure::new("history", "No model batch to undo."))?;
                self.backward(&patch);
                let changes = patch.changes().inverse();
                self.redo.push(patch);
                Ok(changes)
            }
            Action::Redo => {
                let patch = self
                    .redo
                    .pop()
                    .ok_or_else(|| Failure::new("history", "No model batch to redo."))?;
                self.forward(&patch);
                let changes = patch.changes();
                self.undo.push_back(patch);
                Ok(changes)
            }
            _ => fail("invalid_request", "Use undo or redo."),
        }
    }
}
