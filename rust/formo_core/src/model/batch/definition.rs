// SPDX-License-Identifier: GPL-3.0-or-later
//! Resize a shared prism once, after resolving and checking the entire family.
//! The map is keyed by the current owner. A later split keeps that version.
use super::super::geometry::placed;
use super::{fail, Batch, Failure, Host, ObjectFilter, Outcome, Result, Target, GEOMETRY_LIMIT};
use formo_api::EditTargets;

impl<H: Host> Batch<'_, H> {
    pub(super) fn set_component_height(
        &mut self,
        target: Target,
        expected: usize,
        height: f64,
    ) -> Result<Outcome> {
        if expected == 0 || expected > self.edit_budget {
            return fail("limit", "Edit 1 to 8192 placements per recipe.");
        }
        self.edit_budget -= expected;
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
        mesh.set_height(height)?;
        let local = mesh.local();
        let last_id = members[expected - 1].id.clone();
        for (i, item) in members.into_iter().enumerate() {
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
        self.patch.definitions.insert(owner.clone(), mesh);
        Ok(Outcome::Edited {
            count: expected,
            first_id: owner,
            last_id,
        })
    }
}
