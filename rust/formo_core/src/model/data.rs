// SPDX-License-Identifier: GPL-3.0-or-later
//! Named public records in the document's existing plugin_data object.
//! Do not expose arbitrary legacy fields or use untrusted file paths as keys.
use super::{fail, Host, Result};
use formo_api::{
    valid_plugin_name, Failure, Outcome, RecordSchema, RecordUpdate, MAX_DOCUMENT_DATA_BYTES,
    MAX_DOCUMENT_DATA_PLUGINS, MAX_REQUEST_BYTES,
};
use serde_json::Value;
use std::collections::BTreeMap;

pub(super) const PREFIX: &str = "formo.plugin.v1/";
pub(super) type Records = BTreeMap<String, Value>;
/// Before commit this holds the outgoing values. After commit each slot
/// holds only its predecessor, with None for a new key. Redo swaps it back.
pub(super) type Pending = BTreeMap<String, Option<Value>>;

pub(super) fn swap(records: &mut Records, patch: &mut Pending) {
    for (key, pending) in patch {
        *pending = match pending.take() {
            Some(value) => records.insert(key.clone(), value),
            None => records.remove(key),
        };
    }
}

pub(super) fn key(plugin: &str) -> Result<String> {
    if !valid_plugin_name(plugin) {
        return fail(
            "plugin_id",
            "Use a registered-style plugin identifier of up to 48 ASCII bytes.",
        );
    }
    Ok(format!("{PREFIX}{plugin}"))
}

fn portable(value: &Value, depth: usize) -> bool {
    if depth > 16 {
        return false;
    }
    match value {
        Value::Number(n) => n
            .as_f64()
            .is_some_and(|v| v.abs() <= 9_007_199_254_740_991.0),
        Value::Array(items) => items.iter().all(|v| portable(v, depth + 1)),
        Value::Object(items) => items.values().all(|v| portable(v, depth + 1)),
        _ => true,
    }
}

fn size(value: &Value) -> Result<usize> {
    if value.is_null() || !portable(value, 0) {
        return fail(
            "document_data",
            "Use a non-null JSON value, depth at most 16, with numbers in the safe integer range.",
        );
    }
    let size = serde_json::to_vec(value)
        .map_err(|_| Failure::new("document_data", "Invalid JSON document record."))?
        .len();
    if size > MAX_DOCUMENT_DATA_BYTES {
        return fail("limit", "A document record is limited to 64 KiB.");
    }
    Ok(size)
}

// Stored next to a payload in a reserved key that a plugin ID cannot
// contain. No object inside the user's arbitrary JSON has special meaning.
pub(super) const SCHEMA_SUFFIX: &str = ":schema";

pub(super) fn count(records: &Records) -> usize {
    records
        .keys()
        .filter(|key| key.starts_with(PREFIX) && !key.ends_with(SCHEMA_SUFFIX))
        .count()
}

fn invalid_schema() -> Failure {
    Failure::new(
        "schema_invalid",
        "Malformed or orphaned plugin record metadata.",
    )
}

fn check_schema(schema: &RecordSchema) -> Result<()> {
    if schema.version == 0
        || schema
            .objects
            .iter()
            .any(|target| matches!(target, formo_api::Target::Ref { .. }))
    {
        return Err(invalid_schema());
    }
    check_link_counts(schema)
}

pub(super) fn check_link_counts(schema: &RecordSchema) -> Result<()> {
    if schema.objects.len() > 128 || schema.resources.len() > 128 {
        return fail(
            "limit",
            "Use up to 128 object links and 128 resource links per record.",
        );
    }
    Ok(())
}

pub(super) fn supported(records: &Records, workbench: bool) -> bool {
    count(records) <= MAX_DOCUMENT_DATA_PLUGINS
        && records.iter().all(|(key, value)| {
            let Some(name) = key.strip_prefix(PREFIX) else {
                // A pre-SDK workbench may have its own private fields. Only
                // retain inert portable JSON, under the whole document limit.
                // Its bytes never enter the public lookup or write namespace.
                return workbench && portable(value, 0);
            };
            size(value).is_ok()
                && if let Some(owner) = name.strip_suffix(super::resources::SUFFIX) {
                    super::resources::supported(owner, value)
                } else if let Some(owner) = name.strip_suffix(SCHEMA_SUFFIX) {
                    valid_plugin_name(owner) && records.contains_key(&format!("{PREFIX}{owner}"))
                } else {
                    valid_plugin_name(name)
                }
        })
}

/// Charge the same logical bytes for each read, including repeats and
/// reads of writes staged earlier in the recipe.
#[derive(Default)]
pub(super) struct Budget {
    bytes: usize,
    slots: Option<usize>,
    archive_bytes: usize,
}

impl Budget {
    pub(super) fn archive(&mut self, bytes: usize) -> Result<()> {
        self.archive_bytes += bytes;
        if self.archive_bytes > MAX_REQUEST_BYTES {
            return fail("limit", "Limit expanded bundles to 1 MiB per recipe.");
        }
        Ok(())
    }

    fn charge(&mut self, value: &Value) -> Result<usize> {
        let bytes = size(value)?;
        self.bytes += bytes;
        if self.bytes > MAX_REQUEST_BYTES {
            return fail(
                "limit",
                "Read or write at most 1 MiB of document data per recipe.",
            );
        }
        Ok(bytes)
    }

    pub(super) fn metadata(
        &mut self,
        host: &impl Host,
        patch: &Pending,
        key: &str,
    ) -> Result<Option<RecordSchema>> {
        let Some(value) = self.read(host, patch, &format!("{key}{SCHEMA_SUFFIX}"))? else {
            return Ok(None);
        };
        let schema = serde_json::from_value(value).map_err(|_| invalid_schema())?;
        check_schema(&schema)?;
        Ok(Some(schema))
    }

    pub fn get(&mut self, host: &impl Host, patch: &Pending, plugin: String) -> Result<Outcome> {
        let key = key(&plugin)?;
        let value = self.read(host, patch, &key)?;
        let schema = self.metadata(host, patch, &key)?;
        if schema.is_some() && value.is_none() {
            return Err(invalid_schema());
        }
        Ok(Outcome::DocumentData {
            plugin,
            value,
            schema,
        })
    }

    pub(super) fn read(
        &mut self,
        host: &impl Host,
        patch: &Pending,
        key: &str,
    ) -> Result<Option<Value>> {
        let value = match patch.get(key) {
            Some(staged) => staged.clone(),
            None => host.document_data(key)?,
        };
        if let Some(v) = &value {
            self.charge(v)?;
        }
        Ok(value)
    }

    pub fn put(
        &mut self,
        host: &impl Host,
        patch: &mut Pending,
        plugin: String,
        value: Value,
        update: Option<RecordUpdate>,
    ) -> Result<Outcome> {
        let key = key(&plugin)?;
        let present = if patch.contains_key(&key) {
            true
        } else if let Some(previous) = host.document_data(&key)? {
            // Never silently replace a corrupt or unsupported record.
            size(&previous)?;
            true
        } else {
            false
        };
        let prior = self.metadata(host, patch, &key)?;
        if prior.is_some() && !present {
            return Err(invalid_schema());
        }
        let schema_version = if let Some(RecordUpdate { from, to }) = update {
            let current = present.then(|| prior.map_or(0, |s| s.version));
            if from != current {
                return fail(
                    "schema_conflict",
                    "The plugin data version changed. Read the record again.",
                );
            }
            let version = to.version;
            if version == 0
                || current.is_some_and(|v| version != v && Some(version) != v.checked_add(1))
            {
                return fail(
                    "schema_step",
                    "Advance one data version per step or edit the current version.",
                );
            }
            check_schema(&to)?;
            let metadata = serde_json::to_value(to).map_err(|_| invalid_schema())?;
            self.charge(&metadata)?;
            patch.insert(format!("{key}{SCHEMA_SUFFIX}"), Some(metadata));
            Some(version)
        } else {
            if prior.is_some() {
                return fail(
                    "schema_required",
                    "Specify the observed plugin record version before replacing it.",
                );
            }
            None
        };
        let bytes = self.stage(host, patch, key, present, value)?;
        Ok(Outcome::DataStored {
            plugin,
            bytes,
            schema_version,
        })
    }

    pub(super) fn stage(
        &mut self,
        host: &impl Host,
        patch: &mut Pending,
        key: String,
        present: bool,
        value: Value,
    ) -> Result<usize> {
        let bytes = self.charge(&value)?;
        if !present {
            let count = match self.slots {
                Some(n) => n,
                None => host.document_data_count()?,
            };
            if count >= MAX_DOCUMENT_DATA_PLUGINS {
                return fail(
                    "limit",
                    "A document can store at most 32 public plugin records.",
                );
            }
            self.slots = Some(count + 1);
        }
        patch.insert(key, Some(value));
        Ok(bytes)
    }
}

/// Only the schema's declared links identify model objects. Never
/// guess by matching strings inside an unknown payload.
pub(super) fn check_relocation(
    host: &impl Host,
    records: &Records,
    selected: &std::collections::HashSet<&str>,
) -> Result<()> {
    visit_relocation_roots(host, records, |id| {
        if selected.contains(id.as_str()) {
            return fail(
                "object_in_use",
                "A document record references a selected object.",
            );
        }
        Ok(())
    })
}

pub(super) fn visit_relocation_roots(
    host: &impl Host,
    records: &Records,
    mut visit: impl FnMut(String) -> Result<()>,
) -> Result<()> {
    let mut budget = Budget::default();
    let pending = Pending::new();
    let unknown = || {
        Failure::new(
            "protected_record",
            "A document record has no declared object dependencies. Keep all placements.",
        )
    };
    for key in records.keys() {
        let name = key.strip_prefix(PREFIX).ok_or_else(unknown)?;
        if name.ends_with(SCHEMA_SUFFIX) || name.ends_with(super::resources::SUFFIX) {
            continue;
        }
        let schema = budget.metadata(host, &pending, key)?.ok_or_else(unknown)?;
        for target in schema.objects {
            let id = match target {
                formo_api::Target::Id { id } => id,
                formo_api::Target::Member { root_id, .. } => root_id,
                formo_api::Target::Ref { .. } => return Err(invalid_schema()),
            };
            visit(id)?;
        }
    }
    Ok(())
}
