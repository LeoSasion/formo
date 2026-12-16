// SPDX-License-Identifier: GPL-3.0-or-later
//! Compile a guest's contracts once at registration. No files, network or
//! ambient host registry. Only local definitions can travel with discovery.
use formo_api::Failure;
use formo_plugin_api::CommandSpec;
use jsonschema::{Draft, PatternOptions, Validator};
use serde_json::Value;

pub(super) struct Contract {
    pub input: Validator,
    pub output: Option<Validator>,
    pub options: Option<Validator>,
}

fn local_schema(value: &Value) -> bool {
    match value {
        Value::Object(obj) => obj.iter().all(|(name, item)| match name.as_str() {
            "$id" | "$dynamicRef" | "$recursiveRef" | "$anchor" | "$dynamicAnchor" => false,
            "$schema" => item == "https://json-schema.org/draft/2020-12/schema",
            "$ref" => item.as_str().is_some_and(|uri| uri.starts_with("#/$defs/")),
            // These are literal data, even when a property is named "$ref".
            "default" | "const" | "enum" | "examples" => true,
            "properties" | "patternProperties" | "dependentSchemas" | "$defs" => item
                .as_object()
                .is_some_and(|map| map.values().all(local_schema)),
            _ => local_schema(item),
        }),
        Value::Array(rows) => rows.iter().all(local_schema),
        _ => true,
    }
}

pub(super) fn compile(schema: &Value) -> Result<Validator, Failure> {
    let invalid = || {
        Failure::new(
            "plugin_schema",
            "Use a valid Draft 2020-12 object schema with local definitions.",
        )
    };
    if schema["type"] != "object" || !local_schema(schema) {
        return Err(invalid());
    }
    jsonschema::options()
        .with_draft(Draft::Draft202012)
        .with_pattern_options(
            PatternOptions::regex()
                .size_limit(65536)
                .dfa_size_limit(65536),
        )
        .build(schema)
        .map_err(|_| invalid())
}

impl Contract {
    pub fn compile(spec: &CommandSpec) -> Result<Self, Failure> {
        Ok(Self {
            input: compile(&spec.input_schema)?,
            output: spec.output_schema.as_ref().map(compile).transpose()?,
            options: spec
                .tool
                .as_ref()
                .map(|t| compile(&t.options))
                .transpose()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn checked_local_definitions_and_literal_payloads() {
        let schema = json!({
            "type":"object", "required":["width"],"additionalProperties":false,
            "properties":{"width":{"$ref":"#/$defs/Length"},"$ref":{"type":"string"}},
            "$defs":{"Length":{"type":"number","exclusiveMinimum":0}},
            "examples":[{"width":1,"$ref":"part"}]
        });
        let contract = compile(&schema).unwrap();
        assert!(contract.is_valid(&json!({"width":2.0,"$ref":"label"})));
        for invalid in [
            json!({}),
            json!({"width":"x"}),
            json!({"width":2, "z":1}),
            json!({"width":-1}),
        ] {
            assert!(!contract.is_valid(&invalid));
        }
    }

    #[test]
    fn reject_dangling_external_and_unknown_draft_requirements() {
        for bad in [
            json!({"type":"object","$ref":"#/$defs/absent"}),
            json!({"type":"object","$ref":"file:///never"}),
            json!({"type":"object","properties":{"data":{"$ref":"https://example.invalid/schema"}}}),
            json!({"type":"object","$schema":"https://example.invalid/version"}),
            json!({"type":"object","required":true}),
            json!({"type":"object","$id":"other"}),
        ] {
            assert_eq!(compile(&bad).unwrap_err().code, "plugin_schema");
        }
    }
}
