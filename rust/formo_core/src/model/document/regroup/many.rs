// SPDX-License-Identifier: GPL-3.0-or-later
//! Several root wrappers share one contact pass and one history entry.
use super::{data, fail, families, Creation, Document, Mesh, Regroup, Result};
use crate::model::{Edit, Patch};
use formo_api::Outcome;
use std::collections::{HashMap, HashSet};

impl Regroup {
    pub(super) fn protected(mesh: &Mesh) -> bool {
        mesh.has_hidden_elements()
            || mesh.attributes().is_some_and(|a| {
                a.edges.iter().any(|e| e.protected) || a.faces.iter().any(|f| f.protected)
            })
    }

    pub(super) fn check_plain_group(doc: &Document, group: &Creation) -> Result<()> {
        if group
            .container
            .as_ref()
            .is_none_or(|c| c.source.is_some() || c.text.is_some() || c.terrain.is_some())
            || doc.shared.contains_key(&group.object.id)
        {
            return fail("placement", "Select independent ordinary groups.");
        }
        for row in group.children() {
            // Regroup::plan checks every descendant in its composed pose
            // and resolves component meshes from the original definition.
            if row.container.is_some() || row.source_id().is_some() {
                continue;
            }
            let Some(mesh) = row.mesh.as_ref() else {
                return fail("placement", "Select independent ordinary groups.");
            };
            if !doc.loose(&row.object, mesh) || Self::protected(mesh) {
                return fail(
                    "locked",
                    "Keep hidden, locked or protected members in place.",
                );
            }
        }
        Ok(())
    }

    pub(in crate::model::document) fn can_weld(mesh: &Mesh) -> bool {
        !mesh.has_rims() && !Self::protected(mesh)
    }

    /// Slots refer to the original root list. Expanding later wrappers first
    /// keeps the earlier indices valid. Undo collapses them in reverse order.
    pub(in crate::model::document) fn apply_all(
        doc: &mut Document,
        patch: &mut Patch,
        forward: bool,
    ) {
        let Some(first) = patch.regroup.as_deref_mut() else {
            return;
        };
        if patch.additional_regroups.is_empty() {
            first.apply(doc, forward);
            return;
        }
        let mut plans: Vec<_> = std::iter::once(&mut *first)
            .chain(&mut patch.additional_regroups)
            .collect();
        plans.sort_unstable_by_key(|g| g.slots.0[0]);
        if forward {
            plans.reverse();
        }
        for plan in plans {
            plan.apply_placements(doc, forward);
        }
        // Intermediate layouts can have no valid definition owner. Publish
        // the new handles only once, after every placement is in its slot.
        families::apply(doc, &first.transfers, forward);
    }

    pub(in crate::model::document) fn join_many(
        doc: &mut Document,
        patch: &mut Patch,
        results: &mut Vec<Outcome>,
    ) -> Result<bool> {
        let mut indices: Vec<_> = patch.regroups().map(|g| g.slots.0[0]).collect();
        indices.sort_unstable();
        let mut roots = patch.regroups().map(|g| g.root.id.as_str()).collect();
        let transfers = families::lift_many(doc, &indices, &mut roots)?;
        data::check_relocation(doc, &doc.plugin_data, &roots)?;
        // Keep the shared plan on the first request for journal, curve and
        // starter tracking. The choice of holder never chooses a mesh owner.
        patch.regroup.as_mut().expect("first group").transfers = transfers;
        let mut members = patch
            .regroups()
            .flat_map(|g| g.members.iter().cloned())
            .collect::<Vec<_>>();
        let mut seen = HashSet::new();
        if members
            .iter()
            .any(|id| doc.index.contains_key(id) || !seen.insert(id))
        {
            return fail("placement", "Resolve each released member unambiguously.");
        }
        Self::apply_all(doc, patch, true);
        // Process the earliest owner last so the request order never chooses
        // which original placement survives a contact between released panels.
        members.sort_unstable_by_key(|id| std::cmp::Reverse(doc.index[id]));
        for id in members {
            let member = &doc.objects[doc.index[&id]].object;
            // A lifted subgroup remains closed, even where a descendant
            // touches a newly released panel.
            if member.child_count != 0 || member.prototype_id.is_some() {
                continue;
            }
            patch.edited.push(Edit {
                before: member.clone(),
                after: member.clone(),
                repaint: false,
            });
        }
        let outcome = doc.join_loose(patch, results, None);
        patch
            .edited
            .retain(|e| patch.geometry.contains_key(&e.after.id));
        Self::apply_all(doc, patch, false);
        outcome
    }

    /// A survivor may itself be absorbed later. Resolve the final owner once
    /// before attributing a retired member to its original wrapper.
    pub(in crate::model::document) fn record_welds(
        patch: &mut Patch,
        results: &mut [Outcome],
        pairs: Vec<[String; 2]>,
    ) -> Result<()> {
        let Some(parts) = patch.regroup_parts.as_deref() else {
            return fail(
                "selection",
                "Cannot trace all lifted rows through the joins.",
            );
        };
        let mut owners = HashMap::<String, String>::new();
        for [from, to] in pairs.into_iter().rev() {
            let survivor = owners.get(&to).cloned().unwrap_or(to);
            if !parts.contains_key(&survivor) || owners.insert(from, survivor).is_some() {
                return fail("selection", "Cannot resolve the surviving geometry.");
            }
        }
        let plans = patch
            .regroup
            .iter_mut()
            .map(Box::as_mut)
            .chain(&mut patch.additional_regroups);
        for (group, result) in plans.zip(results) {
            let Outcome::Reparented { parent, .. } = result else {
                return fail("selection", "Cannot identify the original parent.");
            };
            for id in &group.members {
                if let Some(owner) = owners.get(id) {
                    group.weld.pairs.push([id.clone(), owner.clone()]);
                }
            }
            parent.joined.clone_from(&group.weld.pairs);
        }
        Ok(())
    }
}
