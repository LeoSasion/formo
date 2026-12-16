// SPDX-License-Identifier: GPL-3.0-or-later
use crate::guest::Guest;
use crate::workbench;
use formo_api::{Action, Failure, Reply, Request, MAX_REQUEST_BYTES};
use formo_core::model::{self, Access, Document};
use formo_plugin_api::Entry;
use serde_json::{json, Value};

pub struct Session {
    pub local: Option<Document>,
    pub access: Access,
    pub guest: Option<Guest>,
    pub entry: Entry,
    pub fresh_run: bool,
    pub allow_save: bool,
}

impl Session {
    pub fn failure(&self, error: Failure) -> Reply {
        self.local
            .as_ref()
            .map(Document::status)
            .unwrap_or_else(|| Reply::empty("", ""))
            .failed(error)
    }

    fn plan(&self, name: &str, input: &[u8]) -> Result<Request, Failure> {
        if name == "formo_model" {
            model::decode(input)
        } else if let Some(guest) = &self.guest {
            serde_json::from_slice(input)
                .map_err(|_| Failure::new("invalid_request", "Expected a plugin invocation."))
                .and_then(|args| guest.plan(self.entry, name, args))
        } else {
            Err(Failure::new(
                "plugin_command",
                "No plugin registered this command.",
            ))
        }
    }

    pub fn call(&mut self, name: &str, input: &[u8]) -> Reply {
        self.invoke(name, input).1
    }

    pub fn invoke(&mut self, name: &str, input: &[u8]) -> (Option<Action>, Reply) {
        match self.plan(name, input) {
            Ok(request) => (Some(request.action), self.execute(request)),
            Err(error) => (None, self.failure(error)),
        }
    }

    fn execute(&mut self, mut request: Request) -> Reply {
        // One-shot local runs read a private snapshot and never overwrite
        // the input. Stateful and live writers always need an explicit base.
        if let Some(doc) = &mut self.local {
            if self.fresh_run && request.action == Action::Apply && request.base.is_none() {
                request.base = Some(doc.status().revision);
            }
            return doc.execute(self.access, request);
        }
        if !self.access.write
            && matches!(request.action, Action::Apply | Action::Undo | Action::Redo)
        {
            return self.failure(Failure::new(
                "permission",
                "The local MCP host is read-only.",
            ));
        }
        workbench::model(&request).unwrap_or_else(|error| self.failure(error))
    }

    pub fn tools(&self) -> Vec<Value> {
        let mut tools = vec![json!({
            "name":"formo_model",
            "description":"Query with version 1 and action query to obtain revision. Validate or preview ordered steps, apply with base set to revision, undo or redo one batch. Lengths in replies are metres.",
            "inputSchema":formo_api::request_schema(),
            "outputSchema":formo_api::reply_schema()
        })];
        if self.local.is_none() {
            tools.extend(workbench::tools());
        }
        if let Some(guest) = &self.guest {
            tools.extend(guest.tools(self.entry, self.access.write));
        }
        tools
    }

    /// Stdio JSON-RPC. Notifications never execute tools or emit a reply.
    pub fn rpc(&mut self, bytes: &[u8]) -> Option<Value> {
        let message: Value = match serde_json::from_slice(bytes) {
            Ok(v) if bytes.len() <= MAX_REQUEST_BYTES => v,
            _ => return Some(rpc_error(Value::Null, -32700, "Invalid or oversized JSON.")),
        };
        if message["jsonrpc"] != "2.0" || !message["method"].is_string() {
            return Some(rpc_error(Value::Null, -32600, "Invalid JSON-RPC request."));
        }
        let id = message.get("id")?.clone();
        let params = &message["params"];
        let result = match message["method"].as_str()? {
            "initialize" => {
                let protocol = params["protocolVersion"]
                    .as_str()
                    .filter(|v| matches!(*v, "2024-11-05" | "2025-03-26" | "2025-06-18"))
                    .unwrap_or("2025-06-18");
                json!({"protocolVersion":protocol, "capabilities":{"tools":{}},
                    "serverInfo":{"name":"formo","version":env!("CARGO_PKG_VERSION")}})
            }
            "ping" => json!({}),
            "tools/list" => json!({"tools":self.tools()}),
            "tools/call" => {
                let Some(name) = params["name"].as_str() else {
                    return Some(rpc_error(id, -32602, "Expected tool name."));
                };
                if self.local.is_none() {
                    if let Some(result) = workbench::call(
                        name,
                        params.get("arguments"),
                        self.access.write,
                        self.allow_save,
                    ) {
                        return Some(rpc_response(id, result));
                    }
                }
                let mut result = self.call(name, params["arguments"].to_string().as_bytes());
                let mut content = vec![Value::Null];
                for item in &mut result.results {
                    if let formo_api::Outcome::Render { png_base64, .. } = item {
                        // Keep image bytes in the image block only. Structured
                        // results still link it to the requested object and size.
                        content.push(json!({"type":"image","mimeType":"image/png",
                            "data": std::mem::take(png_base64)}));
                    }
                }
                // MCP needs both text and the typed result. Materialize the
                // object once, then move it and the image blocks into the reply.
                let mut answer = json!({"isError":!result.ok});
                let data = json!(result);
                content[0] = json!({"type":"text", "text": data.to_string()});
                answer["structuredContent"] = data;
                answer["content"] = Value::Array(content);
                answer
            }
            _ => return Some(rpc_error(id, -32601, "Unknown method.")),
        };
        Some(rpc_response(id, result))
    }
}

fn rpc_response(id: Value, result: Value) -> Value {
    let mut reply = json!({"jsonrpc":"2.0","id":id});
    reply["result"] = result;
    reply
}

fn rpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
