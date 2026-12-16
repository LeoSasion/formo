#[path = "plugin_events.rs"]
mod events;
#[path = "plugin_recipes.rs"]
mod plugins;
#[path = "plugin_tools.rs"]
mod tools;

use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui::{self, Context, Key};
use serde::Deserialize;
use serde_json::json;

use super::Workbench;
use crate::{api::{self, Request, Update}, chrome};

#[derive(Deserialize)]
struct Reply {
    output: String,
    error: String,
    refresh: bool,
    rolled_back: bool,
    #[serde(skip)]
    preview: Option<egui::ColorImage>,
}

#[derive(Default)]
struct Buffer {
    input: String,
    lines: Vec<String>,
    history: Vec<String>,
    cursor: usize,
    preview: Option<egui::TextureHandle>,
}

pub(super) struct PythonConsole {
    open: bool,
    token: Option<String>,
    recipe: bool,
    current: Buffer,
    other: Buffer,
    waiting: bool,
    tool: Option<tools::Interaction>,
    watches: events::Watches,
    edit_ids: Vec<String>,
    replies: (Sender<Result<Reply, String>>, Receiver<Result<Reply, String>>),
}

impl Default for PythonConsole {
    fn default() -> Self {
        Self {
            open: false,
            token: std::env::var("FORMO_WORKBENCH_DESKTOP_TOKEN").ok().filter(|token| token.len() >= 32),
            recipe: false,
            current: Buffer::default(),
            other: Buffer {
                input: r#"{"version":1,"action":"query","steps":[{"op":"list","limit":10}]}"#.into(),
                ..Buffer::default()
            },
            waiting: false,
            tool: None,
            watches: events::Watches::default(),
            edit_ids: Vec::new(),
            replies: mpsc::channel(),
        }
    }
}

fn model_input(source: &str, revision: Option<&str>) -> Result<serde_json::Value, String> {
    let mut value: serde_json::Value = serde_json::from_str(source).map_err(|e| e.to_string())?;
    if let Some(object) = value.as_object_mut()
        && !object.contains_key("base")
        && let Some(base) = revision
    {
        object.insert("base".into(), json!(base));
    }
    Ok(value)
}

fn model_reply(bytes: Vec<u8>) -> Result<Reply, String> {
    use base64::Engine;
    let mut response: serde_json::Value = super::delivery::decode(bytes)?;
    let mut preview = None;
    if let Some(rows) = response["results"].as_array_mut() {
        for row in rows {
            if matches!(row["kind"].as_str(), Some("render" | "render_selection"))
                && let Some(serde_json::Value::String(data)) = row.as_object_mut().and_then(|o| o.remove("png_base64"))
            {
                let png = base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| e.to_string())?;
                preview = Some(super::components::png_thumbnail(png)?);
            }
        }
    }
    let error = response["error"]["message"].as_str().unwrap_or_default().to_owned();
    let refresh = response["events"].as_array().is_some_and(|v| !v.is_empty())
        || response["error"]["code"] == "conflict";
    Ok(Reply {
        output: serde_json::to_string_pretty(&response).map_err(|e| e.to_string())?,
        refresh, error, rolled_back: false, preview,
    })
}

impl PythonConsole {
    fn show(&mut self, recipe: bool) {
        if self.waiting { return; }
        if self.recipe != recipe {
            std::mem::swap(&mut self.current, &mut self.other);
            self.recipe = recipe;
        }
        self.open = true;
    }
}

impl Workbench {
    pub(super) fn private_desktop_token(&self) -> Option<&str> {
        self.python_console.token.as_deref().filter(|_| self.endpoint.strip_prefix("http://127.0.0.1:")
            .is_some_and(|port| port.parse::<u16>().is_ok()))
    }

    pub(super) fn python_console_modal(&self) -> bool {
        self.python_console.open
    }

    pub(super) fn open_python_console(&mut self) {
        if self.private_desktop_token().is_some() {
            self.python_console.show(false);
        }
    }

    pub(super) fn open_model_recipe(&mut self) {
        self.python_console.show(true);
    }

    pub(super) fn python_console_dialog(&mut self, ctx: &Context) {
        if let Ok(reply) = self.python_console.replies.1.try_recv() {
            self.python_console.waiting = false;
            match reply {
                Ok(reply) => {
                    self.python_console.current.preview = reply.preview.map(|image|
                        ctx.load_texture("model-preview", image, egui::TextureOptions::LINEAR));
                    if !reply.output.is_empty() {
                        self.python_console.current.lines.push(reply.output);
                    }
                    if !reply.error.is_empty() {
                        if self.python_console.open {
                            self.python_console.current.lines.push(reply.error);
                        } else {
                            self.error = Some(reply.error);
                        }
                    }
                    if reply.rolled_back {
                        let label = self.t("The modeling transaction was rolled back.", "建模事务已回滚。");
                        self.python_console.current.lines.push(label.into());
                    }
                    if reply.refresh && let Some(url) = self.session_url("") {
                        self.modeling.snapshot(Request::get(url), Update::Edited { select_result: false, line: false },
                            self.client.0.clone(), ctx.clone());
                    } else {
                        self.busy = false;
                    }
                }
                Err(error) => {
                    if !self.python_console.open { self.error = Some(error.clone()); }
                    self.python_console.current.lines.push(error);
                    if let Some(url) = self.session_url("") {
                        self.modeling.snapshot(Request::get(url), Update::Resynced, self.client.0.clone(), ctx.clone());
                    } else {
                        self.busy = false;
                    }
                }
            }
        }
        if !self.python_console.open {
            return;
        }
        let recipe = self.python_console.recipe;
        let (title, hint) = if recipe {
            (self.t("Model Recipe", "建模配方"),
             self.t("Paste formo_api v1 JSON. Preview before applying. A missing base uses the displayed revision.",
                    "粘贴 formo_api v1 JSON。建议先预览。省略 base 时使用当前显示的版本。"))
        } else {
            (self.t("Python Console", "Python 控制台"),
             self.t("Use scene, mesh, selection, groups and layers in the current document.",
                    "可使用当前文档的 scene、mesh、selection、groups 和 layers。"))
        };
        let clear = self.t("Clear output", "清空输出");
        let run_label = self.t("Run", "运行");
        let close_label = self.t("Close", "关闭");
        let console = &mut self.python_console;
        let mut run = false;
        let mut close = false;
        let width = chrome::dialog_width(ctx, 660.0);
        let response = chrome::modal(ctx, "python-console", |ui| {
            ui.set_width(width);
            chrome::dialog_title(ui, title);
            ui.label(hint);
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 220.0).clamp(90.0, 330.0))
                .stick_to_bottom(true).show(ui, |ui| {
                    for line in &console.current.lines {
                        ui.monospace(line);
                    }
                    if let Some(image) = &console.current.preview {
                        ui.add(egui::Image::new(image).max_width(width).max_height(300.0));
                    }
                });
            ui.horizontal(|ui| {
                ui.monospace(if recipe { "JSON" } else { ">>>" });
                let editor = if recipe {
                    egui::TextEdit::multiline(&mut console.current.input).desired_rows(4)
                } else {
                    egui::TextEdit::singleline(&mut console.current.input)
                };
                let entry = ui.add_enabled(!self.busy,
                    editor.font(egui::TextStyle::Monospace)
                        .desired_width((width - 52.0).max(80.0)));
                if !recipe && entry.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter)) {
                    run = true;
                    entry.request_focus();
                }
                for (key, step) in [(Key::ArrowUp, -1), (Key::ArrowDown, 1)] {
                    if !recipe && entry.has_focus() && ui.input(|input| input.key_pressed(key)) {
                        console.current.cursor = console.current.cursor.saturating_add_signed(step).min(console.current.history.len());
                        console.current.input = console.current.history.get(console.current.cursor).cloned().unwrap_or_default();
                    }
                }
            });
            if console.waiting {
                ui.spinner();
            }
            chrome::dialog_actions(ui, |ui| {
                run |= ui.add_enabled(!self.busy && !console.current.input.trim().is_empty(),
                    chrome::dialog_primary(run_label)).clicked();
                if ui.button(clear).clicked() {
                    console.current.lines.clear();
                    console.current.preview = None;
                }
                close = ui.add(chrome::dialog_secondary(close_label)).clicked();
            });
        });
        if close || response.should_close() {
            console.open = false;
        }
        if run && !self.busy && !console.current.input.trim().is_empty() {
            let (route, body, source) = if recipe {
                let source = console.current.input.clone();
                match model_input(&source, self.modeling.revision()) {
                    Ok(body) => ("model", body, source),
                    Err(error) => {
                        console.current.lines.push(error);
                        return;
                    }
                }
            } else {
                let source = std::mem::take(&mut console.current.input);
                console.current.history.push(source.clone());
                console.current.cursor = console.current.history.len();
                let body = json!({"source":source,"token":console.token,"ids":self.selected});
                ("python-console", body, source)
            };
            if recipe && body.get("observer").is_some() {
                self.control_observer(ctx, body);
                return;
            }
            if recipe && body.get("tool").is_some() {
                self.start_plugin_tool(ctx, body);
                return;
            }
            console.current.preview = None;
            console.current.lines.push(format!(">>> {source}"));
            if console.current.lines.len() > 250 {
                console.current.lines.drain(..console.current.lines.len() - 220);
            }
            let tx = console.replies.0.clone();
            if let Some(url) = self.session_url(route) {
                self.begin();
                self.python_console.waiting = true;
                let ctx = ctx.clone();
                let finish = move |result: Result<Vec<u8>, String>| {
                    let reply = if recipe { result.and_then(model_reply) } else { result.and_then(super::delivery::decode) };
                    if tx.send(reply).is_ok() {
                        ctx.request_repaint();
                    }
                };
                if recipe {
                    plugins::dispatch(url, body, finish);
                } else {
                    api::fetch(api::json_request(url, body), finish);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipes_bind_the_displayed_revision_and_keep_explicit_stale_bases() {
        assert_eq!(model_input(r#"{"version":1}"#, Some("doc-7")).unwrap()["base"], "doc-7");
        assert_eq!(model_input(r#"{"base":"doc-6"}"#, Some("doc-7")).unwrap()["base"], "doc-6");
        assert!(model_input("print(42)", Some("doc-7")).is_err());
        assert!(!model_reply(br#"{"ok":true,"events":[]}"#.to_vec()).unwrap().refresh);
        assert!(model_reply(br#"{"ok":true,"events":[{}]}"#.to_vec()).unwrap().refresh);
        assert!(model_reply(br#"{"error":{"code":"conflict"}}"#.to_vec()).unwrap().refresh);
    }

    #[test]
    fn recipe_text_and_output_do_not_cross_into_the_legacy_console() {
        let mut console = PythonConsole::default();
        console.current.input = "draft".into();
        console.show(true);
        assert!(console.current.input.starts_with('{'));
        console.current.lines.push("result".into());
        console.show(false);
        assert_eq!(console.current.input, "draft");
        assert!(console.current.lines.is_empty());
    }
}
