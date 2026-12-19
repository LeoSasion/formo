// SPDX-License-Identifier: GPL-3.0-or-later
//! Narrow the generated request schema for clients that discover one step
//! at a time. The full request and its validator remain authoritative.
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::OnceLock;

// Only static versioned types are shared. Commands, permissions and model
// contents belong to the active session and never enter this cache.
fn request() -> &'static Value {
    static FULL: OnceLock<Value> = OnceLock::new();
    FULL.get_or_init(super::request_schema)
}

fn step_name(step: &Value) -> Option<&str> {
    step["properties"]["op"]["const"].as_str()
}

fn collect_refs(value: &Value, names: &mut BTreeSet<String>) {
    match value {
        Value::Array(children) => {
            for child in children {
                collect_refs(child, names);
            }
        }
        Value::Object(row) => {
            if let Some(name) = row
                .get("$ref")
                .and_then(Value::as_str)
                .and_then(|r| r.strip_prefix("#/$defs/"))
            {
                names.insert(name.to_owned());
            }
            for part in row.values() {
                collect_refs(part, names);
            }
        }
        _ => {}
    }
}

/// Include transitive dependencies once. Recursive definitions, including
/// AssemblyPart, can refer back to an already discovered schema.
fn self_contained(mut root: Value, defs: &Value) -> Option<Value> {
    let mut names = BTreeSet::new();
    let mut needed = serde_json::Map::new();
    collect_refs(&root, &mut names);
    while let Some(name) = names.pop_first() {
        if needed.contains_key(&name) {
            continue;
        }
        let target = defs.get(&name)?;
        collect_refs(target, &mut names);
        needed.insert(name, target.clone());
    }
    if !needed.is_empty() {
        root["$defs"] = Value::Object(needed);
    }
    Some(root)
}

pub fn operation_schema(op: &str) -> Option<Value> {
    let schema = request();
    let defs = &schema["$defs"];
    let mut step = defs["Step"]["oneOf"]
        .as_array()?
        .iter()
        .find(|step| step_name(step) == Some(op))?
        .clone();
    step["$schema"] = schema["$schema"].clone();
    self_contained(step, defs)
}

/// Name all available operations without sending their arguments and
/// result shapes in the initial tool advertisement.
pub fn compact_request_schema() -> Value {
    static COMPACT: OnceLock<Value> = OnceLock::new();
    COMPACT.get_or_init(compact).clone()
}

fn compact() -> Value {
    let mut schema = request().clone();
    let mut defs = schema
        .as_object_mut()
        .expect("request object")
        .remove("$defs")
        .expect("request definitions");
    let codes = defs["Step"]["oneOf"]
        .as_array()
        .expect("step schemas")
        .iter()
        .map(|step| step_name(step).expect("tagged operation"))
        .collect::<Vec<_>>();
    defs["Step"] = json!({
        "type":"object", "required":["op"], "properties":{"op":{"type":"string","enum":codes}},
        "description":"Call formo_describe with op to get the full schema for this step."
    });
    self_contained(schema, &defs).expect("complete request references")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_operation_is_exact_with_a_closed_reference_set() {
        let original = crate::request_schema();
        let defs = &original["$defs"];
        let steps = defs["Step"]["oneOf"].as_array().unwrap();
        let compact = compact_request_schema();
        let codes = compact["$defs"]["Step"]["properties"]["op"]["enum"]
            .as_array()
            .unwrap();
        assert_eq!(steps.len(), codes.len());
        assert_eq!(compact["properties"], original["properties"]);
        assert_eq!(compact["required"], original["required"]);
        for (code, step) in codes.iter().zip(steps) {
            let name = code.as_str().unwrap();
            assert_eq!(step_name(step), Some(name));
            let mut reduced = operation_schema(name).unwrap();
            let fields = reduced.as_object_mut().unwrap();
            assert_eq!(fields.remove("$schema").unwrap(), original["$schema"]);
            let local = fields.remove("$defs").unwrap_or_else(|| json!({}));
            let mut check = BTreeSet::new();
            collect_refs(&reduced, &mut check);
            collect_refs(&local, &mut check);
            assert_eq!(check.len(), local.as_object().unwrap().len());
            for key in check {
                assert_eq!(local[&key], defs[&key]);
            }
            assert_eq!(reduced, *step);
        }
        assert!(operation_schema("unknown").is_none());
        assert!(operation_schema(" ").is_none());
    }
}
