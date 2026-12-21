// SPDX-License-Identifier: GPL-3.0-or-later
//! Resolve aliases before persistence. Resource versions are checked after
//! the last step, so a migration may update both sides in either order.
use super::super::{data, resources};
use super::{Batch, Host, Result, Target};
use formo_api::{RecordSchema, RecordUpdate};

impl<H: Host> Batch<'_, H> {
    fn resolve_record_links(&mut self, schema: &mut RecordSchema) -> Result<()> {
        data::check_link_counts(schema)?;
        for (index, target) in schema.objects.iter_mut().enumerate() {
            let link = match target {
                Target::Member { root_id, path } => {
                    self.member(root_id.clone(), path, false).map(|_| ())
                }
                _ => self
                    .read(target.clone())
                    .map(|object| *target = Target::Id { id: object.id }),
            };
            link.map_err(|mut error| {
                error.item = Some(index);
                error
            })?;
        }
        Ok(())
    }

    pub(super) fn store_record(
        &mut self,
        plugin: String,
        value: serde_json::Value,
        mut schema: Option<RecordUpdate>,
    ) -> Result<formo_api::Outcome> {
        if let Some(update) = &mut schema {
            self.resolve_record_links(&mut update.to)?;
        }
        self.data.put(
            self.host,
            &mut self.patch.plugin_data,
            plugin,
            value,
            schema,
        )
    }

    pub(in crate::model) fn check_record(&mut self, plugin: &str, opening: bool) -> Result<()> {
        let key = data::key(plugin)?;
        if !opening
            && !self
                .patch
                .plugin_data
                .contains_key(&format!("{key}{}", data::SCHEMA_SUFFIX))
            && !self
                .patch
                .plugin_data
                .contains_key(&format!("{key}{}", resources::SUFFIX))
        {
            return Ok(());
        }
        let Some(mut schema) = self
            .data
            .metadata(self.host, &self.patch.plugin_data, &key)?
        else {
            return Ok(());
        };
        // Removal and regrouping run alone and check existing links independently.
        // All other steps preserve IDs. Recheck every saved link on open.
        if opening {
            self.resolve_record_links(&mut schema)?;
        }
        if !schema.resources.is_empty() {
            self.library(plugin.to_owned())?
                .verify_links(&schema.resources)?;
        }
        Ok(())
    }
}
