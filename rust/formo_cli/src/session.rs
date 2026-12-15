// SPDX-License-Identifier: GPL-3.0-or-later
use crate::guest::Guest;
use formo_api::{Action, Failure, Reply, Request, MAX_REQUEST_BYTES};
use formo_core::model::{self, Access, Document};
use formo_plugin_api::Entry;
use serde_json::{json, Value};
use std::io::Read;
use std::time::Duration;

pub struct Session {
    pub local: Option<Document>,
    pub access: Access,
    pub guest: Option<Guest>,
    pub entry: Entry,
    pub fresh_run: bool,
}

fn disconnected() -> Failure {
    Failure::new("workbench", "Check the enabled local workbench connection.")
}

/// The workbench connection uses the same scoped, loopback-only MCP bridge.
/// Do not inherit system proxies, follow redirects, or send connection details to a guest.
fn workbench(request: &Request) -> Result<Reply, Failure> {
    let url = std::env::var("FORMO_WORKBENCH_MCP_URL").map_err(|_| disconnected())?;
    let port = url
        .strip_prefix("http://127.0.0.1:")
        .and_then(|s| s.strip_suffix("/api/workbench-mcp"))
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|&p| p != 0)
        .ok_or_else(disconnected)?;
    let token = std::env::var("FORMO_WORKBENCH_MCP_TOKEN").map_err(|_| disconnected())?;
    if token.is_empty()
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(disconnected());
    }
    let agent = ureq::AgentBuilder::new()
        .try_proxy_from_env(false)
        .redirects(0)
        .timeout(Duration::from_secs(30))
        .build();
    let body = json!({"tool":"formo_model","arguments":request});
    let result = agent
        .post(&format!("http://127.0.0.1:{port}/api/workbench-mcp"))
        .set("Content-Type", "application/json")
        .set("Authorization", &format!("Bearer {token}"))
        .send_string(&body.to_string())
        .map_err(|_| disconnected())?;
    serde_json::from_reader(result.into_reader().take(16 * 1024 * 1024)).map_err(|_| disconnected())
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
        workbench(&request).unwrap_or_else(|error| self.failure(error))
    }

    pub fn tools(&self) -> Vec<Value> {
        let mut tools = vec![json!({
            "name":"formo_model",
            "description":"Query with version 1 and action query to obtain revision. Validate or preview ordered steps, apply with base set to revision, undo or redo one batch. Lengths in replies are metres.",
            "inputSchema":formo_api::request_schema(),
            "outputSchema":formo_api::reply_schema()
        })];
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
                content[0] = json!({"type":"text", "text": json!(result).to_string()});
                json!({"content":content, "isError":!result.ok, "structuredContent":result})
            }
            _ => return Some(rpc_error(id, -32601, "Unknown method.")),
        };
        Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
    }
}

fn rpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
