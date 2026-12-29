// SPDX-License-Identifier: GPL-3.0-or-later
//! Plan a hierarchy of placements. All geometry comes from addressable
//! components. A command never reparents or consumes the original objects.
use super::super::hierarchy::{Container, Pose, MAX_DEPTH};
use super::{
    fail, Batch, Creation, Host, Object, Outcome, Point, Positions, Result, Uuid, MAX_CREATED,
};
use formo_api::AssemblyPart;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum CopyMode {
    Duplicate,
    Capture,
    Paste,
}

impl<H: Host> Batch<'_, H> {
    // Keep a temporary handle for precision and paint checks. Only the
    // canonical prototype ID survives publication of the new placement.
    pub(in crate::model) fn linked_mesh(
        &mut self,
        owner: &str,
        occurrence: &Object,
        expected: Option<&super::Mesh>,
    ) -> Result<(String, super::Mesh)> {
        if !self.patch.copy_links.contains_key(owner) {
            if let Some(link) = self.host.copy_link(owner, &self.tree_budget)? {
                self.patch.copy_links.insert(owner.to_owned(), link);
            }
        }
        let linked = self.patch.copy_links.get(owner);
        let key = linked
            .and_then(|l| l.visible.as_deref())
            .unwrap_or(owner)
            .to_owned();
        let (key, source, mesh) = if let Some(link) = linked.filter(|l| l.visible.is_none()) {
            (
                link.anchor.id.clone(),
                link.source.clone(),
                link.mesh.clone(),
            )
        } else {
            let source = self.placement_source(super::Target::Id { id: key.clone() })?;
            let node = self.host.scale_group(&key)?;
            if node.container.is_some() || source.prototype_id.as_deref() != Some(&key) {
                return fail("definition_conflict", "Copy a leaf component.");
            }
            (
                key,
                source,
                node.mesh
                    .clone()
                    .ok_or_else(super::super::hierarchy::missing)?,
            )
        };
        if source.drawing_axes != occurrence.drawing_axes
            || source.scale_factors != occurrence.scale_factors
            || expected.is_some_and(|m| !m.same_snapshot(&mesh))
        {
            return fail(
                "definition_conflict",
                "The component has changed. Copy it again.",
            );
        }
        self.charge_copies(&mesh.local(), 1)?;
        self.check_mesh_labels(&mesh)?;
        Ok((key, mesh))
    }

    /// Copy independent descendants and keep shared leaves as instances.
    pub(super) fn copy_members(
        &mut self,
        source: &Creation,
        depth: usize,
        mode: CopyMode,
    ) -> Result<Box<Container>> {
        let invalid = || {
            formo_api::Failure::new(
                "protected_group",
                "Copy an editable group with independent geometry or linked leaf instances.",
            )
        };
        let tree = source.container.as_deref().ok_or_else(invalid)?;
        if depth >= MAX_DEPTH
            || source.mesh.is_some()
            || tree.source.is_some()
            || tree.terrain.is_some()
                && (depth != 0 || tree.text.is_some() || tree.children.len() != 1)
            || tree.children.is_empty()
            || source.object.prototype_id.is_some()
        {
            return Err(invalid());
        }
        // Only independent top-level signs can be edited as native text.
        if tree.text.as_ref().is_some_and(|record| {
            depth != 0
                || !record.valid()
                || source.object.child_count != tree.children.len()
                || source.object.instance_scale.is_some()
        }) {
            return Err(invalid());
        }
        let mut children = Vec::with_capacity(tree.children.len().min(MAX_CREATED));
        for child in &tree.children {
            self.control.check()?;
            if !self.allowed(&(&child.object).into()) {
                return fail("locked", "Keep hidden and locked group members in place.");
            }
            if child.object.translation.is_none()
                || self.host.has_nested_instances(&child.object.id)
            {
                return Err(invalid());
            }
            self.writable_layer(
                child
                    .object
                    .layer
                    .as_deref()
                    .unwrap_or(formo_api::DEFAULT_LAYER),
            )?;
            let mut object = child.object.clone();
            object.id = self.child_id()?;
            if tree.text.is_some() && self.dry_run {
                // Like solid_text, charge the full UID in both the glyph and record.
                object.id = format!("{:0>32}", object.id);
            }
            self.patch.attribute_topics.layers |= object.layer.is_some();
            self.patch.attribute_topics.materials |= object.material.is_some();
            if let Some(source) = child.source_id() {
                if child.container.is_some() {
                    return Err(invalid());
                }
                let (owner, expected) = if mode == CopyMode::Paste {
                    (source, Some(child.mesh.as_ref().ok_or_else(invalid)?))
                } else {
                    (self.host.visible_definition(source)?, None)
                };
                let (owner, mesh) = self.linked_mesh(owner, &object, expected)?;
                // The FM planner resolves this key to one embedded handle.
                self.nested_sources.insert(owner.to_owned());
                object.prototype_id = Some(owner.to_owned());
                children.push(Creation {
                    object,
                    mesh: (mode != CopyMode::Duplicate).then_some(mesh),
                    container: None,
                });
                continue;
            }
            let container = if child.container.is_some() {
                Some(self.copy_members(child, depth + 1, mode)?)
            } else {
                let mesh = child.mesh.as_ref().ok_or_else(invalid)?;
                if mesh.attributes().is_some_and(|a| {
                    a.edges.iter().any(|e| e.protected) || a.faces.iter().any(|f| f.protected)
                }) {
                    return Err(invalid());
                }
                self.charge_mesh_copy(mesh)?;
                None
            };
            children.push(Creation {
                object,
                mesh: child.mesh.clone(),
                container,
            });
        }
        if tree.terrain.is_some() && !self.checked_terrain.contains(&source.object.id) {
            // The batch reads either committed roots or a single immutable
            // clipboard. Validate the local plan once per original, after
            // charging for its geometry. Every placement is checked separately.
            super::super::terrain::check_independent(
                source,
                self.host.site().ok_or_else(invalid)?,
            )?;
            if mode != CopyMode::Paste {
                self.host.check_terrain_copy(source)?;
            }
            self.checked_terrain.insert(source.object.id.clone());
        }
        let text = if let Some(record) = &tree.text {
            // Charge all child copies before checking the glyph topology.
            // Live roots must also pass the editor's reference checks. Paste
            // uses the independently rebound snapshot from a prior capture.
            let original = match mode {
                CopyMode::Paste => source.pristine_text(),
                CopyMode::Duplicate | CopyMode::Capture => {
                    std::ptr::eq(self.host.lettering(&source.object.id)?, source)
                }
            };
            if !original {
                return Err(invalid());
            }
            Some(record.rebind_copy(&children)?)
        } else {
            None
        };
        Ok(Box::new(Container {
            children,
            source: None,
            text,
            terrain: tree.terrain,
        }))
    }

    pub(super) fn place_assembly(
        &mut self,
        alias: Option<String>,
        name: String,
        origin: Point,
        children: Vec<AssemblyPart>,
    ) -> Result<Outcome> {
        self.index_batch(self.patch.created.len());
        // Do not expose this root to its own children as a recipe source.
        let id = self.new_root_id(None)?;
        let root = self.placement_record(id, Some(name), origin, "", None)?;
        let tree = self.assembly_group(root, children, Pose::default(), 0)?;
        if let Some(key) = alias {
            self.bind(key, &tree.object.id)?;
        }
        Ok(self.add_root(tree).outcome())
    }

    pub(super) fn check_embedded_source(&self, id: &str) -> Result<()> {
        if self.nested_sources.contains(id) {
            return fail("definition_conflict","A new assembly already uses this definition. Finish definition edits before placing it.");
        }
        Ok(())
    }

    pub(super) fn child_id(&mut self) -> Result<String> {
        // The root is reserved, but still being assembled.
        if self.patch.created.len() + 1 + self.nested_created >= MAX_CREATED {
            return fail(
                "limit",
                "Create at most 8192 groups including all children per batch.",
            );
        }
        let index = self.nested_created;
        self.nested_created += 1;
        Ok(if self.dry_run {
            format!("preview:child:{index}")
        } else {
            Uuid::new_v4().simple().to_string()
        })
    }

    fn assembly_group(
        &mut self,
        mut object: Object,
        parts: Vec<AssemblyPart>,
        parent: Pose,
        depth: usize,
    ) -> Result<Creation> {
        if depth >= MAX_DEPTH {
            return fail("limit", "Use at most 32 child levels per assembly.");
        }
        if parts.is_empty() {
            return fail("children", "Provide at least one child in every new group.");
        }
        let world = parent.child(Pose {
            origin: object.translation.expect("new group"),
            exact_origin: None,
            orientation: (&object).into(),
        })?;
        let mut children = Vec::with_capacity(parts.len().min(MAX_CREATED));
        for part in parts {
            let (target, positions, names) = match part {
                AssemblyPart::Group {
                    name,
                    origin,
                    children: items,
                } => {
                    let id = self.child_id()?;
                    let group = self.placement_record(id, Some(name), origin, "", None)?;
                    children.push(self.assembly_group(group, items, world, depth + 1)?);
                    continue;
                }
                AssemblyPart::Instance {
                    target,
                    origin,
                    name,
                } => (
                    target,
                    Positions::Explicit(vec![origin]),
                    name.map(|n| vec![n]),
                ),
                AssemblyPart::PlaceInstances {
                    target,
                    origins,
                    grid,
                    names,
                } => (target, Positions::new(origins, grid)?, names),
            };
            let count = positions.len();
            if count == 0
                || count
                    > MAX_CREATED.saturating_sub(self.patch.created.len() + 1 + self.nested_created)
            {
                return fail(
                    "limit",
                    "Supply at least one origin and create at most 8192 groups including children.",
                );
            }
            if names.as_ref().is_some_and(|items| items.len() != count) {
                return fail("names", "Supply one name per origin or omit names.");
            }
            let source = self.placement_source(target)?;
            let owner = source.prototype_id.as_deref().expect("checked component");
            let bounds = self.local(owner)?;
            self.nested_sources.insert(owner.to_owned());
            let mut labels = names.unwrap_or_default().into_iter();
            let start = children.len();
            children.reserve(count);
            for index in 0..count {
                self.control.check()?;
                let mut append = || {
                    let id = self.child_id()?;
                    let object = self.placement_record(
                        id,
                        labels.next(),
                        positions.origin(index),
                        &source.name,
                        Some(&source),
                    )?;
                    let child = Creation {
                        object,
                        mesh: None,
                        container: None,
                    };
                    let pose = world.child(child.pose())?;
                    pose.placed(bounds.clone())?;
                    children.push(child);
                    // Containers start unrotated. The grid must retain
                    // neighbours after both local and world rounding.
                    positions.check_spacing(&children[start..], [0.; 3])?;
                    positions.check_spacing(&children[start..], world.origin)
                };
                append().map_err(|mut failure| {
                    failure.item = Some(index);
                    failure
                })?;
            }
        }
        object.child_count = children.len();
        Ok(Creation {
            object,
            mesh: None,
            container: Some(Box::new(Container {
                terrain: None,
                text: None,
                source: None,
                children,
            })),
        })
    }
}
