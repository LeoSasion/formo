use eframe::egui::{
    self, Color32, FontId, Painter, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, Vec2,
};
use serde_json::json;

use crate::viewport::WatermarkLayer;

use super::{
    EndpointType, FaceMode, Preset, ProfileCap, Style, Workbench, chrome,
    watermarks::WatermarkEditor,
};

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(super) enum StylePage {
    #[default]
    Browse,
    Edit,
    Mix,
}

pub(super) enum LibraryPrompt {
    Save(String),
    Delete(String),
}

impl Workbench {
    pub(in crate::app) fn styles_panel(&mut self, ui: &mut Ui) {
        let style = ui.style_mut();
        chrome::paper_controls(style);
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.interact_size.y = 36.0;
        for role in [egui::TextStyle::Body, egui::TextStyle::Button] {
            style.text_styles.insert(role, FontId::proportional(16.0));
        }
        ui.add_space(14.0);
        ui.label(
            RichText::new(self.t("Styles", "样式"))
                .font(FontId::new(22.0, chrome::heading_family())),
        );
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() && self.appearance.catalog.is_none() {
            self.request_appearance_catalog(ui.ctx());
        }
        #[cfg(not(target_arch = "wasm32"))]
        let current = if self.is_native() {
            self.native_style_name()
        } else {
            Some(self.appearance.document.name.clone())
        };
        #[cfg(target_arch = "wasm32")]
        let current = Some(self.appearance.document.name.clone());
        ui.horizontal(|ui| {
            ui.colored_label(chrome::colors(ui).muted, self.t("Current style", "当前样式"));
            let name = match current.as_deref() {
                Some(name) => Self::style_name(name, self.chinese),
                None if self.appearance.document.style == Style::default()
                    && self.viewport.modeling_aids().is_default() =>
                {
                    self.t("Project defaults", "工程初始外观")
                }
                None => self.t("Custom", "自定义"),
            };
            ui.add(egui::Label::new(name).truncate())
                .on_hover_text(name);
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let size = egui::vec2(ui.available_width() / 3.0, 36.0);
            for (page, text) in [
                (StylePage::Browse, self.t("Select", "选择")),
                (StylePage::Edit, self.t("Edit", "编辑")),
                (StylePage::Mix, self.t("Mix", "混合")),
            ] {
                let active = self.appearance.page == page;
                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                super::style_selection(ui, rect, &response, active, text);
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    text,
                    FontId::proportional(16.0),
                    chrome::colors(ui).ink,
                );
                if response.clicked() {
                    self.appearance.page = page;
                }
            }
        });
        ui.separator();
        if let Some(error) = &self.appearance.catalog_error {
            ui.label(error);
            if ui.button(self.t("Reload styles", "重新载入样式")).clicked() {
                self.request_appearance_catalog(ui.ctx());
            }
        }
        if self.appearance.catalog.is_none() && self.appearance.page != StylePage::Edit {
            if self.appearance.pending.is_some() {
                ui.spinner();
            }
            return;
        }
        let page = self.appearance.page;
        egui::ScrollArea::vertical()
            .id_salt(("style page", page))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_enabled_ui(
                    self.session.is_some() && !self.busy && self.appearance.pending.is_none(),
                    |ui| match page {
                        StylePage::Browse => self.browse_styles(ui, current.as_deref()),
                        StylePage::Edit => self.style_editor(ui),
                        StylePage::Mix => self.style_mix(ui),
                    },
                );
            });
    }

    fn browse_styles(&mut self, ui: &mut Ui, current: Option<&str>) {
        let builtin = self.t("Built-in styles", "内置样式");
        let user = self.t("My styles", "我的样式");
        chrome::combo_box("style library collection")
            .width(ui.available_width())
            .selected_text(if self.appearance.my_styles {
                user
            } else {
                builtin
            })
            .show_ui(ui, |ui| {
                chrome::combo_option(ui, &mut self.appearance.my_styles, false, builtin);
                chrome::combo_option(ui, &mut self.appearance.my_styles, true, user);
            });
        ui.add_space(4.0);
        let collection = if self.appearance.my_styles {
            "user"
        } else {
            "builtin"
        };
        let watermark_endpoint = self
            .appearance
            .my_styles
            .then(|| {
                if self.is_native() {
                    Some(String::new())
                } else {
                    self.session_url("watermark-image")
                }
            })
            .flatten();
        let Some(catalog) = &self.appearance.catalog else {
            return;
        };
        let presets: Vec<_> = catalog
            .styles
            .iter()
            .filter(|p| p.collection == collection)
            .collect();
        let chinese = self.chinese;
        let delete_label = self.t("Delete style…", "删除样式…");
        let mut apply = None;
        let mut delete = None;
        let mut save = false;
        if presets.is_empty() {
            ui.colored_label(
                chrome::colors(ui).muted,
                self.t("No saved styles yet.", "还没有已保存的样式。"),
            );
        } else {
            let gap = ui.spacing().item_spacing.x;
            let columns = ((ui.available_width() + gap) / (92.0 + gap))
                .floor()
                .clamp(1.0, 3.0) as usize;
            let width = (ui.available_width() - (columns - 1) as f32 * gap) / columns as f32;
            for row in presets.chunks(columns) {
                ui.horizontal(|ui| {
                    for &preset in row {
                        let label = if self.appearance.my_styles {
                            &preset.name
                        } else {
                            Self::style_name(&preset.name, chinese)
                        };
                        let response = preset_card(
                            ui,
                            preset,
                            label,
                            Some(preset.name.as_str()) == current,
                            width,
                            Sense::click(),
                            watermark_endpoint
                                .as_deref()
                                .map(|url| (&mut self.appearance.watermarks, url)),
                        );
                        if response.clicked() {
                            apply = Some(preset.name.clone());
                        }
                        if self.appearance.my_styles {
                            chrome::context_menu(&response).show(|ui| {
                                if chrome::menu_row(ui, delete_label, "", false, true).clicked() {
                                    delete = Some(preset.name.clone());
                                    ui.close();
                                }
                            });
                        }
                    }
                });
            }
        }
        ui.add_space(8.0);
        let can_delete = current
            .filter(|name| self.appearance.my_styles && presets.iter().any(|p| p.name == *name));
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(self.t("Save current style…", "保存当前样式…"))
                .clicked()
            {
                save = true;
            }
            if let Some(name) = can_delete
                && ui.button(self.t("Delete…", "删除…")).clicked()
            {
                delete = Some(name.to_owned());
            }
        });
        if save {
            self.appearance.prompt = Some(LibraryPrompt::Save(String::new()));
        } else if let Some(name) = delete {
            self.appearance.prompt = Some(LibraryPrompt::Delete(name));
        } else if let Some(name) = apply {
            self.edit(
                ui.ctx(),
                json!({"op":"style_apply", "name":name, "collection":collection}),
            );
        }
    }

    pub(in crate::app) fn styles_dialog(&mut self, ctx: &egui::Context) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.watermark_removal_dialog(ctx) {
            return;
        }
        let Some(mut prompt) = self.appearance.prompt.take() else {
            return;
        };
        let pending = self.appearance.pending.is_some();
        let mut send = None;
        let mut cancel = false;
        let modal = chrome::modal(ctx, "manage style", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 368.0));
            let (name, op, action, valid) = match &mut prompt {
                LibraryPrompt::Save(text) => {
                    chrome::dialog_title(ui, self.t("Save current style", "保存当前样式"));
                    let empty = text.is_empty();
                    let field = ui.add_enabled(
                        !pending,
                        chrome::dialog_input(
                            egui::TextEdit::singleline(text)
                                .hint_text(self.t("Style name", "样式名称"))
                                .char_limit(120),
                        ),
                    );
                    if empty && ui.memory(|m| m.focused().is_none()) {
                        field.request_focus();
                    }
                    let name = text.trim();
                    let exists = self
                        .appearance
                        .catalog
                        .as_ref()
                        .is_some_and(|c| c.styles.iter().any(|p| p.name == name));
                    if exists {
                        ui.label(self.t("This name is already in use.", "此名称已被使用。"));
                    }
                    (
                        name,
                        "style_save",
                        self.t("Save", "保存"),
                        !name.is_empty() && !exists,
                    )
                }
                LibraryPrompt::Delete(name) => {
                    chrome::dialog_title(ui, self.t("Delete saved style", "删除已保存的样式"));
                    ui.label(if self.chinese {
                        format!("从「我的样式」中删除「{name}」？")
                    } else {
                        format!("Delete “{name}” from My styles?")
                    });
                    (
                        name.as_str(),
                        "style_delete",
                        self.t("Delete", "删除"),
                        true,
                    )
                }
            };
            if let Some(error) = &self.appearance.catalog_error {
                ui.label(error);
            }
            chrome::dialog_actions(ui, |ui| {
                if ui
                    .add_enabled(!pending && valid, chrome::dialog_primary(action))
                    .clicked()
                    || (op == "style_save"
                        && !pending
                        && valid
                        && ctx.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    send = Some(json!({"op":op, "name":name, "collection":"user"}));
                }
                cancel = ui
                    .add_enabled(!pending, chrome::dialog_secondary(self.t("Cancel", "取消")))
                    .clicked();
            });
        });
        if !pending && (cancel || modal.should_close()) {
            self.appearance.catalog_error = None;
            return;
        }
        self.appearance.prompt = Some(prompt);
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            if let Some(request) = send
                && let Err(error) = self.edit_native_library(&request)
            {
                self.appearance.catalog_error = Some(error);
            }
            return;
        }
        if let Some(mut request) = send
            && let Some(url) = self.session_url("appearance")
        {
            if let Some(slot) = self.extra_pane() {
                request["pane"] = json!(slot);
            }
            self.fetch_style_catalog(ctx, crate::api::json_request(url, request));
        }
    }
}

pub(super) fn preset_card(
    ui: &mut Ui,
    preset: &Preset,
    label: &str,
    selected: bool,
    width: f32,
    sense: Sense,
    watermarks: Option<(&mut WatermarkEditor, &str)>,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 90.0), sense);
    let caption = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - 28.0), rect.max);
    let sample = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.top() + 29.0),
        Vec2::new(72.0_f32.min(width), 56.0),
    );
    let watermarks = watermarks.filter(|_| {
        preset.watermarks_visible && !preset.watermarks.is_empty() && ui.is_rect_visible(sample)
    });
    style_preview(ui.painter(), sample, preset, watermarks);
    super::style_selection(ui, caption, &response, selected, label);
    let galley = egui::WidgetText::from(RichText::new(label).size(15.0)).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        (width - 6.0).max(1.0),
        egui::TextStyle::Body,
    );
    let position = egui::Align2::CENTER_CENTER
        .anchor_size(caption.center(), galley.size())
        .min;
    ui.painter().galley(position, galley, chrome::colors(ui).ink);
    response.on_hover_text(label)
}

fn style_preview(
    painter: &Painter,
    rect: Rect,
    preset: &Preset,
    mut watermarks: Option<(&mut WatermarkEditor, &str)>,
) {
    let style = preset.style;
    let color = |rgb: [f32; 3], shade: f32| {
        let [r, g, b] = rgb.map(|v| (v * shade * 255.0).round().clamp(0.0, 255.0) as u8);
        Color32::from_rgb(r, g, b)
    };
    let p = |x: f32, y: f32| rect.min + egui::vec2(rect.width() * x, rect.height() * y);
    painter.rect_filled(rect, 0, color(style.background, 1.0));
    if style.sky {
        painter.rect_filled(
            Rect::from_min_max(rect.min, p(1.0, 0.59)),
            0,
            color(style.sky_color, 1.0),
        );
    }
    if style.ground {
        painter.rect_filled(
            Rect::from_min_max(p(0.0, 0.59), rect.max),
            0,
            color(style.ground_color, 1.0),
        );
    }
    if let Some((editor, endpoint)) = &mut watermarks {
        editor.paint_preset_watermarks(painter, rect, preset, endpoint, WatermarkLayer::Background);
    }
    let wire = style.face_mode == FaceMode::Wireframe;
    let top = p(0.49, 0.12);
    let left = p(0.17, 0.31);
    let joint = p(0.49, 0.51);
    let right = p(0.81, 0.31);
    let low_left = p(0.17, 0.67);
    let bottom = p(0.49, 0.87);
    let low_right = p(0.81, 0.67);
    let material = if matches!(style.face_mode, FaceMode::Textures | FaceMode::Shaded) {
        [0.69, 0.55, 0.39]
    } else {
        style.front_color
    };
    for (face, rgb, shade) in [
        (vec![top, right, joint, left], style.front_color, 1.0),
        (
            vec![left, joint, bottom, low_left],
            style.front_color,
            if style.face_mode == FaceMode::HiddenLine {
                1.0
            } else {
                0.88
            },
        ),
        (
            vec![joint, right, low_right, bottom],
            material,
            if style.face_mode == FaceMode::HiddenLine {
                1.0
            } else {
                0.82
            },
        ),
    ] {
        let mut fill = color(rgb, shade);
        if wire {
            fill = Color32::TRANSPARENT;
        } else if style.xray {
            fill = fill.gamma_multiply(f32::from(style.xray_opacity) / 100.0);
        }
        painter.add(Shape::convex_polygon(face, fill, Stroke::NONE));
    }
    if !matches!(style.face_mode, FaceMode::Wireframe | FaceMode::HiddenLine) {
        let mut back = color(style.back_color, 0.88);
        if style.xray {
            back = back.gamma_multiply(f32::from(style.xray_opacity) / 100.0);
        }
        painter.add(Shape::convex_polygon(
            vec![p(0.25, 0.45), p(0.40, 0.54), p(0.40, 0.73), p(0.25, 0.64)],
            back,
            Stroke::NONE,
        ));
    }
    if style.face_mode == FaceMode::Textures {
        for t in [0.2, 0.4, 0.6, 0.8] {
            painter.line_segment(
                [joint.lerp(right, t), bottom.lerp(low_right, t)],
                Stroke::new(0.6_f32, color(material, 0.70)),
            );
        }
    }
    if wire || style.xray {
        let back = p(0.49, 0.47);
        for end in [top, low_left, low_right] {
            let stroke = Stroke::new(0.8_f32, color(style.edge_color, 1.0));
            if wire {
                painter.line_segment([back, end], stroke);
            } else {
                painter.extend(Shape::dashed_line(&[back, end], stroke, 2.0, 2.0));
            }
        }
    }
    preview_edges(
        painter,
        rect,
        style,
        color(style.edge_color, 1.0),
        [top, left, joint, right, low_left, bottom, low_right],
    );
    if let Some((editor, endpoint)) = watermarks {
        editor.paint_preset_watermarks(painter, rect, preset, endpoint, WatermarkLayer::Foreground);
    }
}

fn preview_edges(painter: &Painter, rect: Rect, style: Style, color: Color32, corners: [Pos2; 7]) {
    let [top, left, joint, right, low_left, bottom, low_right] = corners;
    let painter = painter.with_clip_rect(rect);
    let scale = (rect.width() / 100.0).min(rect.height() / 80.0);
    let extension = if style.extensions {
        f32::from(style.extension_length.min(10)) * scale
    } else {
        0.0
    };
    let show_edges = style.edges || style.xray || style.face_mode == FaceMode::Wireframe;
    let mut markers = Vec::new();
    for (a, b, outline) in [
        (top, left, true),
        (top, right, true),
        (left, joint, false),
        (joint, right, false),
        (left, low_left, true),
        (joint, bottom, false),
        (right, low_right, true),
        (low_left, bottom, true),
        (bottom, low_right, true),
    ] {
        let profile = style.profiles && outline;
        if !show_edges && !profile {
            continue;
        }
        let length = (b - a).length();
        let mut start = -extension;
        let mut end = length + extension;
        if start >= end {
            continue;
        }
        let direction = (b - a) / length;
        let position = |distance| a + direction * distance;

        // The cube is an illustration. Its lower edges represent the foreground.
        let depth = ((0.5 * (a.y + b.y) - top.y) / (bottom.y - top.y)).clamp(0.0, 1.0);
        let depth_width = if style.depth_cue {
            1.0 + f32::from(style.depth_cue_width - 1) * depth
        } else {
            1.0
        };
        let profile_width = if profile {
            f32::from(style.profile_width)
        } else {
            1.0
        };
        let width = (depth_width.max(profile_width).min(8.0) * scale).max(1.0);
        let cap = if profile {
            style.profile_cap
        } else {
            ProfileCap::Butt
        };
        let overhang = match cap {
            ProfileCap::Square => (width * 0.5 - 2.0 * scale).max(0.0),
            ProfileCap::RoundExtended => width * 0.5,
            ProfileCap::Butt | ProfileCap::Round => 0.0,
        };
        start -= overhang;
        end += overhang;
        if matches!(cap, ProfileCap::Round | ProfileCap::RoundExtended) {
            let radius = (0.5 * width).min(0.5 * (end - start));
            let left = position(start + radius);
            let right = position(end - radius);
            painter.line_segment([left, right], Stroke::new(width, color));
            painter.circle_filled(left, radius, color);
            painter.circle_filled(right, radius, color);
        } else {
            painter.line_segment([position(start), position(end)], Stroke::new(width, color));
        }

        if !style.endpoints {
            continue;
        }
        if style.endpoint_type == EndpointType::Default {
            let size = (f32::from(style.endpoint_length) * scale).min(0.5 * length);
            for (lo, hi) in [
                (start.max(0.0), end.min(size)),
                (start.max(length - size), end.min(length)),
            ] {
                if lo < hi {
                    painter.line_segment(
                        [position(lo), position(hi)],
                        Stroke::new(width + 2.0 * scale, color),
                    );
                }
            }
        } else {
            for point in [a, b] {
                if !markers.contains(&point) {
                    markers.push(point);
                }
            }
        }
    }

    let size = f32::from(style.endpoint_size) * scale;
    let r = 0.5 * size;
    for center in markers {
        match style.endpoint_type {
            EndpointType::Round => {
                painter.circle_filled(center, r, color);
            }
            EndpointType::Square => {
                painter.rect_filled(Rect::from_center_size(center, Vec2::splat(size)), 0, color);
            }
            EndpointType::Triangle => {
                painter.add(Shape::convex_polygon(
                    vec![
                        center + egui::vec2(0.0, -r),
                        center + egui::vec2(r, r),
                        center + egui::vec2(-r, r),
                    ],
                    color,
                    Stroke::NONE,
                ));
            }
            EndpointType::Default => {}
        }
    }
}
