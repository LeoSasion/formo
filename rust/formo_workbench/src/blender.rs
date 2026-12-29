use std::{path::PathBuf, sync::mpsc, time::Duration};

use eframe::egui::{self, Align, Align2, Context, FontId, Layout, Rect, RichText, Ui, Vec2};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{Panel, Workbench};
use crate::{
    api,
    chrome,
};

#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Engine {
    #[default]
    Eevee,
    Cycles,
}

#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Ambience {
    #[default]
    Day,
    Night,
    Overcast,
}

#[derive(Deserialize)]
struct Light {
    name: String,
    kind: String,
    power: f64,
    on: bool,
}

#[derive(Deserialize)]
struct Config {
    renderer: Option<String>,
    available: bool,
    engine: Engine,
    quality: u8,
    width: u32,
    ground: bool,
    keep_blend: bool,
    ambience: Ambience,
    lights: Vec<Light>,
}

#[derive(Deserialize, Default)]
struct Status {
    state: String,
    progress: Option<f32>,
    error: Option<String>,
    #[serde(default)]
    blend: bool,
}

enum Reply {
    Config(Result<Config, String>),
    Status(Result<Status, String>),
    Preview(Result<egui::ColorImage, String>),
    Saved(Result<Option<PathBuf>, String>),
    Picked(Option<PathBuf>),
}

pub(super) struct Blender {
    session: Option<String>,
    config: Option<Config>,
    config_pending: bool,
    config_stale: bool,
    status: Status,
    status_pending: bool,
    next_poll: f64,
    image: Option<egui::TextureHandle>,
    image_pending: bool,
    viewing: bool,
    exporting: bool,
    notice: Option<String>,
    events: (
        mpsc::Sender<(String, Reply)>,
        mpsc::Receiver<(String, Reply)>,
    ),
}

impl Default for Blender {
    fn default() -> Self {
        Self {
            session: None,
            config: None,
            config_pending: false,
            config_stale: true,
            status: Status::default(),
            status_pending: false,
            next_poll: 0.0,
            image: None,
            image_pending: false,
            viewing: false,
            exporting: false,
            notice: None,
            events: mpsc::channel(),
        }
    }
}

impl Blender {
    fn send(&self, ctx: &Context) -> impl FnOnce(Reply) + Send + 'static {
        let tx = self.events.0.clone();
        let session = self.session.clone().unwrap_or_default();
        let ctx = ctx.clone();
        move |reply| {
            let _ = tx.send((session, reply));
            ctx.request_repaint();
        }
    }

    fn request<T: serde::de::DeserializeOwned>(
        &self,
        ctx: &Context,
        request: api::Request,
        reply: impl FnOnce(Result<T, String>) -> Reply + Send + 'static,
    ) {
        let send = self.send(ctx);
        api::fetch(request, move |bytes| {
            send(reply(bytes.and_then(super::delivery::decode)))
        });
    }

    fn running(&self) -> bool {
        self.status.state == "rendering"
    }

    pub(super) fn refresh_lights(&mut self, replaced: bool) {
        self.config_stale = true;
        if replaced {
            self.session = None;
        }
    }
}

impl Workbench {
    pub(super) fn poll_blender(&mut self, ctx: &Context) {
        let time = ctx.input(|input| input.time);
        if self.blender.session != self.session {
            self.blender = Blender {
                session: self.session.clone(),
                ..Blender::default()
            };
            if self.panel == Panel::Blender {
                self.blender_status(ctx, None);
            }
        }
        while let Ok((session, reply)) = self.blender.events.1.try_recv() {
            if self.blender.session.as_ref() != Some(&session) {
                continue;
            }
            match reply {
                Reply::Config(result) => {
                    self.blender.config_pending = false;
                    match result {
                        Ok(mut config) => {
                            if let Some(previous) = &self.blender.config {
                                config.engine = previous.engine;
                                config.quality = previous.quality;
                                config.width = previous.width;
                                config.ground = previous.ground;
                                config.keep_blend = previous.keep_blend;
                            }
                            self.blender.config = Some(config);
                            self.blender.notice = None;
                        }
                        Err(error) => self.blender.notice = Some(error),
                    }
                }
                Reply::Status(result) => {
                    self.blender.status_pending = false;
                    self.blender.next_poll = time + 0.5;
                    match result {
                        Ok(status) => {
                            if status.state == "failed" {
                                self.blender.notice = status
                                    .error
                                    .as_ref()
                                    .filter(|error| !error.is_empty())
                                    .cloned()
                                    .or_else(|| {
                                        Some(
                                            self.t(
                                                "Blender stopped without a complete image.",
                                                "Blender 未生成完整图像。",
                                            )
                                            .into(),
                                        )
                                    });
                            }
                            self.blender.status = status;
                        }
                        Err(error) => self.blender.notice = Some(error),
                    }
                }
                Reply::Preview(result) => {
                    self.blender.image_pending = false;
                    match result {
                        Ok(image) => {
                            self.blender.image = Some(ctx.load_texture(
                                "blender-render",
                                image,
                                egui::TextureOptions::LINEAR,
                            ));
                            self.blender.viewing = true;
                        }
                        Err(error) => self.blender.notice = Some(error),
                    }
                }
                Reply::Saved(result) => {
                    self.blender.exporting = false;
                    match result {
                        Ok(Some(path)) => {
                            self.blender.notice = Some(
                                path.file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned(),
                            )
                        }
                        Ok(None) => (),
                        Err(error) => self.blender.notice = Some(error),
                    }
                }
                Reply::Picked(path) => {
                    self.blender.config_pending = false;
                    if let Some(path) = path {
                        self.configure_blender(ctx, Some(path.to_string_lossy().into_owned()));
                    }
                }
            }
        }
        if self.blender.running() && !self.blender.status_pending {
            if time >= self.blender.next_poll {
                self.blender_status(ctx, None);
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64(self.blender.next_poll - time));
            }
        }
    }

    fn configure_blender(&mut self, ctx: &Context, path: Option<String>) {
        let Some(url) = self.session_url("blender-config") else {
            return;
        };
        self.blender.config_pending = true;
        self.blender.config_stale = false;
        let request = path.map_or_else(
            || api::Request::get(url.clone()),
            |path| api::json_request(url.clone(), json!({"path":path})),
        );
        self.blender.request(ctx, request, Reply::Config);
    }

    fn blender_status(&mut self, ctx: &Context, args: Option<serde_json::Value>) {
        let Some(url) = self.session_url("blender-render") else {
            return;
        };
        self.blender.status_pending = true;
        let request = args.map_or_else(
            || api::Request::get(url.clone()),
            |args| api::json_request(url.clone(), args),
        );
        self.blender.request(ctx, request, Reply::Status);
    }

    fn start_blender(&mut self, ctx: &Context) {
        let Some(config) = &self.blender.config else {
            return;
        };
        let camera = self.viewport.camera_pose();
        let aspect = camera.frame_aspect.unwrap_or(self.viewport.camera_aspect());
        let height = (config.width as f32 / aspect).round().clamp(64.0, 4096.0) as u32;
        let args = json!({
            "engine":config.engine, "quality":config.quality,
            "width":config.width, "height":height, "camera":camera,
            "ground":config.ground, "keep_blend":config.keep_blend
        });
        self.blender.image = None;
        self.blender.viewing = false;
        self.blender.notice = None;
        self.blender_status(ctx, Some(args));
    }

    fn blender_output(&mut self, ctx: &Context, kind: &'static str) {
        let Some(url) = self.session_url("blender-output") else {
            return;
        };
        if kind == "preview" {
            if self.blender.image.is_some() {
                self.blender.viewing = true;
            } else if !self.blender.image_pending {
                self.blender.image_pending = true;
                let send = self.blender.send(ctx);
                api::fetch(
                    api::Request::get(format!("{url}?kind=preview")),
                    move |result| {
                        send(Reply::Preview(
                            result.and_then(super::components::png_thumbnail),
                        ));
                    },
                );
            }
            return;
        }
        self.blender.exporting = true;
        let label = if kind == "blend" {
            "Blender project"
        } else {
            "PNG image"
        };
        let stem = crate::api::document_stem(&self.document_name);
        let protected = self.export_protected_paths();
        let name = format!("{stem}-render.{kind}");
        let send = self.blender.send(ctx);
        api::fetch(
            api::Request::get(format!("{url}?kind={kind}")),
            move |result| match result {
                Ok(bytes) => api::save_artifact(name, None, label, kind, bytes, protected, move |result| {
                    send(Reply::Saved(result))
                }),
                Err(error) => send(Reply::Saved(Err(error))),
            },
        );
    }

    pub(super) fn blender_panel(&mut self, ui: &mut Ui) {
        if self.blender.config_stale && !self.blender.config_pending && !self.busy {
            self.configure_blender(ui.ctx(), None);
            if self.blender.status.state.is_empty() && !self.blender.status_pending {
                self.blender_status(ui.ctx(), None);
            }
        }
        self.panel_heading(ui, self.t("Blender render", "Blender 渲染"));
        ui.label(RichText::new(&self.document_name).color(chrome::colors(ui).muted).size(14.0));
        let mut choose = false;
        let mut visibility = None;
        let mut save = None;
        let mut ambience = None;
        let mut view = false;
        let mut back = false;
        let chinese = self.chinese;
        let t = |en, zh| if chinese { zh } else { en };
        let running = self.blender.running() || self.blender.status_pending;
        if let Some(config) = self.blender.config.as_mut() {
            let renderer = config.renderer.as_deref().unwrap_or(t(
                "Blender is not installed or selected.",
                "未找到 Blender。",
            ));
            ui.label(RichText::new(t("Renderer", "渲染器")).strong());
            ui.add(egui::Label::new(renderer).truncate())
                .on_hover_text(renderer);
            choose = ui
                .add_enabled(
                    !running && !self.blender.config_pending,
                    egui::Button::new(t("Choose Blender…", "选择 Blender…")),
                )
                .clicked();
            ui.separator();
            ui.label(RichText::new(t("Render settings", "渲染设置")).strong());
            ui.add_enabled_ui(!running, |ui| {
                super::inspector::field_row(ui, t("Engine", "引擎"), |ui| {
                    let options = [(Engine::Eevee, "EEVEE"), (Engine::Cycles, "Cycles")];
                    let label = if config.engine == Engine::Cycles {
                        "Cycles"
                    } else {
                        "EEVEE"
                    };
                    chrome::combo_box("blender-engine")
                        .width(ui.available_width())
                        .selected_text(label)
                        .show_ui(ui, |ui| {
                            for (engine, label) in options {
                                chrome::combo_option(ui, &mut config.engine, engine, label);
                            }
                        });
                });
                super::inspector::field_row(ui, t("Quality", "质量"), |ui| {
                    let quality = [t("Draft", "草稿"), t("Medium", "中"), t("High", "高")];
                    chrome::combo_box("blender-quality")
                        .width(ui.available_width())
                        .selected_text(quality[usize::from(config.quality.min(2))])
                        .show_ui(ui, |ui| {
                            for (index, quality) in quality.into_iter().enumerate() {
                                chrome::combo_option(ui, &mut config.quality, index as u8, quality);
                            }
                        });
                });
                super::inspector::field_row(ui, t("Output width", "输出宽度"), |ui| {
                    ui.add(
                        egui::DragValue::new(&mut config.width)
                            .range(64..=4096)
                            .suffix(" px"),
                    );
                });
                ui.checkbox(
                    &mut config.keep_blend,
                    t("Keep .blend file", "保留 .blend 文件"),
                );
            });
            ui.separator();
            ui.label(RichText::new(t("Environment", "环境")).strong());
            ui.add_enabled_ui(!running && !self.busy, |ui| {
                super::inspector::field_row(ui, t("Lighting", "光照"), |ui| {
                    let mut selected = config.ambience;
                    let options = [
                        (Ambience::Day, t("Sunlight", "日光")),
                        (Ambience::Overcast, t("Overcast", "阴天")),
                        (Ambience::Night, t("Night", "夜间")),
                    ];
                    let label = options
                        .iter()
                        .find(|(choice, _)| *choice == selected)
                        .unwrap()
                        .1;
                    chrome::combo_box("blender-ambience")
                        .width(ui.available_width())
                        .selected_text(label)
                        .show_ui(ui, |ui| {
                            for (choice, label) in options {
                                chrome::combo_option(ui, &mut selected, choice, label);
                            }
                        });
                    if selected != config.ambience {
                        config.ambience = selected;
                        ambience = Some(selected);
                    }
                });
                ui.checkbox(
                    &mut config.ground,
                    t("Ground receives shadows", "地面接收阴影"),
                );
                for (index, light) in config.lights.iter_mut().enumerate() {
                    let name = if light.name.is_empty() {
                        if light.kind == "spot" {
                            t("Spot light", "聚光灯")
                        } else {
                            t("Point light", "点光源")
                        }
                    } else {
                        &light.name
                    };
                    if ui
                        .checkbox(&mut light.on, format!("{name} · {} W", light.power.round()))
                        .changed()
                    {
                        visibility = Some((index, light.on));
                    }
                }
            });
        } else if self.blender.config_pending {
            ui.spinner();
        }
        ui.separator();
        ui.label(RichText::new(t("Result", "结果")).strong());
        match self.blender.status.state.as_str() {
            "complete" => {
                let (row, rect) =
                    super::inspector::collection_row(ui, &self.document_name, true, 82.0, false);
                super::inspector::row_text(ui, rect, &self.document_name, 10.0, chrome::colors(ui).ink);
                ui.painter().text(
                    rect.right_center() - Vec2::new(6.0, 0.0),
                    Align2::RIGHT_CENTER,
                    t("Complete", "完成"),
                    FontId::proportional(13.0),
                    chrome::colors(ui).muted,
                );
                view = row.clicked();
                ui.horizontal_wrapped(|ui| {
                    if self.blender.viewing {
                        back = ui.button(t("Back to model", "返回模型")).clicked();
                    } else {
                        view |= ui
                            .add_enabled(
                                !self.blender.image_pending,
                                egui::Button::new(t("View image", "查看图像")),
                            )
                            .clicked();
                    }
                    if ui
                        .add_enabled(
                            !self.blender.exporting,
                            egui::Button::new(t("Save image as…", "图像另存为…")),
                        )
                        .clicked()
                    {
                        save = Some("png");
                    }
                    if self.blender.status.blend
                        && ui
                            .add_enabled(
                                !self.blender.exporting,
                                egui::Button::new(t("Save .blend…", "保存 .blend…")),
                            )
                            .clicked()
                    {
                        save = Some("blend");
                    }
                });
            }
            "rendering" => {
                if let Some(progress) = self.blender.status.progress {
                    ui.add(egui::ProgressBar::new(progress).show_percentage());
                } else {
                    ui.spinner();
                }
            }
            "cancelled" => {
                ui.label(t("Render cancelled.", "渲染已取消。"));
            }
            _ => (),
        }
        if let Some(notice) = &self.blender.notice {
            ui.label(RichText::new(notice).color(chrome::colors(ui).muted));
        }
        if choose {
            self.blender.config_pending = true;
            let send = self.blender.send(ui.ctx());
            api::pick_blender_path(move |path| send(Reply::Picked(path)));
        }
        if let Some(ambience) = ambience {
            self.edit(
                ui.ctx(),
                json!({"op":"blender_lighting", "ambience":ambience}),
            );
        } else if let Some((index, on)) = visibility {
            self.edit(
                ui.ctx(),
                json!({"op":"blender_lighting", "light":index, "on":on}),
            );
        }
        if view {
            self.blender_output(ui.ctx(), "preview");
        }
        if let Some(output) = save {
            self.blender_output(ui.ctx(), output);
        }
        if back {
            self.blender.viewing = false;
        }
    }

    pub(super) fn blender_footer(&mut self, ui: &mut Ui) {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let running = self.blender.running();
            let enabled = !self.blender.status_pending
                && !self.busy
                && (running
                    || self
                        .blender
                        .config
                        .as_ref()
                        .is_some_and(|config| config.available));
            let label = if running {
                self.t("Cancel render", "取消渲染")
            } else {
                self.t("Render", "渲染")
            };
            if ui
                .add_enabled(enabled, chrome::dialog_primary(label))
                .clicked()
            {
                if running {
                    self.blender_status(ui.ctx(), Some(json!({"cancel":true})));
                } else {
                    self.start_blender(ui.ctx());
                }
            }
        });
    }

    pub(super) fn blender_canvas(&self, ui: &mut Ui) -> bool {
        if self.panel != Panel::Blender || !self.blender.viewing {
            return false;
        }
        let Some(image) = &self.blender.image else {
            return false;
        };
        let (rect, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
        ui.painter().rect_filled(rect, 0, chrome::colors(ui).panel);
        let source = image.size_vec2();
        let scale = (rect.width() / source.x).min(rect.height() / source.y);
        ui.painter().image(
            image.id(),
            Rect::from_center_size(rect.center(), source * scale),
            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        true
    }

    pub(super) fn close_blender_preview(&mut self) -> bool {
        if self.panel == Panel::Blender && self.blender.viewing {
            self.blender.viewing = false;
            return true;
        }
        false
    }
}
