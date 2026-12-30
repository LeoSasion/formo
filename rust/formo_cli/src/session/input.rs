// SPDX-License-Identifier: GPL-3.0-or-later
//! Read MCP cancellations while the single document owner runs a tool.
//! Only IDs and cancellation controls are shared with the input thread.
//! Reject excess work before dispatch so a full inbox cannot hide a cancel.
use super::{rpc_error, Session};
use crate::{next_line, print_json};
use formo_core::model::RequestControl;
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{
        mpsc::{sync_channel, SyncSender, TrySendError},
        Arc, Mutex,
    },
};

const READ_AHEAD: usize = 4;

#[derive(Default)]
struct Pending(Mutex<HashMap<Value, Arc<RequestControl>>>);

struct Input {
    message: Value,
    // Non-tool requests (including initialize) are never cancellable.
    call: Option<(Value, Arc<RequestControl>)>,
}

fn valid_id(id: &Value) -> bool {
    id.is_string() || id.is_i64() || id.is_u64()
}

impl Pending {
    /// None consumes a notification. Err is a protocol reply, not a tool.
    fn receive(&self, line: &[u8]) -> Option<Result<Input, Value>> {
        let message = match formo_api::read_message(line) {
            Ok(v) => v,
            Err(_) => {
                return Some(Err(rpc_error(
                    Value::Null,
                    -32700,
                    "Invalid or oversized JSON.",
                )))
            }
        };
        if message["jsonrpc"] != "2.0" || !message["method"].is_string() {
            return Some(Err(rpc_error(
                Value::Null,
                -32600,
                "Invalid JSON-RPC request.",
            )));
        }
        let method = &message["method"];
        let Some(id) = message.get("id") else {
            if method == "notifications/cancelled" {
                let params = &message["params"];
                let id = &params["requestId"];
                if valid_id(id) && params.get("reason").is_none_or(Value::is_string) {
                    if let Some(job) = self.0.lock().expect("pending calls").get(id) {
                        job.cancel();
                    }
                }
            }
            return None;
        };
        if !valid_id(id) {
            return Some(Err(rpc_error(
                Value::Null,
                -32600,
                "Expected a string or integer request ID.",
            )));
        }
        let call = if method == "tools/call" {
            let mut pending = self.0.lock().expect("pending calls");
            if pending.contains_key(id) {
                return Some(Err(rpc_error(
                    id.clone(),
                    -32600,
                    "Request ID already in progress.",
                )));
            }
            let job = Arc::new(RequestControl::default());
            pending.insert(id.clone(), Arc::clone(&job));
            Some((id.clone(), job))
        } else {
            None
        };
        Some(Ok(Input { message, call }))
    }

    /// A busy reply may overtake queued responses. It is correlated by RPC
    /// ID and never enters the document, save or subscription machinery.
    fn enqueue(
        &self,
        sender: &SyncSender<Result<Input, Value>>,
        line: &[u8],
    ) -> Result<Option<Value>, &'static str> {
        let Some(input) = self.receive(line) else {
            return Ok(None);
        };
        match sender.try_send(input) {
            Ok(()) => Ok(None),
            Err(TrySendError::Disconnected(_)) => Err("The MCP document owner stopped."),
            Err(TrySendError::Full(Err(error))) => Ok(Some(error)),
            Err(TrySendError::Full(Ok(mut input))) => {
                if let Some((id, _)) = input.call {
                    self.0.lock().expect("pending calls").remove(&id);
                }
                Ok(Some(rpc_error(
                    input.message["id"].take(),
                    -32000,
                    "MCP request queue full. Retry later with a new request ID.",
                )))
            }
        }
    }

    fn execute(&self, session: &mut Session, input: Input) -> Option<Value> {
        let Some((id, job)) = input.call else {
            return session.rpc(input.message, &RequestControl::default());
        };
        let result = session.rpc(input.message, &job);
        // Removing the ID and deciding whether to send the result are ordered
        // against cancellation. Late notifications cannot affect a later call.
        self.0.lock().expect("pending calls").remove(&id);
        if job.is_cancelled() {
            None
        } else {
            result
        }
    }
}

impl Session {
    pub(crate) fn serve(&mut self) -> Result<(), &'static str> {
        let pending = Arc::new(Pending::default());
        let reader = Arc::clone(&pending);
        let (sender, receiver) = sync_channel(READ_AHEAD);
        let worker = std::thread::Builder::new()
            .name("formo-mcp-input".into())
            .spawn(move || {
                let mut stdin = std::io::stdin().lock();
                let mut line = Vec::new();
                while next_line(&mut stdin, &mut line)? {
                    if let Some(error) = reader.enqueue(&sender, &line)? {
                        // All producers take the same stdout lock for one full frame.
                        print_json(&error)?;
                    }
                }
                Ok(())
            })
            .map_err(|_| "Cannot start the MCP input reader.")?;
        for input in receiver {
            let response = match input {
                Ok(input) => pending.execute(self, input),
                Err(error) => Some(error),
            };
            if let Some(message) = response {
                print_json(&message)?;
                self.after_reply()?;
            }
        }
        worker.join().map_err(|_| "The MCP input reader stopped.")?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Save;
    use formo_core::model::{Access, Document};
    use serde_json::json;

    fn session() -> Session {
        Session {
            removal: Default::default(),
            local: Some(Document::default()),
            access: Access::OWNER,
            entry: formo_plugin_host::Entry::Mcp,
            fresh_run: false,
            compact: false,
            save: Save::Disabled,
            feed: Default::default(),
            plugins: Default::default(),
        }
    }

    #[test]
    fn repeated_action_or_target_never_reaches_the_cli_or_mcp_document() {
        let queue = Pending::default();
        let mut host = session();
        host.fresh_run = true;
        let before = host.local.as_ref().unwrap().status();
        for input in [
            r#"{"version":1,"action":"preview","action":"apply","steps":[{"op":"box","size":[1,1,1]}]}"#,
            r#"{"version":1,"action":"apply","steps":[{"op":"set_document_data","plugin":"demo","value":{"n":1,"n":2}}]}"#,
            r#"{"version":1,"action":"query","steps":[{"op":"get","target":{"id":"a","id":"b"}}]}"#,
        ] {
            let cli = host.call("formo_model", input.as_bytes());
            assert_eq!(cli.error.unwrap().code, "invalid_request");
            let line = format!(
                r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"formo_model","arguments":{input}}}}}"#
            );
            let Some(Err(error)) = queue.receive(line.as_bytes()) else {
                panic!("MCP accepted a duplicate field");
            };
            assert_eq!(error["error"]["code"], -32700);
            assert_eq!(host.local.as_ref().unwrap().status(), before);
            assert!(!host.local.as_ref().unwrap().history_state().can_undo);
        }
    }

    #[test]
    fn mcp_bounds_compact_arguments_before_dispatch_but_cli_bounds_the_input() {
        let queue = Pending::default();
        let mut host = session();
        let before = host.local.as_ref().unwrap().status();
        // Expanding the exponents leaves enough room for the original RPC envelope.
        let args = |pad: usize| {
            format!(
                r#"{{"numbers":[{}0],"pad":"{}"}}"#,
                "1e10,".repeat(32),
                "x".repeat(pad)
            )
        };
        let compact = |s: &str| {
            formo_api::read_message(s.as_bytes())
                .unwrap()
                .to_string()
                .len()
        };
        let padding = formo_api::MAX_REQUEST_BYTES - compact(&args(0));
        for extra in [0, 1] {
            let input = args(padding + extra);
            assert_eq!(compact(&input), formo_api::MAX_REQUEST_BYTES + extra);
            for (name, code) in [
                ("formo_model", "invalid_request"),
                ("missing", "plugin_command"),
            ] {
                assert_eq!(host.call(name, input.as_bytes()).error.unwrap().code, code);
                let line = format!(
                    r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"{name}","arguments":{input}}}}}"#
                );
                assert!(line.len() < formo_api::MAX_REQUEST_BYTES);
                let job = queue.receive(line.as_bytes()).unwrap().unwrap();
                let reply = queue.execute(&mut host, job).unwrap();
                let error = &reply["result"]["structuredContent"]["error"];
                assert_eq!(error["code"], if extra == 0 { code } else { "limit" });
            }
        }
        assert_eq!(host.local.as_ref().unwrap().status(), before);
        assert!(!host.local.as_ref().unwrap().history_state().can_undo);
    }

    #[test]
    fn missing_and_null_tool_arguments_follow_the_same_error_path() {
        let queue = Pending::default();
        let mut host = session();
        let before = host.local.as_ref().unwrap().status();
        for (name, code) in [
            ("formo_model", "invalid_request"),
            ("unknown", "plugin_command"),
        ] {
            for params in [json!({"name":name}), json!({"name":name,"arguments":null})] {
                let line =
                    json!({"jsonrpc":"2.0","id":"reused","method":"tools/call","params":params});
                let input = queue
                    .receive(&serde_json::to_vec(&line).unwrap())
                    .unwrap()
                    .unwrap();
                let reply = queue.execute(&mut host, input).unwrap();
                assert_eq!(reply["id"], "reused");
                assert_eq!(reply["result"]["structuredContent"]["error"]["code"], code);
            }
        }
        let line = br#"{"jsonrpc":"2.0","id":"reused","method":"tools/call","params":{}}"#;
        let job = queue.receive(line).unwrap().unwrap();
        assert_eq!(
            queue.execute(&mut host, job).unwrap()["error"]["code"],
            -32602
        );
        assert_eq!(host.local.as_ref().unwrap().status(), before);
    }

    #[test]
    fn typed_ids_only_cancel_pending_calls_and_never_initialize() {
        let queue = Pending::default();
        let mut session = session();
        let before = session.local.as_ref().unwrap().status();
        let write = |id: Value| {
            json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"formo_model",
                "arguments":{"version":1,"action":"apply","base":before.revision,
                    "steps":[{"op":"box","size":[1,1,1]}]}}})
            .to_string()
        };
        let cancel = |params: Value| {
            assert!(queue
                .receive(
                    json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":params})
                        .to_string()
                        .as_bytes()
                )
                .is_none());
        };
        cancel(json!({"requestId":9}));
        let number = queue.receive(write(json!(9)).as_bytes()).unwrap().unwrap();
        let text = queue
            .receive(write(json!("9")).as_bytes())
            .unwrap()
            .unwrap();
        assert!(queue.receive(write(json!(9)).as_bytes()).unwrap().is_err());
        cancel(json!({"requestId":9,"reason":42}));
        cancel(json!({"requestId":"9","reason":"stop"}));
        cancel(json!({"requestId":"9"}));
        assert!(queue.execute(&mut session, text).is_none());
        assert_eq!(session.local.as_ref().unwrap().status(), before);
        let done = queue.execute(&mut session, number).unwrap();
        assert_eq!(done["result"]["structuredContent"]["ok"], true, "{done}");
        cancel(json!({"requestId":9}));
        let init = queue
            .receive(br#"{"jsonrpc":"2.0","id":10,"method":"initialize"}"#)
            .unwrap()
            .unwrap();
        cancel(json!({"requestId":10}));
        assert_eq!(queue.execute(&mut session, init).unwrap()["id"], 10);
        assert!(queue.0.lock().unwrap().is_empty());
    }

    #[test]
    fn full_inbox_cannot_delay_cancellation_or_leak_a_rejected_write() {
        let queue = Pending::default();
        let mut session = session();
        let before = session.local.as_ref().unwrap().status();
        let write = |id: u32| {
            serde_json::to_vec(&json!({"jsonrpc":"2.0","id":id,"method":"tools/call",
                "params":{"name":"formo_model","arguments":{"version":1,"action":"apply",
                    "base":before.revision,"steps":[{"op":"box","size":[1,2,3]}]}}}))
            .unwrap()
        };
        let (send, receive) = sync_channel(READ_AHEAD);
        let accept = |line: &[u8]| queue.enqueue(&send, line).unwrap();
        // Hold the first write outside the channel as if the owner was
        // still planning it. Fill all remaining slots before any pop.
        assert!(accept(&write(1)).is_none());
        let active = receive.try_recv().unwrap().unwrap();
        assert!(accept(&write(2)).is_none());
        for i in 1..READ_AHEAD {
            assert!(accept(
                json!({"jsonrpc":"2.0","method":"ping","id":10+i})
                    .to_string()
                    .as_bytes()
            )
            .is_none());
        }
        let busy = accept(&write(3)).unwrap();
        assert_eq!(busy["id"], 3);
        assert_eq!(busy["error"]["code"], -32000);
        assert_eq!(accept(&write(1)).unwrap()["error"]["code"], -32600);
        assert_eq!(accept(b"{invalid").unwrap()["error"]["code"], -32700);
        assert_eq!(
            accept(br#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#).unwrap()["error"]["code"],
            -32600
        );
        assert!(accept(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        assert_eq!(queue.0.lock().unwrap().len(), 2);
        for i in [1, 2, 3] {
            assert!(accept(json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":i}}).to_string().as_bytes()).is_none());
        }
        assert!(queue.execute(&mut session, active).is_none());
        assert!(queue
            .execute(&mut session, receive.try_recv().unwrap().unwrap())
            .is_none());
        for i in 1..READ_AHEAD {
            let reply = queue
                .execute(&mut session, receive.try_recv().unwrap().unwrap())
                .unwrap();
            assert_eq!(reply["id"], 10 + i);
            assert_eq!(reply["result"], json!({}));
        }
        assert!(receive.try_recv().is_err());
        assert!(queue.0.lock().unwrap().is_empty());
        assert_eq!(session.local.as_ref().unwrap().status(), before);
        // A new ID can make progress after the backlog drains.
        assert!(accept(&write(4)).is_none());
        let answer = queue
            .execute(&mut session, receive.try_recv().unwrap().unwrap())
            .unwrap();
        assert_eq!(answer["result"]["structuredContent"]["ok"], true);
        assert_eq!(
            answer["result"]["structuredContent"]["events"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn queued_save_is_cancelled_before_publication() {
        let queue = Pending::default();
        let mut session = session();
        let folder = tempfile::tempdir().unwrap();
        let output = folder.path().join("cancelled.fm");
        session.save = Save::New(output.clone());
        let save =
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"save_document",
            "arguments":{"base":session.local.as_ref().unwrap().status().revision}}})
            .to_string();
        let queued = queue.receive(save.as_bytes()).unwrap().unwrap();
        assert!(queue
            .receive(
                br#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":2}}"#
            )
            .is_none());
        assert!(queue.execute(&mut session, queued).is_none());
        assert!(!output.exists());
        assert!(matches!(session.save, Save::New(_)));
    }
}
