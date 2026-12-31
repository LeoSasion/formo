use std::ops::RangeInclusive;

use eframe::egui::{self, Color32, Id, RichText, Stroke, Ui, WidgetInfo, WidgetType, vec2};
use serde_json::{Map, Value, json};

use super::{EndpointType, FaceMode, ProfileCap, Style, Workbench, chrome};

const CONTROL_HEIGHT: f32 = 36.0;

#[derive(Clone, Copy)]
struct ColorDraft {
    origin: (Color32, Option<bool>),
    value: Color32,
}

struct EdgeAmount<'a> {
    toggle: &'static str,
    label: &'a str,
    enabled: bool,
    key: &'static str,
    help: &'a str,
    value: i16,
    range: RangeInclusive<i16>,
}

impl Workbench {
    pub(in crate::app) fn style_editor(&mut self, ui: &mut Ui) {
        let current = self.appearance.document.style;
        ui.spacing_mut().icon_width = 17.0;
        let edges = self.t("Edge settings", "边线设置");
        chrome::section(ui, "style-edges", edges, true, |ui| {
            self.style_edges(ui, current)
        });
        let faces = self.t("Face settings", "面设置");
        chrome::section(ui, "style-faces", faces, false, |ui| {
            self.style_faces(ui, current)
        });
        let background = self.t("Background settings", "背景设置");
        chrome::section(ui, "style-background", background, false, |ui| {
            self.style_background(ui, current)
        });
        let marks = self.t("Watermark settings", "水印设置");
        chrome::section(ui, "style-watermarks", marks, false, |ui| {
            self.watermark_controls(ui)
        });
    }

    fn style_edges(&mut self, ui: &mut Ui, current: Style) {
        let mut changes = Map::new();
        let mut edges = current.edges;
        if ui.checkbox(&mut edges, self.t("Edges", "边线")).changed() {
            changes.insert("edges".into(), json!(edges));
        }
        self.style_color(
            ui,
            "edge_color",
            self.t("Edge color", "边线颜色"),
            current.edge_color,
            None,
        );

        ui.add_space(6.0);
        let profiles = self.style_edge_amount(
            ui,
            &mut changes,
            EdgeAmount {
                toggle: "profiles",
                label: self.t("Profiles", "轮廓"),
                enabled: current.profiles,
                key: "profile_width",
                help: self.t(
                    "Profile width in screen pixels.",
                    "轮廓宽度以屏幕像素为单位。",
                ),
                value: current.profile_width.into(),
                range: 1..=20,
            },
        );
        ui.add_enabled_ui(profiles, |ui| {
            let cap = style_choice(
                ui,
                "profile_cap",
                self.t("Profile cap", "轮廓线帽"),
                current.profile_cap,
                [
                    (ProfileCap::Butt, self.t("Square flush", "齐平方头")),
                    (ProfileCap::Round, self.t("Round flush", "齐平圆头")),
                    (ProfileCap::Square, self.t("Square extended", "延长方头")),
                    (
                        ProfileCap::RoundExtended,
                        self.t("Round extended", "延长圆头"),
                    ),
                ],
            );
            if cap != current.profile_cap {
                changes.insert("profile_cap".into(), json!(cap));
            }
        });

        ui.add_space(6.0);
        self.style_edge_amount(
            ui,
            &mut changes,
            EdgeAmount {
                toggle: "depth_cue",
                label: self.t("Depth cue", "景深线宽"),
                enabled: current.depth_cue,
                key: "depth_cue_width",
                help: self.t(
                    "Width of nearby edges. Distant edges become thinner.",
                    "设置近处线宽。远处的边线会变细。",
                ),
                value: current.depth_cue_width.into(),
                range: 1..=20,
            },
        );
        self.style_edge_amount(
            ui,
            &mut changes,
            EdgeAmount {
                toggle: "extensions",
                label: self.t("Edge extensions", "边线延长"),
                enabled: current.extensions,
                key: "extension_length",
                help: self.t(
                    "Positive values extend edges. Negative values shorten them.",
                    "正值延长边线，负值缩短边线。",
                ),
                value: current.extension_length.into(),
                range: -50..=50,
            },
        );

        ui.add_space(6.0);
        let (key, help, value) = if current.endpoint_type == EndpointType::Default {
            (
                "endpoint_length",
                self.t("Endpoint stroke length.", "端点笔画长度。"),
                current.endpoint_length,
            )
        } else {
            (
                "endpoint_size",
                self.t(
                    "Marker size in screen pixels.",
                    "标记大小以屏幕像素为单位。",
                ),
                current.endpoint_size,
            )
        };
        let endpoints = self.style_edge_amount(
            ui,
            &mut changes,
            EdgeAmount {
                toggle: "endpoints",
                label: self.t("Endpoints", "端点"),
                enabled: current.endpoints,
                key,
                help,
                value: value.into(),
                range: 1..=50,
            },
        );
        ui.add_enabled_ui(endpoints, |ui| {
            let shape = style_choice(
                ui,
                "endpoint_type",
                self.t("Endpoint type", "端点类型"),
                current.endpoint_type,
                [
                    (EndpointType::Default, self.t("Default stroke", "默认笔画")),
                    (EndpointType::Round, self.t("Round dot", "圆点")),
                    (EndpointType::Square, self.t("Square dot", "方点")),
                    (EndpointType::Triangle, self.t("Triangle", "三角形")),
                ],
            );
            if shape != current.endpoint_type {
                changes.insert("endpoint_type".into(), json!(shape));
            }
        });
        if !changes.is_empty() {
            self.set_appearance(ui, "style", Value::Object(changes));
        }
    }

    fn style_faces(&mut self, ui: &mut Ui, current: Style) {
        let options = [
            (FaceMode::Textures, self.t("Textures", "纹理")),
            (FaceMode::Shaded, self.t("Shaded", "着色")),
            (FaceMode::HiddenLine, self.t("Hidden line", "隐藏线")),
            (FaceMode::Monochrome, self.t("Monochrome", "单色")),
            (FaceMode::Wireframe, self.t("Wireframe", "线框")),
        ];
        let mut mode = current.face_mode;
        let title = options
            .iter()
            .find(|(value, _)| *value == mode)
            .map_or(options[0].1, |(_, title)| *title);
        style_field(ui, self.t("Face mode", "面模式"), 132.0, |ui, label| {
            chrome::combo_box("style-face-mode")
                .width(ui.available_width())
                .selected_text(title)
                .truncate()
                .show_ui(ui, |ui| {
                    for (value, title) in options {
                        chrome::combo_option(ui, &mut mode, value, title);
                    }
                })
                .response
                .labelled_by(label)
                .on_hover_text(title);
        });
        if mode != current.face_mode {
            self.set_appearance(ui, "style", json!({"face_mode": mode}));
        }

        self.style_color(
            ui,
            "front_color",
            self.t("Front color", "正面颜色"),
            current.front_color,
            None,
        );
        self.style_color(
            ui,
            "back_color",
            self.t("Back color", "背面颜色"),
            current.back_color,
            Some(current.back_color_auto),
        );
        ui.add_space(6.0);
        self.style_flag(
            ui,
            "material_transparency",
            self.t("Material transparency", "材质透明度"),
            current.material_transparency,
        );
        let xray = self.style_flag(ui, "xray", self.t("X-ray", "X光"), current.xray);
        ui.add_enabled_ui(xray, |ui| {
            let label = self.t("X-ray opacity", "X射线不透明度");
            if let Some(value) = style_opacity(ui, label, current.xray_opacity) {
                self.set_appearance(ui, "style", json!({"xray_opacity": value}));
            }
        });
    }

    fn style_background(&mut self, ui: &mut Ui, current: Style) {
        self.style_color(
            ui,
            "background",
            self.t("Background", "背景颜色"),
            current.background,
            None,
        );
        ui.add_space(6.0);
        self.style_flag(ui, "sky", self.t("Sky", "天空"), current.sky);
        self.style_color(
            ui,
            "sky_color",
            self.t("Sky color", "天空颜色"),
            current.sky_color,
            None,
        );
        self.style_color(
            ui,
            "horizon_color",
            self.t("Horizon color", "地平线颜色"),
            current
                .horizon_color
                .unwrap_or(current.horizon_color_effective),
            Some(current.horizon_color.is_none()),
        );
        ui.add_space(6.0);
        self.style_flag(ui, "ground", self.t("Ground", "地面"), current.ground);
        self.style_color(
            ui,
            "ground_color",
            self.t("Ground color", "地面颜色"),
            current.ground_color,
            None,
        );
        self.style_flag(
            ui,
            "ground_grid",
            self.t("Ground grid", "地面网格"),
            current.ground_grid,
        );
    }

    fn style_flag(&mut self, ui: &mut Ui, key: &str, label: &str, mut value: bool) -> bool {
        if ui.checkbox(&mut value, label).changed() {
            self.set_appearance(ui, "style", json!({(key): value}));
        }
        value
    }

    fn style_edge_amount(
        &self,
        ui: &mut Ui,
        changes: &mut Map<String, Value>,
        amount: EdgeAmount<'_>,
    ) -> bool {
        let draft_id = ui.make_persistent_id(("edge pixels", amount.key));
        let mut value = ui.data(|data| {
            data.get_temp::<(i16, i16)>(draft_id)
                .filter(|(origin, _)| *origin == amount.value)
                .map_or(amount.value, |(_, value)| value)
        });
        let mut enabled = amount.enabled;
        let label_width = label_column(ui);
        let number_width = if self.chinese { 82.0 } else { 72.0 };
        let response = ui
            .horizontal_wrapped(|ui| {
                let toggle = ui
                    .allocate_ui_with_layout(
                        vec2(label_width.min(ui.available_width()), CONTROL_HEIGHT),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.checkbox(&mut enabled, amount.label)
                        },
                    )
                    .inner;
                ui.add_enabled_ui(enabled || amount.enabled, |ui| {
                    ui.style_mut().drag_value_text_style = egui::TextStyle::Body;
                    ui.spacing_mut().interact_size.x = number_width;
                    ui.add(
                        egui::DragValue::new(&mut value)
                            .range(amount.range)
                            .suffix(self.t(" px", " 像素"))
                            .update_while_editing(false),
                    )
                    .labelled_by(toggle.id)
                    .on_hover_text(amount.help)
                    .on_disabled_hover_text(amount.help)
                })
                .inner
            })
            .inner;
        if enabled != amount.enabled {
            changes.insert(amount.toggle.into(), json!(enabled));
        }
        if response.dragged() {
            ui.data_mut(|data| data.insert_temp(draft_id, (amount.value, value)));
        } else {
            ui.data_mut(|data| data.remove::<(i16, i16)>(draft_id));
            if response.enabled()
                && value != amount.value
                && (response.changed() || response.drag_stopped())
            {
                changes.insert(amount.key.into(), json!(value));
            }
        }
        enabled
    }

    fn style_color(
        &mut self,
        ui: &mut Ui,
        key: &str,
        label: &str,
        color: [f32; 3],
        automatic: Option<bool>,
    ) {
        let minimum_width = if automatic == Some(true) { 148.0 } else { 52.0 };
        let result = style_field(ui, label, minimum_width, |ui, label_id| {
            let [r, g, b] = color.map(|channel| (channel * 255.0).round() as u8);
            let swatch = Color32::from_rgb(r, g, b);
            let button = ui
                .add(
                    egui::Button::new("")
                        .fill(swatch)
                        .stroke(Stroke::new(1.0_f32, chrome::colors(ui).line))
                        .min_size(vec2(52.0, CONTROL_HEIGHT)),
                )
                .labelled_by(label_id)
                .on_hover_text(label);
            button.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
            if automatic == Some(true) {
                ui.label(RichText::new(self.t("Automatic", "自动")).color(chrome::colors(ui).muted));
            }
            let popup =
                chrome::menu(&button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            if !ui.is_enabled() {
                egui::Popup::close_id(ui.ctx(), popup.get_id());
                return None;
            }
            let draft_id = popup.get_id().with("style-color");
            let origin = (swatch, automatic);
            if button.clicked() {
                ui.data_mut(|data| data.remove::<ColorDraft>(draft_id));
            }
            popup
                .show(|ui| {
                    let mut draft = ui.data(|data| {
                        data.get_temp::<ColorDraft>(draft_id)
                            .filter(|draft| draft.origin == origin)
                            .map_or(swatch, |draft| draft.value)
                    });
                    let screen = ui.ctx().content_rect().size();
                    ui.spacing_mut().slider_width =
                        (screen.x - 48.0).min(screen.y - 184.0).clamp(120.0, 238.0);
                    egui::color_picker::color_picker_color32(
                        ui,
                        &mut draft,
                        egui::color_picker::Alpha::Opaque,
                    );
                    ui.data_mut(|data| {
                        data.insert_temp(
                            draft_id,
                            ColorDraft {
                                origin,
                                value: draft,
                            },
                        )
                    });

                    let mut result = None;
                    ui.horizontal_wrapped(|ui| {
                        let apply = chrome::dialog_primary(self.t("Apply", "应用"));
                        if ui.add_enabled(draft != swatch, apply).clicked() {
                            let rgb = [draft.r(), draft.g(), draft.b()]
                                .map(|channel| f32::from(channel) / 255.0);
                            result = Some(json!(rgb));
                            ui.close();
                        }
                        if automatic == Some(false)
                            && ui.button(self.t("Use automatic", "使用自动颜色")).clicked()
                        {
                            result = Some(Value::Null);
                            ui.close();
                        }
                        if ui
                            .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                            .clicked()
                        {
                            ui.close();
                        }
                    });
                    result
                })
                .and_then(|popup| popup.inner)
        });
        if let Some(color) = result {
            self.set_appearance(ui, "style", json!({(key): color}));
        }
    }
}

fn label_column(ui: &Ui) -> f32 {
    // Reserve room for the widest paired controls before stacking a field.
    (ui.available_width() - 148.0 - ui.spacing().item_spacing.x).clamp(100.0, 152.0)
}

pub(super) fn style_field<R>(
    ui: &mut Ui,
    title: &str,
    control_width: f32,
    control: impl FnOnce(&mut Ui, Id) -> R,
) -> R {
    let label_width = ui
        .painter()
        .layout_no_wrap(
            title.to_owned(),
            egui::TextStyle::Body.resolve(ui.style()),
            chrome::colors(ui).ink,
        )
        .size()
        .x
        .max(label_column(ui));
    if ui.available_width() >= label_width + control_width + ui.spacing().item_spacing.x {
        ui.horizontal(|ui| {
            let label = ui
                .allocate_ui_with_layout(
                    vec2(label_width, CONTROL_HEIGHT),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(label_width);
                        ui.label(title)
                    },
                )
                .inner;
            control(ui, label.id)
        })
        .inner
    } else {
        let label = ui.label(title);
        ui.horizontal(|ui| control(ui, label.id)).inner
    }
}

fn style_choice<T: Copy + PartialEq, const N: usize>(
    ui: &mut Ui,
    key: &str,
    title: &str,
    current: T,
    options: [(T, &str); N],
) -> T {
    let mut value = current;
    let selected = options
        .iter()
        .find(|(option, _)| *option == current)
        .map_or("", |(_, label)| *label);
    style_field(ui, title, 132.0, |ui, label| {
        chrome::combo_box(key)
            .width(ui.available_width())
            .truncate()
            .selected_text(selected)
            .show_ui(ui, |ui| {
                for (option, label) in options {
                    if chrome::combo_option(ui, &mut value, option, label).clicked() {
                        ui.close();
                    }
                }
            })
            .response
            .labelled_by(label)
            .on_hover_text(selected);
    });
    value
}

fn style_opacity(ui: &mut Ui, title: &str, current: u8) -> Option<u8> {
    let draft = ui.make_persistent_id(("xray-opacity-drag", current));
    let mut value = ui
        .data(|data| data.get_temp::<u8>(draft))
        .unwrap_or(current);
    let response = style_field(ui, title, 116.0, |ui, label| {
        ui.spacing_mut().slider_width = (ui.available_width() - 50.0).clamp(56.0, 200.0);
        let response = ui
            .add(egui::Slider::new(&mut value, 20..=80).show_value(false))
            .labelled_by(label);
        ui.label(format!("{value}%"));
        response
    });
    if response.dragged() {
        ui.data_mut(|data| data.insert_temp(draft, value));
        None
    } else {
        ui.data_mut(|data| data.remove::<u8>(draft));
        (value != current && (response.changed() || response.drag_stopped())).then_some(value)
    }
}
