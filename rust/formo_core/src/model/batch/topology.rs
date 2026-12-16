// SPDX-License-Identifier: GPL-3.0-or-later
use super::{fail, Batch, Host, Object, Orientation, Outcome, Result, Target};
use crate::model::topology;
use formo_api::{MeshInstance, MeshTopology, PreviewTargets, MAX_ANALYSES};
use std::collections::HashMap;

impl<H: Host> Batch<'_, H> {
    fn mesh_definition(&self, owner: &str) -> Result<MeshTopology> {
        if let Some(mesh) = self.patch.definitions.get(owner) {
            return topology::local(mesh);
        }
        let source = self
            .patch
            .forks
            .sources
            .get(owner)
            .map_or(owner, String::as_str);
        if let Some(mesh) = self.staged_mesh(source) {
            topology::local(mesh)
        } else {
            self.host.topology(source)
        }
    }

    pub(super) fn read_meshes(&mut self, targets: PreviewTargets) -> Result<Outcome> {
        if !(1..=MAX_ANALYSES).contains(&targets.requested_count()) {
            return fail("limit", "Read 1 to 64 leaf placements.");
        }
        let members: Vec<bool> = match &targets {
            PreviewTargets::Items(items) => items
                .iter()
                .map(|t| matches!(t, Target::Member { .. }))
                .collect(),
            _ => Vec::new(),
        };
        let mut members = members.into_iter();
        let mut definitions = Vec::new();
        let mut indices = HashMap::<String, usize>::new();
        let instances = self.map_selection(
            targets,
            "Select each mesh placement once.",
            |batch, mut object: Object| {
                batch.analysis.reserve_object()?;
                if object.child_count != 0 {
                    return fail("placement", "Read a leaf placement without children.");
                }
                let owner = object.prototype_id.as_deref().unwrap_or(&object.id);
                let definition = if let Some(index) = indices.get(owner) {
                    *index
                } else {
                    let mesh = batch.mesh_definition(owner)?;
                    topology::charge(&mesh, &mut batch.topology_left)?;
                    let index = definitions.len();
                    indices.insert(owner.to_owned(), index);
                    definitions.push(mesh);
                    index
                };
                // Embedded member handles are private to this batch. They must
                // never be presented as editable top-level prototype IDs.
                if members.next() == Some(true) {
                    object.prototype_id = None;
                }
                Ok(MeshInstance {
                    definition,
                    axes: Orientation::from(&object).rows(),
                    object,
                })
            },
        )?;
        Ok(Outcome::Meshes {
            instances,
            definitions,
        })
    }
}
