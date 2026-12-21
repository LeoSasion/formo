// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only discovery for thin clients. Name resolution and grants come
//! from the same session that handles execution.
use super::{workbench, Save, Session};
use formo_api::{discovery, Failure};
use serde_json::{json, Value};

pub const DESCRIBE: &str = "formo_describe";

fn describe_tool() -> Value {
    json!({
        "name":DESCRIBE,
        "description":"Get the exact JSON Schema of one formo_model step (op) or the complete definition of an advertised tool (command). Reads no model data.",
        "inputSchema":{
            "type":"object","additionalProperties":false,
            "properties":{"op":{"type":"string","minLength":1},"command":{"type":"string","minLength":1}},
            "oneOf":[{"required":["op"]},{"required":["command"]}]
        }
    })
}

impl Session {
    pub fn describe(&self, params: &Value) -> Result<Value, Failure> {
        let invalid = || {
            Failure::new(
                "invalid_request",
                "Specify exactly one operation or command.",
            )
        };
        let fields = params
            .as_object()
            .filter(|o| o.len() == 1)
            .ok_or_else(invalid)?;
        let (key, value) = fields.iter().next().ok_or_else(invalid)?;
        let name = value
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(invalid)?;
        match key.as_str() {
            "op" => discovery::operation_schema(name)
                .map(|schema| {
                    let mut result = json!({"op":name,"version":formo_api::VERSION});
                    result["inputSchema"] = schema;
                    result
                })
                .ok_or_else(|| Failure::new("operation", "No such modeling operation.")),
            "command" => match name {
                "formo_model" => Ok(self.model_tool(false)),
                DESCRIBE if self.compact => Ok(describe_tool()),
                _ => self
                    .services()
                    .into_iter()
                    .find(|tool| tool["name"] == name)
                    .or_else(|| self.plugins.tool(self.entry, self.access.write, name))
                    .ok_or_else(|| {
                        Failure::new(
                            "plugin_command",
                            "This command was not registered for this entry.",
                        )
                    }),
            },
            _ => Err(invalid()),
        }
    }

    fn model_tool(&self, compact: bool) -> Value {
        let mut model = json!({
            "name":"formo_model",
            "description":"Query with version 1 and action query to obtain revision. Validate or preview ordered steps, apply with base set to revision, undo or redo one batch. Lengths in replies are metres. remove_objects requires a separate, one-use host grant for the exact set."
        });
        if compact {
            model["inputSchema"] = discovery::compact_request_schema();
            model["_meta"] =
                json!({"formo/modelWrite":self.access.write, "formo/bound":self.local.is_none()});
        } else {
            model["inputSchema"] = formo_api::request_schema();
            model["outputSchema"] = formo_api::reply_schema();
        }
        if let Some(ids) = self.removal.pending(self.local.as_ref()) {
            model["_meta"]["formo/confirmedRemovalCount"] = json!(ids.len());
        }
        model
    }

    fn services(&self) -> Vec<Value> {
        let mut tools = Vec::new();
        if self.local.is_none() {
            tools.extend(workbench::tools());
        } else if matches!(self.save, Save::New(_) | Save::Published) {
            tools.push(json!({
                "name":"save_document",
                "description":"Save the current revision once to the new .fm file configured by the host. Get base from formo_model first. No path argument.",
                "inputSchema":{"type":"object","properties":{"base":{"type":"string","minLength":1}},
                    "required":["base"],"additionalProperties":false}
            }));
        }
        tools
    }

    pub fn directory(&self) -> Value {
        let mut tools = vec![self.model_tool(self.compact)];
        if self.compact {
            tools.push(describe_tool());
        }
        tools.extend(self.services());
        tools.extend(
            self.plugins
                .tool_schemas(self.entry, self.access.write, self.compact),
        );
        // Move the schemas into their envelope instead of serializing each
        // already-owned JSON tree through the generic serializer again.
        let mut response = json!({});
        response["tools"] = Value::Array(tools);
        response
    }
}
