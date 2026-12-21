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

    fn writable_family(&mut self, target: Target, expected: usize) -> Result<Vec<Object>> {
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

    pub(super) fn edit_component_topology(
        &mut self,
        target: Target,
        scope: ComponentScope,
        expected: Option<MeshHandle>,
        edit: TopologyEdit,
    ) -> Result<Outcome> {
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
        let (handle, change, topics) = super::super::topology::apply(
            &mut mesh,
            (&self.host.context().namespace, &object, None),
            detached.as_ref(),
            expected,
            edit,
            self.scale,
            (&mut self.topology_left, &mut self.attribute_bytes),
        )?;
        self.patch.attribute_topics.include(topics);
        self.replace_definition(members, mesh)?;
        Ok(Outcome::TopologyChanged {
            object,
            handle,
            change: Box::new(change),
        })
    }

    fn replace_definition(&mut self, members: Vec<Object>, mesh: Mesh) -> Result<()> {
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
