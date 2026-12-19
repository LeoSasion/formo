// SPDX-License-Identifier: GPL-3.0-or-later
mod discovery;
mod revision;
pub(crate) use revision::Head;

use crate::workbench;
use formo_api::{Action, Failure, Reply, Request, MAX_REQUEST_BYTES};
use formo_core::model::{self, Access, Document};
use formo_plugin_host::{Entry, Plan, Registry};
use serde_json::{json, Value};

pub enum Save {
    Disabled,
    Workbench,
    New(std::path::PathBuf),
    Published,
}

pub struct Session {
    pub local: Option<Document>,
    pub feed: revision::Feed,
    pub access: Access,
    pub plugins: Registry,
    pub entry: Entry,
    pub fresh_run: bool,
    pub compact: bool,
    pub save: Save,
}

impl Session {
    pub fn failure(&self, error: Failure) -> Reply {
        self.local
            .as_ref()
            .map(Document::status)
            .unwrap_or_else(|| Reply::empty("", ""))
            .failed(error)
    }

    fn plan<'a>(
        plugins: &'a Registry,
        entry: Entry,
        writable: bool,
        name: &str,
        input: &[u8],
    ) -> Result<Plan<'a>, Failure> {
        if name == "formo_model" {
            model::decode(input).map(Plan::Model)
        } else if input.len() > MAX_REQUEST_BYTES {
            Err(Failure::new("limit", "Plugin input exceeds 1 MiB."))
        } else {
            let args = serde_json::from_slice(input)
                .map_err(|_| Failure::new("invalid_request", "Expected a plugin invocation."))?;
            plugins.prepare(entry, writable, name, args)
        }
    }

    pub fn call(&mut self, name: &str, input: &[u8]) -> Reply {
        self.invoke(name, input).1
    }

    pub fn invoke(&mut self, name: &str, input: &[u8]) -> (Option<Action>, Reply) {
        let access = self.access;
        let fresh = self.fresh_run;
        let plan = Self::plan(&self.plugins, self.entry, access.write, name, input);
        let local = &mut self.local;
        match plan {
            Ok(Plan::Model(request)) => (
                Some(request.action),
                Self::execute(local, access, fresh, request),
            ),
            Ok(Plan::Extension(command)) => {
                let action = command.action();
                let initial = if fresh && action == Action::Apply {
                    local.as_ref().map(|d| d.status().revision)
                } else {
                    None
                };
                let result = command.run(initial, |request| {
                    Ok(Self::execute(local, access, false, request))
                });
                (
                    Some(action),
                    result.unwrap_or_else(|error| self.failure(error)),
                )
            }
            Err(error) => (None, self.failure(error)),
        }
    }

    fn execute(
        local: &mut Option<Document>,
        access: Access,
        fresh: bool,
        mut request: Request,
    ) -> Reply {
        // One-shot local runs read a private snapshot and never overwrite
        // the input. Stateful and live writers always need an explicit base.
        if let Some(doc) = local {
            if fresh && request.action == Action::Apply && request.base.is_none() {
                request.base = Some(doc.status().revision);
            }
            return doc.execute(access, request);
        }
        if !access.write && matches!(request.action, Action::Apply | Action::Undo | Action::Redo) {
            return Reply::empty("", "").failed(Failure::new(
                "permission",
                "The local MCP host is read-only.",
            ));
        }
        workbench::model(&request).unwrap_or_else(|error| Reply::empty("", "").failed(error))
    }

    /// Only the host may publish files. A guest cannot return a save step
    /// or a path, and this read barrier never creates a history entry.
    fn save_local(&mut self, args: Option<&Value>) -> Result<Value, Failure> {
        let path = match &self.save {
            Save::New(path) => path,
            Save::Published => {
                return Err(Failure::new(
                    "already_saved",
                    "This session already created its output.",
                ))
            }
            _ => {
                return Err(Failure::new(
                    "permission",
                    "Saving requires --allow-save and --output.",
                ))
            }
        };
        let invalid = || {
            Failure::new(
                "invalid_request",
                "Expected only the current revision in base.",
            )
        };
        let fields = match args {
            None | Some(Value::Null) => None,
            Some(Value::Object(o)) if o.keys().all(|key| key == "base") => Some(o),
            _ => return Err(invalid()),
        };
        let base = fields
            .and_then(|o| o.get("base"))
            .ok_or_else(|| {
                Failure::new(
                    "base_required",
                    "Query the current revision and supply it in base.",
                )
            })?
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(invalid)?;
        let doc = self.local.as_mut().ok_or_else(invalid)?;
        let mut query = Request::new(Action::Query);
        query.base = Some(base.to_owned());
        let state = doc.execute(Access::READ, query);
        if let Some(error) = state.error {
            return Err(error);
        }
        let bytes =
            crate::output::model(path, doc, model::MAX_NATIVE_FILE_BYTES).map_err(|error| {
                if error.kind() == std::io::ErrorKind::FileTooLarge {
                    Failure::new("limit", "The native snapshot exceeds 64 MiB.")
                } else {
                    Failure::new("save_failed", crate::output::message(error))
                }
            })?;
        self.save = Save::Published;
        Ok(
            json!({"version":state.version,"document_id":state.document_id,
                  "revision":state.revision,"saved":true,"bytes":bytes,"format":"fm"}),
        )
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
        if !id.is_string() && !id.is_i64() && !id.is_u64() {
            return Some(rpc_error(
                Value::Null,
                -32600,
                "Expected a string or integer request ID.",
            ));
        }
        let params = &message["params"];
        let result = match message["method"].as_str()? {
            "initialize" => {
                self.feed.stop();
                let protocol = params["protocolVersion"]
                    .as_str()
                    .filter(|v| matches!(*v, "2024-11-05" | "2025-03-26" | "2025-06-18"))
                    .unwrap_or("2025-06-18");
                json!({"protocolVersion":protocol, "capabilities":{"tools":{},"resources":{"subscribe":true}},
                    "serverInfo":{"name":"formo","version":env!("CARGO_PKG_VERSION")}})
            }
            "ping" => json!({}),
            method @ ("resources/list"
            | "resources/templates/list"
            | "resources/read"
            | "resources/subscribe"
            | "resources/unsubscribe") => {
                return Some(self.resource(id, method, params));
            }
            "tools/list" => self.directory(),
            "tools/call" => {
                let Some(name) = params["name"].as_str() else {
                    return Some(rpc_error(id, -32602, "Expected tool name."));
                };
                if self.compact && name == discovery::DESCRIBE {
                    return Some(rpc_response(
                        id,
                        service_result(self.describe(&params["arguments"])),
                    ));
                }
                if self.local.is_none() {
                    if let Some(result) = workbench::call(
                        name,
                        params.get("arguments"),
                        self.access.write,
                        matches!(self.save, Save::Workbench),
                    ) {
                        return Some(rpc_response(id, service_result(result)));
                    }
                } else if name == "save_document" {
                    let result = self.save_local(params.get("arguments"));
                    return Some(rpc_response(id, service_result(result)));
                }
                let mut result = self.call(name, params["arguments"].to_string().as_bytes());
                if result.ok && !result.events.is_empty() {
                    self.feed.committed();
                }
                let mut content = vec![Value::Null];
                for item in &mut result.results {
                    if let formo_api::Outcome::Render { png_base64, .. }
                    | formo_api::Outcome::RenderSelection { png_base64, .. } = item
                    {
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

fn service_result(response: Result<Value, Failure>) -> Value {
    let (error, answer) = match response {
        Ok(data) => (false, data),
        Err(e) => (true, json!({"error":e})),
    };
    let mut result =
        json!({"content":[{"type":"text", "text":answer.to_string()}], "isError":error});
    if answer.is_object() {
        result["structuredContent"] = answer;
    }
    result
}

fn rpc_response(id: Value, result: Value) -> Value {
    let mut reply = json!({"jsonrpc":"2.0","id":id});
    reply["result"] = result;
    reply
}

fn rpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
