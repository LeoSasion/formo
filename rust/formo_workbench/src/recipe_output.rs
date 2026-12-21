// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounded desktop text. This is the last presentation step, after a guest
//! has consumed its typed query results and the host has decided publication.
use super::{Buffer, Reply, plugins::Response};
use base64::Engine;
use formo_api::Outcome;
use serde_json::{Value, json};
use std::io::{self, Write};

const ENTRY_BYTES: usize = 32 * 1024;
const OUTPUT_BYTES: usize = 128 * 1024;
const ENTRIES: usize = 250;

// Stop serializing at the display budget. Do not allocate a full copy of
// topology, resources or STEP text just to decide whether it fits.
#[derive(Default)]
struct Text(Vec<u8>);

impl Write for Text {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > ENTRY_BYTES - self.0.len() {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn display(value: &impl serde::Serialize) -> Option<String> {
    let mut text = Text::default();
    if serde_json::to_writer_pretty(&mut text, value).is_err()
        || text.0.iter().filter(|&&byte| byte == b'\n').count() > 400
    {
        text.0.clear();
        serde_json::to_writer(&mut text, value).ok()?;
    }
    String::from_utf8(text.0).ok()
}

fn clipped(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.into();
    }
    const MARK: &str = " … [truncated]";
    let mut end = limit - MARK.len();
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{MARK}", &text[..end])
}

impl Buffer {
    pub(super) fn push(&mut self, line: String) {
        self.lines.push(line);
        self.bound_output();
    }

    // Also apply to observer messages and legacy console output.
    pub(super) fn bound_output(&mut self) {
        let mut used = 0;
        let mut kept = 0;
        for line in self.lines.iter_mut().rev().take(ENTRIES) {
            if line.len() > ENTRY_BYTES {
                *line = clipped(line, ENTRY_BYTES);
            }
            used += line.len();
            if used > OUTPUT_BYTES {
                break;
            }
            kept += 1;
        }
        self.lines.drain(..self.lines.len() - kept);
    }
}

fn discovery(info: Value) -> String {
    if let Some(text) = display(&info) {
        return text;
    }
    // Keep command discovery useful even when the schema set is large.
    let mut summary = json!({"schemas_omitted":true});
    for key in ["tools", "providers", "view_observers", "document_observers"] {
        if let Some(items) = info[key].as_array() {
            summary[key] = Value::Array(items.iter().map(|v| json!({"name":v["name"]})).collect());
        }
    }
    display(&summary).unwrap_or_else(|| {
        json!({
            "output_omitted":true,"tools_count":info["tools"].as_array().map(Vec::len),
            "hint":"Use formo schema --plugin for full details."
        })
        .to_string()
    })
}

fn summary(reply: &formo_api::Reply) -> String {
    let mut result = json!({
        "output_omitted": true, "ok":reply.ok, "version":reply.version,
        "document_id": reply.document_id, "revision":reply.revision,
        "operation_revision":reply.operation_revision,
        "results_count":reply.results.len(),"events_count":reply.events.len(),
        "hint":"Narrow the query or use CLI/MCP for full output."
    });
    if let Some(first) = reply.events.first() {
        let changes = &first.changes;
        result["created_count"] = json!(changes.created.len());
        result["created_sample"] = json!(changes.created.iter().take(8).collect::<Vec<_>>());
        result["updated_count"] = json!(changes.updated.len());
        result["removed_count"] = json!(changes.removed.len());
    }
    if let Some(plugin) = &reply.plugin {
        result["plugin"] =
            json!({"command":plugin.command,"source_revision":plugin.source_revision});
    }
    if let Some(error) = &reply.error {
        result["error"] = json!({"code": error.code,"step":error.step,"item":error.item,
            "message":clipped(&error.message, 2048)});
    }
    result.to_string()
}

pub(super) fn model_reply(response: Response) -> Result<Reply, String> {
    let mut result = Reply::default();
    let mut reply = match response {
        Response::Local(info) => {
            result.output = discovery(info);
            return Ok(result);
        }
        Response::Model(reply) => reply,
    };
    // Refresh is driven by the authoritative result, never by its text.
    result.refresh = !reply.events.is_empty()
        || reply
            .error
            .as_ref()
            .is_some_and(|e| matches!(e.code.as_str(), "conflict" | "operation_used"));
    if let Some(error) = &reply.error {
        result.error = clipped(&error.message, ENTRY_BYTES);
    }
    let mut last = None;
    for row in &mut reply.results {
        if let Outcome::Render { png_base64, .. } | Outcome::RenderSelection { png_base64, .. } =
            row
        {
            last = Some(std::mem::take(png_base64));
        }
    }
    if let Some(data) = last {
        let png = base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(|e| e.to_string())?;
        result.preview = Some(super::super::components::png_thumbnail(png)?);
    }
    result.output = match display(&reply) {
        None => summary(&reply),
        Some(text) if result.preview.is_none() => text,
        Some(text) => {
            // Strip the empty transport field from the small, already
            // bounded image description. It is not an empty PNG.
            let mut description: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
            if let Some(rows) = description["results"].as_array_mut() {
                for row in rows {
                    if let Some(object) = row.as_object_mut() {
                        object.remove("png_base64");
                    }
                }
            }
            display(&description).unwrap_or_else(|| summary(&reply))
        }
    };
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use formo_api::{Failure, PluginResult, Reply as Model};
    use formo_core::model::{Access, Document};

    fn output(reply: Model) -> Reply {
        model_reply(Response::Model(Box::new(reply))).unwrap()
    }

    #[test]
    fn only_commits_and_conflicts_refresh_the_display() {
        let reply = Model::empty("a", "r");
        assert!(!output(reply.clone()).refresh);
        for code in ["conflict", "operation_used", "invalid_request"] {
            let mut failure = Failure::new(code, &"错误".repeat(ENTRY_BYTES));
            failure.step = Some(2);
            let shown = output(reply.clone().failed(failure));
            let brief: Value = serde_json::from_str(&shown.output).unwrap();
            assert_eq!(brief["error"]["code"], code);
            assert_eq!(brief["error"]["step"], 2);
            assert_eq!(shown.refresh, code != "invalid_request");
            assert!(shown.output.len() <= ENTRY_BYTES && shown.error.len() <= ENTRY_BYTES);
        }
    }

    #[test]
    fn huge_report_keeps_the_commit_receipt_and_small_results_keep_their_fields() {
        let mut doc = Document::default();
        let mut made = doc.execute(
            Access::OWNER,
            serde_json::from_value(json!({
                "version":1,"action":"apply","base":doc.status().revision,
                "steps":[{"op":"box","size":[1,2,3]}]
            }))
            .unwrap(),
        );
        assert!(made.ok);
        let full = output(made.clone());
        assert!(full.refresh);
        assert_eq!(serde_json::from_str::<Model>(&full.output).unwrap(), made);
        made.plugin = Some(PluginResult {
            command: "custom.result".into(),
            source_revision: "source".into(),
            data: json!({"large":"大".repeat(200_000)}),
        });
        let revision = made.revision.clone();
        let id = made.events[0].changes.created[0].clone();
        let shown = output(made);
        assert!(shown.refresh && shown.output.len() < 1024);
        let brief: Value = serde_json::from_str(&shown.output).unwrap();
        assert_eq!(brief["revision"], revision);
        assert_eq!(brief["created_sample"][0], id);
        assert_eq!(brief["plugin"]["command"], "custom.result");
        assert_eq!(brief["events_count"], 1);
        assert_eq!(brief["output_omitted"], true);
    }

    #[test]
    fn discovery_and_mixed_utf8_observer_output_have_a_budget() {
        let result = model_reply(Response::Local(
            json!({"tools":[{"name":"wall","schema":"a".repeat(ENTRY_BYTES)}]}),
        ))
        .unwrap();
        assert!(!result.refresh);
        let tools: Value = serde_json::from_str(&result.output).unwrap();
        assert_eq!(tools["tools"][0]["name"], "wall");
        assert_eq!(tools["schemas_omitted"], true);
        let mut buffer = Buffer::default();
        for i in 0..500 {
            buffer.push(i.to_string());
        }
        assert_eq!(buffer.lines.len(), ENTRIES);
        buffer
            .lines
            .extend((0..6).map(|_| "层".repeat(ENTRY_BYTES)));
        buffer.bound_output();
        buffer.push("latest".into());
        assert!(buffer.lines.iter().map(String::len).sum::<usize>() <= OUTPUT_BYTES);
        assert!(buffer.lines.iter().all(|s| s.len() <= ENTRY_BYTES));
        assert_eq!(buffer.lines.last().unwrap(), "latest");
    }
}
