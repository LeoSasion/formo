//! Canonical model appearance and the Display inspector's controls.

use std::sync::mpsc;

use eframe::egui::{self, Color32, Context, Pos2, Rect, RichText, Shape, Stroke, Ui, Vec2};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    api::{self, Request},
    chrome,
};

use super::Workbench;

#[path = "appearance/editor.rs"]
mod editor;
#[path = "appearance/library.rs"]
mod library;
#[cfg(not(target_arch = "wasm32"))]
#[path = "appearance/native.rs"]
mod native;
#[path = "appearance/mix.rs"]
mod mix;
#[path = "appearance/watermarks.rs"]
mod watermarks;
use editor::style_field;
use library::{LibraryPrompt, StylePage, preset_card};

pub(crate) use formo_api::{EndpointType, FaceMode, ProfileCap, SceneStyle as Style};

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
    #[serde(default)]
    pub(crate) back_color_auto: bool,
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
    pub(super) style: Style,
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

#[cfg(not(target_arch = "wasm32"))]
impl PaneAppearance {
    pub(super) fn with_native_marks(mut self, bundle: &formo_api::WatermarkBundle) -> Self {
        self.watermarks =
            crate::viewport::PaneWatermarks::native(bundle, self.document.style.background);
        self.document.watermarks = watermarks::native_rows(bundle);
        self.document.watermarks_visible = bundle.stack.visible;
        self
    }

    pub(crate) fn from_style(style: Style, site: Option<[f64; 2]>, north: f64, year: u16) -> Self {
        use formo_core::model::display::{FogDisplay, shadow_direction};
        let fog = FogDisplay::from_style(&style);
        let vector = shadow_direction(&style.shadow, year, site, north);
        let render = AppearanceRender {
            face_mode: style.face_mode,
            edges: style.edges,
            profiles: style.profiles,
            profile_width: style.profile_width,
            profile_cap: style.profile_cap,
            depth_cue: style.depth_cue,
            depth_cue_width: style.depth_cue_width,
            extensions: style.extensions,
            extension_length: style.extension_length,
            endpoints: style.endpoints,
            endpoint_length: style.endpoint_length,
            endpoint_type: style.endpoint_type,
            endpoint_size: style.endpoint_size,
            edge_color: style.edge_color,
            front_color: style.front_color,
            back_color: style.back_color,
            back_color_auto: style.back_color_auto,
            background: fog.background,
            ground_grid: style.ground_grid,
            axes: style.axes,
            sky: style.sky,
            sky_color: fog.sky,
            horizon_color: fog.horizon,
            ground: style.ground,
            ground_color: fog.ground,
            xray: style.xray,
            xray_opacity: style.xray_opacity,
            material_transparency: style.material_transparency,
            fog_enabled: style.fog.enabled,
            fog_start: fog.start,
            fog_end: fog.end,
            fog_color: fog.color,
            shadow_vector: vector,
            shadow_darkness: style.shadow.darkness,
        };
        Self {
            document: AppearanceSnapshot {
                style,
                fog: style.fog,
                shadow: Shadow {
                    settings: style.shadow,
                    vector,
                },
                ..Default::default()
            },
            render: Some(render),
            watermarks: Default::default(),
        }
    }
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

pub(crate) use formo_api::ModelingAids;
use formo_api::SceneFog as Fog;

#[derive(Clone, Copy, Default, Deserialize)]
struct Shadow {
    #[serde(flatten)]
    settings: formo_api::SceneShadow,
    vector: Option<[f32; 3]>,
}

#[derive(Deserialize)]
struct Preset {
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    aids: ModelingAids,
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
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    stamp: Option<api::FileStamp>,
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
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn native_style(&self) -> Style {
        self.appearance.document.style
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn edit_native_style(&mut self, ctx: &Context, command: &Value) {
        let original = self.native_style();
        let mut values = json!(original);
        for (key, value) in command
            .get("style")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            if key == "back_color" {
                values["back_color_auto"] = json!(value.is_null());
                if value.is_null() {
                    values[key] = json!(Style::default().back_color);
                    continue;
                }
            }
            values[key] = value.clone();
        }
        for (name, mut section) in [
            ("fog", json!(original.fog)),
            ("shadow", json!(original.shadow)),
        ] {
            if let Some(changes) = command.get(name).and_then(Value::as_object) {
                for (key, value) in changes {
                    section[key] = value.clone();
                }
                values[name] = section;
            }
        }
        let invalid = ["style", "fog", "shadow"]
            .iter()
            .any(|key| command.get(*key).is_some_and(|v| !v.is_object()));
        let Some(mut style) = serde_json::from_value::<Style>(values)
            .ok()
            .filter(Style::supported)
            .filter(|s| {
                !invalid
                    && (s.shadow.day <= month_days(s.shadow.month)
                        || (s.shadow.month, s.shadow.day)
                            == (original.shadow.month, original.shadow.day))
            })
        else {
            self.error = Some(
                self.t("Invalid viewport style.", "视口样式无效。")
                    .to_owned(),
            );
            return;
        };
        style.horizon_color_effective = style.horizon_color.unwrap_or(style.background);
        if original != style {
            self.set_native_style(self.viewport.slot(), style);
            self.mark_document_changed();
            ctx.request_repaint();
        }
    }

    pub(super) fn follow_pane_appearance(&mut self, snapshot: AppearanceSnapshot) {
        self.load_appearance(snapshot, false);
        self.appearance.fog_draft = None;
        self.appearance.time_drag = None;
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
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            self.load_native_catalog();
            return;
        }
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
        if self.is_native() && self.appearance.catalog.is_none() {
            // Retain direct access to the editor on the first visit.
            self.appearance.page = StylePage::Edit;
        }
        self.request_appearance_catalog(ctx);
    }

    pub(super) fn styles_modal(&self) -> bool {
        self.appearance.prompt.is_some() || self.appearance.watermarks.removing()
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
            ui.spacing_mut().item_spacing = Vec2::splat(10.0);
            chrome::section(ui, "display-style", self.t("Style", "样式"), true, |ui| {
                self.styles(ui)
            });
            let shadows = self.t("Shadows", "阴影");
            chrome::section(ui, "display-shadows", shadows, true, |ui| {
                self.shadow_controls(ui)
            });
            chrome::section(ui, "display-fog", self.t("Fog", "雾"), false, |ui| {
                self.fog_controls(ui)
            });
            let edges = self.t("Edges and Guides", "边线与辅助线");
            chrome::section(ui, "display-edges", edges, false, |ui| {
                self.edge_controls(ui)
            });
            let aids = self.t("Modelling aids", "建模辅助显示");
            chrome::section(ui, "display-aids", aids, false, |ui| {
                self.modeling_aids_panel(ui)
            });
        });
    }

    pub(super) fn section_fill_controls(
        &self,
        ui: &mut Ui,
        changes: &mut serde_json::Map<String, serde_json::Value>,
    ) {
        let mut aids = self.viewport.modeling_aids();
        ui.scope(|ui| {
            ui.spacing_mut().interact_size.y = 32.;
            ui.spacing_mut().item_spacing.y = 4.;
            let toggle = ui.checkbox(
                &mut aids.show_section_fill,
                self.t("Show section fills", "显示剖切填充"),
            );
            #[cfg(feature = "qa-benchmark")]
            if ui.is_rect_visible(toggle.rect) {
                ui.ctx().data_mut(|d| {
                    d.insert_temp(egui::Id::new("qa-section-fill"), toggle.rect.center())
                });
            }
            if toggle.changed() {
                changes.insert("show_section_fill".into(), json!(aids.show_section_fill));
            }
            let label = self.t("Default", "默认色");
            let hint = self.t("Default section fill color", "默认剖切填充颜色");
            let mut color = |ui: &mut Ui| {
                if color_picker(ui, &mut aids.section_fill_color, hint, self.chinese) {
                    changes.insert("section_fill_color".into(), json!(aids.section_fill_color));
                }
            };
            ui.scope(|ui| {
                if self.panel == super::Panel::Display {
                    style_field(ui, label, 112.0, |ui, _| color(ui));
                } else {
                    super::annotations::annotation_field(ui, self.chinese, label, color);
                }
            })
            .response
            .on_hover_text(hint);
        });
    }

    fn modeling_aids_panel(&mut self, ui: &mut Ui) {
        let mut aids = self.viewport.modeling_aids();
        if self.is_native() {
            aids.show_axes = self.appearance.document.style.axes;
        }
        let chinese = self.chinese;
        let t = |en, zh| if chinese { zh } else { en };
        let mut changes = serde_json::Map::new();
        ui.colored_label(chrome::colors(ui).muted, t("Viewport colours", "视口颜色"));
        for (key, mut value, en, zh) in [
            ("selected", aids.selected, "Selection", "选中"),
            ("locked", aids.locked, "Locked objects", "锁定对象"),
            ("guides", aids.guides, "Guide color", "辅助线颜色"),
            ("section_active", aids.section_active, "Active plane", "活动剖面"),
            ("section_inactive", aids.section_inactive, "Inactive plane", "非活动剖面"),
            ("section_cut", aids.section_cut, "Section cut", "剖切线"),
        ] {
            if key == "section_active" {
                ui.add_space(6.0);
                ui.colored_label(chrome::colors(ui).muted, t("Section rendering", "剖面渲染"));
            }
            style_field(ui, t(en, zh), 112.0, |ui, _| {
                if color_picker(ui, &mut value, t(en, zh), chinese) {
                    changes.insert(key.into(), json!(value));
                }
            });
        }
        if self.is_native() {
            self.section_fill_controls(ui, &mut changes);
        }
        let mut width = aids.section_cut_width;
        style_field(ui, t("Cut width", "剖切线宽"), 80.0, |ui, _| {
            if ui
                .add(
                    egui::DragValue::new(&mut width)
                        .range(1.0..=20.0)
                        .speed(0.5)
                        .suffix(" px"),
                )
                .changed()
            {
                changes.insert("section_cut_width".into(), json!(width));
            }
        });
        ui.add_space(6.0);
        ui.colored_label(chrome::colors(ui).muted, t("Visibility", "可见性"));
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
        if self.is_native() && ui.checkbox(
            &mut aids.model_linetypes, t("Line types in model", "模型中的线型"),
        ).changed() {
            changes.insert("model_linetypes".into(), json!(aids.model_linetypes));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native()
            && let Some(axes) = changes.remove("show_axes")
        {
            self.edit_native_style(ui.ctx(), &json!({"style":{"axes":axes}}));
        }
        if !changes.is_empty() {
            self.edit(ui.ctx(), json!({"op":"modeling_aids", "aids":changes}));
        }
    }

    fn styles(&mut self, ui: &mut Ui) {
        let style = self.appearance.document.style;
        let mut selected = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let width = ui.available_width() / 3.0;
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
        ui.add_space(6.0);
        if let Some(mode) = selected {
            self.set_appearance(ui, "style", json!({"face_mode": mode, "xray": false}));
        }
        let library = self.t("Style Library…", "样式库…");
        if ui
            .add_sized(
                [ui.available_width(), 32.0],
                egui::Button::new(RichText::new(library).size(15.0)).frame_when_inactive(false),
            )
            .clicked()
        {
            self.open_styles(ui.ctx());
        }
        ui.add_space(6.0);
    }

    fn shadow_controls(&mut self, ui: &mut Ui) {
        let shadow = self.appearance.document.shadow.settings;
        let mut enabled = shadow.enabled;
        if environment_toggle(
            ui,
            &mut enabled,
            self.t("Show shadows", "显示阴影"),
            format!("{:02}:{:02}", shadow.hour, shadow.minute),
        ) {
            self.set_appearance(ui, "shadow", json!({"enabled":enabled}));
        }
        if !enabled {
            return;
        }
        ui.scope(|ui| {
            let (mut month, mut day) = (shadow.month, shadow.day);
            style_field(ui, self.t("Date", "日期"), 148.0, |ui, _| {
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
            style_field(ui, self.t("Time", "时间"), 122.0, |ui, _| {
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
            ui.spacing_mut().slider_width = ui.available_width();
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
            style_field(ui, self.t("Darkness", "深浅"), 80.0, |ui, _| {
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
            style_field(ui, self.t("Time zone", "时区"), 132.0, |ui, _| {
                chrome::combo_box("shadow-zone")
                    .width(ui.available_width())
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
            if shadow.enabled && self.appearance.document.shadow.vector.is_none() {
                ui.label(
                    RichText::new(self.t("The sun is below the horizon.", "太阳位于地平线以下。"))
                        .color(chrome::colors(ui).muted),
                );
            }
        });
        ui.add_space(6.0);
    }

    fn fog_controls(&mut self, ui: &mut Ui) {
        let original = self.appearance.document.fog;
        let mut fog = self.appearance.fog_draft.unwrap_or(original);
        if environment_toggle(
            ui,
            &mut fog.enabled,
            self.t("Show fog", "显示雾"),
            format!("{} {:.2} m", self.t("Distance", "距离"), fog.distance),
        ) {
            self.set_appearance(ui, "fog", json!({"enabled": fog.enabled}));
        }
        if fog.enabled {
            style_field(ui, self.t("Distance", "距离"), 112.0, |ui, _| {
                ui.add(
                    egui::DragValue::new(&mut fog.distance)
                        .range(0.0..=40000.0)
                        .speed(0.1)
                        .suffix(" m"),
                );
            });
            style_field(ui, self.t("Thickness", "厚度"), 112.0, |ui, _| {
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
                style_field(ui, self.t("Fog color", "雾颜色"), 112.0, |ui, _| {
                    color_picker(
                        ui,
                        &mut fog.color,
                        self.t("Edit Color", "编辑颜色"),
                        self.chinese,
                    );
                });
            });
            if ui
                .add_enabled(
                    fog != original,
                    chrome::dialog_primary(self.t("Apply", "应用")),
                )
                .clicked()
            {
                self.set_appearance(ui, "fog", json!(fog));
            }
        }
        self.appearance.fog_draft = (fog != self.appearance.document.fog).then_some(fog);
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
        style_field(ui, self.t("Background", "背景"), 112.0, |ui, _| {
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

fn environment_toggle(ui: &mut Ui, enabled: &mut bool, label: &str, summary: String) -> bool {
    ui.horizontal(|ui| {
        let toggle = ui.checkbox(enabled, label);
        if !*enabled {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let text = RichText::new(&summary)
                    .size(14.0)
                    .color(chrome::colors(ui).muted);
                ui.add(egui::Label::new(text).truncate())
                    .on_hover_text(summary);
            });
        }
        toggle.changed()
    })
    .inner
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn environment_switches_keep_their_summary_and_restore_the_fields() {
    let ctx = Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let mut app = Workbench::build(&cc, "native:".into()).unwrap();
    app.chinese = false;
    app.appearance.document.shadow.settings.hour = 9;
    app.appearance.document.shadow.settings.minute = 35;
    app.appearance.document.fog.distance = 7.5;
    for enabled in [false, true, false] {
        app.appearance.document.shadow.settings.enabled = enabled;
        app.appearance.document.fog.enabled = enabled;
        let frame = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_width(365.0);
                app.shadow_controls(ui);
                app.fog_controls(ui);
            });
        });
        let shown = |label: &str| {
            frame.shapes.iter().any(|s| {
                matches!(&s.shape, egui::Shape::Text(text) if text.galley.text() == label)
            })
        };
        assert!(shown("Show shadows") && shown("Show fog"));
        for label in ["09:35", "Distance 7.50 m"] {
            assert_eq!(shown(label), !enabled, "{label}");
        }
        for label in ["Date", "Time zone", "Darkness", "Thickness", "Apply"] {
            assert_eq!(shown(label), enabled, "{label}");
        }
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
    // Only the transparent sample draws its edges directly on the panel.
    let ink = chrome::colors(ui).ink;
    let outline = if mode == FaceMode::Wireframe {
        ink
    } else {
        chrome::INK
    };
    for (face, fill) in [
        (vec![top, right, joint, left], colors[0]),
        (vec![left, joint, bottom, low_left], colors[1]),
        (vec![joint, right, low_right, bottom], colors[2]),
    ] {
        ui.painter().add(Shape::convex_polygon(
            face,
            fill,
            Stroke::new(1.0_f32, outline),
        ));
    }
    style_selection(ui, label_rect, &response, selected, label);
    response.on_hover_text(label)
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
    ui.painter().add(chrome::horizontal_control_background(
        response, rect, selected,
    ));
    let text = egui::WidgetText::from(RichText::new(label).size(14.0)).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        (rect.width() - 6.0).max(1.0),
        egui::TextStyle::Body,
    );
    let at = rect.center() - text.size() * 0.5;
    ui.painter().galley(at, text, chrome::colors(ui).ink);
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

#[cfg(windows)]
pub(super) fn shadow_year() -> u16 {
    let mut now = windows_sys::Win32::Foundation::SYSTEMTIME::default();
    // SAFETY: GetLocalTime writes one SYSTEMTIME to the provided writable value.
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut now) };
    now.wYear
}

#[cfg(not(any(windows, target_arch = "wasm32")))]
pub(super) fn shadow_year() -> u16 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let mut days = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 86400;
    // Gregorian 400-year cycles. Resolve the current calendar year without storing a clock in FM.
    let mut year = 1970 + (days / 146097).min(157) as u16 * 400;
    days %= 146097;
    loop {
        let span = if formo_api::SceneShadow::days_in_month(2, year) == 29 {
            366
        } else {
            365
        };
        if days < span {
            return year;
        }
        days -= span;
        year += 1;
    }
}

fn month_days(month: u8) -> u8 {
    #[cfg(not(target_arch = "wasm32"))]
    let year = shadow_year();
    #[cfg(target_arch = "wasm32")]
    let year = js_sys::Date::new_0().get_full_year() as u16;
    formo_api::SceneShadow::days_in_month(month, year)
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
