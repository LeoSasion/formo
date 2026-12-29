use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
};

use eframe::egui::{self, Align, Color32, Context, Layout, RichText, TextureHandle, Ui, Vec2};
use serde_json::json;

use super::{Workbench, imports::Unit};
use crate::{
    api::{self, Request, SavedRender},
    chrome,
    viewport::{CaptureFrame, CaptureSource},
};

#[cfg(not(target_arch = "wasm32"))]
#[path = "delivery_mkv.rs"]
mod mkv;
#[path = "delivery_video.rs"]
mod video;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ExportKind {
    Image,
    Model,
    Video,
}

impl ExportKind {
    pub fn file(self) -> (&'static str, &'static str) {
        match self {
            Self::Image => ("PNG image", "png"),
            Self::Model => ("glTF binary model", "glb"),
            Self::Video => ("Matroska video", "mkv"),
        }
    }
}

enum DeliveryEvent {
    Scene(u64, Result<CaptureSource, String>),
    Preview(u64, Result<CaptureFrame, String>),
    File(
        (&'static str, &'static str),
        String,
        Result<Vec<u8>, String>,
    ),
    #[cfg(not(target_arch = "wasm32"))]
    StlUnit(Unit),
    Saved(Result<Option<PathBuf>, String>),
    #[cfg(not(target_arch = "wasm32"))]
    Video(video::VideoEvent),
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum ModelFormat {
    #[default]
    Glb,
    Obj,
    Dae,
    Stl,
}

impl ModelFormat {
    fn name(self) -> &'static str {
        match self {
            Self::Glb => "GLB",
            Self::Obj => "OBJ",
            Self::Dae => "DAE",
            Self::Stl => "STL",
        }
    }

    fn file(self) -> (&'static str, &'static str) {
        match self {
            Self::Glb => ExportKind::Model.file(),
            Self::Obj => ("OBJ model and sidecar files", "zip"),
            Self::Dae => ("COLLADA model and textures", "zip"),
            Self::Stl => ("STL mesh", "stl"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct PreviewOptions {
    size: [u32; 2],
    transparent: bool,
    selection: bool,
    materials: bool,
}

struct ExportDialog {
    binding: Option<(String, String)>,
    kind: ExportKind,
    name: String,
    current: CaptureSource,
    selected: Option<CaptureSource>,
    saved_source: Option<CaptureSource>,
    saved_id: Option<String>,
    source_ticket: u64,
    preview_ticket: u64,
    previous: Option<PreviewOptions>,
    texture: Option<TextureHandle>,
    error: Option<String>,
    options: PreviewOptions,
    fps: u32,
    movie: bool,
    first_frame: bool,
    model_format: ModelFormat,
    stl_unit: Unit,
}

impl ExportDialog {
    fn source(&self) -> Option<&CaptureSource> {
        if self.options.selection {
            self.selected.as_ref()
        } else if self.saved_id.is_some() {
            self.saved_source.as_ref()
        } else {
            Some(&self.current)
        }
    }
}

pub(super) struct Delivery {
    channel: (Sender<DeliveryEvent>, Receiver<DeliveryEvent>),
    dialog: Option<ExportDialog>,
    ticket: u64,
    pub busy: bool,
    pub notice: Option<String>,
    pub video_available: bool,
    stl_unit: Unit,
    #[cfg(not(target_arch = "wasm32"))]
    video_probe_sent: bool,
    #[cfg(not(target_arch = "wasm32"))]
    video: Option<video::VideoExport>,
}

impl Default for Delivery {
    fn default() -> Self {
        Self {
            channel: mpsc::channel(),
            dialog: None,
            ticket: 0,
            busy: false,
            notice: None,
            video_available: false,
            stl_unit: Unit::Mm,
            #[cfg(not(target_arch = "wasm32"))]
            video_probe_sent: false,
            #[cfg(not(target_arch = "wasm32"))]
            video: None,
        }
    }
}

impl Delivery {
    #[cfg(all(feature = "qa-benchmark", not(target_arch = "wasm32")))]
    pub(super) fn replay_sequence(&mut self, name: &str) -> Result<bool, String> {
        let d = self.dialog.as_mut().ok_or("missing sequence dialog")?;
        if let Some(error) = d.error.as_ref() {
            return Err(error.clone());
        }
        if d.kind != ExportKind::Video || d.binding.is_none() {
            return Err("not a native export".into());
        }
        d.name = name.into();
        d.fps = 24;
        d.options.size = [320, 180];
        d.movie = name == "SceneMovie";
        d.options.transparent = !d.movie;
        Ok(d.saved_source.is_some() && d.texture.is_some() && d.previous == Some(d.options))
    }

    pub fn modal(&self) -> bool {
        self.dialog.is_some() || self.video_active()
    }

    fn ticket(&mut self) -> u64 {
        self.ticket += 1;
        self.ticket
    }

    fn send(&self, ctx: &Context) -> impl Fn(DeliveryEvent) + Send + 'static {
        let tx = self.channel.0.clone();
        let ctx = ctx.clone();
        move |event| {
            if tx.send(event).is_ok() {
                ctx.request_repaint();
            }
        }
    }
}

impl Workbench {
    pub(super) fn open_delivery(&mut self, kind: ExportKind, _ctx: &Context) {
        let current = self.viewport.capture_source();
        let selected = (kind == ExportKind::Model && !self.selected.is_empty())
            .then(|| current.frame_selection(&self.selected))
            .flatten();
        self.delivery.notice = None;
        let sequence = self.is_native() && kind == ExportKind::Video;
        let binding = sequence
            .then(|| {
                self.session
                    .clone()
                    .zip(self.modeling.revision().map(str::to_owned))
            })
            .flatten();
        self.delivery.dialog = Some(ExportDialog {
            binding,
            kind,
            current,
            selected,
            name: if kind == ExportKind::Video && self.is_native() {
                crate::api::document_stem(&self.document_name).to_owned()
            } else {
                format!(
                    "{}.{}",
                    crate::api::document_stem(&self.document_name),
                    kind.file().1
                )
            },
            saved_source: None,
            saved_id: None,
            source_ticket: 0,
            preview_ticket: 0,
            previous: None,
            texture: None,
            error: None,
            options: PreviewOptions {
                size: if kind == ExportKind::Video {
                    [1280, 720]
                } else {
                    [1920, 1080]
                },
                transparent: false,
                selection: false,
                materials: true,
            },
            fps: 30,
            movie: false,
            first_frame: true,
            model_format: ModelFormat::Glb,
            stl_unit: self.delivery.stl_unit,
        });
        #[cfg(not(target_arch = "wasm32"))]
        if sequence {
            self.presentation.stop();
            self.sequence_preview(_ctx);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if kind == ExportKind::Model
            && let Some(url) = self.session_url("exchange-preferences")
        {
            #[derive(serde::Deserialize)]
            struct Settings {
                stl_unit: Unit,
            }
            let send = self.delivery.send(_ctx);
            api::fetch(api::Request::get(url), move |result| {
                if let Ok(settings) = result.and_then(decode::<Settings>) {
                    send(DeliveryEvent::StlUnit(settings.stl_unit));
                }
            });
        }
    }

    pub(super) fn delivery_received(&mut self, ctx: &Context) {
        while let Ok(event) = self.delivery.channel.1.try_recv() {
            match event {
                #[cfg(not(target_arch = "wasm32"))]
                DeliveryEvent::Video(event) => self.video_received(ctx, event),
                DeliveryEvent::Scene(ticket, result) => {
                    if let Some(dialog) = self
                        .delivery
                        .dialog
                        .as_mut()
                        .filter(|dialog| dialog.source_ticket == ticket)
                    {
                        dialog.previous = None;
                        match result {
                            Ok(source) => dialog.saved_source = Some(source),
                            Err(error) => dialog.error = Some(error),
                        }
                    }
                }
                DeliveryEvent::Preview(ticket, result) => {
                    if let Some(dialog) = self
                        .delivery
                        .dialog
                        .as_mut()
                        .filter(|dialog| dialog.preview_ticket == ticket)
                    {
                        match result {
                            Ok(frame) => {
                                let [width, height] = frame.size.map(|value| value as usize);
                                let image = egui::ColorImage::from_rgba_unmultiplied(
                                    [width, height],
                                    &frame.rgba,
                                );
                                dialog.texture = Some(ctx.load_texture(
                                    "export preview",
                                    image,
                                    egui::TextureOptions::LINEAR,
                                ));
                            }
                            Err(error) => dialog.error = Some(error),
                        }
                    }
                }
                DeliveryEvent::File(format, name, result) => {
                    self.save_delivery_result(ctx, format, name, result)
                }
                #[cfg(not(target_arch = "wasm32"))]
                DeliveryEvent::StlUnit(unit) => {
                    let previous = self.delivery.stl_unit;
                    self.delivery.stl_unit = unit;
                    if let Some(dialog) = self.delivery.dialog.as_mut()
                        && dialog.kind == ExportKind::Model
                        && dialog.stl_unit == previous
                    {
                        dialog.stl_unit = unit;
                    }
                }
                DeliveryEvent::Saved(result) => {
                    self.delivery.busy = false;
                    match result {
                        Ok(Some(path)) => {
                            let name = path.file_name().unwrap_or_default().to_string_lossy();
                            self.delivery.notice =
                                Some(format!("{} {name}", self.t("Exported", "已导出")));
                        }
                        Ok(None) => {}
                        Err(error) => self.error = Some(error),
                    }
                }
            }
        }
    }

    fn save_delivery_result(
        &mut self,
        ctx: &Context,
        format: (&'static str, &'static str),
        name: String,
        result: Result<Vec<u8>, String>,
    ) {
        match result {
            Ok(bytes) => {
                let (label, extension) = format;
                let send = self.delivery.send(ctx);
                api::save_artifact(name, None, label, extension, bytes, self.export_protected_paths(), move |result| {
                    send(DeliveryEvent::Saved(result));
                });
            }
            Err(error) => {
                self.delivery.busy = false;
                self.error = Some(error);
            }
        }
    }

    pub(super) fn delivery_dialog(&mut self, ctx: &Context) {
        self.video_progress(ctx);
        let Some(mut dialog) = self.delivery.dialog.take() else {
            return;
        };
        if let Some((session, rev)) = &dialog.binding
            && (self.session.as_ref() != Some(session)
                || self.modeling.revision() != Some(rev.as_str()))
        {
            self.viewport.clear_capture_scene();
            return;
        }
        let (title, format, submit) = match dialog.kind {
            ExportKind::Image => (
                self.t("Export Image", "导出图像"),
                "PNG",
                self.t("Export PNG", "导出 PNG"),
            ),
            ExportKind::Model => (
                self.t("Export 3D Model", "导出 3D 模型"),
                dialog.model_format.name(),
                if dialog.model_format == ModelFormat::Glb {
                    self.t("Export GLB", "导出 GLB")
                } else {
                    self.t("Export Model", "导出模型")
                },
            ),
            ExportKind::Video if self.is_native() => (
                self.t("Export Scene Animation", "导出场景动画"),
                if dialog.movie {
                    "MKV"
                } else {
                    self.t("PNG sequence", "PNG 序列")
                },
                self.t("Choose Folder…", "选择文件夹…"),
            ),
            ExportKind::Video => (
                self.t("Export Scene Animation", "导出场景动画"),
                "MKV",
                self.t("Export Video", "导出视频"),
            ),
        };
        let width = chrome::dialog_width(ctx, 852.0);
        let mut apply = false;
        let mut cancel = false;
        let before_id = dialog.saved_id.clone();
        let response = chrome::modal(ctx, "delivery", |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.heading(title);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    cancel |= self
                        .icon_button(ui, "window_close", self.t("Close", "关闭"), true)
                        .clicked();
                });
            });
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(14.0);
            if width >= 662.0 {
                let preview_width = width - 302.0;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 26.0;
                    ui.allocate_ui_with_layout(
                        Vec2::new(preview_width, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_min_width(preview_width);
                            self.delivery_preview(ui, &dialog, preview_width);
                        },
                    );
                    ui.allocate_ui_with_layout(
                        Vec2::new(255.0, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| self.delivery_fields(ui, &mut dialog, format),
                    );
                });
            } else {
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 170.0).max(160.0))
                    .show(ui, |ui| {
                        self.delivery_preview(ui, &dialog, (width - 12.0).max(1.0));
                        ui.add_space(10.0);
                        self.delivery_fields(ui, &mut dialog, format);
                    });
            }
            if let Some(error) = &dialog.error {
                ui.label(RichText::new(error).color(chrome::colors(ui).marker));
            }
            chrome::dialog_footer(ui, |ui| {
                let ready = dialog.source().is_some()
                    && (dialog.binding.is_none()
                        || dialog.error.is_none() && dialog.texture.is_some())
                    && !self.delivery.busy
                    && (dialog.kind != ExportKind::Video
                        || (self.is_native() || self.delivery.video_available)
                            && dialog.video_size_valid());
                let button = chrome::dialog_primary(submit).min_size(Vec2::new(128.0, 40.0));
                apply |= ui.add_enabled(ready, button).clicked();
                cancel |= ui
                    .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                    .clicked();
                let editing_text = ctx
                    .memory(|memory| memory.focused())
                    .is_some_and(|id| egui::TextEdit::load_state(ctx, id).is_some());
                if ready && !dialog.first_frame && !editing_text && !egui::Popup::is_any_open(ctx) {
                    apply |= ctx.input_mut(|input| {
                        input.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                    });
                }
            });
        });
        dialog.first_frame = false;
        if cancel || response.should_close() {
            self.viewport.clear_capture_scene();
            return;
        }
        if dialog.saved_id != before_id {
            dialog.saved_source = None;
            dialog.texture = None;
            dialog.error = None;
            dialog.previous = None;
            dialog.source_ticket = self.delivery.ticket();
            if let Some(id) = &dialog.saved_id
                && let Some(url) =
                    self.session_url(&format!("render-scene?view={}", urlencoding::encode(id)))
            {
                let ticket = dialog.source_ticket;
                let send = self.delivery.send(ctx);
                let display = dialog.current.display;
                #[cfg(windows)]
                let photo = self
                    .views
                    .iter()
                    .find(|view| &view.id == id)
                    .filter(|_| dialog.kind == ExportKind::Image)
                    .and_then(|view| view.photo.clone())
                    .zip(
                        self.session_url(&format!("photo-image?view={}", urlencoding::encode(id))),
                    );
                #[cfg(windows)]
                let photo_context = ctx.clone();
                api::fetch(Request::get(url), move |result| {
                    let source = result
                        .and_then(decode::<SavedRender>)
                        .map(|render| CaptureSource::saved(render.mesh, render.camera, display));
                    #[cfg(windows)]
                    if let (Some((photo, url)), Ok(source)) = (photo, &source) {
                        let source = source.clone();
                        api::fetch(Request::get(url), move |bytes| {
                            let matched = bytes
                                .and_then(|bytes| photo.backdrop(&photo_context, &bytes))
                                .map(|photo| source.with_photo(photo));
                            send(DeliveryEvent::Scene(ticket, matched));
                        });
                        return;
                    }
                    send(DeliveryEvent::Scene(ticket, source));
                });
            }
        }
        if apply && dialog.source().is_some() {
            self.export_delivery(ctx, dialog);
            self.viewport.clear_capture_scene();
            return;
        }
        if dialog.previous != Some(dialog.options)
            && let Some(mut source) = dialog.source().cloned()
        {
            dialog.previous = Some(dialog.options);
            dialog.preview_ticket = self.delivery.ticket();
            dialog.texture = None;
            let transparent = dialog.options.transparent;
            if transparent && dialog.binding.is_some() {
                source.hide_construction_grid();
            }
            let framing = dialog.options.size;
            let max = 520.0 / framing[0] as f32;
            let scale = max.min(310.0 / framing[1] as f32).min(1.0);
            let size = framing.map(|n| ((n as f32 * scale).round() as u32).max(1));
            if !dialog.options.materials {
                source.display.monochrome = true;
            }
            let ticket = dialog.preview_ticket;
            let send = self.delivery.send(ctx);
            self.viewport.capture_target().render(
                &source,
                size,
                framing,
                transparent,
                move |result| {
                    send(DeliveryEvent::Preview(ticket, result));
                },
            );
        }
        self.delivery.dialog = Some(dialog);
    }

    fn delivery_preview(&self, ui: &mut Ui, dialog: &ExportDialog, width: f32) {
        ui.label(RichText::new(self.t("Preview", "预览")).strong().size(18.0));
        ui.add_space(6.0);
        let [width_px, height_px] = dialog.options.size;
        let max_height = (ui.ctx().content_rect().height() * 0.36).clamp(120.0, 320.0);
        let ratio = width_px as f32 / height_px as f32;
        let height = (width / ratio).min(max_height);
        let size = Vec2::new(width.min(height * ratio), height);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        if dialog.options.transparent {
            let step = 12.0;
            let painter = ui.painter().with_clip_rect(rect);
            for y in 0..(size.y / step).ceil() as u32 {
                for x in 0..(size.x / step).ceil() as u32 {
                    painter.rect_filled(
                        egui::Rect::from_min_size(
                            rect.min + Vec2::new(x as f32 * step, y as f32 * step),
                            Vec2::splat(step),
                        ),
                        0,
                        if (x + y) % 2 == 0 { chrome::colors(ui).paper } else { chrome::colors(ui).line },
                    );
                }
            }
        } else {
            ui.painter().rect_filled(rect, 0, crate::chrome::CANVAS);
        }
        if let Some(texture) = &dialog.texture {
            egui::Image::new(texture).paint_at(ui, rect);
        } else if dialog.error.is_none() {
            ui.put(
                egui::Rect::from_center_size(rect.center(), Vec2::splat(24.0)),
                egui::Spinner::new(),
            );
        }
    }

    fn delivery_fields(&self, ui: &mut Ui, dialog: &mut ExportDialog, format: &str) {
        ui.spacing_mut().item_spacing.y = 12.0;
        ui.visuals_mut().widgets.inactive.bg_stroke =
            egui::Stroke::new(1.0_f32, Color32::from_gray(155));
        egui::Grid::new("delivery fields")
            .min_col_width(80.0)
            .spacing([12.0, 12.0])
            .show(ui, |ui| {
                ui.label(self.t("Format", "格式"));
                if dialog.kind == ExportKind::Video && self.is_native() {
                    chrome::combo_box("native animation format")
                        .width(160.)
                        .selected_text(format)
                        .show_ui(ui, |ui| {
                            chrome::combo_option(
                                ui,
                                &mut dialog.movie,
                                false,
                                self.t("PNG sequence", "PNG 序列"),
                            );
                            chrome::combo_option(ui, &mut dialog.movie, true, "MKV · Motion JPEG");
                        });
                    if dialog.movie {
                        dialog.options.transparent = false;
                    }
                } else if dialog.kind == ExportKind::Model && !cfg!(target_arch = "wasm32") {
                    let before = dialog.model_format;
                    chrome::combo_box("model export format")
                        .width(160.0)
                        .selected_text(format)
                        .show_ui(ui, |ui| {
                            for (kind, label) in [
                                (ModelFormat::Glb, "GLB"),
                                (ModelFormat::Obj, "OBJ · ZIP"),
                                (ModelFormat::Dae, "DAE · ZIP"),
                                (ModelFormat::Stl, "STL"),
                            ] {
                                chrome::combo_option(ui, &mut dialog.model_format, kind, label);
                            }
                        });
                    if dialog.model_format != before {
                        dialog.name = std::path::Path::new(&dialog.name)
                            .with_extension(dialog.model_format.file().1)
                            .to_string_lossy()
                            .into_owned();
                        dialog.options.materials = dialog.model_format != ModelFormat::Stl;
                    }
                } else {
                    ui.label(format);
                }
                ui.end_row();
                if dialog.kind == ExportKind::Image {
                    ui.label(self.t("Source", "来源"));
                    let current = self.t("Current View", "当前视图");
                    let selected = self
                        .views
                        .iter()
                        .find(|view| Some(&view.id) == dialog.saved_id.as_ref())
                        .map_or(current, |view| &view.name);
                    chrome::combo_box("image source")
                        .width(160.0)
                        .selected_text(selected)
                        .show_ui(ui, |ui| {
                            chrome::combo_option(ui, &mut dialog.saved_id, None, current);
                            for view in &self.views {
                                if view.camera.is_some() {
                                    chrome::combo_option(
                                        ui,
                                        &mut dialog.saved_id,
                                        Some(view.id.clone()),
                                        &view.name,
                                    );
                                }
                            }
                        });
                    ui.end_row();
                }
                match dialog.kind {
                    ExportKind::Image | ExportKind::Video => {
                        for (index, label) in [self.t("Width", "宽度"), self.t("Height", "高度")]
                            .into_iter()
                            .enumerate()
                        {
                            ui.label(label);
                            ui.add_sized(
                                [160.0, 34.0],
                                egui::DragValue::new(&mut dialog.options.size[index])
                                    .range(16..=4096)
                                    .suffix(" px"),
                            );
                            ui.end_row();
                        }
                        if dialog.kind == ExportKind::Video {
                            ui.label(self.t("Frame Rate", "帧率"));
                            chrome::combo_box("video fps")
                                .selected_text(format!("{} fps", dialog.fps))
                                .show_ui(ui, |ui| {
                                    for rate in [24, 25, 30, 60] {
                                        chrome::combo_option(
                                            ui,
                                            &mut dialog.fps,
                                            rate,
                                            format!("{rate} fps"),
                                        );
                                    }
                                });
                            ui.end_row();
                        }
                    }
                    ExportKind::Model => {
                        ui.label(self.t("Scope", "范围"));
                        ui.vertical(|ui| {
                            for (selected, label) in [
                                (false, self.t("Entire Model", "整个模型")),
                                (true, self.t("Current Selection", "当前选区")),
                            ] {
                                if Self::scope_button(
                                    ui,
                                    label,
                                    dialog.options.selection == selected,
                                    !selected || dialog.selected.is_some(),
                                ) {
                                    dialog.options.selection = selected;
                                }
                            }
                        });
                        ui.end_row();
                    }
                }
            });
        if dialog.kind == ExportKind::Image || dialog.kind == ExportKind::Video && self.is_native()
        {
            if dialog.kind == ExportKind::Video {
                ui.label(if dialog.movie {
                    self.t("File name (.mkv)", "文件名 (.mkv)")
                } else {
                    self.t("Frame folder", "序列文件夹")
                });
                ui.add(
                    chrome::dialog_input(egui::TextEdit::singleline(&mut dialog.name))
                        .desired_width(230.),
                );
                let note = if dialog.movie {
                    self.t("Saved scenes without annotations or audio. Motion JPEG files can be large.",
                        "按保存顺序导出场景，不含标注与音轨。Motion JPEG 文件较大。")
                } else {
                    self.t("Saved scenes in order, without annotations. Use a new folder name. Completed frames remain if cancelled.",
                        "按保存顺序导出场景，不含标注。请使用新文件夹名。取消后保留已完成帧。")
                };
                ui.label(RichText::new(note).size(13.0));
                if !dialog.video_size_valid() {
                    ui.label(self.t(
                        "Use even dimensions up to 8.29 megapixels.",
                        "宽高须为偶数，总像素不超过 829 万。",
                    ));
                }
            }
            if dialog.movie {
                return;
            }
            ui.checkbox(
                &mut dialog.options.transparent,
                self.t("Transparent Background", "透明背景"),
            );
        } else if dialog.kind == ExportKind::Model {
            if dialog.model_format == ModelFormat::Glb {
                ui.checkbox(
                    &mut dialog.options.materials,
                    self.t("Include Materials and Textures", "包含材质和贴图"),
                );
            } else if dialog.model_format == ModelFormat::Stl {
                ui.label(self.t("STL file unit", "STL 文件单位"));
                chrome::combo_box("stl output unit")
                    .width(160.0)
                    .selected_text(dialog.stl_unit.label(self))
                    .show_ui(ui, |ui| {
                        for unit in Unit::ALL {
                            chrome::combo_option(ui, &mut dialog.stl_unit, unit, unit.label(self));
                        }
                    });
            } else {
                ui.label(self.t(
                    "The ZIP contains the model and its companion files.",
                    "ZIP 包含模型和随附文件。",
                ));
            }
            ui.horizontal(|ui| {
                ui.add_sized(
                    [81.0, 28.0],
                    egui::Label::new(self.t("File Name", "文件名")).halign(Align::Min),
                );
                ui.add(
                    chrome::dialog_input(egui::TextEdit::singleline(&mut dialog.name))
                        .desired_width(160.0),
                );
            });
        } else if !dialog.video_size_valid() {
            ui.label(self.t(
                "Use even dimensions, up to 8.29 million pixels.",
                "宽高须为偶数，总像素不超过 829 万。",
            ));
        }
    }

    fn scope_button(ui: &mut Ui, label: &str, selected: bool, enabled: bool) -> bool {
        let response = ui.add_enabled(
            enabled,
            egui::Button::new(label)
                .selected(selected)
                .frame(selected)
                .fill(if selected {
                    chrome::colors(ui).active
                } else {
                    Color32::TRANSPARENT
                })
                .stroke(egui::Stroke::NONE)
                .min_size(Vec2::new(162.0, 28.0)),
        );
        if selected {
            ui.painter().vline(
                response.rect.left() + 1.0,
                response.rect.y_range(),
                egui::Stroke::new(2.0_f32, chrome::colors(ui).marker),
            );
        }
        response.clicked()
    }

    fn export_delivery(&mut self, ctx: &Context, dialog: ExportDialog) {
        let kind = dialog.kind;
        let format = if kind == ExportKind::Model {
            dialog.model_format.file()
        } else {
            kind.file()
        };
        let extension = format.1;
        let stem = dialog
            .name
            .trim()
            .trim_end_matches(&format!(".{extension}"));
        let name = format!(
            "{}.{extension}",
            if stem.is_empty() { "FORMO" } else { stem }
        );
        let name = name.replace(['/', '\\', ':'], "_");
        self.delivery.busy = true;
        match kind {
            ExportKind::Image => {
                let size = dialog.options.size;
                let source = dialog.source().expect("Ready image capture");
                let send = self.delivery.send(ctx);
                self.viewport.capture_target().render(
                    source,
                    size,
                    size,
                    dialog.options.transparent,
                    move |result| {
                        send(DeliveryEvent::File(
                            format,
                            name,
                            result.and_then(|frame| frame.png()),
                        ));
                    },
                );
            }
            ExportKind::Model => {
                let glb = dialog.model_format == ModelFormat::Glb;
                if let Some(url) = self.session_url(if glb { "export-glb" } else { "export-model" })
                {
                    let ids = dialog.options.selection.then_some(&self.selected);
                    let paint = dialog.options.materials;
                    if dialog.model_format == ModelFormat::Stl {
                        self.delivery.stl_unit = dialog.stl_unit;
                    }
                    let payload = if glb {
                        json!({"ids":ids, "materials":paint, "textures":paint})
                    } else {
                        json!({"ids":ids, "unit":dialog.stl_unit, "format":dialog.model_format.name().to_ascii_lowercase()})
                    };
                    let send = self.delivery.send(ctx);
                    api::fetch(api::json_request(url, payload), move |result| {
                        send(DeliveryEvent::File(format, name, result));
                    });
                }
            }
            ExportKind::Video => {
                #[cfg(not(target_arch = "wasm32"))]
                if self.is_native() {
                    self.start_sequence(ctx, &dialog);
                    return;
                }
                self.start_video_export(ctx, name, dialog.options.size, dialog.fps)
            }
        }
    }

    pub(super) fn export_status(&self) -> Option<&str> {
        if self.delivery.busy {
            Some(self.t("Exporting…", "正在导出…"))
        } else {
            self.delivery.notice.as_deref()
        }
    }
}

impl ExportDialog {
    fn video_size_valid(&self) -> bool {
        let [width, height] = self.options.size;
        width.is_multiple_of(2) && height.is_multiple_of(2) && width * height <= 3840 * 2160
    }
}

pub(super) fn decode<T: serde::de::DeserializeOwned>(bytes: Vec<u8>) -> Result<T, String> {
    serde_json::from_slice(&bytes).map_err(|error| error.to_string())
}
