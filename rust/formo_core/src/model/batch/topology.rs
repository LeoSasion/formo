// SPDX-License-Identifier: GPL-3.0-or-later
use super::{fail, Batch, Host, Object, Orientation, Outcome, Result, Target};
use crate::model::topology;
use formo_api::{Element, MeshHandle, MeshInstance, PreviewTargets, MAX_ANALYSES};
use std::collections::HashMap;

impl<H: Host> Batch<'_, H> {
    fn mesh_definition(&self, owner: &str) -> Result<topology::Snapshot> {
        if let Some(mesh) = self.patch.definitions.get(owner) {
            return topology::Snapshot::new(mesh);
        }
        let source = self
            .patch
            .forks
            .sources
            .get(owner)
            .map_or(owner, String::as_str);
        if let Some(mesh) = self.staged_mesh(source) {
            topology::Snapshot::new(mesh)
        } else {
            self.host.topology(source)
        }
    }

    fn path(target: &Target) -> Option<Vec<String>> {
        if let Target::Member { root_id, path } = target {
            Some(std::iter::once(root_id).chain(path).cloned().collect())
        } else {
            None
        }
    }

    fn reserve_leaf<'o>(&mut self, object: &'o Object) -> Result<&'o str> {
        self.analysis.reserve_object()?;
        if object.child_count != 0 {
            return fail("placement", "Read a leaf placement without children.");
        }
        Ok(object.prototype_id.as_deref().unwrap_or(&object.id))
    }

    pub(super) fn read_definition(&mut self, owner: &str) -> Result<topology::Snapshot> {
        let mesh = self.mesh_definition(owner)?;
        topology::charge(&mesh.graph, &mut self.topology_left)?;
        Ok(mesh)
    }

    pub(super) fn resolve_elements(
        &mut self,
        target: Target,
        from: MeshHandle,
        elements: Vec<Element>,
    ) -> Result<Outcome> {
        if !(1..=256).contains(&elements.len()) {
            return fail("limit", "Resolve 1 to 256 elements.");
        }
        let path = Self::path(&target);
        let object = self.query_leaf(target)?;
        let owner = self.reserve_leaf(&object)?;
        let mesh = self.read_definition(owner)?;
        let handle = topology::handle(&self.host.context().namespace, &object, path, mesh.stamp());
        let matches = topology::resolve(&handle, &mesh, &from, elements)?;
        Ok(Outcome::Elements { handle, matches })
    }

    pub(super) fn map_occurrences<T>(
        &mut self,
        targets: PreviewTargets,
        duplicate: &str,
        mut project: impl FnMut(&mut Self, Object, Option<Vec<String>>) -> Result<T>,
    ) -> Result<Vec<T>> {
        // Full paths preserve the nesting context. The model still requires
        // unique placement IDs, even for instances of a shared definition.
        let paths: Vec<_> = match &targets {
            PreviewTargets::Items(items) => items.iter().map(Self::path).collect(),
            _ => Vec::new(),
        };
        let mut paths = paths.into_iter();
        self.map_selection(targets, duplicate, |batch, object| {
            project(batch, object, paths.next().flatten())
        })
    }

    pub(super) fn read_meshes(&mut self, targets: PreviewTargets) -> Result<Outcome> {
        if !(1..=MAX_ANALYSES).contains(&targets.requested_count()) {
            return fail("limit", "Read 1 to 64 leaf placements.");
        }
        let mut definitions = Vec::new();
        let mut indices = HashMap::<String, (usize, String)>::new();
        let instances = self.map_occurrences(
            targets,
            "Select each mesh placement once.",
            |batch, mut object: Object, path| {
                let owner = batch.reserve_leaf(&object)?;
                let (definition, stamp) = if let Some(row) = indices.get(owner) {
                    row.clone()
                } else {
                    let mesh = batch.read_definition(owner)?;
                    let row = (definitions.len(), mesh.stamp());
                    indices.insert(owner.to_owned(), row.clone());
                    definitions.push(mesh.graph);
                    row
                };
                let nested = path.is_some();
                let handle =
                    topology::handle(&batch.host.context().namespace, &object, path, stamp);
                // Embedded member handles are private to this batch. They must
                // never be presented as editable top-level prototype IDs.
                if nested {
                    object.prototype_id = None;
                }
                Ok(MeshInstance {
                    handle,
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
