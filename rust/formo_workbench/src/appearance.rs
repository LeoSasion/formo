//! Canonical model appearance and the Display inspector's controls.

use std::sync::mpsc;

use eframe::egui::{
    self, Align2, Color32, Context, FontId, Pos2, Rect, RichText, Shape, Stroke, Ui, Vec2,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    api::{self, Request},
    chrome::{self, INK, MUTED},
};

use super::Workbench;

#[path = "appearance/editor.rs"]
mod editor;
#[path = "appearance/library.rs"]
mod library;
#[path = "appearance/mix.rs"]
mod mix;
#[path = "appearance/watermarks.rs"]
mod watermarks;
use library::{LibraryPrompt, StylePage, preset_card};

#[derive(Clone, Copy, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FaceMode {
    #[default]
    Textures,
    Shaded,
    HiddenLine,
    Monochrome,
    Wireframe,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProfileCap {
    #[default]
    Butt,
    Round,
    Square,
    RoundExtended,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum EndpointType {
    #[default]
    Default,
    Round,
    Square,
    Triangle,
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
pub(crate) struct AppearanceRender {
    pub(crate) face_mode: FaceMode,
    pub(crate) edges: bool,
    #[serde(default = "profiles_default")]
    pub(crate) profiles: bool,
    #[serde(default = "profile_width_default")]
    pub(crate) profile_width: u8,
    #[serde(default)]
    pub(crate) profile_cap: ProfileCap,
    #[serde(default)]
    pub(crate) depth_cue: bool,
    #[serde(default = "depth_cue_width_default")]
    pub(crate) depth_cue_width: u8,
    #[serde(default)]
    pub(crate) extensions: bool,
    #[serde(default = "extension_length_default")]
    pub(crate) extension_length: i8,
    #[serde(default)]
    pub(crate) endpoints: bool,
    #[serde(default = "endpoint_length_default")]
    pub(crate) endpoint_length: u8,
    #[serde(default)]
    pub(crate) endpoint_type: EndpointType,
    #[serde(default = "endpoint_size_default")]
    pub(crate) endpoint_size: u8,
    pub(crate) edge_color: [f32; 3],
    pub(crate) front_color: [f32; 3],
    pub(crate) back_color: [f32; 3],
    pub(crate) background: [f32; 3],
    pub(crate) ground_grid: bool,
    pub(crate) axes: bool,
    pub(crate) sky: bool,
    pub(crate) sky_color: [f32; 3],
    pub(crate) horizon_color: Option<[f32; 3]>,
    pub(crate) ground: bool,
    pub(crate) ground_color: [f32; 3],
    pub(crate) xray: bool,
    pub(crate) xray_opacity: u8,
    pub(crate) material_transparency: bool,
    pub(crate) fog_enabled: bool,
    pub(crate) fog_start: f32,
    pub(crate) fog_end: f32,
    pub(crate) fog_color: [f32; 3],
    pub(crate) shadow_vector: Option<[f32; 3]>,
    pub(crate) shadow_darkness: f32,
}

fn profiles_default() -> bool {
    true
}

fn profile_width_default() -> u8 {
    1
}

fn depth_cue_width_default() -> u8 {
    4
}

fn extension_length_default() -> i8 {
    3
}

fn endpoint_length_default() -> u8 {
    3
}

fn endpoint_size_default() -> u8 {
    6
}

#[derive(Clone, Deserialize)]
#[serde(default)]
pub(crate) struct AppearanceSnapshot {
    name: String,
    style: Style,
    watermarks: Vec<watermarks::Watermark>,
    watermarks_visible: bool,
    fog: Fog,
    shadow: Shadow,
}

#[derive(Clone, Deserialize)]
pub(crate) struct PaneAppearance {
    pub(crate) document: AppearanceSnapshot,
    pub(crate) render: Option<AppearanceRender>,
    #[serde(flatten)]
    pub(crate) watermarks: crate::viewport::PaneWatermarks,
}

impl Default for AppearanceSnapshot {
    fn default() -> Self {
        Self {
            name: "Default".into(),
            style: Style::default(),
            watermarks: Vec::new(),
            watermarks_visible: true,
            fog: Fog::default(),
            shadow: Shadow::default(),
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(default)]
pub(crate) struct ModelingAids {
    pub selected: [f32; 3],
    pub selected_explicit: bool,
    pub locked: [f32; 3],
    pub guides: [f32; 3],
    pub section_active: [f32; 3],
    pub section_inactive: [f32; 3],
    pub section_cut: [f32; 3],
    pub section_cut_width: f32,
    pub show_hidden_geometry: bool,
    pub show_guides: bool,
    pub show_axes: bool,
    pub show_section_planes: bool,
    pub show_section_cuts: bool,
    pub color_by_layer: bool,
}

impl Default for ModelingAids {
    fn default() -> Self {
        Self {
            selected: [0.95, 0.45, 0.16],
            selected_explicit: false,
            locked: [0.9, 0.12, 0.12],
            guides: [70.0 / 255.0, 90.0 / 255.0, 120.0 / 255.0],
            section_active: [243.0 / 255.0, 115.0 / 255.0, 41.0 / 255.0],
            section_inactive: [178.0 / 255.0, 182.0 / 255.0, 188.0 / 255.0],
            section_cut: [0.13, 0.17, 0.23],
            section_cut_width: 2.5,
            show_hidden_geometry: false,
            show_guides: true,
            show_axes: false,
            show_section_planes: true,
            show_section_cuts: true,
            color_by_layer: false,
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(default)]
struct Style {
    face_mode: FaceMode,
    edges: bool,
    profiles: bool,
    profile_width: u8,
    profile_cap: ProfileCap,
    depth_cue: bool,
    depth_cue_width: u8,
    extensions: bool,
    extension_length: i8,
    endpoints: bool,
    endpoint_length: u8,
    endpoint_type: EndpointType,
    endpoint_size: u8,
    edge_color: [f32; 3],
    front_color: [f32; 3],
    back_color: [f32; 3],
    back_color_auto: bool,
    ground_grid: bool,
    axes: bool,
    xray: bool,
    xray_opacity: u8,
    material_transparency: bool,
    background: [f32; 3],
    sky: bool,
    sky_color: [f32; 3],
    horizon_color: Option<[f32; 3]>,
    horizon_color_effective: [f32; 3],
    ground: bool,
    ground_color: [f32; 3],
}

impl Default for Style {
    fn default() -> Self {
        let background = [244.0 / 255.0, 244.0 / 255.0, 242.0 / 255.0];
        Self {
            face_mode: FaceMode::Textures,
            edges: true,
            profiles: profiles_default(),
            profile_width: profile_width_default(),
            profile_cap: ProfileCap::Butt,
            depth_cue: false,
            depth_cue_width: depth_cue_width_default(),
            extensions: false,
            extension_length: extension_length_default(),
            endpoints: false,
            endpoint_length: endpoint_length_default(),
            endpoint_type: EndpointType::Default,
            endpoint_size: endpoint_size_default(),
            edge_color: [0.39, 0.37, 0.34],
            front_color: [0.94, 0.93, 0.90],
            back_color: [0.62, 0.70, 0.78],
            back_color_auto: true,
            ground_grid: true,
            axes: false,
            xray: false,
            xray_opacity: 60,
            material_transparency: true,
            background,
            sky: false,
            sky_color: [0.925, 0.935, 0.945],
            horizon_color: None,
            horizon_color_effective: background,
            ground: false,
            ground_color: [0.815, 0.820, 0.815],
        }
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
#[serde(default)]
struct Fog {
    enabled: bool,
    distance: f64,
    thickness: f64,
    color: [f32; 3],
    use_background: bool,
}

impl Default for Fog {
    fn default() -> Self {
        Self {
            enabled: false,
            distance: 10.0,
            thickness: 10.0,
            color: [0.74, 0.76, 0.78],
            use_background: false,
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(default)]
struct Shadow {
    enabled: bool,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    darkness: f32,
    utc_offset: Option<i8>,
    vector: Option<[f32; 3]>,
}

impl Default for Shadow {
    fn default() -> Self {
        Self {
            enabled: false,
            month: 3,
            day: 21,
            hour: 12,
            minute: 0,
            darkness: 0.55,
            utc_offset: None,
            vector: None,
        }
    }
}

#[derive(Deserialize)]
struct Preset {
    name: String,
    collection: String,
    #[serde(default)]
    watermarks: Vec<watermarks::Watermark>,
    #[serde(default)]
    watermarks_visible: bool,
    #[serde(flatten)]
    style: Style,
}

#[derive(Deserialize)]
struct Catalog {
    styles: Vec<Preset>,
}

#[derive(Default)]
pub(super) struct Appearance {
    document: AppearanceSnapshot,
    catalog: Option<Catalog>,
    pending: Option<mpsc::Receiver<Result<Catalog, String>>>,
    time_drag: Option<u16>,
    fog_draft: Option<Fog>,
    page: StylePage,
    my_styles: bool,
    mix: mix::MixState,
    watermarks: watermarks::WatermarkEditor,
    prompt: Option<LibraryPrompt>,
    catalog_error: Option<String>,
}

impl Workbench {
    pub(super) fn follow_pane_appearance(&mut self, snapshot: AppearanceSnapshot) {
        self.load_appearance(snapshot, false);
        self.appearance.fog_draft = None;
    }

    pub(super) fn load_appearance(&mut self, snapshot: AppearanceSnapshot, replaced: bool) {
        if replaced || self.appearance.document.fog != snapshot.fog {
            self.appearance.fog_draft = None;
        }
        if replaced {
            self.reset_watermark_editor();
            self.appearance.time_drag = None;
            self.appearance.prompt = None;
        }
        self.reconcile_watermark_selection(&snapshot);
        self.appearance.document = snapshot;
    }

    pub(super) fn poll_appearance(&mut self, _ctx: &Context) {
        self.poll_watermarks(_ctx);
        let received = self
            .appearance
            .pending
            .as_ref()
            .map(|pending| pending.try_recv());
        match received {
            Some(Ok(Ok(catalog))) => {
                if matches!(self.appearance.prompt, Some(LibraryPrompt::Save(_))) {
                    self.appearance.my_styles = true;
                    self.appearance.page = StylePage::Browse;
                }
                self.appearance.prompt = None;
                self.appearance.watermarks.retain_thumbnails(
                    self.appearance
                        .document
                        .watermarks
                        .iter()
                        .chain(catalog.styles.iter().flat_map(|preset| &preset.watermarks)),
                );
                self.appearance.catalog = Some(catalog);
                self.appearance.pending = None;
            }
            Some(Ok(Err(error))) => {
                self.appearance.pending = None;
                self.appearance.catalog_error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => self.appearance.pending = None,
            _ => {}
        }
    }

    fn request_appearance_catalog(&mut self, ctx: &Context) {
        let Some(url) = self.session_url("appearance") else {
            return;
        };
        self.fetch_style_catalog(ctx, Request::get(url));
    }

    fn fetch_style_catalog(&mut self, ctx: &Context, request: Request) {
        if self.appearance.pending.is_some() {
            return;
        }
        let (send, receive) = mpsc::channel();
        let ctx = ctx.clone();
        self.appearance.pending = Some(receive);
        self.appearance.catalog_error = None;
        api::fetch(request, move |response| {
            let result = response
                .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| e.to_string()));
            let _ = send.send(result);
            ctx.request_repaint();
        });
    }

    pub(super) fn open_styles(&mut self, ctx: &Context) {
        self.panel = super::Panel::Styles;
        self.inspector_open = Some(true);
        self.request_appearance_catalog(ctx);
    }

    pub(super) fn styles_modal(&self) -> bool {
        self.appearance.prompt.is_some()
    }

    fn style_name(name: &str, chinese: bool) -> &str {
        if !chinese {
            return name;
        }
        match name {
            "Default" => "默认",
            "Architectural" => "建筑",
            "Shaded" => "着色",
            "Hidden line" => "隐藏线",
            "Monochrome" => "单色",
            "Wireframe" => "线框",
            "X-ray" => "X 光",
            _ => name,
        }
    }

    pub(super) fn appearance_panel(&mut self, ui: &mut Ui) {
        let has_document = self.session.is_some();
        ui.add_enabled_ui(has_document && !self.busy, |ui| {
            egui::CollapsingHeader::new(RichText::new(self.t("Style", "样式")).strong())
                .default_open(true)
                .show(ui, |ui| self.styles(ui));
            ui.separator();
            egui::CollapsingHeader::new(RichText::new(self.t("Shadows", "阴影")).strong())
                .default_open(true)
                .show(ui, |ui| self.shadow_controls(ui));
            ui.separator();
            egui::CollapsingHeader::new(RichText::new(self.t("Fog", "雾")).strong())
                .show(ui, |ui| self.fog_controls(ui));
            ui.separator();
            egui::CollapsingHeader::new(
                RichText::new(self.t("Edges and Guides", "边线与辅助线")).strong(),
            )
            .show(ui, |ui| self.edge_controls(ui));
            ui.separator();
            egui::CollapsingHeader::new(
                RichText::new(self.t("Modelling aids", "建模辅助显示")).strong(),
            )
            .show(ui, |ui| self.modeling_aids_panel(ui));
        });
    }

    fn modeling_aids_panel(&mut self, ui: &mut Ui) {
        let aids = self.viewport.modeling_aids();
        let chinese = self.chinese;
        let t = |en, zh| if chinese { zh } else { en };
        let mut changes = serde_json::Map::new();
        ui.label(RichText::new(t("Viewport colours", "视口颜色")).size(17.0));
        for (key, mut value, en, zh) in [
            ("selected", aids.selected, "Selection", "选中"),
            ("locked", aids.locked, "Locked objects", "锁定对象"),
            ("guides", aids.guides, "Guides", "辅助线"),
            ("section_active", aids.section_active, "Active plane", "活动剖面"),
            ("section_inactive", aids.section_inactive, "Inactive plane", "非活动剖面"),
            ("section_cut", aids.section_cut, "Section cut", "剖切线"),
        ] {
            if key == "section_active" {
                ui.separator();
                ui.label(RichText::new(t("Section rendering", "剖面渲染")).size(17.0));
            }
            super::inspector::field_row(ui, t(en, zh), |ui| {
                if color_picker(ui, &mut value, t(en, zh), chinese) {
                    changes.insert(key.into(), json!(value));
                }
                let [r, g, b] = value.map(|channel| (channel * 255.0).round() as u8);
                ui.label(RichText::new(format!("#{r:02X}{g:02X}{b:02X}")).color(MUTED));
            });
        }
        let mut width = aids.section_cut_width;
        super::inspector::field_row(ui, t("Cut width", "剖切线宽"), |ui| {
            if ui.add(egui::DragValue::new(&mut width).range(1.0..=20.0).speed(0.5).suffix(" px")).changed() {
                changes.insert("section_cut_width".into(), json!(width));
            }
        });
        ui.separator();
        ui.label(RichText::new(t("Visibility", "可见性")).size(17.0));
        for row in [
            [("show_guides", aids.show_guides, "Guides", "辅助线"),
             ("show_axes", aids.show_axes, "Model axes", "模型轴线")],
            [("show_section_planes", aids.show_section_planes, "Section planes", "剖面"),
             ("show_section_cuts", aids.show_section_cuts, "Section cuts", "剖切")],
            [("show_hidden_geometry", aids.show_hidden_geometry, "Hidden geometry", "隐藏几何"),
             ("color_by_layer", aids.color_by_layer, "Colour by layer", "按图层着色")],
        ] {
            ui.horizontal_wrapped(|ui| {
                for (key, mut value, en, zh) in row {
                    if ui.checkbox(&mut value, t(en, zh)).changed() {
                        changes.insert(key.into(), json!(value));
                    }
                }
            });
        }
        if !changes.is_empty() {
            self.edit(ui.ctx(), json!({"op":"modeling_aids", "aids":changes}));
        }
    }

    fn styles(&mut self, ui: &mut Ui) {
        let style = self.appearance.document.style;
        let mut selected = None;
        ui.add_space(5.0);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 2.0 * ui.spacing().item_spacing.x) / 3.0;
            for (mode, label) in [
                (FaceMode::Textures, self.t("Shaded", "着色")),
                (FaceMode::Wireframe, self.t("Wireframe", "线框")),
                (FaceMode::Monochrome, self.t("Monochrome", "单色")),
            ] {
                let active = !style.xray
                    && (style.face_mode == mode
                        || (mode == FaceMode::Textures && style.face_mode == FaceMode::Shaded));
                if style_card(ui, label, mode, active, width).clicked() {
                    selected = Some(mode);
                }
            }
        });
        ui.add_space(7.0);
        if let Some(mode) = selected {
            self.set_appearance(ui, "style", json!({"face_mode": mode, "xray": false}));
        }
        if ui.button(self.t("Style Library…", "样式库…")).clicked() {
            self.open_styles(ui.ctx());
        }
        ui.add_space(5.0);
    }

    fn shadow_controls(&mut self, ui: &mut Ui) {
        let shadow = self.appearance.document.shadow;
        let mut enabled = shadow.enabled;
        if ui
            .checkbox(&mut enabled, self.t("Show shadows", "显示阴影"))
            .changed()
        {
            self.set_appearance(ui, "shadow", json!({"enabled":enabled}));
        }
        ui.add_enabled_ui(enabled, |ui| {
            let (mut month, mut day) = (shadow.month, shadow.day);
            ui.horizontal(|ui| {
                ui.label(self.t("Date", "日期"));
                date_combo(ui, "shadow-month", &mut month, 12, self.t("", " 月"));
                if month != shadow.month {
                    day = day.min(month_days(month));
                }
                let end = month_days(month).max(day);
                date_combo(ui, "shadow-day", &mut day, end, self.t("", " 日"));
            });
            if (month, day) != (shadow.month, shadow.day) {
                self.set_appearance(ui, "shadow", json!({"month":month, "day":day}));
            }

            let current = u16::from(shadow.hour) * 60 + u16::from(shadow.minute);
            let mut value = self.appearance.time_drag.unwrap_or(current);
            ui.horizontal(|ui| {
                ui.label(self.t("Time", "时间"));
                let (mut hour, mut minute) = (value / 60, value % 60);
                let before = (hour, minute);
                ui.add(
                    egui::DragValue::new(&mut hour)
                        .range(0..=23)
                        .custom_formatter(two_digits),
                );
                ui.label(":");
                ui.add(
                    egui::DragValue::new(&mut minute)
                        .range(0..=59)
                        .custom_formatter(two_digits),
                );
                if (hour, minute) != before {
                    value = hour * 60 + minute;
                }
            });
            let time = ui.add(egui::Slider::new(&mut value, 0..=1439).show_value(false));
            if time.dragged() {
                self.appearance.time_drag = Some(value);
            } else if value != current
                && (time.drag_stopped() || value != self.appearance.time_drag.unwrap_or(current))
            {
                self.appearance.time_drag = None;
                self.set_appearance(
                    ui,
                    "shadow",
                    json!({"hour":value / 60, "minute":value % 60}),
                );
            } else if time.drag_stopped() {
                self.appearance.time_drag = None;
            }

            let mut darkness = ((1.0 - shadow.darkness) * 100.0).round() as u16;
            ui.horizontal(|ui| {
                ui.label(self.t("Darkness", "深浅"));
                let field = ui.add(
                    egui::DragValue::new(&mut darkness)
                        .range(0..=100)
                        .suffix("%"),
                );
                if field.changed() {
                    self.set_appearance(
                        ui,
                        "shadow",
                        json!({"darkness":1.0 - f64::from(darkness) / 100.0}),
                    );
                }
            });
            let mut zone = shadow.utc_offset;
            ui.horizontal(|ui| {
                ui.label(self.t("Time zone", "时区"));
                chrome::combo_box("shadow-zone")
                    .selected_text(zone.map_or_else(
                        || self.t("Automatic", "自动").into(),
                        |off| format!("UTC{off:+03}:00"),
                    ))
                    .show_ui(ui, |ui| {
                        chrome::combo_option(ui, &mut zone, None, self.t("Automatic", "自动"));
                        for off in -12..=14 {
                            chrome::combo_option(
                                ui,
                                &mut zone,
                                Some(off),
                                format!("UTC{off:+03}:00"),
                            );
                        }
                    });
            });
            if zone != shadow.utc_offset {
                self.set_appearance(ui, "shadow", json!({"utc_offset":zone}));
            }
            if shadow.enabled && shadow.vector.is_none() {
                ui.label(
                    RichText::new(self.t("The sun is below the horizon.", "太阳位于地平线以下。"))
                        .color(MUTED),
                );
            }
        });
        ui.add_space(5.0);
    }

    fn fog_controls(&mut self, ui: &mut Ui) {
        let original = self.appearance.document.fog;
        let mut fog = self.appearance.fog_draft.unwrap_or(original);
        if ui
            .checkbox(&mut fog.enabled, self.t("Show fog", "显示雾"))
            .changed()
        {
            self.set_appearance(ui, "fog", json!({"enabled": fog.enabled}));
        }
        ui.add_enabled_ui(fog.enabled, |ui| {
            ui.horizontal(|ui| {
                ui.label(self.t("Distance", "距离"));
                ui.add(
                    egui::DragValue::new(&mut fog.distance)
                        .range(0.0..=40000.0)
                        .speed(0.1)
                        .suffix(" m"),
                );
            });
            ui.horizontal(|ui| {
                ui.label(self.t("Thickness", "厚度"));
                ui.add(
                    egui::DragValue::new(&mut fog.thickness)
                        .range(0.01..=40000.0)
                        .speed(0.1)
                        .suffix(" m"),
                );
            });
            ui.checkbox(
                &mut fog.use_background,
                self.t("Use background color", "使用背景颜色"),
            );
            ui.add_enabled_ui(!fog.use_background, |ui| {
                ui.horizontal(|ui| {
                    ui.label(self.t("Fog color", "雾颜色"));
                    color_picker(
                        ui,
                        &mut fog.color,
                        self.t("Edit Color", "编辑颜色"),
                        self.chinese,
                    );
                });
            });
            if ui
                .add_enabled(fog != original, egui::Button::new(self.t("Apply", "应用")))
                .clicked()
            {
                self.set_appearance(ui, "fog", json!(fog));
            }
        });
        self.appearance.fog_draft = (fog != original).then_some(fog);
    }

    fn edge_controls(&mut self, ui: &mut Ui) {
        let style = self.appearance.document.style;
        for (key, mut value, label) in [
            ("edges", style.edges, self.t("Edges", "边线")),
            ("ground_grid", style.ground_grid, self.t("Grid", "网格")),
            ("axes", style.axes, self.t("Axes", "轴线")),
        ] {
            if ui.checkbox(&mut value, label).changed() {
                self.set_appearance(ui, "style", json!({(key):value}));
            }
        }
        ui.horizontal(|ui| {
            ui.label(self.t("Background", "背景"));
            let mut color = style.background;
            if color_picker(
                ui,
                &mut color,
                self.t("Edit Color", "编辑颜色"),
                self.chinese,
            ) {
                self.set_appearance(
                    ui,
                    "style",
                    json!({"background":color,"sky":false,"ground":false}),
                );
            }
        });
    }

    fn set_appearance(&mut self, ui: &Ui, section: &str, data: Value) {
        self.edit(ui.ctx(), json!({"op":"appearance_set", (section):data}));
    }
}

fn style_card(
    ui: &mut Ui,
    label: &str,
    mode: FaceMode,
    selected: bool,
    width: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 83.0), egui::Sense::click());
    let label_rect = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - 25.0), rect.max);
    style_selection(ui, label_rect, &response, selected, label);
    let center = Pos2::new(rect.center().x, rect.top() + 22.0);
    let point = |x, y| center + Vec2::new(x, y);
    let top = point(0.0, -16.0);
    let left = point(-20.0, -8.0);
    let joint = point(0.0, 0.0);
    let right = point(20.0, -8.0);
    let low_left = point(-20.0, 16.0);
    let bottom = point(0.0, 24.0);
    let low_right = point(20.0, 16.0);
    let colors = match mode {
        FaceMode::Wireframe => [Color32::TRANSPARENT; 3],
        FaceMode::Monochrome => [
            Color32::from_gray(234),
            Color32::from_gray(205),
            Color32::from_gray(174),
        ],
        _ => [
            Color32::from_rgb(240, 235, 224),
            Color32::from_rgb(219, 207, 188),
            Color32::from_rgb(191, 176, 157),
        ],
    };
    for (face, fill) in [
        (vec![top, right, joint, left], colors[0]),
        (vec![left, joint, bottom, low_left], colors[1]),
        (vec![joint, right, low_right, bottom], colors[2]),
    ] {
        ui.painter()
            .add(Shape::convex_polygon(face, fill, Stroke::new(1.0_f32, INK)));
    }
    ui.painter().text(
        label_rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(14.0),
        INK,
    );
    response
}

fn style_selection(ui: &Ui, rect: Rect, response: &egui::Response, selected: bool, label: &str) {
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            label,
        )
    });
    ui.painter().add(chrome::horizontal_control_background(response, rect, selected));
}

fn date_combo(ui: &mut Ui, id: &str, value: &mut u8, max: u8, suffix: &str) {
    chrome::combo_box(id)
        .width(44.0)
        .selected_text(format!("{:02}{suffix}", value))
        .show_ui(ui, |ui| {
            for n in 1..=max {
                chrome::combo_option(ui, value, n, format!("{n:02}{suffix}"));
            }
        });
}

fn month_days(month: u8) -> u8 {
    match month {
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn two_digits(value: f64, _: std::ops::RangeInclusive<usize>) -> String {
    format!("{:02}", value as u16)
}

fn color_picker(ui: &mut Ui, color: &mut [f32; 3], label: &str, chinese: bool) -> bool {
    let mut display = color.map(|channel| (channel * 255.0).round() as u8);
    if !chrome::color_edit(ui, &mut display, None, label, chinese).changed() {
        return false;
    }
    *color = display.map(|channel| f32::from(channel) / 255.0);
    true
}
