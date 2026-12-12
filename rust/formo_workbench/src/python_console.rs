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
}

pub(super) struct PythonConsole {
    open: bool,
    token: Option<String>,
    input: String,
    lines: Vec<String>,
    history: Vec<String>,
    cursor: usize,
    waiting: bool,
    replies: (Sender<Result<Reply, String>>, Receiver<Result<Reply, String>>),
}

impl Default for PythonConsole {
    fn default() -> Self {
        Self {
            open: false,
            token: std::env::var("FORMO_WORKBENCH_DESKTOP_TOKEN").ok().filter(|token| token.len() >= 32),
            input: String::new(),
            lines: Vec::new(),
            history: Vec::new(),
            cursor: 0,
            waiting: false,
            replies: mpsc::channel(),
        }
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
        self.python_console.open = self.private_desktop_token().is_some();
    }

    pub(super) fn python_console_dialog(&mut self, ctx: &Context) {
        if let Ok(reply) = self.python_console.replies.1.try_recv() {
            self.python_console.waiting = false;
            match reply {
                Ok(reply) => {
                    if !reply.output.is_empty() {
                        self.python_console.lines.push(reply.output);
                    }
                    if !reply.error.is_empty() {
                        self.python_console.lines.push(reply.error);
                    }
                    if reply.rolled_back {
                        let label = self.t("The modeling transaction was rolled back.", "建模事务已回滚。");
                        self.python_console.lines.push(label.into());
                    }
                    if reply.refresh && let Some(url) = self.session_url("") {
                        self.modeling.snapshot(Request::get(url), Update::Edited { select_result: false, line: false },
                            self.client.0.clone(), ctx.clone());
                    } else {
                        self.busy = false;
                    }
                }
                Err(error) => {
                    self.python_console.lines.push(error);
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
        let title = self.t("Python Console", "Python 控制台");
        let hint = self.t("Use scene, mesh, selection, groups and layers in the current document.",
                          "可使用当前文档的 scene、mesh、selection、groups 和 layers。");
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
                    for line in &console.lines {
                        ui.monospace(line);
                    }
                });
            ui.horizontal(|ui| {
                ui.monospace(">>>");
                let entry = ui.add_enabled(!self.busy,
                    egui::TextEdit::singleline(&mut console.input).font(egui::TextStyle::Monospace)
                        .desired_width((width - 52.0).max(80.0)));
                if entry.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter)) {
                    run = true;
                    entry.request_focus();
                }
                for (key, step) in [(Key::ArrowUp, -1), (Key::ArrowDown, 1)] {
                    if entry.has_focus() && ui.input(|input| input.key_pressed(key)) {
                        console.cursor = console.cursor.saturating_add_signed(step).min(console.history.len());
                        console.input = console.history.get(console.cursor).cloned().unwrap_or_default();
                    }
                }
            });
            if console.waiting {
                ui.spinner();
            }
            chrome::dialog_actions(ui, |ui| {
                run |= ui.add_enabled(!self.busy && !console.input.trim().is_empty(),
                    chrome::dialog_primary(run_label)).clicked();
                if ui.button(clear).clicked() {
                    console.lines.clear();
                }
                close = ui.add(chrome::dialog_secondary(close_label)).clicked();
            });
        });
        if close || response.should_close() {
            console.open = false;
        }
        if run && !self.busy && !console.input.trim().is_empty() {
            let source = std::mem::take(&mut console.input);
            console.history.push(source.clone());
            console.cursor = console.history.len();
            console.lines.push(format!(">>> {source}"));
            if console.lines.len() > 250 {
                console.lines.drain(..console.lines.len() - 220);
            }
            let token = console.token.clone();
            let tx = console.replies.0.clone();
            if let Some(url) = self.session_url("python-console") {
                self.begin();
                self.python_console.waiting = true;
                let ctx = ctx.clone();
                let request = api::json_request(url, json!({"source":source,"token":token,"ids":self.selected}));
                api::fetch(request, move |result| {
                    if tx.send(result.and_then(super::delivery::decode)).is_ok() {
                        ctx.request_repaint();
                    }
                });
            }
        }
    }
}
