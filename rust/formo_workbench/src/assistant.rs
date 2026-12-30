use std::{sync::mpsc, time::Duration};

use base64::{Engine, engine::general_purpose::STANDARD};
use eframe::egui::{self, Context, Key, Ui};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Workbench;
use crate::{api, chrome};

#[derive(Default, Deserialize)]
struct Settings {
    provider: String,
    model: String,
    url: String,
}

#[derive(Clone, Serialize)]
struct Message {
    role: &'static str,
    text: String,
}

#[derive(Deserialize)]
struct Reply {
    settings: Option<Settings>,
    models: Option<Vec<String>>,
    job: Option<String>,
    answer: Option<String>,
    notice: Option<String>,
    error: Option<String>,
}

#[derive(Serialize)]
struct Attachment {
    name: String,
    data: String,
}

enum Event {
    Reply(String, u64, Result<Reply, String>),
    Image(String, Result<Option<Attachment>, String>),
}

pub(super) struct Assistant {
    session: Option<String>,
    loaded: bool,
    settings: Settings,
    key: String,
    input: String,
    models: Vec<String>,
    messages: Vec<Message>,
    attachment: Option<Attachment>,
    picking: bool,
    notice: Option<String>,
    job: Option<String>,
    waiting: bool,
    epoch: u64,
    poll_at: f64,
    events: (mpsc::Sender<Event>, mpsc::Receiver<Event>),
}

impl Default for Assistant {
    fn default() -> Self {
        Self {
            session: None, loaded: false, settings: Settings::default(), key: String::new(),
            input: String::new(), models: Vec::new(), messages: Vec::new(), attachment: None,
            picking: false, notice: None, job: None, waiting: false, epoch: 0, poll_at: 0.0,
            events: mpsc::channel(),
        }
    }
}

fn provider_choice(id: &str, chinese: bool) -> &str {
    match (id, chinese) {
        ("auto", false) => "Auto (by key)", ("auto", true) => "自动识别密钥",
        ("ollama", false) => "Local service", ("ollama", true) => "本地服务",
        ("groq", _) => "Groq", ("anthropic", _) => "Anthropic", ("openai", _) => "OpenAI",
        ("gemini", _) => "Gemini", ("openrouter", _) => "OpenRouter", ("deepseek", _) => "DeepSeek",
        ("opencode", _) => "OpenCode Go", _ => id,
    }
}

impl Workbench {
    fn assistant_command(&self, session: &str, mut body: Value) -> Option<api::Request> {
        let token = self.private_desktop_token()?;
        body["token"] = json!(token);
        body["chinese"] = json!(self.chinese);
        let url = format!("{}/api/session/{session}/assistant", self.endpoint);
        Some(api::json_request(url, body))
    }

    fn assistant_request(&mut self, ctx: &Context, session: String, body: Value) {
        let Some(request) = self.assistant_command(&session, body) else { return };
        let epoch = self.assistant.epoch;
        let tx = self.assistant.events.0.clone();
        let ctx = ctx.clone();
        self.assistant.waiting = true;
        api::fetch(request, move |result| {
            if tx.send(Event::Reply(session, epoch, result.and_then(super::delivery::decode))).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    pub(super) fn reset_assistant(&mut self, next: Option<&str>) {
        if (self.assistant.waiting || self.assistant.job.is_some())
            && let Some(old) = self.assistant.session.as_deref()
            && Some(old) != next
            && let Some(request) = self.assistant_command(old, json!({"action":"stop"}))
        {
            api::fetch(request, |_| {});
        }
        // Detach queued answers and file pickers before drawing the next panel.
        // The next document may even reuse the previous session identifier.
        self.assistant = Assistant {
            session: next.map(str::to_owned),
            loaded: self.assistant.loaded,
            settings: std::mem::take(&mut self.assistant.settings),
            models: std::mem::take(&mut self.assistant.models),
            ..Default::default()
        };
    }

    pub(super) fn poll_assistant(&mut self, ctx: &Context) {
        while let Ok(event) = self.assistant.events.1.try_recv() {
            match event {
                Event::Reply(session, epoch, result)
                    if self.assistant.session.as_ref() == Some(&session) && epoch == self.assistant.epoch => {
                    self.assistant.waiting = false;
                    match result {
                        Ok(reply) => {
                            if let Some(settings) = reply.settings {
                                self.assistant.settings = settings;
                                self.assistant.loaded = true;
                            }
                            if let Some(answer) = reply.answer {
                                self.assistant.messages.push(Message { role: "assistant", text: answer });
                            }
                            if let Some(models) = reply.models {
                                self.assistant.models = models;
                            }
                            self.assistant.job = reply.job;
                            self.assistant.notice = reply.notice.or(reply.error);
                        }
                        Err(error) => {
                            self.assistant.notice = Some(error);
                            self.assistant.job = None;
                        }
                    }
                }
                Event::Image(session, image) if self.assistant.session.as_ref() == Some(&session) => {
                    self.assistant.picking = false;
                    match image {
                        Ok(Some(image)) => self.assistant.attachment = Some(image),
                        Ok(None) => {}
                        Err(error) => self.assistant.notice = Some(error),
                    }
                }
                _ => {}
            }
        }
        if let Some(session) = self.assistant.session.clone() {
            let now = ctx.input(|i| i.time);
            if !self.assistant.waiting && now >= self.assistant.poll_at {
                if let Some(job) = self.assistant.job.clone() {
                    self.assistant_request(ctx, session, json!({"action":"status", "job":job}));
                    self.assistant.poll_at = now + 0.45;
                }
            }
            if self.assistant.job.is_some() {
                ctx.request_repaint_after(Duration::from_millis(450));
            }
        }
    }

    pub(super) fn open_assistant(&mut self, ctx: &Context) {
        if !self.assistant.loaded && !self.assistant.waiting && let Some(session) = self.session.clone() {
            self.assistant_request(ctx, session, json!({"action":"load"}));
        }
    }

    fn choose_assistant_image(&mut self, ctx: &Context, session: String) {
        self.assistant.picking = true;
        let tx = self.assistant.events.0.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let selected = api::system_file_dialog().and_then(|dialog| {
                pollster::block_on(dialog.add_filter("PNG / JPEG", &["png", "jpg", "jpeg"]).pick_file())
            });
            let image = selected.map(|file| {
                if std::fs::metadata(file.path()).map_err(|e| e.to_string())?.len() > 2 * 1024 * 1024 {
                    return Err("Choose a PNG or JPEG image under 2 MiB.".to_owned());
                }
                let bytes = std::fs::read(file.path()).map_err(|e| e.to_string())?;
                Ok(Attachment { name: file.file_name(), data: STANDARD.encode(bytes) })
            }).transpose();
            if tx.send(Event::Image(session, image)).is_ok() { ctx.request_repaint(); }
        });
    }

    pub(super) fn assistant_panel(&mut self, ui: &mut Ui) {
        let Some(session) = self.session.clone() else { return };
        if self.private_desktop_token().is_none() {
            return;
        }
        let chinese = self.chinese;
        let t = |en, zh| if chinese { zh } else { en };
        let mut action = None;
        let mut attach = false;
        let assistant = &mut self.assistant;
        let running = assistant.job.is_some() || assistant.waiting;
        ui.heading(t("AI Assistant", "AI 助手"));
        ui.label(&self.document_name);
        ui.add_space(8.0);
        chrome::section(ui, "assistant-connection", t("Connection", "连接"), true, |ui| {
            ui.label(t("Provider", "提供方"));
            chrome::combo_box("assistant-provider")
                .selected_text(provider_choice(&assistant.settings.provider, chinese)).show_ui(ui, |ui| {
                    for id in ["auto", "ollama", "openai", "anthropic", "gemini", "groq", "openrouter", "deepseek", "opencode"] {
                        if chrome::combo_option(ui, &mut assistant.settings.provider, id.into(), provider_choice(id, chinese)).changed() {
                            assistant.settings.model.clear();
                            assistant.models.clear();
                            assistant.key.clear();
                        }
                    }
                });
            ui.label(t("Model", "模型"));
            ui.add(egui::TextEdit::singleline(&mut assistant.settings.model)
                .hint_text(t("Provider default", "提供方默认模型")).desired_width(f32::INFINITY));
            if !assistant.models.is_empty() {
                chrome::combo_box("assistant-models").selected_text(t("Available models", "可用模型"))
                    .show_ui(ui, |ui| {
                        for model in &assistant.models {
                            chrome::combo_option(ui, &mut assistant.settings.model, model.clone(), model);
                        }
                    });
            }
            if matches!(assistant.settings.provider.as_str(), "auto" | "ollama") {
                ui.label(t("Server URL", "服务地址"));
                ui.add(egui::TextEdit::singleline(&mut assistant.settings.url).desired_width(f32::INFINITY));
            }
            ui.label(t("API key", "API 密钥"));
            ui.add(egui::TextEdit::singleline(&mut assistant.key).password(true).desired_width(f32::INFINITY)
                .hint_text(t("Use saved key or environment", "使用已存密钥或环境变量")));
            ui.add_enabled_ui(!running && assistant.loaded, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (label, request) in [(t("Test connection", "测试连接"), "test"),
                        (t("Models", "模型列表"), "models"), (t("Save", "保存配置"), "save")] {
                        if ui.button(label).clicked() { action = Some(request); }
                    }
                });
            });
        });
        ui.separator();
        ui.strong(t("Conversation", "对话"));
        egui::ScrollArea::vertical().id_salt("assistant-messages").stick_to_bottom(true)
            .max_height(220.0).show(ui, |ui| {
                for message in &assistant.messages {
                    ui.strong(if message.role == "user" { t("You", "你") } else { t("Assistant", "助手") });
                    ui.label(&message.text);
                    ui.separator();
                }
            });
        if let Some(notice) = &assistant.notice { ui.label(notice); }
        if running { ui.spinner(); }
        ui.label(t("Message", "消息"));
        let entry = ui.add(egui::TextEdit::multiline(&mut assistant.input).desired_width(f32::INFINITY)
            .desired_rows(2).char_limit(12000).return_key(egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, Key::Enter)));
        let enter = entry.has_focus() && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Enter));
        if let Some(name) = assistant.attachment.as_ref().map(|image| image.name.clone()) {
            ui.horizontal_wrapped(|ui| {
                ui.label(name);
                if ui.button(t("Remove", "移除")).clicked() { assistant.attachment = None; }
            });
        }
        ui.horizontal_wrapped(|ui| {
            attach = ui.add_enabled(!running && !assistant.picking, egui::Button::new(t("Attach image…", "附加图片…"))).clicked();
            let ready = assistant.loaded && !running && (!assistant.input.trim().is_empty() || assistant.attachment.is_some());
            if ui.add_enabled(ready, chrome::dialog_primary(t("Send", "发送"))).clicked() || (ready && enter) {
                action = Some("send");
            }
            if running && ui.button(t("Stop", "停止")).clicked() { action = Some("stop"); }
            if !assistant.loaded && !running && ui.button(t("Retry", "重试")).clicked() { action = Some("load"); }
        });
        if attach { self.choose_assistant_image(ui.ctx(), session.clone()); }
        if let Some(action) = action {
            let assistant = &mut self.assistant;
            assistant.notice = None;
            let mut body = json!({"action":action, "provider":assistant.settings.provider, "model":assistant.settings.model,
                "url":assistant.settings.url, "key":assistant.key});
            match action {
                "save" => assistant.key.clear(),
                "stop" => { assistant.epoch += 1; assistant.job = None; }
                "send" => {
                    assistant.messages.push(Message { role: "user", text: std::mem::take(&mut assistant.input) });
                    let start = assistant.messages.len().saturating_sub(20);
                    body["messages"] = json!(assistant.messages[start..]);
                    if let Some(image) = assistant.attachment.take() { body["attachment"] = json!(image); }
                }
                _ => {}
            }
            self.assistant_request(ui.ctx(), session, body);
        }
    }
}

#[test]
fn replacement_detaches_answers_and_image_pickers_before_the_panel_draws() {
    use crate::native::{Job, Projects};
    use crate::api::Update;
    let ctx = Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let mut app = Workbench::build(&cc, "native:".into()).unwrap();
    let projects = Projects::default();
    let a = projects.run(Job::New).unwrap();
    let session = a.session.clone();
    app.native = Some(projects.clone());
    app.apply_snapshot(a, Update::Opened, None);
    let tx = app.assistant.events.0.clone();
    app.assistant.input = "draft A".into();
    app.assistant.picking = true;
    app.assistant.waiting = true;
    tx.send(Event::Reply(session.clone(), 0, Err("old reply".into()))).unwrap();
    app.apply_snapshot(projects.run(Job::New).unwrap(), Update::Opened, None);
    assert!(app.assistant.input.is_empty() && !app.assistant.picking && !app.assistant.waiting);
    app.poll_assistant(&ctx);
    assert!(app.assistant.notice.is_none());
    app.apply_snapshot(projects.run(Job::Refresh(session.clone())).unwrap(), Update::Opened, None);
    assert!(tx.send(Event::Image(session.clone(), Err("late picker".into()))).is_err());
    app.assistant.picking = true;
    app.assistant.events.0.send(Event::Image(session, Err("current picker".into()))).unwrap();
    app.poll_assistant(&ctx);
    assert!(!app.assistant.picking);
    assert_eq!(app.assistant.notice.as_deref(), Some("current picker"));
}
