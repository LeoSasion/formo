// SPDX-License-Identifier: GPL-3.0-or-later
//! Resolve a scoped subscription at read time. A resource edit must not
//! enumerate the document or put every indirect user in the journal.
use super::super::hierarchy::{self, Node};
use super::{fail, valid_id, Batch, Host, Outcome, Result, Target, DEFAULT_LAYER};
use formo_api::EventDependencies;
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
pub(in crate::model) struct Budget {
    bytes: usize,
    pub(in crate::model) rows: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            bytes: 512 * 1024,
            rows: 1_048_576,
        }
    }
}

#[derive(Default)]
pub(in crate::model) struct Keys {
    roots: BTreeSet<String>,
    definitions: BTreeSet<String>,
    materials: BTreeSet<String>,
    layers: BTreeSet<String>,
    pub(in crate::model) meshes: std::collections::HashSet<usize>,
    pub(in crate::model) budget: Budget,
}

impl Budget {
    fn add(&mut self, keys: &mut BTreeSet<String>, key: &str, max: usize) -> Result<()> {
        if keys.contains(key) {
            return Ok(());
        }
        if key.trim().is_empty() || key.len() > max || key.chars().any(char::is_control) {
            return fail(
                "invalid_filter",
                "A dependency key cannot be used in an event filter.",
            );
        }
        if keys.len() == 256 || key.len() > self.bytes {
            return fail("limit", "Narrow the selection to 256 distinct keys per field and 512 KiB of keys per batch.");
        }
        self.bytes -= key.len();
        keys.insert(key.into());
        Ok(())
    }
}

impl Keys {
    pub(in crate::model) fn layer(&mut self, name: &str) -> Result<()> {
        self.budget.add(&mut self.layers, name, 1024)
    }

    pub(in crate::model) fn material(&mut self, name: &str) -> Result<()> {
        self.budget.add(&mut self.materials, name, 1024)
    }

    pub(in crate::model) fn attributes(&mut self, mesh: &crate::model::Mesh) -> Result<()> {
        let Some(table) = mesh.attributes() else {
            return self.layer(DEFAULT_LAYER);
        };
        // Tables belong to the document or the staged patch throughout this read.
        if !self.meshes.insert(std::ptr::from_ref(table) as usize) {
            return Ok(());
        }
        let local = mesh.local();
        if crate::model::attributes::uses_default_layer(table, local.edges + local.faces) {
            self.layer(DEFAULT_LAYER)?;
        }
        self.budget.rows = self
            .budget
            .rows
            .checked_sub(table.edges.len() + table.faces.len())
            .ok_or_else(|| formo_api::Failure::new("limit", "Select fewer mesh resource tags."))?;
        for name in table
            .edges
            .iter()
            .filter_map(|e| e.layer.as_deref())
            .chain(table.faces.iter().filter_map(|f| f.layer.as_deref()))
        {
            self.layer(name)?;
        }
        for name in table
            .edges
            .iter()
            .filter_map(|e| e.material.as_deref())
            .chain(
                table
                    .faces
                    .iter()
                    .flat_map(|f| [f.material.as_deref(), f.back_material.as_deref()])
                    .flatten(),
            )
        {
            self.material(name)?;
        }
        Ok(())
    }

    fn labels(&mut self, layer: Option<&str>, material: Option<&str>) -> Result<()> {
        self.layer(layer.unwrap_or(DEFAULT_LAYER))?;
        if let Some(name) = material {
            self.material(name)?;
        }
        Ok(())
    }

    fn owner(&mut self, id: Option<&str>) -> Result<()> {
        if let Some(id) = id {
            self.budget.add(&mut self.definitions, id, 256)?;
        }
        Ok(())
    }
}

impl<H: Host> Batch<'_, H> {
    pub(super) fn read_dependencies(&mut self, targets: Vec<Target>) -> Result<Outcome> {
        if !(1..=formo_api::MAX_ANALYSES).contains(&targets.len()) {
            return fail("limit", "Select 1 to 64 placements or paths.");
        }
        self.page(0, targets.len())?;
        let mut keys = Keys {
            budget: self.dependency_budget,
            ..Default::default()
        };
        for (index, target) in targets.into_iter().enumerate() {
            self.dependencies_of(target, &mut keys).map_err(|mut e| {
                e.item = Some(index);
                e
            })?;
        }
        self.dependency_budget = keys.budget;
        Ok(Outcome::Dependencies {
            affected: EventDependencies {
                roots: keys.roots.into_iter().collect(),
                definitions: keys.definitions.into_iter().collect(),
                layers: keys.layers.into_iter().collect(),
                materials: keys.materials.into_iter().collect(),
                ..EventDependencies::default()
            },
        })
    }

    fn dependencies_of(&mut self, target: Target, keys: &mut Keys) -> Result<()> {
        let (root, path) = match target {
            Target::Member { root_id, path } => {
                if path.is_empty() || path.len() > hierarchy::MAX_DEPTH {
                    return fail("limit", "Supply 1 to 32 child IDs.");
                }
                if !valid_id(&root_id) || path.iter().any(|id| !valid_id(id)) {
                    return fail("id", "Use object IDs from this document.");
                }
                (self.by_id(&root_id)?, path)
            }
            target => (self.read(target)?, Vec::new()),
        };
        keys.budget.add(&mut keys.roots, &root.id, 256)?;
        keys.labels(root.layer.as_deref(), root.material.as_deref())?;
        keys.owner(root.prototype_id.as_deref())?;
        if let Some(created) = self.creation(&root.id) {
            // A new tree has no externally addressable child IDs yet.
            if !path.is_empty() {
                return Err(hierarchy::missing());
            }
            for node in hierarchy::walk(std::slice::from_ref(created)) {
                self.charge_node()?;
                let item = &node.object;
                keys.labels(item.layer.as_deref(), item.material.as_deref())?;
                keys.owner(item.prototype_id.as_deref())?;
                let owner = item.prototype_id.as_ref().unwrap_or(&item.id);
                let source = self.patch.forks.sources.get(owner).unwrap_or(owner);
                if let Some(mesh) = self
                    .patch
                    .definitions
                    .get(owner)
                    .or_else(|| self.staged_mesh(source))
                    .or(node.mesh.as_ref())
                {
                    keys.attributes(mesh)?;
                } else if item.prototype_id.is_some() && self.creation(source).is_none() {
                    self.host
                        .mesh_dependencies(&self.host.root_group(source)?, keys)?;
                }
            }
            return Ok(());
        }

        let host = self.host;
        let group = host.root_group(&root.id)?;
        host.check_member(&group)?;
        if path.is_empty() {
            self.charge_node()?;
            let owner = root.prototype_id.as_ref().unwrap_or(&root.id);
            let source = self.patch.forks.sources.get(owner).unwrap_or(owner);
            if let Some(mesh) = self
                .patch
                .definitions
                .get(owner)
                .or_else(|| self.staged_mesh(source))
            {
                keys.attributes(mesh)?;
            } else {
                host.mesh_dependencies(&group, keys)?;
            }
            return self.descendants(&group, 0, keys);
        }
        let mut first = true;
        let mut budget = self.scan_budget;
        let found = hierarchy::resolve(
            group,
            &root,
            &path,
            &mut budget,
            |node| {
                // Follow the ancestor chain, never the siblings' subtrees.
                // Only the selected node contributes its own mesh.
                if first {
                    first = false;
                } else {
                    self.charge_node()?;
                    host.check_member(node)?;
                    let (layer, material) = node.labels()?;
                    keys.labels(layer.as_deref(), material.as_deref())?;
                }
                Ok(())
            },
            |parent, id, count| host.member_child(parent, id, count),
        )?;
        self.scan_budget = budget;
        self.descendants(&found.node, path.len(), keys)
    }

    fn charge_node(&self) -> Result<()> {
        let remaining = self.tree_budget.get();
        if remaining == 0 {
            return fail("limit", "Narrow the subscribed group tree.");
        }
        self.tree_budget.set(remaining - 1);
        Ok(())
    }

    fn descendants(&self, node: &H::Group<'_>, depth: usize, keys: &mut Keys) -> Result<()> {
        let count = node.count()?;
        if depth != 0 {
            let replacement = self.member_replacement(node)?;
            if let Some(mesh) = replacement {
                keys.attributes(mesh)?;
            } else {
                self.host.mesh_dependencies(node, keys)?;
            }
            if count == 0 && replacement.is_none() {
                let source = self.host.member_source(node)?;
                let owner =
                    hierarchy::Handoff::current_owner(&self.patch.forks.handoffs, source.visible);
                keys.owner(owner.as_deref())?;
            }
        }
        if depth == hierarchy::MAX_DEPTH && count != 0 {
            return fail("limit", "This group exceeds the supported nesting depth.");
        }
        for i in 0..count {
            self.charge_node()?;
            let child = node.at(i)?;
            self.host.check_member(&child)?;
            let (layer, material) = child.labels()?;
            keys.labels(layer.as_deref(), material.as_deref())?;
            self.descendants(&child, depth + 1, keys)?;
        }
        Ok(())
    }
}
