// SPDX-License-Identifier: GPL-3.0-or-later
//! Explicit top-level removal, independent of viewport selection and undo of creation.
use super::super::{attributes::Topics, data, Mesh};
use super::{fail, slots::Slots, Creation, Document, Result};
use std::collections::HashSet;

#[derive(Clone, Debug, Default)]
pub(in crate::model) struct Removal {
    pub ids: Vec<String>,
    pub definitions: Vec<(String, bool)>,
    pub geometry: bool,
    pub topics: Topics,
    // Runs follow document order. The receipt instead preserves request order.
    slots: Slots,
    rows: Vec<Creation>,
}

impl Removal {
    pub(super) fn plan(
        doc: &Document,
        ids: Vec<String>,
        mut check: impl FnMut(&Mesh) -> Result<()>,
    ) -> Result<Self> {
        let selected: HashSet<_> = ids.iter().map(String::as_str).collect();
        let mut distinct = HashSet::new();
        let mut plan = Self::default();
        for (i, id) in ids.iter().enumerate() {
            // Batch has already resolved the complete selection against this
            // document, without allowing container paths or aliases.
            let index = doc.index[id];
            let c = &doc.objects[index];
            let mut validate = || -> Result<()> {
                if c.container.is_some() {
                    return fail("placement", "Select leaf objects without children.");
                }
                if doc.shared.contains_key(id) {
                    return fail(
                        "definition_conflict",
                        "The selected definition has nested uses.",
                    );
                }
                if let Some(owner) = c.object.prototype_id.as_ref() {
                    plan.definitions.push((owner.clone(), c.mesh.is_some()));
                }
                let owner = c.object.prototype_id.as_ref().unwrap_or(id);
                if distinct.insert(owner.as_str()) {
                    let mesh = doc.local_mesh(owner)?;
                    check(mesh)?;
                    if let Some(table) = mesh.attributes() {
                        plan.topics.include(Topics::between(None, table));
                    }
                }
                Ok(())
            };
            validate().map_err(|mut error| {
                error.item = Some(i);
                error
            })?;
            plan.topics.layers |= c.object.layer.is_some();
            plan.topics.materials |= c.object.material.is_some();
            plan.geometry |= c.mesh.is_some();
            plan.slots.0.push(index);
        }
        if doc.objects.iter().any(|c| {
            c.object.prototype_id.as_deref().is_some_and(|owner| {
                selected.contains(owner) && !selected.contains(c.object.id.as_str())
            })
        }) {
            return fail(
                "definition_conflict",
                "Keep the owner of a shared definition.",
            );
        }
        if doc
            .dimensions
            .iter()
            .flat_map(|d| d.path_ids())
            .any(|id| selected.contains(id.as_str()))
        {
            return fail(
                "object_in_use",
                "A dimension is attached to the selected object.",
            );
        }
        data::check_relocation(doc, &doc.plugin_data, &selected)?;
        plan.slots.0.sort_unstable();
        if plan.geometry {
            plan.slots.check_rims(doc, &selected, false)?;
        }

        plan.ids = ids;
        Ok(plan)
    }
}

impl Removal {
    pub(super) fn take(&mut self, doc: &mut Document) {
        self.rows = self.slots.take(doc);
        self.slots.reindex(doc);
    }

    pub(super) fn restore(&mut self, doc: &mut Document) {
        self.slots.restore(doc, std::mem::take(&mut self.rows));
        self.slots.reindex(doc);
    }
}
