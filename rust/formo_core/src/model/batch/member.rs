// SPDX-License-Identifier: GPL-3.0-or-later
//! Resolve every ancestor before editing a single occurrence. Never add
//! child IDs to the top-level index or infer edit rights from a read handle.
use super::super::hierarchy::{self, Node};
use super::{fail, valid_id, Batch, Host, Object, Outcome, Result, Target};
use formo_api::ComponentScope;

#[derive(Clone, Copy, PartialEq)]
enum MemberUse {
    Info,
    Geometry,
    Independent,
    PrivateComponent,
}

// The first embedded ID can still identify an unedited peer's source.
// Use a separate cache key for detached geometry. This namespace is
// reserved by valid_id and is never serialized as an object identifier.
const PRIVATE: &str = "preview:private-leaf:";

impl<'a, H: Host> Batch<'a, H> {
    pub(super) fn member(
        &mut self,
        root_id: String,
        path: &[String],
        geometry: bool,
    ) -> Result<hierarchy::Resolved<H::Group<'a>>> {
        self.resolve_member(
            root_id,
            path,
            if geometry {
                MemberUse::Geometry
            } else {
                MemberUse::Info
            },
        )
    }

    fn resolve_member(
        &mut self,
        root_id: String,
        path: &[String],
        usage: MemberUse,
    ) -> Result<hierarchy::Resolved<H::Group<'a>>> {
        if path.is_empty() || path.len() > hierarchy::MAX_DEPTH {
            return fail("limit", "Supply 1 to 32 child IDs.");
        }
        if !valid_id(&root_id) || path.iter().any(|id| !valid_id(id)) {
            return fail("id", "Use object IDs from this document.");
        }
        let root = self.by_id(&root_id)?;
        if root.child_count == 0 {
            return Err(hierarchy::missing());
        }
        let host = self.host;
        let mut depth = 0;
        let mut remaining = self.scan_budget;
        let resolved = hierarchy::resolve(
            host.root_group(&root.id)?,
            &root,
            path,
            &mut remaining,
            |node| {
                if usage != MemberUse::Info {
                    host.check_member(node)?;
                }
                if matches!(usage, MemberUse::Independent | MemberUse::PrivateComponent) {
                    let row =
                        node.describe(hierarchy::Pose::default(), hierarchy::Pose::default())?;
                    let private_leaf = usage == MemberUse::PrivateComponent && depth == path.len();
                    if row.component && !private_leaf {
                        return fail(
                            "shared_geometry",
                            "Use instance scope for a component leaf under independent ancestors.",
                        );
                    }
                    if private_leaf && !row.component {
                        return fail(
                            "not_component",
                            "Only a component leaf accepts instance scope.",
                        );
                    }
                    // The top-level state may have changed earlier in this recipe.
                    let blocked = if depth == 0 {
                        !root.editable
                    } else {
                        row.locked || row.hidden || !self.can_edit_layer(row.layer.as_deref())
                    };
                    if blocked {
                        return fail(
                            "locked",
                            "The selected path crosses a hidden, locked or protected node.",
                        );
                    }
                    host.check_member_write(node)?;
                    depth += 1;
                }
                Ok(())
            },
            |parent, key, count| host.member_child(parent, key, count),
        )?;
        self.scan_budget = remaining;
        if path.len() == hierarchy::MAX_DEPTH && resolved.node.count()? > 0 {
            return fail("limit", "This group exceeds the supported nesting depth.");
        }
        Ok(resolved)
    }

    fn member_object(found: &hierarchy::Resolved<H::Group<'_>>) -> Result<Object> {
        let item = found.node.describe(found.local, found.world)?;
        let orientation = found.world.orientation;
        Ok(Object {
            id: item.id,
            name: item.name,
            layer: item.layer,
            material: item.material,
            prototype_id: None,
            child_count: item.child_count,
            translation: Some(found.world.origin),
            rotation_z: orientation.degrees,
            mirrored: orientation.mirrored,
            frame: orientation.frame,
            hidden: item.hidden,
            locked: item.locked,
            editable: false,
        })
    }

    pub(super) fn member_info(&mut self, root_id: String, path: Vec<String>) -> Result<Outcome> {
        let found = self.member(root_id, &path, false)?;
        Ok(Outcome::Object {
            object: Self::member_object(&found)?,
        })
    }

    pub(super) fn measure_member(&mut self, root_id: String, path: Vec<String>) -> Result<Outcome> {
        let found = self.member(root_id, &path, true)?;
        let geometry = self.host.assembly_measurement(
            found.node,
            found.world,
            path.len(),
            &self.tree_budget,
            |node, _| self.member_measurement(node),
        )?;
        Ok(Outcome::Measurement {
            id: path.into_iter().next_back().expect("nonempty path"),
            geometry,
        })
    }

    pub(super) fn member_replacement(&self, node: &H::Group<'_>) -> Result<Option<&super::Mesh>> {
        if self.patch.member_paths.is_empty() {
            return Ok(None);
        }
        let uid = node.uid()?;
        Ok(self
            .patch
            .member_paths
            .get(uid.as_ref())
            .and_then(|_| self.patch.geometry.get(uid.as_ref()))
            .map(|c| &c.after))
    }

    pub(super) fn member_measurement(&self, node: &H::Group<'_>) -> Result<Option<super::Extent>> {
        Ok(self.member_replacement(node)?.map(super::Mesh::extent))
    }

    pub(super) fn edit_member_topology(
        &mut self,
        root_id: String,
        path: Vec<String>,
        scope: Option<ComponentScope>,
        expected: Option<formo_api::MeshHandle>,
        edit: formo_api::TopologyEdit,
    ) -> Result<Outcome> {
        use formo_api::Failure;
        let usage = match scope {
            None => MemberUse::Independent,
            Some(ComponentScope::Instance) => {
                self.reserve_edits(1)?;
                MemberUse::PrivateComponent
            }
            Some(ComponentScope::Definition { .. }) => {
                return fail(
                    "definition_conflict",
                    "A nested path cannot authorize a definition-wide edit.",
                )
            }
        };
        let expected = expected
            .ok_or_else(|| Failure::new("conflict", "Supply the observed occurrence handle."))?;
        let found = self.resolve_member(root_id.clone(), &path, usage)?;
        let object = Self::member_object(&found)?;
        if object.child_count != 0 {
            return fail("placement", "Edit a leaf without children.");
        }
        let id = &object.id;
        let route: Vec<_> = std::iter::once(root_id.clone()).chain(path).collect();
        if route != expected.path {
            return fail("conflict", "Read the handle on this exact child path.");
        }
        if let Some(route_before) = self.patch.member_paths.get(id) {
            if route_before != &route {
                return Err(hierarchy::ambiguous());
            }
        } else {
            let source = self.host.member_source(&found.node)?;
            if usage == MemberUse::PrivateComponent {
                self.patch.member_forks.insert(
                    id.clone(),
                    hierarchy::MemberFork {
                        embedded: source.embedded,
                        visible: source.visible,
                    },
                );
            } else if source.visible.is_some() || source.embedded != *id {
                return fail("definition_conflict", "Select an independent nested mesh.");
            }
            let before = match source.mesh {
                Some(mesh) => mesh,
                None => self
                    .host
                    .editable_mesh(id, scope, None, &edit)?
                    .ok_or_else(|| {
                        Failure::new(
                            "protected_mesh",
                            "Select an editable member with supported metadata.",
                        )
                    })?,
            };
            let vertices = before.local().vertices;
            if vertices > self.segments_left as usize {
                return fail("limit", super::GEOMETRY_LIMIT);
            }
            self.segments_left -= vertices as u32;
            let root = self.raw_object(&root_id)?;
            self.update(root.clone(), root, false);
            self.patch.member_paths.insert(id.clone(), route.clone());
            self.patch.geometry.insert(
                id.clone(),
                super::super::GeometryChange {
                    after: before.clone(),
                    before,
                },
            );
        }
        self.check_mesh_labels(&self.patch.geometry[id].after)?;
        let mesh = &mut self
            .patch
            .geometry
            .get_mut(id)
            .expect("registered leaf")
            .after;
        let (handle, change, topics) = super::super::topology::apply(
            mesh,
            (&self.host.context().namespace, &object, Some(route)),
            None,
            Some(expected),
            edit,
            self.scale,
            (&mut self.topology_left, &mut self.attribute_bytes),
        )?;
        self.patch.attribute_topics.include(topics);
        found.world.placed(mesh.extent())?;
        let key = if usage == MemberUse::PrivateComponent {
            format!("{PRIVATE}{id}")
        } else {
            id.clone()
        };
        self.analysis.invalidate(&key);
        self.measurements.get_mut().remove(&key);
        Ok(Outcome::TopologyChanged {
            object,
            handle,
            change: Box::new(change),
        })
    }

    /// Use the first current top-level owner for analysis and summary
    /// caching while it shares this mesh. Once detached, use the embedded
    /// anchor so the two independent definitions never share an edit.
    pub(super) fn query_leaf(&mut self, target: Target) -> Result<Object> {
        let Target::Member { root_id, path } = target else {
            return self.read(target);
        };
        let found = self.member(root_id, &path, true)?;
        let mut object = Self::member_object(&found)?;
        if object.child_count != 0 {
            return fail("placement", "Choose a leaf placement without children.");
        }
        object.prototype_id = Some(self.attach_member(&found.node)?);
        Ok(object)
    }

    pub(super) fn attach_member(&mut self, node: &H::Group<'_>) -> Result<String> {
        if !self.patch.member_forks.is_empty() {
            let id = node.uid()?;
            if self.patch.member_forks.contains_key(id.as_ref()) {
                return Ok(format!("{PRIVATE}{id}"));
            }
        }
        let source = self.host.member_source(node)?;
        let owner = hierarchy::Handoff::current_owner(&self.patch.forks.handoffs, source.visible);
        if let Some(id) = owner {
            Ok(id)
        } else {
            if let Some(mesh) = source.mesh {
                self.member_meshes
                    .entry(source.embedded.clone())
                    .or_insert(mesh);
            }
            Ok(source.embedded)
        }
    }

    pub(super) fn staged_geometry(&self, id: &str) -> Option<&super::Mesh> {
        let key = if self.patch.member_forks.is_empty() {
            id
        } else if self.patch.member_forks.contains_key(id) {
            // The unmodified definition may still use the occurrence's ID.
            return None;
        } else {
            id.strip_prefix(PRIVATE).unwrap_or(id)
        };
        self.patch.geometry.get(key).map(|change| &change.after)
    }
}
