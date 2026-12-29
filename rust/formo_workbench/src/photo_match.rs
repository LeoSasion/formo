use std::{
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    time::Duration,
};

use eframe::egui::{
    self, Align, Color32, Context, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use super::{Panel, Workbench};
use crate::{
    api,
    chrome::{self, CANVAS, INK},
    viewport::HomeCamera,
};

const RED: Color32 = Color32::from_rgb(225, 45, 45);
const GREEN: Color32 = Color32::from_rgb(28, 163, 62);
const BLUE: Color32 = Color32::from_rgb(33, 91, 222);
const PHOTO_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "tif", "tiff", "bmp", "webp"];

#[derive(Clone, Deserialize)]
pub(crate) struct PhotoInfo {
    name: String,
    aspect: f32,
    show_model: bool,
    front: bool,
    opacity: f32,
}

impl PhotoInfo {
    pub(super) fn backdrop(
        &self,
        ctx: &Context,
        bytes: &[u8],
    ) -> Result<crate::viewport::PhotoBackdrop, String> {
        let (size, rgba) = crate::viewport::decode_surface_png(bytes)?;
        let image = Arc::new(egui::ColorImage::from_rgba_unmultiplied(
            size.map(|side| side as usize),
            &rgba,
        ));
        let texture = ctx.load_texture(
            &self.name,
            image.as_ref().clone(),
            egui::TextureOptions::LINEAR,
        );
        Ok(crate::viewport::PhotoBackdrop {
            texture,
            image,
            aspect: self.aspect,
            front: self.front,
            opacity: self.opacity,
            show_model: self.show_model,
        })
    }
}

#[derive(Clone)]
pub(crate) struct PhotoLayer {
    pub texture: egui::TextureHandle,
    pub image: Option<Arc<egui::ColorImage>>,
    pub aspect: f32,
    pub front: bool,
    pub opacity: f32,
    pub show_model: bool,
    pub camera: Option<HomeCamera>,
}

#[derive(Clone, PartialEq, Eq)]
enum PhotoKey {
    Asset(String),
    View(String),
}

impl PhotoKey {
    fn query(&self) -> String {
        match self {
            Self::Asset(id) => format!("asset={id}"),
            Self::View(id) => format!("view={id}"),
        }
    }

    fn fields(&self) -> Value {
        match self {
            Self::Asset(id) => json!({"asset":id}),
            Self::View(id) => json!({"view":id}),
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
struct Calibration {
    x_lines: [[[f32; 2]; 2]; 2],
    y_lines: [[[f32; 2]; 2]; 2],
    origin: [f32; 2],
    scale_point: [f32; 2],
    scale_length: f64,
    show_model: bool,
    photo_front: bool,
    photo_opacity: f32,
    use_exif_focal: bool,
}

#[derive(Deserialize)]
struct FitError {
    key: String,
    message: String,
}

#[derive(Deserialize)]
struct PhotoWire {
    asset: Option<String>,
    view: Option<String>,
    photo: PhotoInfo,
    state: Calibration,
    reference: String,
    exif_focal: Option<f64>,
    camera: Option<HomeCamera>,
    error: Option<FitError>,
}

struct Pixels {
    texture: egui::TextureHandle,
    image: Arc<egui::ColorImage>,
}

impl Pixels {
    fn layer(&self, info: &PhotoInfo, camera: Option<HomeCamera>) -> PhotoLayer {
        PhotoLayer {
            texture: self.texture.clone(),
            image: Some(Arc::clone(&self.image)),
            aspect: info.aspect,
            front: info.front,
            opacity: info.opacity,
            show_model: info.show_model,
            camera,
        }
    }
}

#[derive(Clone, Copy)]
enum Handle {
    End { x: bool, line: usize, end: usize },
    Line { x: bool, line: usize },
    Origin,
    Scale,
}

struct Drag {
    handle: Handle,
    last: [f32; 2],
}

struct Draft {
    key: PhotoKey,
    info: PhotoInfo,
    state: Calibration,
    reference: String,
    reference_applied: String,
    reference_input: Option<String>,
    exif_focal: Option<f64>,
    camera: Option<HomeCamera>,
    fit_error: Option<FitError>,
    error: Option<String>,
    pixels: Option<Pixels>,
    drag: Option<Drag>,
    revision: u64,
    solved: u64,
    pending: Option<u64>,
    preset: Option<&'static str>,
    snap: bool,
}

impl Draft {
    fn touch(&mut self, snap: bool) {
        self.revision += 1;
        self.snap |= snap;
        self.error = None;
    }

    fn options(&self) -> Value {
        let mut fields = self.key.fields();
        fields["state"] = json!(self.state);
        fields
    }

    fn can_save(&self) -> bool {
        self.solved == self.revision
            && self.pending.is_none()
            && self.camera.is_some()
            && self.fit_error.is_none()
            && self.error.is_none()
    }
}

enum Reply {
    Picked(Result<Option<api::PickedFile>, String>),
    Open(Result<PhotoWire, String>),
    Fit(PhotoKey, u64, Result<PhotoWire, String>),
    Image(PhotoKey, Result<egui::ColorImage, String>),
}

pub(super) struct PhotoWorkspace {
    draft: Option<Draft>,
    saved: Option<(String, PhotoLayer)>,
    saved_request: Option<String>,
    choosing: bool,
    loading: bool,
    committing: bool,
    generation: u64,
    error: Option<String>,
    messages: (Sender<(u64, Reply)>, Receiver<(u64, Reply)>),
}

impl Default for PhotoWorkspace {
    fn default() -> Self {
        Self {
            draft: None,
            saved: None,
            saved_request: None,
            choosing: false,
            loading: false,
            committing: false,
            generation: 0,
            error: None,
            messages: mpsc::channel(),
        }
    }
}

impl PhotoWorkspace {
    fn savable_draft(&self) -> Option<&Draft> {
        // Keep the old draft visible until a replacement arrives or is cancelled.
        if self.choosing || self.loading || self.committing {
            return None;
        }
        self.draft.as_ref().filter(|draft| draft.can_save())
    }

    fn request(
        &self,
        ctx: &Context,
        request: api::Request,
        make_reply: impl FnOnce(Result<Vec<u8>, String>) -> Reply + Send + 'static,
    ) {
        let sender = self.messages.0.clone();
        let generation = self.generation;
        let ctx = ctx.clone();
        api::fetch(request, move |result| {
            if sender.send((generation, make_reply(result))).is_ok() {
                ctx.request_repaint();
            }
        });
    }
}

fn decode<T: DeserializeOwned>(bytes: Vec<u8>) -> Result<T, String> {
    super::delivery::decode(bytes)
}

impl Workbench {
    pub(super) fn open_photo_match(&mut self, ctx: &Context) {
        if self.session.is_none() || self.busy || self.photo_match.committing {
            return;
        }
        self.panel = Panel::PhotoMatch;
        self.inspector_open = Some(true);
        if self.photo_match.draft.is_some() || self.photo_match.loading || self.photo_match.choosing
        {
            return;
        }
        if let Some(view) = self
            .views
            .iter()
            .find(|view| Some(&view.id) == self.current_view.as_ref() && view.photo.is_some())
        {
            let key = PhotoKey::View(view.id.clone());
            let Some(url) = self.photo_url("photo-match", &key) else {
                return;
            };
            self.photo_match.loading = true;
            self.photo_match
                .request(ctx, api::Request::get(url), |result| {
                    Reply::Open(result.and_then(decode))
                });
        } else {
            self.pick_photo(ctx);
        }
    }

    fn pick_photo(&mut self, ctx: &Context) {
        let photo = &mut self.photo_match;
        if photo.choosing || photo.loading || photo.committing || self.busy {
            return;
        }
        photo.choosing = true;
        photo.error = None;
        let sender = photo.messages.0.clone();
        let generation = photo.generation;
        let ctx = ctx.clone();
        api::pick_bytes("Photos", PHOTO_EXTENSIONS, move |result| {
            if sender.send((generation, Reply::Picked(result))).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    pub(super) fn close_photo_draft(&mut self) -> bool {
        let photo = &mut self.photo_match;
        if photo.committing || photo.choosing {
            return false;
        }
        let closed = photo.draft.take().is_some() || photo.loading;
        if closed {
            photo.generation += 1;
            photo.loading = false;
            photo.error = None;
            photo.saved_request = None;
            self.panel = Panel::Scenes;
        }
        closed
    }

    pub(super) fn refresh_photo_match(&mut self, replaced: bool) {
        let photo = &mut self.photo_match;
        if replaced {
            photo.generation += 1;
            photo.draft = None;
            photo.saved = None;
            photo.saved_request = None;
            photo.choosing = false;
            photo.loading = false;
            photo.committing = false;
            photo.error = None;
            return;
        }
        let Some(view) = self
            .views
            .iter()
            .find(|v| Some(&v.id) == self.current_view.as_ref())
            .filter(|view| view.photo.is_some())
        else {
            photo.saved = None;
            photo.saved_request = None;
            return;
        };
        let meta = view.photo.as_ref().unwrap();
        if photo.committing
            && let Some(draft) = photo.draft.take()
        {
            photo.committing = false;
            if let Some(camera) = view.camera {
                self.viewport.apply_pose(&camera);
            }
            if let Some(pixels) = draft.pixels {
                photo.saved = Some((view.id.clone(), pixels.layer(meta, view.camera)));
                photo.saved_request = Some(view.id.clone());
            }
            self.panel = Panel::Scenes;
        } else if let Some((_, layer)) = photo.saved.as_mut().filter(|(id, _)| id == &view.id) {
            if layer.camera != view.camera
                && let Some(camera) = view.camera
            {
                self.viewport.apply_pose(&camera);
            }
            layer.camera = view.camera;
            layer.show_model = meta.show_model;
            layer.front = meta.front;
            layer.opacity = meta.opacity;
        }
    }

    pub(super) fn sync_photo_view(&mut self, ctx: &Context) {
        let Some(view) = self
            .views
            .iter()
            .find(|v| Some(&v.id) == self.current_view.as_ref())
            .filter(|view| view.photo.is_some() && view.camera.is_some())
        else {
            return;
        };
        if self.photo_match.saved_request.as_deref() != Some(&view.id) {
            let key = PhotoKey::View(view.id.clone());
            self.photo_match.saved_request = Some(view.id.clone());
            self.request_photo_image(ctx, key);
        }
    }

    pub(super) fn photo_layer(&self) -> Option<&PhotoLayer> {
        self.photo_match
            .saved
            .as_ref()
            .filter(|(id, _)| Some(id) == self.current_view.as_ref())
            .map(|(_, layer)| layer)
    }

    fn photo_url(&self, route: &str, key: &PhotoKey) -> Option<String> {
        self.session_url(route)
            .map(|url| format!("{url}?{}", key.query()))
    }

    fn request_photo_image(&self, ctx: &Context, key: PhotoKey) {
        let Some(url) = self.photo_url("photo-image", &key) else {
            return;
        };
        self.photo_match
            .request(ctx, api::Request::get(url), |result| {
                let image = result.and_then(|bytes| {
                    let (size, rgba) = crate::viewport::decode_surface_png(&bytes)?;
                    Ok(egui::ColorImage::from_rgba_unmultiplied(
                        size.map(|v| v as usize),
                        &rgba,
                    ))
                });
                Reply::Image(key, image)
            });
    }

    pub(super) fn poll_photo_match(&mut self, ctx: &Context) {
        while let Ok((generation, message)) = self.photo_match.messages.1.try_recv() {
            if generation != self.photo_match.generation {
                continue;
            }
            match message {
                Reply::Picked(result) => {
                    self.photo_match.choosing = false;
                    match result {
                        Ok(Some(file)) => {
                            if let Some(url) = self.session_url("photo-import") {
                                let url = format!("{url}?name={}", urlencoding::encode(&file.name));
                                self.photo_match.loading = true;
                                self.photo_match.request(
                                    ctx,
                                    api::Request::upload(url, file.bytes),
                                    |result| Reply::Open(result.and_then(decode)),
                                );
                            }
                        }
                        Ok(None) => (),
                        Err(error) => self.photo_match.error = Some(error),
                    }
                }
                Reply::Open(result) => {
                    self.photo_match.loading = false;
                    match result {
                        Ok(wire) => self.open_photo_draft(ctx, wire),
                        Err(error) => self.photo_match.error = Some(error),
                    }
                }
                Reply::Fit(key, revision, result) => {
                    if let Some(draft) = self
                        .photo_match
                        .draft
                        .as_mut()
                        .filter(|draft| draft.key == key && draft.pending == Some(revision))
                    {
                        draft.pending = None;
                        if revision == draft.revision {
                            draft.solved = revision;
                            match result {
                                Ok(wire) => {
                                    // Display toggles can move while the camera solves.
                                    let mut state = wire.state;
                                    state.show_model = draft.state.show_model;
                                    state.photo_front = draft.state.photo_front;
                                    state.photo_opacity = draft.state.photo_opacity;
                                    draft.state = state;
                                    if draft.reference == draft.reference_applied
                                        || draft.reference_input.as_ref() == Some(&draft.reference)
                                    {
                                        draft.reference = wire.reference.clone();
                                    }
                                    draft.reference_applied = wire.reference;
                                    draft.reference_input = None;
                                    draft.fit_error = wire.error;
                                    draft.error = None;
                                    if let Some(camera) = wire.camera {
                                        draft.camera = Some(camera);
                                    }
                                }
                                Err(error) => draft.error = Some(error),
                            }
                        }
                    }
                }
                Reply::Image(key, result) => match result {
                    Ok(image) => {
                        let texture = ctx.load_texture(
                            "matched-photo",
                            image.clone(),
                            egui::TextureOptions::LINEAR,
                        );
                        let pixels = Pixels {
                            texture,
                            image: Arc::new(image),
                        };
                        if let PhotoKey::View(id) = &key
                            && Some(id) == self.current_view.as_ref()
                            && let Some(view) = self.views.iter().find(|view| &view.id == id)
                            && let Some(info) = &view.photo
                        {
                            self.photo_match.saved =
                                Some((id.clone(), pixels.layer(info, view.camera)));
                        }
                        if let Some(draft) = self
                            .photo_match
                            .draft
                            .as_mut()
                            .filter(|draft| draft.key == key)
                        {
                            draft.pixels = Some(pixels);
                        }
                    }
                    Err(error) => {
                        if let Some(draft) =
                            self.photo_match.draft.as_mut().filter(|d| d.key == key)
                        {
                            draft.error = Some(error);
                        } else {
                            self.photo_match.error = Some(error);
                        }
                    }
                },
            }
        }
        if self.photo_match.committing && !self.busy && self.error.is_some() {
            self.photo_match.committing = false;
        }
    }

    fn open_photo_draft(&mut self, ctx: &Context, wire: PhotoWire) {
        let key = if let Some(view) = wire.view {
            PhotoKey::View(view)
        } else if let Some(asset) = wire.asset {
            PhotoKey::Asset(asset)
        } else {
            return;
        };
        self.panel = Panel::PhotoMatch;
        self.inspector_open = Some(true);
        self.paste_pending = false;
        self.photo_match.draft = Some(Draft {
            key: key.clone(),
            info: wire.photo,
            state: wire.state,
            reference: wire.reference.clone(),
            reference_applied: wire.reference,
            reference_input: None,
            exif_focal: wire.exif_focal,
            camera: wire.camera,
            fit_error: wire.error,
            error: None,
            pixels: None,
            drag: None,
            revision: 0,
            solved: 0,
            pending: None,
            preset: None,
            snap: false,
        });
        self.request_photo_image(ctx, key);
    }

    fn solve_photo_draft(&mut self, ctx: &Context) {
        let Some(url) = self.session_url("photo-match") else {
            return;
        };
        let Some(draft) = &mut self.photo_match.draft else {
            return;
        };
        if draft.pending.is_some() || draft.solved == draft.revision || self.photo_match.committing
        {
            return;
        }
        let revision = draft.revision;
        let mut fields = draft.options();
        if let Some(preset) = draft.preset.take() {
            fields["preset"] = json!(preset);
        }
        if let Some(text) = &draft.reference_input {
            fields["reference"] = json!(text);
        }
        if std::mem::take(&mut draft.snap) {
            fields["snap"] = json!(true);
        }
        draft.pending = Some(revision);
        let key = draft.key.clone();
        self.photo_match
            .request(ctx, api::json_request(url, fields), move |result| {
                Reply::Fit(key, revision, result.and_then(decode))
            });
    }

    fn apply_photo_draft(&mut self, ctx: &Context) {
        if self.busy {
            return;
        }
        let Some(draft) = self.photo_match.savable_draft() else {
            return;
        };
        let mut fields = draft.options();
        fields["op"] = json!("photo_save");
        self.photo_match.committing = true;
        self.edit(ctx, fields);
    }

    pub(super) fn photo_match_panel(&mut self, ui: &mut Ui) {
        ui.add_space(10.0);
        ui.heading(
            RichText::new(self.t("Photo Match", "照片匹配"))
                .font(FontId::new(22.0, chrome::heading_family())),
        );
        ui.add_space(6.0);
        let Some(draft) = &self.photo_match.draft else {
            if self.photo_match.choosing || self.photo_match.loading {
                ui.spinner();
            }
            if let Some(error) = &self.photo_match.error {
                ui.colored_label(Color32::DARK_RED, error);
            }
            let label =
                if self.views.iter().any(|view| {
                    view.photo.is_some() && Some(&view.id) == self.current_view.as_ref()
                }) {
                    self.t("Edit Reference Lines…", "编辑参考线…")
                } else {
                    self.t("Choose Photo…", "选择照片…")
                };
            if ui
                .add_enabled(!self.busy, egui::Button::new(label))
                .clicked()
            {
                self.open_photo_match(ui.ctx());
            }
            return;
        };
        let file = draft.info.name.clone();
        let mut choose = false;
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), 38.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                if let Some(icon) = self.icons.image("photo_match", 24.0) {
                    ui.add(icon);
                    ui.add_space(8.0);
                }
                let width = (ui.available_width() - 84.0).max(20.0);
                ui.add_sized([width, 30.0], egui::Label::new(&file).truncate())
                    .on_hover_text(&file);
                ui.add_space(8.0);
                choose = ui
                    .add_sized([74.0, 31.0], egui::Button::new(self.t("Change…", "更换…")))
                    .clicked();
            },
        );
        if choose {
            self.pick_photo(ui.ctx());
        }
        ui.add_space(9.0);
        ui.separator();
        ui.add_space(9.0);
        ui.label(
            RichText::new(self.t("Reference Lines", "参考线"))
                .strong()
                .size(16.0),
        );
        let mut exif = draft_exif(&self.photo_match);
        let focal = self.photo_match.draft.as_ref().and_then(|d| d.exif_focal);
        let mut preset = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            chrome::combo_box("photo calibration mode")
                .selected_text(if exif {
                    self.t("EXIF Focal Length", "EXIF 焦距")
                } else {
                    self.t("Two Vanishing Points", "双消失点")
                })
                .width(150.0)
                .show_ui(ui, |ui| {
                    chrome::combo_option(
                        ui,
                        &mut exif,
                        false,
                        self.t("Two Vanishing Points", "双消失点"),
                    );
                    if let Some(focal) = focal {
                        chrome::combo_option(
                            ui,
                            &mut exif,
                            true,
                            format!(
                                "{} ({focal:.0} mm)",
                                self.t("EXIF Focal Length", "EXIF 焦距")
                            ),
                        );
                    }
                });
            let resets = ui.button(self.t("Reset Reference Lines", "重置参考线"));
            chrome::menu(&resets).show(|ui| {
                for (code, title) in [
                    ("outside", self.t("Exterior Corner", "外角")),
                    ("inside", self.t("Interior Corner", "内角")),
                    ("above", self.t("From Above", "俯视")),
                ] {
                    if ui.button(title).clicked() {
                        preset = Some(code);
                        ui.close();
                    }
                }
            });
        });
        let reference_label = self.t("Reference Length", "参考长度");
        let show_label = self.t("Show Model", "显示模型");
        let front_label = self.t("Photo in Front", "照片置前");
        let opacity_label = self.t("Photo Opacity", "照片透明度");
        let chinese = self.chinese;
        let draft = self.photo_match.draft.as_mut().unwrap();
        if exif != draft.state.use_exif_focal {
            draft.state.use_exif_focal = exif;
            draft.touch(true);
        }
        if let Some(preset) = preset {
            draft.preset = Some(preset);
            draft.touch(true);
        }
        ui.horizontal(|ui| {
            ui.label(reference_label);
            let input =
                ui.add(egui::TextEdit::singleline(&mut draft.reference).desired_width(128.0));
            let enter = input.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if (enter || input.lost_focus()) && draft.reference != draft.reference_applied {
                draft.reference_input = Some(draft.reference.clone());
                draft.touch(true);
            }
        });
        ui.add_space(13.0);
        ui.separator();
        ui.add_space(9.0);
        ui.label(RichText::new(self.t("Display", "显示")).strong().size(16.0));
        let draft = self.photo_match.draft.as_mut().unwrap();
        ui.checkbox(&mut draft.state.show_model, show_label);
        ui.checkbox(&mut draft.state.photo_front, front_label);
        ui.label(opacity_label);
        let mut opacity = draft.state.photo_opacity * 100.0;
        if ui
            .add(
                egui::Slider::new(&mut opacity, 5.0..=100.0)
                    .fixed_decimals(0)
                    .suffix("%"),
            )
            .changed()
        {
            draft.state.photo_opacity = opacity / 100.0;
        }
        let error = draft.error.clone().or_else(|| {
            draft
                .fit_error
                .as_ref()
                .map(|error| photo_fit_error(chinese, error))
        });
        if let Some(error) = error {
            ui.colored_label(Color32::DARK_RED, error);
        } else if self.photo_match.committing || self.photo_match.loading {
            ui.spinner();
        }
        let can_save = !self.busy && self.photo_match.savable_draft().is_some();
        egui::TopBottomPanel::bottom("photo-match-footer")
            .exact_height(58.0)
            .show_separator_line(true)
            .frame(egui::Frame::new().fill(chrome::colors(ui).panel))
            .show_inside(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let save = ui.add_enabled(
                        can_save,
                        egui::Button::new(
                            RichText::new(self.t("Save as Scene", "保存为场景"))
                                .color(Color32::WHITE),
                        )
                        .fill(INK)
                        .min_size(Vec2::new(138.0, 41.0)),
                    );
                    if save.clicked() {
                        self.apply_photo_draft(ui.ctx());
                    }
                    if ui
                        .add_enabled(
                            !self.busy,
                            egui::Button::new(self.t("Cancel", "取消")).frame(false),
                        )
                        .clicked()
                    {
                        self.close_photo_draft();
                    }
                });
            });
    }

    pub(super) fn photo_match_canvas(
        &mut self,
        ui: &mut Ui,
        render: Option<&eframe::egui_wgpu::RenderState>,
    ) -> bool {
        if self.photo_match.draft.is_none() {
            return false;
        }
        self.solve_photo_draft(ui.ctx());
        let shows_model = self.photo_match.draft.as_ref().is_some_and(|draft| {
            draft.state.show_model && draft.pixels.is_some() && draft.camera.is_some()
        });
        self.sync_single_gpu_pane(render, shows_model);
        let draft = self.photo_match.draft.as_mut().unwrap();
        let (canvas, response) = ui.allocate_exact_size(
            ui.available_size().max(Vec2::splat(1.0)),
            Sense::click_and_drag(),
        );
        let rect = photo_rect(canvas.shrink(16.0), draft.info.aspect);
        let painter = ui.painter().with_clip_rect(canvas);
        painter.rect_filled(canvas, 0, CANVAS);
        if let Some(pixels) = &draft.pixels {
            photo_image(&painter, &pixels.texture, rect, 1.0);
            if draft.state.show_model
                && let Some(camera) = &draft.camera
            {
                self.viewport.paint_matched_model(ui, rect, camera);
                if draft.state.photo_front {
                    photo_image(&painter, &pixels.texture, rect, draft.state.photo_opacity);
                }
            }
        } else {
            egui::Spinner::new()
                .paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(27.0)));
        }
        draw_handles(&painter, rect, &draft.state);
        if self.photo_match.committing || self.busy || self.confirm.is_some() {
            return true;
        }
        if draft.drag.is_some() && response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if response
            .hover_pos()
            .and_then(|p| find_handle(rect, &draft.state, p))
            .is_some()
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(position) = ui.input(|i| i.pointer.press_origin())
            && let Some(handle) = find_handle(rect, &draft.state, position)
        {
            draft.drag = Some(Drag {
                handle,
                last: fit_uv(rect, position),
            });
        }
        if response.dragged_by(egui::PointerButton::Primary)
            && let Some(position) = response.interact_pointer_pos()
            && let Some(drag) = &mut draft.drag
        {
            let point = fit_uv(rect, position);
            if point != drag.last {
                move_handle(&mut draft.state, drag, point);
                draft.touch(false);
            }
        }
        if response.drag_stopped_by(egui::PointerButton::Primary) && draft.drag.take().is_some() {
            draft.touch(true);
        }
        if draft.revision != draft.solved && draft.pending.is_none() {
            ui.ctx().request_repaint_after(Duration::from_millis(20));
        }
        true
    }
}

fn draft_exif(workspace: &PhotoWorkspace) -> bool {
    workspace
        .draft
        .as_ref()
        .is_some_and(|draft| draft.state.use_exif_focal)
}

fn photo_fit_error(chinese: bool, error: &FitError) -> String {
    if !chinese {
        return error.message.clone();
    }
    match error.key.as_str() {
        "short" => "参考线的两个端点不能重合。",
        "parallel_x" => "两条红线平行，请沿照片中汇聚的边缘调整。",
        "parallel_y" => "两条绿线平行，请沿照片中汇聚的边缘调整。",
        "same_point" => "红线和绿线须分别指向不同的消失点。",
        "focal" => "请把红线和绿线对准实际互相垂直的边缘。",
        "scale" => "请把蓝色端点沿蓝轴移到原点上方。",
        _ => return error.message.clone(),
    }
    .into()
}

pub(crate) fn photo_rect(outer: Rect, aspect: f32) -> Rect {
    let aspect = aspect.clamp(0.001, 1000.0);
    let height = outer.height().max(1.0).min(outer.width().max(1.0) / aspect);
    Rect::from_center_size(outer.center(), Vec2::new(height * aspect, height))
}

pub(crate) fn photo_image(
    painter: &egui::Painter,
    texture: &egui::TextureHandle,
    rect: Rect,
    opacity: f32,
) {
    let uv = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
    painter.image(
        texture.id(),
        rect,
        uv,
        Color32::WHITE.gamma_multiply(opacity.clamp(0.0, 1.0)),
    );
}

fn photo_point(rect: Rect, uv: [f32; 2]) -> Pos2 {
    rect.min + Vec2::new(uv[0] * rect.width(), uv[1] * rect.height())
}

fn fit_uv(rect: Rect, point: Pos2) -> [f32; 2] {
    [
        ((point.x - rect.left()) / rect.width()).clamp(-0.3, 1.3),
        ((point.y - rect.top()) / rect.height()).clamp(-0.3, 1.3),
    ]
}

fn draw_handles(painter: &egui::Painter, rect: Rect, state: &Calibration) {
    let painter = painter.with_clip_rect(rect.expand(6.0));
    for (color, lines) in [(RED, state.x_lines), (GREEN, state.y_lines)] {
        for line in lines {
            let [a, b] = line.map(|uv| photo_point(rect, uv));
            painter.line_segment([a, b], Stroke::new(1.75_f32, color));
            for endpoint in [a, b] {
                painter.rect(
                    Rect::from_center_size(endpoint, Vec2::splat(9.0)),
                    0,
                    Color32::WHITE,
                    Stroke::new(1.65_f32, color),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }
    let origin = photo_point(rect, state.origin);
    let scale = photo_point(rect, state.scale_point);
    painter.line_segment([origin, scale], Stroke::new(1.9_f32, BLUE));
    painter.rect_filled(Rect::from_center_size(scale, Vec2::splat(9.0)), 0, BLUE);
    painter.line_segment(
        [
            origin - egui::vec2(10.0, 0.0),
            origin + egui::vec2(10.0, 0.0),
        ],
        Stroke::new(1.6_f32, BLUE),
    );
    painter.line_segment(
        [
            origin - egui::vec2(0.0, 10.0),
            origin + egui::vec2(0.0, 10.0),
        ],
        Stroke::new(1.6_f32, BLUE),
    );
}

fn find_handle(rect: Rect, state: &Calibration, cursor: Pos2) -> Option<Handle> {
    let mut best = 11.0;
    let mut closest = None;
    let mut point = |descriptor, uv| {
        let distance = photo_point(rect, uv).distance(cursor);
        if distance < best {
            best = distance;
            closest = Some(descriptor);
        }
    };
    point(Handle::Origin, state.origin);
    point(Handle::Scale, state.scale_point);
    for (x, lines) in [(true, &state.x_lines), (false, &state.y_lines)] {
        for (i, line) in lines.iter().enumerate() {
            for (j, uv) in line.iter().enumerate() {
                point(Handle::End { x, line: i, end: j }, *uv);
            }
        }
    }
    if closest.is_some() {
        return closest;
    }
    for (x, lines) in [(true, &state.x_lines), (false, &state.y_lines)] {
        for (i, line) in lines.iter().enumerate() {
            let [a, b] = line.map(|uv| photo_point(rect, uv));
            let ab = b - a;
            let denominator = ab.length_sq();
            if denominator > 1e-5 {
                let t = ((cursor - a).dot(ab) / denominator).clamp(0.0, 1.0);
                let d = (a + ab * t).distance(cursor);
                if d < best.min(6.0) {
                    best = d;
                    closest = Some(Handle::Line { x, line: i });
                }
            }
        }
    }
    closest
}

fn move_handle(state: &mut Calibration, drag: &mut Drag, point: [f32; 2]) {
    let delta = [point[0] - drag.last[0], point[1] - drag.last[1]];
    let shift = |uv: &mut [f32; 2]| {
        uv[0] = (uv[0] + delta[0]).clamp(-0.5, 1.5);
        uv[1] = (uv[1] + delta[1]).clamp(-0.5, 1.5);
    };
    match drag.handle {
        Handle::Origin => {
            shift(&mut state.origin);
            shift(&mut state.scale_point);
        }
        Handle::Scale => state.scale_point = point,
        Handle::End { x, line, end } => {
            let axes = if x {
                &mut state.x_lines
            } else {
                &mut state.y_lines
            };
            axes[line][end] = point;
        }
        Handle::Line { x, line } => {
            let axes = if x {
                &mut state.x_lines
            } else {
                &mut state.y_lines
            };
            for uv in &mut axes[line] {
                shift(uv);
            }
        }
    }
    drag.last = point;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn replacing_a_photo_blocks_saving_the_previous_draft_until_cancelled_or_replaced() {
        let ctx = Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = Workbench::build(&cc, String::new()).unwrap();
        let wire = |name: &str| PhotoWire {
            asset: Some(name.into()),
            view: None,
            photo: PhotoInfo {
                name: name.into(),
                aspect: 1.0,
                show_model: true,
                front: false,
                opacity: 1.0,
            },
            state: Calibration {
                x_lines: [[[0.0; 2]; 2]; 2],
                y_lines: [[[0.0; 2]; 2]; 2],
                origin: [0.5, 0.5],
                scale_point: [0.5, 0.2],
                scale_length: 3.0,
                show_model: true,
                photo_front: false,
                photo_opacity: 1.0,
                use_exif_focal: false,
            },
            reference: "3 m".into(),
            exif_focal: None,
            camera: Some(app.viewport.camera_pose()),
            error: None,
        };
        let (old, new) = (wire("old"), wire("new"));
        app.open_photo_draft(&ctx, old);
        let (tx, generation) = (
            app.photo_match.messages.0.clone(),
            app.photo_match.generation,
        );
        app.photo_match.choosing = true;
        assert!(app.photo_match.savable_draft().is_none());
        app.apply_photo_draft(&ctx);
        assert!(!app.photo_match.committing);
        tx.send((generation, Reply::Picked(Ok(None)))).unwrap();
        app.poll_photo_match(&ctx);
        assert_eq!(
            app.photo_match.savable_draft().unwrap().options()["asset"],
            "old"
        );

        app.photo_match.loading = true;
        assert!(app.photo_match.savable_draft().is_none());
        app.apply_photo_draft(&ctx);
        assert!(!app.photo_match.committing);
        tx.send((generation, Reply::Open(Ok(new)))).unwrap();
        app.poll_photo_match(&ctx);
        assert_eq!(
            app.photo_match.savable_draft().unwrap().options()["asset"],
            "new"
        );
    }

    #[test]
    fn photo_handles_follow_the_letterboxed_image_when_dragged() {
        let canvas = Rect::from_min_size(egui::pos2(8.0, 16.0), egui::vec2(400.0, 400.0));
        let rect = photo_rect(canvas, 2.0);
        assert_eq!(rect.size(), egui::vec2(400.0, 200.0));
        assert_eq!(rect.center(), canvas.center());
        assert!(canvas.contains_rect(photo_rect(canvas, 1000.0)));

        let mut calibration = Calibration {
            x_lines: [
                [[0.125, 0.25], [0.375, 0.25]],
                [[0.125, 0.75], [0.375, 0.75]],
            ],
            y_lines: [
                [[0.625, 0.25], [0.875, 0.25]],
                [[0.625, 0.75], [0.875, 0.75]],
            ],
            origin: [0.5, 0.75],
            scale_point: [0.5, 0.5],
            scale_length: 3.0,
            show_model: true,
            photo_front: true,
            photo_opacity: 0.5,
            use_exif_focal: false,
        };

        let start = photo_point(rect, [0.25, 0.25]);
        let handle = find_handle(rect, &calibration, start).unwrap();
        let mut line = Drag {
            handle,
            last: fit_uv(rect, start),
        };
        move_handle(&mut calibration, &mut line, [0.25, 0.375]);
        assert_eq!(calibration.x_lines[0], [[0.125, 0.375], [0.375, 0.375]]);

        let start = photo_point(rect, calibration.origin);
        let handle = find_handle(rect, &calibration, start).unwrap();
        let mut origin = Drag {
            handle,
            last: fit_uv(rect, start),
        };
        move_handle(&mut calibration, &mut origin, [0.625, 0.75]);
        assert_eq!(calibration.origin, [0.625, 0.75]);
        assert_eq!(calibration.scale_point, [0.625, 0.5]);
    }
}
