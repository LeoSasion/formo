// SPDX-License-Identifier: GPL-3.0-or-later
//! Non-modeling services of the bound document. No local document or guest
//! has access to the bridge itself. The workbench owns save and its history.
use formo_api::{Failure, Reply, Request};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::io::Read;
use std::time::{Duration, Instant};

const TOOLS: [(&str, &str); 4] = [
    (
        "document_info",
        "Read the bound document name, ID, revision, dirty state and effective permissions.",
    ),
    (
        "query_model",
        "Read geometry counts, materials, layers and BIM data for the bound document.",
    ),
    (
        "list_scenes",
        "List saved scene names in the bound document.",
    ),
    (
        "save_document",
        "Request a save to the current local file. Requires --allow-save and workbench permission.",
    ),
];

pub fn tools() -> impl Iterator<Item = Value> {
    TOOLS.into_iter().map(|(name, description)| {
        json!({
            "name":name, "description":description,
            "inputSchema":{"type":"object","properties":{},"additionalProperties":false}
        })
    })
}

fn disconnected() -> Failure {
    Failure::new("workbench", "Check the enabled local workbench connection.")
}

fn endpoint(url: &str) -> Result<u16, Failure> {
    url.strip_prefix("http://127.0.0.1:")
        .and_then(|s| s.strip_suffix("/api/workbench-mcp"))
        .filter(|s| s.bytes().all(|c| c.is_ascii_digit()))
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|&p| p != 0)
        .ok_or_else(disconnected)
}

fn client(timeout: Duration) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .try_proxy_from_env(false)
        .redirects(0)
        .timeout(timeout)
        .build()
}

/// The same scoped, loopback-only transport for every bound tool.
/// Never follow redirects or expose connection details in error messages.
fn post<T: DeserializeOwned>(body: &Value, timeout: Duration) -> Result<T, Failure> {
    post_with(&client(timeout), body)
}

fn post_with<T: DeserializeOwned>(agent: &ureq::Agent, body: &Value) -> Result<T, Failure> {
    read_response(send(agent, body)?)
}

fn send(agent: &ureq::Agent, body: &Value) -> Result<ureq::Response, Failure> {
    let port = endpoint(&std::env::var("FORMO_WORKBENCH_MCP_URL").map_err(|_| disconnected())?)?;
    let token = std::env::var("FORMO_WORKBENCH_MCP_TOKEN").map_err(|_| disconnected())?;
    if token.is_empty()
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(disconnected());
    }
    let result = agent
        .post(&format!("http://127.0.0.1:{port}/api/workbench-mcp"))
        .set("Content-Type", "application/json")
        .set("Authorization", &format!("Bearer {token}"))
        .send_string(&body.to_string())
        .map_err(|err| match err {
            ureq::Error::Status(400, _) if body["tool"] == "save_document" => Failure::new(
                "save_unavailable",
                "Check the existing file, save permission and pending requests in FORMO.",
            ),
            _ => disconnected(),
        })?;
    if result.status() != 200 {
        return Err(disconnected());
    }
    Ok(result)
}

fn read_response<T: DeserializeOwned>(result: ureq::Response) -> Result<T, Failure> {
    const LIMIT: u64 = 16 * 1024 * 1024;
    // Bound the actual bytes even for chunked responses. Parse the slice
    // once instead of walking the HTTP reader for every JSON byte.
    let mut bytes = Vec::new();
    result
        .into_reader()
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| disconnected())?;
    if bytes.len() as u64 > LIMIT {
        return Err(disconnected());
    }
    serde_json::from_slice(&bytes).map_err(|_| disconnected())
}

// Reuse transport state only. Check endpoint and authorization per request.
thread_local! {
    static READER: ureq::Agent = client(Duration::from_secs(2));
}

pub fn revision() -> Result<crate::session::Head, Failure> {
    READER.with(|agent| post_with(agent, &json!({"tool":"revision_head"})))
}

/// Confirm an available observer slot before acknowledging an MCP subscription.
/// Only headers are immediate. The worker consumes the deferred one-byte body.
pub fn begin_wait(observer: u64, seen: &crate::session::Head) -> Result<ureq::Response, Failure> {
    READER.with(|agent| {
        send(
            agent,
            &json!({"tool":"wait_revision","observer":observer,"seen":seen}),
        )
    })
}

pub fn wait_revision(pending: ureq::Response) -> Result<bool, Failure> {
    let hint: u8 = read_response(pending)?;
    match hint {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(disconnected()),
    }
}

pub fn cancel_revision(observer: u64) {
    // Best effort. The worker also has a bounded wait if cancellation races
    // with registration or the endpoint is no longer available.
    let _ = post::<Value>(
        &json!({"tool":"cancel_revision","observer":observer}),
        Duration::from_millis(150),
    );
}

pub fn model(request: &Request) -> Result<Reply, Failure> {
    post(
        &json!({"tool":"formo_model","arguments":request}),
        Duration::from_secs(30),
    )
}

fn wait_for_save(mut state: Value) -> Result<Value, Failure> {
    let request = state["id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(disconnected)?
        .to_owned();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if state["id"] != request {
            return Err(disconnected());
        }
        match state["state"].as_str() {
            Some("done") => return Ok(state),
            Some("queued" | "running") => {}
            Some("error") => {
                return Err(Failure::new(
                    "save_failed",
                    "The native workbench did not complete this save.",
                ))
            }
            _ => return Err(disconnected()),
        }
        std::thread::sleep(Duration::from_millis(250));
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(Failure::new(
                "save_timeout",
                "Check the current save in FORMO before retrying.",
            ));
        }
        state = post(
            &json!({"tool":"save_status", "request":request}),
            remaining.min(Duration::from_secs(6)),
        )?;
    }
}

fn run(name: &str, args: Option<&Value>, edit: bool, save: bool) -> Result<Value, Failure> {
    if !matches!(args, None | Some(Value::Null))
        && !matches!(args, Some(Value::Object(o)) if o.is_empty())
    {
        return Err(Failure::new(
            "invalid_request",
            "This workbench tool takes no arguments.",
        ));
    }
    if name == "save_document" && !save {
        return Err(Failure::new(
            "permission",
            "Saving requires --allow-save and workbench permission.",
        ));
    }
    let mut data: Value = post(&json!({"tool":name}), Duration::from_secs(6))?;
    match name {
        "save_document" => wait_for_save(data),
        "document_info" if data.is_object() => {
            data["allow_modeling"] = json!(edit && data["allow_modeling"] == true);
            data["allow_save"] = json!(save && data["allow_save"] == true);
            Ok(data)
        }
        "query_model" if data.is_object() => Ok(data),
        "list_scenes" if data.is_array() => Ok(data),
        _ => Err(disconnected()),
    }
}

/// Only the four advertised services enter this branch. Internal save_status
/// and model_schema are deliberately absent from tools/call.
pub fn call(
    name: &str,
    args: Option<&Value>,
    edit: bool,
    save: bool,
) -> Option<Result<Value, Failure>> {
    if !TOOLS.iter().any(|(n, _)| *n == name) {
        return None;
    }
    Some(run(name, args, edit, save))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_loopback_endpoint() {
        assert_eq!(
            endpoint("http://127.0.0.1:8000/api/workbench-mcp").unwrap(),
            8000
        );
        for bad in [
            "http://localhost:8000/api/workbench-mcp",
            "http://127.0.0.1:0/api/workbench-mcp",
            "http://127.0.0.1:65536/api/workbench-mcp",
            "http://127.0.0.1:8/api/workbench-mcp?x",
            "http://127.0.0.1:+1/api/workbench-mcp",
            "http://127.0.0.1:8/other",
        ] {
            assert!(endpoint(bad).is_err());
        }
    }

    #[test]
    fn no_implicit_service_or_permission() {
        assert_eq!(tools().count(), 4);
        for name in [
            "save_status",
            "model_schema",
            "formo_model",
            "run_python",
            "revision_head",
            "wait_revision",
            "cancel_revision",
        ] {
            assert!(call(name, None, true, true).is_none());
        }
        assert_eq!(
            run("save_document", None, true, false).unwrap_err().code,
            "permission"
        );
        assert_eq!(
            run("save_document", Some(&json!({"path":"x.fm"})), true, true)
                .unwrap_err()
                .code,
            "invalid_request"
        );
        assert!(wait_for_save(json!({"state":"done"})).is_err());
        assert_eq!(
            wait_for_save(json!({"state":"error", "id":"1"}))
                .unwrap_err()
                .code,
            "save_failed"
        );
    }
}
