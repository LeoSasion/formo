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
    Copy,
    Parent,
}

// The first embedded ID can still identify an unedited peer's source.
// Use a separate cache key for detached geometry. This namespace is
// reserved by valid_id and is never serialized as an object identifier.
const PRIVATE: &str = "preview:private-leaf:";

// Charge the full UUID length without aliasing decimal indices 1, 10, 100, ...
fn preview_member_id(id: &str) -> String {
    format!("{id:_<32}")
}

#[test]
fn preview_member_ids_remain_distinct_at_uuid_length() {
    for prefix in ["preview:", "preview:child:"] {
        let mut ids = std::collections::HashSet::new();
        for i in 0..255 {
            let id = preview_member_id(&format!("{prefix}{i}"));
            assert_eq!(id.len(), 32);
            assert!(id.starts_with(prefix));
            assert!(ids.insert(id));
        }
    }
}

impl Batch<'_, crate::model::Document> {
    pub(in crate::model) fn capture_component_row(
        &mut self,
        id: &str,
        expected: usize,
        elements: &[formo_api::Element],
    ) -> Result<super::Creation> {
        let family = self.writable_family(Target::Id { id: id.to_owned() }, expected)?;
        let mut object = family
            .into_iter()
            .find(|o| o.id == id)
            .ok_or_else(hierarchy::missing)?;
        let owner = object.prototype_id.take().ok_or_else(hierarchy::missing)?;
        if object.child_count != 0
            || object.translation.is_none()
            || self.host.has_nested_instances(&owner)
        {
            return fail(
                "placement",
                "Copy elements inside an editable top-level leaf component.",
            );
        }
        let source = self
            .host
            .root_group(&owner)?
            .mesh
            .as_ref()
            .ok_or_else(hierarchy::missing)?;
        self.capture_family_parts(object, source.clone(), elements)
    }

    pub(in crate::model) fn capture_family_parts(
        &mut self,
        mut object: Object,
        source: crate::model::Mesh,
        elements: &[formo_api::Element],
    ) -> Result<super::Creation> {
        if object.instance_scale.is_some() {
            return fail("shared_geometry", "Copy from an unscaled occurrence or copy the entire instance.");
        }
        object.prototype_id = None;
        object.editable = true;
        let (mesh, _) = self
            .filter_selection(source, elements, false, None)?
            .ok_or_else(hierarchy::missing)?;
        // Axes and accumulated scaling belong to the original component.
        // Mesh coordinates already include scaling. Keep only its rigid pose.
        object.drawing_axes = None;
        object.scale_factors = None;
        Ok(super::Creation {
            object,
            mesh: Some(mesh),
            container: None,
        })
    }

    pub(in crate::model) fn capture_row(
        &mut self,
        path: &[String],
        id: String,
        elements: &[formo_api::Element],
        paint: Option<&String>,
    ) -> Result<super::Creation> {
        let (mut object, node) = if let Some((root, tail)) = path.split_first() {
            let mut route = tail.to_vec();
            route.push(id);
            let found = self.resolve_member(root.clone(), &route, MemberUse::Copy)?;
            (Self::member_object(&found)?, found.node)
        } else {
            let object = self.writable(Target::Id { id })?;
            let row = self.host.root_group(&object.id)?;
            (object, row)
        };
        if object.translation.is_none() {
            return fail("placement", "Copy independent geometry only.");
        }
        object.editable = true;
        if object.material.is_none() {
            object.material = paint.cloned();
        }
        if let Some(source) = node.source_id() {
            if !elements.is_empty() || node.container.is_some() {
                return fail(
                    "placement",
                    "Select the whole leaf component or open its definition.",
                );
            }
            let owner = if path.is_empty() {
                source
            } else {
                self.host.visible_definition(source)?
            };
            let (owner, mesh) = self.linked_mesh(owner, &object, None)?;
            object.prototype_id = Some(owner.to_owned());
            return Ok(super::Creation {
                object,
                mesh: Some(mesh),
                container: None,
            });
        }
        if self.host.has_nested_instances(&object.id) {
            return fail("placement", "Select the shared definition.");
        }
        if node.container.is_some() {
            if !elements.is_empty() {
                return fail("placement", "Select a group as a whole.");
            }
            let container = self.copy_members(node, 0, super::assembly::CopyMode::Capture)?;
            return Ok(super::Creation {
                object,
                container: Some(container),
                mesh: None,
            });
        }
        let mesh = node.mesh.as_ref().ok_or_else(hierarchy::missing)?;
        let mesh = if elements.is_empty() {
            if mesh.attributes().is_some_and(|table| {
                table.edges.iter().any(|e| e.protected) || table.faces.iter().any(|f| f.protected)
            }) {
                return fail(
                    "protected_mesh",
                    "Keep protected geometry in its original definition.",
                );
            }
            self.charge_mesh_copy(mesh)?;
            mesh.clone()
        } else {
            self.filter_selection(mesh.clone(), elements, false, None)?
                .ok_or_else(hierarchy::missing)?
                .0
        };
        Ok(super::Creation {
            object,
            mesh: Some(mesh),
            container: None,
        })
    }
}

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
        self.resolve_member_with_paint(root_id, path, usage)
            .map(|(found, _)| found)
    }

    fn resolve_member_with_paint(
        &mut self,
        root_id: String,
        path: &[String],
        usage: MemberUse,
    ) -> Result<(hierarchy::Resolved<H::Group<'a>>, bool)> {
        if path.is_empty() && usage != MemberUse::Parent || path.len() > hierarchy::MAX_DEPTH {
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
        let mut ancestor_paint = root.material.is_some();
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
                if matches!(
                    usage,
                    MemberUse::Parent
                        | MemberUse::Independent
                        | MemberUse::PrivateComponent
                        | MemberUse::Copy
                ) {
                    let row =
                        node.describe(hierarchy::Pose::default(), hierarchy::Pose::default())?;
                    // Use the staged root above and keep inherited paint off the leaf.
                    if depth > 0 && depth < path.len() {
                        ancestor_paint |= row.material.is_some();
                    }
                    let private_leaf = usage == MemberUse::PrivateComponent && depth == path.len();
                    if row.component
                        && !private_leaf
                        && !(usage == MemberUse::Copy && depth == path.len())
                    {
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
        Ok((resolved, ancestor_paint))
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
            instance_scale: item.instance_scale,
            scale_factors: item.scale_factors,
            drawing_axes: item.drawing_axes,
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

    // Defer candidate pairs to the native gesture planner. Explicit
    // recipes and unresolved contacts must still fail before admission.
    fn check_copy_neighbors(
        &mut self,
        root_id: &str,
        path: &[String],
        world: hierarchy::Pose,
        change: &formo_api::TopologyChange,
    ) -> Result<()> {
        use super::super::{geometry::WireMesh, topology};
        let (id, ancestors) = path.split_last().ok_or_else(hierarchy::missing)?;
        let root = self.by_id(root_id)?;
        let host = self.host;
        let parent = hierarchy::resolve(
            host.root_group(root_id)?,
            &root,
            ancestors,
            &mut self.scan_budget,
            |_| Ok(()),
            |node, key, count| host.member_child(node, key, count),
        )?;
        let count = super::check_count(parent.node.count()?, self.scan_budget)?;
        self.scan_budget -= count;
        if count <= 1 {
            return Ok(());
        }
        let mut peers = Vec::new();
        for i in 0..count {
            let node = parent.node.at(i)?;
            let uid = node.uid()?.as_ref().to_owned();
            if &uid == id || node.count()? != 0 {
                continue;
            }
            let local = node.transform()?;
            let pose = parent.world.child(local)?;
            if node.describe(local, pose)?.component {
                continue;
            }
            let extent =
                host.assembly_measurement(node, pose, path.len(), &self.tree_budget, |item, _| {
                    self.member_measurement(item)
                })?;
            peers.push((uid, extent.bounds));
        }
        if peers.is_empty() {
            return Ok(());
        }
        let graph = topology::local(&self.patch.geometry[id].after)?;
        let additions =
            (graph.edges.len() - change.input[1]) + (graph.faces.len() - change.input[2]);
        self.scan_budget = self
            .scan_budget
            .checked_sub(additions.saturating_mul(peers.len()))
            .ok_or_else(|| {
                formo_api::Failure::new("limit", "Reduce the number of member contacts.")
            })?;
        let project = |v: usize| {
            let rotated = world.orientation.apply(graph.points[v]);
            std::array::from_fn(|k| world.origin[k] + rotated[k])
        };
        let mut inspect = |points: &[[f64; 3]]| {
            let [lo, hi] = WireMesh::bounds_of(points);
            for (peer, [a, b]) in &peers {
                if (0..3).all(|k| lo[k] <= b[k] + 0.0001 && hi[k] >= a[k] - 0.0001) {
                    self.patch
                        .member_contacts
                        .insert((id.clone(), peer.clone()));
                }
            }
        };
        for edge in &graph.edges[change.input[1]..] {
            inspect(&edge.map(project));
        }
        for rings in &graph.faces[change.input[2]..] {
            inspect(&rings[0].iter().copied().map(project).collect::<Vec<_>>());
        }
        Ok(())
    }

    pub(in crate::model) fn stamp_geometry(
        &mut self,
        rows: &[super::Creation],
        definitions: &[Option<usize>],
        path: &[String],
        placements: crate::model::ClipPlacements<'_>,
    ) -> Result<()> {
        // Build every placement from the immutable source. Rebase and weld
        // the complete set once, including contacts between new neighbors.
        use crate::model::{geometry, ClipPlacements};
        let mut requested = Vec::with_capacity(rows.len() * placements.len());
        for (index, row) in (0..placements.len()).flat_map(|i| rows.iter().map(move |row| (i, row)))
        {
            self.control.check()?;
            let mut object = row.object.clone();
            self.writable_layer(object.layer.as_deref().unwrap_or(formo_api::DEFAULT_LAYER))?;
            object.id = self.new_root_id(None)?;
            let old = row.pose().origin;
            let (stored, exact) = match placements {
                ClipPlacements::Translate(deltas) => {
                    let delta = deltas[index];
                    (
                        geometry::translate(old, delta)?,
                        std::array::from_fn(|i| old[i] + delta[i]),
                    )
                }
                ClipPlacements::Rotate {
                    axis,
                    pivot,
                    degrees,
                } => {
                    let turn = geometry::Orientation::about(
                        formo_api::RotationAxis::Direction(axis),
                        degrees[index],
                    )?;
                    turn.after(row.pose().orientation).write(&mut object);
                    turn.pivoted(old, pivot)?
                }
            };
            object.translation = Some(stored);
            requested.push(exact);
            if row.container.is_some() {
                let container =
                    self.copy_members(row, path.len(), super::assembly::CopyMode::Paste)?;
                let copy = super::Creation {
                    object,
                    mesh: None,
                    container: Some(container),
                };
                if row.container.as_ref().is_some_and(|g| g.terrain.is_some()) {
                    super::super::terrain::check_pose(&copy, copy.pose())?;
                }
                Self::verify_placement(&copy, copy.pose(), copy.pose(), exact)?;
                self.add_root(copy);
            } else if let Some(owner) = row.source_id() {
                let (owner, mesh) = self.linked_mesh(
                    owner,
                    &object,
                    Some(row.mesh.as_ref().ok_or_else(hierarchy::missing)?),
                )?;
                if !path.is_empty() {
                    self.nested_sources.insert(owner.clone());
                }
                object.prototype_id = Some(owner);
                let copy = super::Creation {
                    object,
                    mesh: Some(mesh),
                    container: None,
                };
                Self::verify_placement(&copy, copy.pose(), copy.pose(), exact)?;
                self.add_root(copy);
            } else {
                let mesh = row.mesh.as_ref().ok_or_else(hierarchy::missing)?;
                self.charge_mesh_copy(mesh)?;
                let stored = self.insert_placement(object, Some(mesh.clone()))?;
                let pose = hierarchy::Pose {
                    exact_origin: Some(exact),
                    ..stored.pose()
                };
                pose.placed(mesh.extent())?;
                if mesh.radial().is_some() {
                    mesh.verify_radial(pose.origin, pose.orientation)?;
                }
            }
        }
        if !definitions.is_empty() {
            // Resolve only new destination IDs. An embedded owner is mounted
            // by prepare_assemblies, with or without a top-level placement.
            let handles: Vec<_> = hierarchy::walk(&self.patch.created[..rows.len()])
                .map(|row| row.object.id.clone())
                .collect();
            if handles.len() != definitions.len() {
                return Err(hierarchy::missing());
            }
            let mut slots = definitions.iter().cycle();
            let mut embedded = std::collections::HashMap::new();
            hierarchy::visit_mut(&mut self.patch.created, true, &mut |copy, _| {
                if let Some(first) = slots.next().ok_or_else(hierarchy::missing)? {
                    // At the project root a visible occurrence takes precedence.
                    // Inside a group all placements are embedded, so a child of
                    // an earlier subgroup may have to own the mesh instead.
                    let owner = if path.is_empty() {
                        &handles[*first]
                    } else {
                        &*embedded
                            .entry(*first)
                            .or_insert_with(|| copy.object.id.clone())
                    };
                    copy.object.prototype_id = Some(owner.clone());
                    // Retain the temporary mesh through rebasing. The
                    // assembly planner mounts one handle and drops the rest.
                    if path.is_empty() && &copy.object.id != owner {
                        copy.mesh = None;
                    }
                }
                Ok(())
            })?;
        }
        if !path.is_empty() {
            self.place_rows(path.to_vec(), &requested)?;
        } else {
            let anchors: std::collections::HashMap<_, _> = self
                .patch
                .copy_links
                .values()
                .filter(|l| l.visible.is_none())
                .map(|l| (&l.anchor.id, l))
                .collect();
            let mut promoted = std::collections::HashMap::<String, String>::new();
            for row in &mut self.patch.created {
                let Some(owner) = &mut row.object.prototype_id else {
                    continue;
                };
                // A mixed cut can also contain freshly mounted definitions.
                // Their first placement owns the only copy of the new mesh.
                if *owner == row.object.id {
                    continue;
                }
                if let Some(link) = anchors.get(owner) {
                    if let Some(first) = promoted.get(owner) {
                        owner.clone_from(first);
                    } else {
                        // The first new root becomes the public handle for
                        // the existing embedded definition, including on redo.
                        promoted.insert(owner.clone(), row.object.id.clone());
                        owner.clone_from(&row.object.id);
                        self.patch.mounts.push(hierarchy::Mount {
                            kind: hierarchy::MountKind::Expose(owner.clone()),
                            embedded: link.anchor.clone(),
                            mesh: link.mesh.clone(),
                        });
                        continue;
                    }
                }
                row.mesh = None;
            }
        }
        Ok(())
    }

    pub(in crate::model) fn check_edit_parent(&mut self, path: &[String]) -> Result<()> {
        let (root, tail) = path.split_first().ok_or_else(hierarchy::missing)?;
        let found = self.resolve_member(root.clone(), tail, MemberUse::Parent)?;
        if !self.host.can_draw_in(&found.node) {
            return fail("placement", "Select an ordinary open group.");
        }
        Ok(())
    }

    pub(super) fn place_member(&mut self, path: Vec<String>) -> Result<Outcome> {
        if self.patch.created.len() != 1 {
            return fail("placement", "Draw one new member.");
        }
        self.place_rows(path, &[])
    }

    fn place_rows(&mut self, path: Vec<String>, requested: &[[f64; 3]]) -> Result<Outcome> {
        use super::super::geometry::{precise_point, Orientation};
        let (root, tail) = path.split_first().ok_or_else(hierarchy::missing)?;
        let found = self.resolve_member(root.clone(), tail, MemberUse::Parent)?;
        if !self.host.can_draw_in(&found.node)
            || path.len() > hierarchy::MAX_DEPTH
            || self.patch.created.is_empty()
        {
            return fail("placement", "Draw inside an independent open group.");
        }
        let mut rows = std::mem::take(&mut self.patch.created);
        for (index, row) in rows.iter_mut().enumerate() {
            // The journal can no longer see these labels in patch.created.
            self.patch.attribute_topics.layers |= row.object.layer.is_some();
            self.patch.attribute_topics.materials |= row.object.material.is_some();
            let desired = row.pose();
            let target = requested.get(index).copied().unwrap_or(desired.origin);
            let parent = found.world;
            let inverse = Orientation::default().relative_to(parent.orientation);
            let delta = std::array::from_fn(|i| desired.origin[i] - parent.origin[i]);
            let local = precise_point(
                inverse.apply(delta),
                "Move the group origin closer to the new geometry.",
            )?;
            row.object.translation = Some(local);
            inverse.after(desired.orientation).write(&mut row.object);
            let stored = parent.child(row.pose())?;
            if (0..3).any(|i| {
                delta[i].abs() > parent.orientation.offset_roundoff(delta)
                    && stored.origin[i] == parent.origin[i]
            }) {
                return fail(
                    "precision",
                    "The drawing would shift inside this parent frame.",
                );
            }
            Self::verify_placement(row, desired, stored, target)?;
            if self.dry_run {
                row.object.id = preview_member_id(&row.object.id);
            }
        }
        let original = self.raw_object(root)?;
        self.update(original.clone(), original, false);
        let result = rows[0].outcome();
        self.patch.member_edit = Some(Box::new(super::super::document::MemberEdit::new(
            path, rows,
        )));
        Ok(result)
    }

    // Rebase the root only. Check every descendant at the final stored
    // pose against both its requested and pre-rebase world position.
    fn verify_placement(
        row: &super::Creation,
        desired: hierarchy::Pose,
        stored: hierarchy::Pose,
        target: [f64; 3],
    ) -> Result<()> {
        if let Some(mesh) = &row.mesh {
            stored.placed(mesh.extent())?;
            if mesh.radial().is_some() {
                mesh.verify_radial(stored.origin, stored.orientation)?;
            }
            for &p in &mesh.wire().points {
                let a = desired.orientation.apply(p);
                let b = stored.orientation.apply(p);
                if (0..3).any(|i| {
                    ((stored.origin[i] - target[i]) + (b[i] - a[i])).abs() >= 0.00005
                        || ((stored.origin[i] - desired.origin[i]) + (b[i] - a[i])).abs() >= 0.00005
                }) {
                    return fail(
                        "precision",
                        "The drawing would shift inside this parent frame.",
                    );
                }
            }
        } else if row.children().is_empty() {
            return Err(hierarchy::missing());
        }
        for child in row.children() {
            let local = child.pose();
            let offset = desired.orientation.apply(local.origin);
            Self::verify_placement(
                child,
                desired.child(local)?,
                stored.child(local)?,
                std::array::from_fn(|i| target[i] + offset[i]),
            )?;
        }
        Ok(())
    }

    pub(super) fn group_members(
        &mut self,
        path: Vec<String>,
        name: String,
        selections: Vec<formo_api::ElementSelection>,
    ) -> Result<Outcome> {
        let Some((root, tail)) = path.split_first() else {
            return Err(hierarchy::missing());
        };
        if path.len() >= hierarchy::MAX_DEPTH
            || !(1..=formo_api::MAX_GROUP_MEMBERS).contains(&selections.len())
        {
            return fail(
                "limit",
                "Group 1 to 255 members within the supported nesting depth.",
            );
        }
        self.writable_layer(self.active_layer())?;
        let mut id = self.child_id()?;
        if self.dry_run {
            id = preview_member_id(&id);
        }
        let mut wrapper = self.placement_record(id, Some(name), [0.; 3], "", None)?;
        wrapper.child_count = selections.len();
        let mut whole = Vec::new();
        let mut extracted = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for part in selections {
            self.control.check()?;
            if !seen.insert(part.id.clone()) {
                return Err(hierarchy::ambiguous());
            }
            let mut route = tail.to_vec();
            route.push(part.id.clone());
            let closed =
                self.regroup_containers && part.expected.is_none() && part.elements.is_empty();
            // A closed occurrence has no element handle. Resolve it under
            // independent ancestors with the same gates as a whole copy.
            let usage = if closed {
                MemberUse::Copy
            } else {
                MemberUse::Independent
            };
            let found = self.resolve_member(root.clone(), &route, usage)?;
            if closed
                && (found.node.count()? != 0
                    || found.node.describe(found.local, found.world)?.component)
            {
                whole.push(part.id);
                continue;
            }
            let (object, mesh) = self.detach_member(&path, route, found, part)?;
            if let Some(mesh) = mesh {
                extracted.push(super::Creation {
                    object,
                    mesh: Some(mesh),
                    container: None,
                });
            } else {
                whole.push(object.id);
            }
        }
        let original = self.raw_object(root)?;
        self.update(original.clone(), original, false);
        self.regroup(path, wrapper, Some(whole), extracted)
    }

    // A complete selection stays in its original slot with its original
    // geometry. A partial one produces a new leaf in the same local frame.
    fn detach_member(
        &mut self,
        path: &[String],
        route: Vec<String>,
        found: hierarchy::Resolved<H::Group<'a>>,
        part: formo_api::ElementSelection,
    ) -> Result<(Object, Option<super::Mesh>)> {
        use formo_api::{Step, TopologyEdit};
        if found.node.count()? != 0 {
            return fail("placement", "Select an independent leaf inside this group.");
        }
        let mut object = Self::member_object(&found)?;
        let source = self.host.member_source(&found.node)?;
        if source.embedded != part.id || source.visible.is_some() {
            return fail("definition_conflict", "Keep shared members in place.");
        }
        let mesh = source.mesh.ok_or_else(hierarchy::missing)?;
        let handle = part.expected.ok_or_else(|| {
            formo_api::Failure::new("conflict", "Read the original group member.")
        })?;
        let mut full = path.to_vec();
        full.push(part.id.clone());
        let subset = self.selection_subset(&object, mesh, Some(full), &handle, &part.elements)?;
        if self.regroup_containers || self.remember_component_parts {
            std::sync::Arc::make_mut(
                self.patch
                    .regroup_parts
                    .get_or_insert_with(Default::default),
            )
            .insert(part.id.clone(), part.elements.clone());
        }
        let Some((mesh, slots)) = subset else {
            return Ok((object, None));
        };
        object.id = self.child_id()?;
        if self.dry_run {
            object.id = preview_member_id(&object.id);
        }
        if H::CURVE_BINDINGS && !slots.is_empty() {
            self.patch
                .curve_groups
                .push((part.id, object.id.clone(), slots));
        }
        object.translation = Some(found.local.origin);
        found.local.orientation.write(&mut object);
        object.editable = true;
        found.world.placed(mesh.extent())?;
        self.step(
            Step::EditTopology {
                target: Target::Member {
                    root_id: path[0].clone(),
                    path: route,
                },
                scope: None,
                expected: Some(handle),
                edit: TopologyEdit::EraseElements {
                    elements: part.elements,
                    keep_shared: true,
                },
            },
            None,
        )?;
        Ok((object, Some(mesh)))
    }

    pub(super) fn component_members(
        &mut self,
        path: Vec<String>,
        name: String,
        mut selections: Vec<formo_api::ElementSelection>,
    ) -> Result<Outcome> {
        use crate::model::document::MemberEdit;
        if selections.len() != 1 {
            return fail(
                "selection",
                "Select geometry in one independent group member.",
            );
        }
        let name = super::name(name)?;
        let (root, tail) = path.split_first().ok_or_else(hierarchy::missing)?;
        let part = selections.pop().unwrap();
        let source = part.id.clone();
        let mut route = tail.to_vec();
        route.push(source.clone());
        let found = self.resolve_member(root.clone(), &route, MemberUse::Independent)?;
        let local = found.local;
        let (mut object, mesh) = self.detach_member(&path, route, found, part)?;
        object.name = name;
        object.prototype_id = Some(object.id.clone());
        object.translation = Some(local.origin);
        local.orientation.write(&mut object);
        object.editable = true;
        let original = self.raw_object(root)?;
        self.update(original.clone(), original, false);
        if mesh.is_some() {
            if let Some(book) = self.host.scenes() {
                self.patch.scenes = book.component_visibility(&[&source], &object.id, self.control)?;
            }
            self.patch.attribute_topics.layers |= object.layer.is_some();
            self.patch.attribute_topics.materials |= object.material.is_some();
        }
        self.patch.member_edit = Some(Box::new(MemberEdit::component(path, source, &object, mesh)));
        Ok(Outcome::Object { object })
    }

    /// Split the empty Qt root definition and every component leaf in the
    /// same patch. The ordinary member editor remains closed to this scope.
    pub(super) fn detach_container(&mut self, target: Target) -> Result<Outcome> {
        use crate::model::{hierarchy::ContainerFork, GeometryChange};
        let object = self.writable(target)?;
        let roots = self.host.container_family(&object.id)?;
        let owner = roots[0];
        let selected = roots.iter().find(|row| row.object.id == object.id)
            .ok_or_else(hierarchy::missing)?;
        let first = owner.object.id == object.id;
        let reassigned: Vec<_> = if first {
            roots[1..].iter().map(|row| row.object.id.clone()).collect()
        } else {
            vec![object.id.clone()]
        };
        self.reserve_edits(ContainerFork::edits(first, roots.len(), selected.children().len()))?;
        for row in &roots {
            self.control.check()?;
            if !self.allowed(&(&row.object).into())
                || row.children().iter().any(|c| !self.allowed(&(&c.object).into()))
            {
                return fail("locked", "Keep all protected component placements in place.");
            }
        }
        for (leaf, holder) in selected.children().iter().zip(owner.children()) {
            let id = &leaf.object.id;
            let mesh = holder.mesh.as_ref().ok_or_else(hierarchy::missing)?;
            self.check_mesh_labels(mesh)?;
            super::charge_private_leaf(mesh, &mut self.fork_budget, &mut self.attribute_bytes)?;
            self.patch.member_paths.insert(id.clone(), vec![object.id.clone(), id.clone()]);
            self.patch.member_forks.insert(id.clone(), hierarchy::MemberFork {
                embedded: holder.object.id.clone(),
                visible: None,
            });
            self.patch.geometry.insert(id.clone(), GeometryChange {
                before: mesh.clone(),
                after: mesh.clone(),
            });
        }
        self.nested_sources.insert(owner.object.id.clone());
        self.nested_sources.insert(reassigned[0].clone());
        self.patch.container_fork = Some(Box::new(ContainerFork {
            target: object.id.clone(),
            before: owner.object.id.clone(),
            reassigned,
        }));
        Ok(Outcome::Object { object })
    }

    pub(super) fn make_unique_member(
        &mut self,
        path: Vec<String>,
        id: String,
        expected: formo_api::MeshHandle,
        name: Option<String>,
    ) -> Result<Outcome> {
        use crate::model::{
            attributes,
            document::{MemberProperty, MemberValue},
            topology, GeometryChange,
        };
        self.reserve_edits(1)?;
        let (root, tail) = path.split_first().ok_or_else(hierarchy::missing)?;
        if expected.path.split_last() != Some((&id, path.as_slice())) {
            return fail("conflict", "Read the handle on this exact child path.");
        }
        if self.patch.member_property.as_ref().is_some_and(|prior| {
            prior.path != path || prior.unique_id().is_none() || prior.values.contains_key(&id)
        }) {
            return fail("scope", "Select distinct components in one ordinary group.");
        }
        let mut route = tail.to_vec();
        route.push(id.clone());
        let found = self.resolve_member(root.clone(), &route, MemberUse::PrivateComponent)?;
        let mut object = Self::member_object(&found)?;
        if object.child_count != 0 || object.id != id {
            return fail("placement", "Choose one shared leaf in an ordinary group.");
        }
        let source = self.host.member_source(&found.node)?;
        let mesh = source.mesh.ok_or_else(hierarchy::missing)?;
        if mesh.pictures().is_some() {
            return fail("reference_image", "Choose a component without pictures.");
        }
        // An anchor split would leave the old writer's curve IDs on the
        // detached occurrence. Only non-owners may acquire fresh IDs here.
        if source.embedded == id && mesh.has_rims() {
            return fail(
                "protected_curve",
                "Keep the original curve definition in place.",
            );
        }
        self.check_mesh_labels(&mesh)?;
        let local = mesh.local();
        self.charge_copies(&local, 1)?;
        if let Some(attrs) = mesh.attributes() {
            if attrs.faces.iter().any(|face| face.hidden) {
                return fail("hidden", "Keep hidden component faces in place.");
            }
            let cost = attributes::check_mapped(attrs, local.edges, local.faces)?;
            attributes::charge(&mut self.attribute_bytes, cost)?;
        }
        let snapshot = topology::Snapshot::new(&mesh)?;
        topology::charge(&snapshot.graph, &mut self.topology_left)?;
        let handle = topology::handle(
            &self.host.context().namespace,
            &object,
            Some(expected.path.clone()),
            snapshot.stamp(),
        );
        if handle != expected {
            return fail("conflict", "Select the current component instance again.");
        }
        let name = name.map(super::name).transpose()?;
        if let Some(value) = &name {
            object.name.clone_from(value);
        }
        object.prototype_id = Some(id.clone());
        object.translation = Some(found.local.origin);
        found.local.orientation.write(&mut object);
        object.editable = true;
        // The normal private-fork planner needs both sides of the binding.
        // Share the immutable snapshot, including its exact topology history.
        self.patch.member_paths.insert(id.clone(), expected.path);
        self.patch.member_forks.insert(
            id.clone(),
            hierarchy::MemberFork {
                embedded: source.embedded,
                visible: source.visible,
            },
        );
        self.patch.geometry.insert(
            id.clone(),
            GeometryChange {
                before: mesh.clone(),
                after: mesh,
            },
        );
        let property = self.patch.member_property.get_or_insert_with(|| {
            Box::new(MemberProperty {
                path,
                values: Default::default(),
                definitions: Default::default(),
            })
        });
        property.values.insert(id, MemberValue::Unique(name));
        Ok(Outcome::Object { object })
    }

    pub(super) fn ungroup_member(&mut self, path: Vec<String>, id: String) -> Result<Outcome> {
        let Some((root, tail)) = path.split_first() else {
            return Err(hierarchy::missing());
        };
        let mut route = tail.to_vec();
        route.push(id);
        let found = self.resolve_member(root.clone(), &route, MemberUse::Independent)?;
        let wrapper = Self::member_object(&found)?;
        let original = self.raw_object(root)?;
        self.update(original.clone(), original, false);
        self.regroup(path, wrapper, None, Vec::new())
    }

    // Curved profiles must keep their analytic rim and the original
    // first-use anchors. The generic explicit face pull rejects curves.
    pub(super) fn extrude_member(
        &mut self,
        root_id: String,
        path: Vec<String>,
        height: f64,
        reverse: bool,
    ) -> Result<Outcome> {
        use super::super::{geometry::Orientation, profile, GeometryChange};
        if !H::RIGID_PLACEMENTS {
            return fail("unsupported_host", "Use a native group.");
        }
        self.require_default_layer()?;
        let found = self.resolve_member(root_id.clone(), &path, MemberUse::Independent)?;
        let mut object = Self::member_object(&found)?;
        let source = self.host.member_source(&found.node)?;
        if object.child_count != 0 || source.visible.is_some() || source.embedded != object.id {
            return fail("placement", "Select an independent flat profile.");
        }
        let before = source
            .mesh
            .filter(|m| m.is_profile())
            .ok_or_else(hierarchy::missing)?;
        self.check_mesh_labels(&before)?;
        let count = before.local().vertices;
        if count > self.segments_left as usize || count > u16::MAX as usize {
            return fail("limit", super::GEOMETRY_LIMIT);
        }
        self.segments_left -= count as u32;
        let id = &object.id;
        let map = self.host.context().has_dimensions.then(|| {
            self.patch
                .vertex_maps
                .entry(id.clone())
                .or_insert_with(|| (0..count as u16).collect::<Vec<_>>().into())
        });
        let mut after = before.clone();
        let topics = profile::extrude(
            &mut after,
            height,
            reverse,
            true,
            map,
            &mut self.attribute_bytes,
        )?;
        self.patch.attribute_topics.include(topics);
        let mut world = found.world;
        if reverse {
            let mirror = Orientation::default().reflected(formo_api::Axis::Z);
            let local = found.local.orientation;
            self.patch.member_frame = Some(Box::new([local, local.after(mirror)]));
            world.orientation = world.orientation.after(mirror);
            world.orientation.write(&mut object);
        }
        world.placed(after.extent())?;
        let root = self.raw_object(&root_id)?;
        self.update(root.clone(), root, false);
        self.patch.member_paths.insert(
            object.id.clone(),
            std::iter::once(root_id).chain(path).collect(),
        );
        self.patch
            .geometry
            .insert(object.id.clone(), GeometryChange { before, after });
        Ok(Outcome::Object { object })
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
        let (found, ancestor_paint) =
            self.resolve_member_with_paint(root_id.clone(), &path, usage)?;
        let object = Self::member_object(&found)?;
        if object.child_count != 0 {
            return fail("placement", "Edit a leaf without children.");
        }
        let id = &object.id;
        let copying = matches!(
            edit,
            formo_api::TopologyEdit::CopyWithin { .. }
                | formo_api::TopologyEdit::RotateWithin { .. }
        );
        if copying && usage != MemberUse::Independent {
            return fail("scope", "Select an independent group member.");
        }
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
            if let formo_api::TopologyEdit::EraseElements {
                elements,
                keep_shared: false,
            } = &edit
            {
                let local = before.local();
                if H::RIGID_PLACEMENTS
                    && usage == MemberUse::Independent
                    && elements.len() == local.edges + local.faces
                    && elements
                        .iter()
                        .all(|e| e.kind != formo_api::ElementKind::Vertex)
                {
                    if self
                        .selection_subset(
                            &object,
                            before.clone(),
                            Some(route.clone()),
                            &expected,
                            elements,
                        )?
                        .is_some()
                    {
                        return fail(
                            "conflict",
                            "Choose every original edge and face of the member.",
                        );
                    }
                    let parent = &route[..route.len() - 1];
                    let removal = self.patch.member_edit.get_or_insert_with(|| {
                        Box::new(super::super::document::MemberEdit::removal(parent.to_vec()))
                    });
                    if removal.path != parent {
                        return fail("conflict", "Select members of one group.");
                    }
                    removal.removed.push(id.clone());
                    if let Some(table) = before.attributes() {
                        self.patch
                            .attribute_topics
                            .include(super::super::attributes::Topics::between(None, table));
                    }
                    self.patch.attribute_topics.layers |= object.layer.is_some();
                    self.patch.attribute_topics.materials |= object.material.is_some();
                    let root = self.raw_object(&root_id)?;
                    self.update(root.clone(), root, false);
                    return Ok(Outcome::Removed {
                        ids: vec![id.clone()],
                    });
                }
            }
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
        if usage == MemberUse::PrivateComponent
            && (mesh.wire_roles().is_some() || mesh.is_explicit() && mesh.radial().is_some())
            && matches!(
                edit,
                formo_api::TopologyEdit::EraseElements { .. }
                    | formo_api::TopologyEdit::PullFace { .. }
            )
        {
            return fail("scope", "Select an independent group member.");
        }
        let (handle, change, topics) = super::super::topology::apply_for_placements(
            mesh,
            (&self.host.context().namespace, &object, Some(route)),
            None,
            Some(expected),
            edit,
            self.scale,
            (&mut self.topology_left, &mut self.attribute_bytes),
            H::CURVE_BINDINGS.then_some(&mut self.patch.curve_retained),
            ancestor_paint,
        )?;
        self.patch.attribute_topics.include(topics);
        found.world.placed(mesh.extent())?;
        if copying {
            self.check_copy_neighbors(&root_id, &handle.path[1..], found.world, &change)?;
        }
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
