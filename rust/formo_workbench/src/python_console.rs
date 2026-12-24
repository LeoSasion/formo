#[path = "plugin_events.rs"]
mod events;
#[path = "plugin_recipes.rs"]
mod plugins;
#[path = "plugin_tools.rs"]
mod tools;
#[path = "recipe_output.rs"]
mod output;
use output::model_reply;

use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui::{self, Context, Key};
use serde::Deserialize;
use serde_json::json;

use super::Workbench;
use crate::{api::{self, Request, Update}, chrome};

#[derive(Default, Deserialize)]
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
    pending_tool: Option<tools::Pending>,
    watches: events::Watches,
    pub(super) edit_ids: Vec<String>,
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
            pending_tool: None,
            watches: events::Watches::default(),
            edit_ids: Vec::new(),
            replies: mpsc::channel(),
        }
    }
}

fn model_input(source: &str, revision: Option<&str>) -> Result<serde_json::Value, String> {
    let mut value = formo_api::read_message(source.as_bytes()).map_err(|e| e.message)?;
    if let Some(object) = value.as_object_mut()
        && !object.contains_key("base")
        // History stores the original recipe text. Never silently rebase a
        // keyed retry after the display changes or its receipt expires.
        && !object.contains_key("operation_id")
        && let Some(base) = revision
    {
        object.insert("base".into(), json!(base));
    }
    Ok(value)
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
    fn model_endpoint(&self) -> Option<plugins::Endpoint> {
        if let Some(projects) = &self.native {
            let session = self.session.as_ref()?;
            return (self.modeling.document_id()? == session).then(|| plugins::Endpoint::Native {
                projects: projects.clone(),
                session: session.clone(),
            });
        }
        self.session_url("model").map(plugins::Endpoint::Service)
    }

    fn refresh_console(&mut self, ctx: &Context, update: Update) {
        // A recipe can move a picked face without changing its object ID.
        // Both desktop transports must discard the previous anchors. Ordinary
        // reads do not reach this path, so a query leaves the gesture intact.
        let message = self.error.take();
        self.pending_gesture = None;
        self.set_tool(super::Tool::Select);
        if let Some(plugins::Endpoint::Native { session, .. }) = self.model_endpoint() {
            self.native_snapshot(ctx, crate::native::Job::Refresh(session), update);
        } else if let Some(url) = self.session_url("") {
            self.modeling.snapshot(Request::get(url), update, self.client.0.clone(), ctx.clone());
        } else {
            self.busy = false;
        }
        self.error = message;
    }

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
            // A late cancel cannot win once the engine entered publication.
            // Always process the actual result of such a commit.
            if self.python_console.pending_tool.take().is_some_and(|p| p.cancelled()) {
                self.busy = false;
                return;
            }
            match reply {
                Ok(reply) => {
                    self.python_console.current.preview = reply.preview.map(|image|
                        ctx.load_texture("model-preview", image, egui::TextureOptions::LINEAR));
                    if !reply.output.is_empty() {
                        self.python_console.current.push(reply.output);
                    }
                    if !reply.error.is_empty() {
                        if self.python_console.open {
                            self.python_console.current.push(reply.error);
                        } else {
                            self.error = Some(reply.error);
                        }
                    }
                    if reply.rolled_back {
                        let label = self.t("The modeling transaction was rolled back.", "建模事务已回滚。");
                        self.python_console.current.push(label.into());
                    }
                    if reply.refresh {
                        self.refresh_console(ctx, Update::Edited { select_result: false, line: false });
                    } else {
                        self.busy = false;
                    }
                }
                Err(error) => {
                    if !self.python_console.open { self.error = Some(error.clone()); }
                    self.python_console.current.push(error);
                    self.refresh_console(ctx, Update::Resynced);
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
        if run {
            self.run_console_input(ctx);
        }
    }

    fn run_console_input(&mut self, ctx: &Context) {
        let console = &mut self.python_console;
        let recipe = console.recipe;
        if !self.busy && !console.current.input.trim().is_empty() {
            let (body, source) = if recipe {
                let source = console.current.input.clone();
                match model_input(&source, self.modeling.revision()) {
                    Ok(body) => (body, source),
                    Err(error) => {
                        console.current.push(error);
                        return;
                    }
                }
            } else {
                let source = std::mem::take(&mut console.current.input);
                console.current.history.push(source.clone());
                console.current.cursor = console.current.history.len();
                let body = json!({"source":source,"token":console.token,"ids":self.selected});
                (body, source)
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
            console.current.push(format!(">>> {source}"));
            let tx = console.replies.0.clone();
            let endpoint = if recipe { self.model_endpoint() } else {
                self.session_url("python-console").map(plugins::Endpoint::Service)
            };
            if let Some(endpoint) = endpoint {
                self.begin();
                self.python_console.waiting = true;
                let ctx = ctx.clone();
                let finish = move |reply| {
                    if tx.send(reply).is_ok() {
                        ctx.request_repaint();
                    }
                };
                if recipe {
                    plugins::dispatch(endpoint, body, move |r| finish(r.and_then(model_reply)));
                } else if let plugins::Endpoint::Service(url) = endpoint {
                    api::fetch(api::json_request(url, body), move |r| finish(r.and_then(super::delivery::decode)));
                }
            } else {
                self.python_console.current.push(self.t("Open a document first.", "请先打开工程。").into());
            }
        }
    }
}

#[cfg(all(feature = "qa-benchmark", feature = "standalone"))]
impl Workbench {
    pub(super) fn replay_recipe(&mut self, ctx: &Context, input: serde_json::Value) -> Result<(), String> {
        self.run(ctx, super::Action::ModelRecipe);
        if !self.python_console.open || !self.python_console.recipe || self.busy {
            return Err("Model Recipe is unavailable".into());
        }
        self.python_console.current.input = input.to_string();
        self.run_console_input(ctx);
        self.python_console.open = false;
        Ok(())
    }

    pub(super) fn replay_console_result(&self) -> Result<serde_json::Value, String> {
        let text = self.python_console.current.lines.last().ok_or("No response")?;
        serde_json::from_str(text).map_err(|_| format!("Unexpected response {}", text.chars().take(100).collect::<String>()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasted_input_never_overwrites_an_earlier_action_or_target() {
        for input in [
            r#"{"version":1,"action":"preview","action":"apply","steps":[{"op":"box","size":[1,1,1]}]}"#,
            r#"{"action":"apply","base":"old","base":"new"}"#,
            r#"{"plugin":"formo.tools.wall","action":"preview","act\u0069on":"apply"}"#,
            r#"{"steps":[{"target":{"id":"first","id":"other"}}]}"#,
        ] {
            assert!(model_input(input, Some("next")).is_err());
        }
    }

    #[test]
    fn recipes_bind_the_displayed_revision_and_keep_explicit_stale_bases() {
        assert_eq!(model_input(r#"{"version":1}"#, Some("doc-7")).unwrap()["base"], "doc-7");
        assert_eq!(model_input(r#"{"base":"doc-6"}"#, Some("doc-7")).unwrap()["base"], "doc-6");
        assert!(model_input("print(42)", Some("doc-7")).is_err());
    }

    #[test]
    fn keyed_recipes_never_adopt_a_different_display_revision() {
        for action in ["query", "apply", "undo", "redo"] {
            let mut request = json!({"version":1,"action":action,
                "operation_id":"b3170b76fc35402bb7a3e049e95b660c"});
            for explicit in [false, true] {
                if explicit {
                    request["base"] = json!("doc-5");
                }
                for displayed in [None, Some("doc-5"), Some("doc-6")] {
                    assert_eq!(model_input(&request.to_string(), displayed).unwrap(), request);
                }
            }
        }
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
