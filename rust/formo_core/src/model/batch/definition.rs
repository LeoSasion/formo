// SPDX-License-Identifier: GPL-3.0-or-later
//! Plan a component edit once, after resolving and checking the requested family.
//! The map is keyed by the current owner. A later split keeps that version.
use super::super::geometry::placed;
use super::{
    fail, Batch, Failure, Host, Mesh, Object, ObjectFilter, Outcome, Result, Target, GEOMETRY_LIMIT,
};
use formo_api::{ComponentScope, EditTargets, MeshHandle, TopologyEdit};

impl<H: Host> Batch<'_, H> {
    pub(super) fn reserve_edits(&mut self, count: usize) -> Result<()> {
        if count == 0 || count > self.edit_budget {
            return fail("limit", "Edit 1 to 8192 placements per recipe.");
        }
        self.edit_budget -= count;
        Ok(())
    }

    pub(in crate::model) fn writable_family(
        &mut self,
        target: Target,
        expected: usize,
    ) -> Result<Vec<Object>> {
        self.reserve_edits(expected)?;
        let targets = EditTargets::Matching {
            filter: ObjectFilter {
                instances_of: Some(target),
                ..Default::default()
            },
            expected,
        };
        let members = self.map_selection(
            targets,
            "Component placements must have distinct IDs.",
            |_, object| Self::ensure_writable(object),
        )?;
        // Matching resolves the original target, including a preview alias.
        // A generated preview ID must never be accepted as an external ID.
        let owner = members[0].id.clone();
        if members[0].prototype_id.as_ref() != Some(&owner) {
            return fail(
                "definition_conflict",
                "The first placement must own this definition.",
            );
        }

        self.check_embedded_source(&owner)?;
        Ok(members)
    }

    /// Plan two local meshes for a shared definition. Keep the picked
    /// occurrence's pose, axes, layer and inherited paint off the new meshes.
    /// The second mesh is absent for an explicit selection of the entire leaf.
    pub(in crate::model) fn split_family_group(
        &mut self,
        picked: &Object,
        mut mesh: Mesh,
        poses: &[super::super::hierarchy::Pose],
        painted: bool,
        handle: &MeshHandle,
        elements: &[formo_api::Element],
    ) -> Result<(Mesh, Option<Mesh>)> {
        self.writable_layer(self.active_layer())?;
        if poses.iter().any(|pose| pose.orientation.stretch.is_some()) {
            // FM currently permits an instance scale only on a leaf.
            return fail(
                "shared_geometry",
                "Keep scaled component instances as leaves.",
            );
        }
        if mesh.pictures().is_some() || mesh.has_rims() {
            return fail(
                "protected_mesh",
                "Keep pictures and analytic curves in their definition.",
            );
        }
        if mesh.has_hidden_elements()
            || mesh.attributes().is_some_and(|attrs| {
                attrs.faces.iter().any(|face| face.protected)
                    || attrs.edges.iter().any(|edge| edge.protected)
            })
        {
            return fail("locked", "Keep protected component geometry in place.");
        }
        let path = Some(handle.path.clone());
        let subset = self.selection_subset(picked, mesh.clone(), path.clone(), handle, elements)?;
        let (selected, remaining) = if let Some((selected, _)) = subset {
            let vertices = mesh.local().vertices;
            if vertices > self.segments_left as usize {
                return fail("limit", GEOMETRY_LIMIT);
            }
            self.segments_left -= vertices as u32;
            // Detach on the original rows. Every edge still incident to an
            // unselected face must survive on the stationary side.
            super::super::topology::apply_for_placements(
                &mut mesh,
                (&self.host.context().namespace, picked, path),
                None,
                Some(handle.clone()),
                TopologyEdit::EraseElements {
                    elements: elements.to_owned(),
                    keep_shared: true,
                },
                self.scale,
                (&mut self.topology_left, &mut self.attribute_bytes),
                None,
                painted,
            )?;
            (selected, Some(mesh))
        } else {
            (mesh, None)
        };
        // Each placement needs the new wrapper and its selected leaf.
        // A surviving loose mesh is a sibling inside the same component.
        if poses.len() > formo_api::MAX_CREATED / (2 + usize::from(remaining.is_some())) {
            return fail("limit", "Group fewer component placements.");
        }
        for (part, grouped) in [(Some(&selected), true), (remaining.as_ref(), false)] {
            let Some(part) = part else { continue };
            let extent = part.extent();
            let vertices = part.local().vertices;
            for pose in poses {
                self.control.check()?;
                // Preview the actual child paths. The selected mesh would
                // live under a new group, the remaining mesh directly under
                // the component. Both keep the same definition coordinates.
                let child = pose.child(Default::default())?;
                let candidate = if grouped {
                    child.child(Default::default())?
                } else {
                    child
                };
                if candidate.origin != pose.origin
                    || candidate.orientation != pose.orientation
                    || candidate.exact_origin.unwrap_or(candidate.origin)
                        != pose.exact_origin.unwrap_or(pose.origin)
                {
                    return fail("precision", "Keep each instance in its original position.");
                }
                if !candidate.orientation.aligned() || candidate.exact_origin.is_some() {
                    self.topology_left = self
                        .topology_left
                        .checked_sub(vertices)
                        .ok_or_else(|| Failure::new("limit", GEOMETRY_LIMIT))?;
                }
                candidate.placed(extent.clone())?;
            }
        }
        Ok((selected, remaining))
    }

    pub(super) fn change_axes(
        &mut self,
        target: Target,
        origin: [f64; 3],
        red: [f64; 3],
        green: [f64; 3],
        instances: Option<usize>,
    ) -> Result<Outcome> {
        use super::super::{
            geometry::{Orientation, precise_point},
            hierarchy::drawing_frame,
        };
        use sculta_core::math::Vec3;
        if !H::RIGID_PLACEMENTS {
            return fail("unsupported_host", "Change axes in a native document.");
        }
        let selected = self.writable(target.clone())?;
        let members = match (selected.prototype_id.as_ref(), instances) {
            (Some(owner), Some(count))
                if selected.child_count == 0 && !self.host.has_nested_instances(owner) =>
            {
                self.writable_family(target, count)?
            }
            (None, None)
                if selected.child_count > 0
                    && self.host.can_draw_in(&self.host.root_group(&selected.id)?) =>
            {
                self.reserve_edits(1)?;
                vec![selected.clone()]
            }
            _ => {
                return fail(
                    "definition_conflict",
                    "Select an independent group or confirm the full component family.",
                );
            }
        };
        let [o, x, y] = [origin, red, green].map(|p| Vec3::from_array(p.map(|v| v * self.scale)));
        for p in [o, x, y] {
            precise_point(p.to_array(), "Move the drawing axes closer to the model.")?;
        }
        let red = x - o;
        let green = y - o;
        if red.len() < 0.0001 || green.len() < 0.0001 || red.cross(green).len() < 0.0001 * red.len()
        {
            return fail(
                "plane",
                "Pick a distinct red point and a green point off the red axis.",
            );
        }
        let desired = Orientation::on_plane(formo_api::WorkPlane {
            normal: red.cross(green).to_array(),
            x_hint: Some(red.to_array()),
        })?;
        let world = Orientation::from(&selected);
        let pose = formo_api::Placement {
            origin: selected
                .translation
                .ok_or_else(super::super::hierarchy::missing)?,
            frame: world.linear(),
        };
        let axes = formo_api::Placement {
            origin: pose.local_point(o.to_array()),
            frame: Orientation::default()
                .relative_to(world)
                .after(desired)
                .rows(),
        };
        precise_point(
            axes.origin,
            "The local drawing origin cannot be stored precisely.",
        )?;
        let mut picked = None;
        for before in members {
            self.control.check()?;
            let pose = formo_api::Placement {
                origin: before
                    .translation
                    .ok_or_else(super::super::hierarchy::missing)?,
                frame: Orientation::from(&before).rows(),
            };
            let mut display = drawing_frame(&pose, &axes);
            if before.instance_scale.is_some() {
                display.origin = formo_api::Placement {
                    origin: pose.origin,
                    frame: Orientation::from(&before).linear(),
                }
                .transform_point(axes.origin);
            }
            precise_point(display.origin, "A drawing origin would lose precision.")?;
            if before.id == selected.id && (Vec3::from_array(display.origin) - o).len() >= 0.00005 {
                return fail("precision", "The drawing origin would move after storage.");
            }
            let mut after = before.clone();
            super::scaling::reframe(&mut after, axes.frame)?;
            after.drawing_axes = Some(Box::new(axes.clone()));
            if after.id == selected.id {
                picked = Some(after.clone());
            }
            self.update(before, after, false);
        }
        Ok(Outcome::Object {
            object: picked.ok_or_else(super::super::hierarchy::missing)?,
        })
    }

    pub(super) fn set_component_height(
        &mut self,
        target: Target,
        expected: usize,
        height: f64,
    ) -> Result<Outcome> {
        let members = self.writable_family(target, expected)?;
        let owner = members[0].id.clone();
        // The source is still the original in the host, even after a staged
        // fork changes the first ID. A private version takes precedence.
        let source = self.patch.forks.sources.get(&owner).unwrap_or(&owner);
        let mut mesh = if let Some(mesh) = self.patch.definitions.get(&owner) {
            mesh.clone()
        } else if let Some(mesh) = self.staged_mesh(source) {
            mesh.clone()
        } else {
            let mesh = self.host.prism(source, true)?.ok_or_else(|| {
                Failure::new(
                    "not_prism",
                    "Use a plain shared box, extruded profile or cylinder.",
                )
            })?;
            let corners = mesh.local().vertices / 2;
            if corners > self.segments_left as usize {
                return fail("limit", GEOMETRY_LIMIT);
            }
            self.segments_left -= corners as u32;
            mesh
        };
        self.check_mesh_labels(&mesh)?;
        mesh.set_height(height)?;
        let last_id = members[expected - 1].id.clone();
        self.replace_definition(members, mesh)?;
        Ok(Outcome::Edited {
            count: expected,
            first_id: owner,
            last_id,
        })
    }

    pub(super) fn edit_embedded_family(
        &mut self,
        target: Target,
        count: usize,
        expected: MeshHandle,
        edit: TopologyEdit,
    ) -> Result<Outcome> {
        self.reserve_edits(count)?;
        let family = self.host.family(&target, count)?;
        if expected.path != family.path {
            return fail("conflict", "Read the selected occurrence again.");
        }
        let mut mesh = family.mesh.clone();
        self.check_mesh_labels(&mesh)?;
        // An embedded occurrence may have no top-level prototype ID.
        // It still edits all members of the shared family.
        if (mesh.wire_roles().is_some() || mesh.is_explicit() && mesh.radial().is_some())
            && matches!(
                edit,
                TopologyEdit::CopyWithin { .. }
                    | TopologyEdit::RotateWithin { .. }
                    | TopologyEdit::PullFace { .. }
                    | TopologyEdit::EraseElements { .. }
            )
        {
            return fail("scope", "Select an independent group member.");
        }
        let vertices = mesh.local().vertices;
        if vertices > self.segments_left as usize {
            return fail("limit", GEOMETRY_LIMIT);
        }
        self.segments_left -= vertices as u32;
        let object = family.picked.clone();
        let (handle, change, topics) = super::super::topology::apply_for_placements(
            &mut mesh,
            (
                &self.host.context().namespace,
                &object,
                Some(family.path.clone()),
            ),
            None,
            Some(expected),
            edit,
            self.scale,
            (&mut self.topology_left, &mut self.attribute_bytes),
            None,
            family.has_owner_paint,
        )?;
        self.patch.attribute_topics.include(topics);
        self.replace_embedded_family(family, mesh)?;
        Ok(Outcome::TopologyChanged {
            object,
            handle,
            change: Box::new(change),
        })
    }

    fn replace_embedded_family(
        &mut self,
        family: super::super::document::Family,
        mesh: Mesh,
    ) -> Result<()> {
        let extent = mesh.extent();
        let vertices = mesh.local().vertices;
        for pose in family.poses {
            // Oblique placements require an additional per-vertex projection.
            if !pose.orientation.aligned() || pose.exact_origin.is_some() {
                self.topology_left = self
                    .topology_left
                    .checked_sub(vertices)
                    .ok_or_else(|| Failure::new("limit", GEOMETRY_LIMIT))?;
            }
            self.control.check()?;
            pose.placed(extent.clone())?;
        }
        for root in family.roots {
            let before = self.raw_object(&root)?;
            self.update(before.clone(), before, false);
        }
        self.patch
            .definitions
            .insert(family.link.key().to_owned(), mesh);
        self.patch.family = Some(Box::new(family.link));
        Ok(())
    }

    pub(in crate::model) fn paste_family(
        &mut self,
        rows: &[super::Creation],
        path: &[String],
        count: usize,
        deltas: &[[f64; 3]],
    ) -> Result<()> {
        use super::super::hierarchy;
        let (root, tail) = path.split_first().ok_or_else(hierarchy::missing)?;
        let target = if tail.is_empty() {
            Target::Id { id: root.clone() }
        } else {
            Target::Member {
                root_id: root.clone(),
                path: tail.to_vec(),
            }
        };
        if tail.is_empty() {
            let object = self.placement_source(target.clone())?;
            let owner = object
                .prototype_id
                .as_deref()
                .ok_or_else(hierarchy::missing)?;
            if !self.host.has_nested_instances(owner) {
                let members = self.writable_family(target, count)?;
                let node = self.host.scale_group(owner)?;
                if node.container.is_some() {
                    return Err(hierarchy::missing());
                }
                let mesh = node.mesh.as_ref().ok_or_else(hierarchy::missing)?.clone();
                let next = self.paste_parts(object, mesh, rows, deltas)?;
                return self.replace_definition(members, next);
            }
        }
        self.reserve_edits(count)?;
        let family = self.host.family(&target, count)?;
        if family.path != path {
            return Err(hierarchy::missing());
        }
        let next = self.paste_parts(family.picked.clone(), family.mesh.clone(), rows, deltas)?;
        self.replace_embedded_family(family, next)
    }

    fn paste_parts(
        &mut self,
        mut frame: Object,
        base: Mesh,
        rows: &[super::Creation],
        deltas: &[[f64; 3]],
    ) -> Result<Mesh> {
        use super::super::{geometry, hierarchy, topology};
        self.check_mesh_labels(&base)?;
        // The current instance's color must not be baked into all peers.
        frame.material = None;
        let mut parts = Vec::with_capacity(rows.len() * deltas.len());
        for &delta in deltas {
            for row in rows {
                self.control.check()?;
                let mut object = row.object.clone();
                let mesh = row.mesh.as_ref().ok_or_else(hierarchy::missing)?;
                if object.layer != frame.layer
                    || object.drawing_axes.is_some()
                    || object.scale_factors.is_some()
                    || mesh.has_rims()
                {
                    return fail("placement", "Use loose geometry on the component layer without custom axes or curve sources.");
                }
                self.writable_layer(object.layer.as_deref().unwrap_or(formo_api::DEFAULT_LAYER))?;
                self.charge_mesh_copy(mesh)?;
                let old = row.pose().origin;
                let point = geometry::translate(old, delta)?;
                let exact = std::array::from_fn(|i| old[i] + delta[i]);
                hierarchy::Pose {
                    origin: point,
                    exact_origin: Some(exact),
                    ..row.pose()
                }
                .placed(mesh.extent())?;
                // Project the requested world position into the component
                // before rounding. The transient placement is never stored.
                object.translation = Some(exact);
                parts.push((object, mesh.clone()));
            }
        }
        let library = self.host.textures().ok_or_else(hierarchy::missing)?;
        topology::join::component(
            &frame,
            Some(base),
            parts,
            library,
            &self.host.context().namespace,
            (&mut self.topology_left, &mut self.attribute_bytes),
            self.control,
        )
    }

    pub(super) fn edit_component_topology(
        &mut self,
        target: Target,
        scope: ComponentScope,
        expected: Option<MeshHandle>,
        edit: TopologyEdit,
    ) -> Result<Outcome> {
        if matches!(
            edit,
            TopologyEdit::CopyWithin { .. } | TopologyEdit::RotateWithin { .. }
        ) && !matches!(scope, ComponentScope::Definition { .. })
        {
            return fail("scope", "Confirm all occurrences of the shared definition.");
        }
        let original = Self::ensure_writable(self.component(target.clone())?)?;
        if original.child_count != 0 {
            return fail("placement", "Choose a leaf placement without children.");
        }
        let (members, object, detached) = match scope {
            ComponentScope::Instance => {
                self.reserve_edits(1)?;
                let object = self.detach(original.clone())?;
                (vec![object.clone()], object, Some(original))
            }
            ComponentScope::Definition { expected: count } => {
                let members = self.writable_family(target, count)?;
                (members, original, None)
            }
        };
        let owner = &members[0].id;
        let source = self.patch.forks.sources.get(owner).unwrap_or(owner);
        // A fresh placement can still reference an existing document mesh.
        // Only definitions built entirely in this recipe can omit the guard.
        if expected.is_none() && self.creation(source).is_none() {
            return fail(
                "conflict",
                "Pass the observed handle for an existing definition.",
            );
        }
        let staged = self
            .patch
            .definitions
            .get(owner)
            .or_else(|| self.staged_mesh(source));
        let mut mesh = if self.creation(source).is_some() {
            staged
                .cloned()
                .ok_or_else(|| Failure::new("document", "Missing component source."))?
        } else {
            // Even an earlier height edit cannot bypass the source's metadata,
            // anchor and sharing checks.
            self.host
                .editable_mesh(source, Some(scope), staged, &edit)?
                .ok_or_else(|| {
                    Failure::new(
                        "protected_mesh",
                        "Select a component without unsupported data or anchors.",
                    )
                })?
        };
        self.check_mesh_labels(&mesh)?;
        if staged.is_none() {
            let n = mesh.local().vertices;
            if n > self.segments_left as usize {
                return fail("limit", GEOMETRY_LIMIT);
            }
            self.segments_left -= n as u32;
        }
        let (handle, change, topics) = super::super::topology::apply_for_placements(
            &mut mesh,
            (&self.host.context().namespace, &object, None),
            detached.as_ref(),
            expected,
            edit,
            self.scale,
            (&mut self.topology_left, &mut self.attribute_bytes),
            None,
            members.iter().any(|m| m.material.is_some()),
        )?;
        self.patch.attribute_topics.include(topics);
        self.replace_definition(members, mesh)?;
        Ok(Outcome::TopologyChanged {
            object,
            handle,
            change: Box::new(change),
        })
    }

    pub(super) fn replace_definition(&mut self, members: Vec<Object>, mesh: Mesh) -> Result<()> {
        let owner = members[0].id.clone();
        let local = mesh.extent();
        for (i, item) in members.into_iter().enumerate() {
            self.control.check()?;
            let position = item.translation.ok_or_else(|| {
                Failure::new("placement", "The component needs a supported placement.")
            })?;
            placed(local.clone(), position, (&item).into()).map_err(|mut error| {
                error.item = Some(i);
                error
            })?;
            // All placements receive the same replacement, including peers
            // with unchanged names, materials and matrices. List every affected ID.
            if self.creation(&item.id).is_none() {
                self.update(item.clone(), item, false);
            }
        }
        self.analysis.invalidate(&owner);
        self.patch.definitions.insert(owner, mesh);
        Ok(())
    }
}
