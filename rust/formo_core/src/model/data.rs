// SPDX-License-Identifier: GPL-3.0-or-later
//! Named public records in the document's existing plugin_data object.
//! Do not expose arbitrary legacy fields or use untrusted file paths as keys.
use super::{fail, Host, Result};
use formo_api::{
    valid_plugin_name, Failure, Outcome, MAX_DOCUMENT_DATA_BYTES, MAX_DOCUMENT_DATA_PLUGINS,
    MAX_REQUEST_BYTES,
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

pub(super) fn supported(records: &Records) -> bool {
    records.len() <= MAX_DOCUMENT_DATA_PLUGINS
        && records.iter().all(|(key, value)| {
            size(value).is_ok()
                && key.strip_prefix(PREFIX).is_some_and(|name| {
                    match name.strip_suffix(super::resources::SUFFIX) {
                        Some(owner) => super::resources::supported(owner, value),
                        None => valid_plugin_name(name),
                    }
                })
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

    pub fn get(&mut self, host: &impl Host, patch: &Pending, plugin: String) -> Result<Outcome> {
        let key = key(&plugin)?;
        let value = self.read(host, patch, &key)?;
        Ok(Outcome::DocumentData { plugin, value })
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
        let bytes = self.stage(host, patch, key, present, value)?;
        Ok(Outcome::DataStored { plugin, bytes })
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
