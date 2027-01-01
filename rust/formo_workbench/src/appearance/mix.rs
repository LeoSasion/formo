use eframe::egui::{self, RichText, Sense, Ui, Vec2};
use serde_json::json;

use super::{Workbench, chrome, preset_card};

#[derive(Default)]
pub(super) struct MixState {
    my_styles: bool,
    source: Option<String>,
}

struct DraggedPreset {
    collection: &'static str,
    name: String,
}

impl Workbench {
    pub(super) fn style_mix(&mut self, ui: &mut Ui) {
        let Some(catalog) = &self.appearance.catalog else {
            return;
        };

        let mut my_styles = self.appearance.mix.my_styles;
        let builtin_label = self.t("Built-in styles", "内置样式");
        let user_label = self.t("My styles", "我的样式");
        chrome::combo_box("style-mix-collection")
            .width(ui.available_width())
            .selected_text(if my_styles { user_label } else { builtin_label })
            .show_ui(ui, |ui| {
                chrome::combo_option(ui, &mut my_styles, false, builtin_label);
                chrome::combo_option(ui, &mut my_styles, true, user_label);
            });

        if self.appearance.mix.my_styles != my_styles {
            self.appearance.mix.my_styles = my_styles;
            self.appearance.mix.source = None;
        }
        let collection = if my_styles { "user" } else { "builtin" };
        let watermark_endpoint = my_styles
            .then(|| {
                if self.is_native() {
                    Some(String::new())
                } else {
                    self.session_url("watermark-image")
                }
            })
            .flatten();
        let chinese = self.chinese;
        let sources: Vec<_> = catalog
            .styles
            .iter()
            .filter(|s| s.collection == collection)
            .collect();
        let selected = sources
            .iter()
            .position(|s| Some(&s.name) == self.appearance.mix.source.as_ref());
        if selected.is_none() {
            self.appearance.mix.source = None;
        }
        if sources.is_empty() {
            let hint = if my_styles {
                self.t(
                    "To add a source, open Select and choose Save current style…",
                    "要添加来源，请在「选择」页点击「保存当前样式…」。",
                )
            } else {
                self.t("No built-in styles available.", "暂无内置样式。")
            };
            ui.label(RichText::new(hint).color(chrome::colors(ui).muted));
            return;
        }
        let label = |i: usize| {
            let name = &sources[i].name;
            if my_styles {
                name.as_str()
            } else {
                Self::style_name(name, chinese)
            }
        };
        let name = selected.map_or(self.t("Choose source style", "选择来源样式"), label);
        if ui.clip_rect().height() < 430.0 {
            let mut next = selected;
            let source_id = "style-mix-source";
            let button_id = ui.make_persistent_id(egui::Id::new(source_id));
            chrome::combo_box(source_id)
                .width(ui.available_width())
                .truncate()
                .selected_text(name)
                .show_ui(ui, |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    let opened_with_focus = ui.memory(|m| m.has_focus(button_id));
                    for i in 0..sources.len() {
                        let source = label(i);
                        let option = chrome::combo_option(ui, &mut next, Some(i), source)
                            .on_hover_text(source);
                        if opened_with_focus && i == selected.unwrap_or(0) {
                            option.request_focus();
                        }
                        if option.clicked() {
                            ui.close();
                            ui.memory_mut(|m| m.request_focus(button_id));
                        }
                    }
                })
                .response
                .on_hover_text(name);
            if next != selected {
                self.appearance.mix.source = next.map(|i| sources[i].name.clone());
            }
        } else {
            ui.label(
                RichText::new(self.t(
                    "Click a category or drag a style onto it.",
                    "点击类别，或将样式拖到类别上。",
                ))
                .color(chrome::colors(ui).muted),
            );
            ui.add(egui::Label::new(RichText::new(name).strong()).truncate())
                .on_hover_text(name);
        }
        let source = self.appearance.mix.source.as_deref();
        let mut action = None;
        let width = ui.available_width();
        let gap = ui.spacing().item_spacing.x;
        let target_cols = if width >= 220.0 { 2 } else { 1 };
        let target_width = (width - gap * (target_cols - 1) as f32) / target_cols as f32;
        let categories = [
            ("edges", self.t("Edges", "边线")),
            ("faces", self.t("Faces", "表面")),
            ("background", self.t("Background", "背景")),
            ("watermarks", self.t("Watermarks", "水印")),
            ("modeling", self.t("Modeling", "建模")),
        ];
        for row in categories.chunks(target_cols) {
            ui.horizontal(|ui| {
                for &(key, label) in row {
                    let button = egui::Button::new(label)
                        .min_size(Vec2::new(target_width, 36.0))
                        .corner_radius(0);
                    let target = ui.add_enabled(source.is_some(), button);
                    if target.enabled()
                        && let Some(name) = source
                    {
                        if target.dnd_hover_payload::<DraggedPreset>().is_some() {
                            ui.painter().rect_stroke(
                                target.rect,
                                0,
                                (2.0, chrome::colors(ui).marker),
                                egui::StrokeKind::Inside,
                            );
                        }
                        if let Some(dragged) = target.dnd_release_payload::<DraggedPreset>() {
                            if dragged.collection == collection && dragged.name == name {
                                action = Some((key, dragged.name.clone()));
                            }
                        } else if target.clicked() {
                            action = Some((key, name.to_owned()));
                        }
                    }
                }
            });
        }

        ui.add_space(12.0);
        let columns = ((width + gap) / (112.0 + gap)).floor().max(1.0) as usize;
        let card_width = (width - gap * (columns - 1) as f32) / columns as f32;
        let mut selected_name = None;
        for row in sources.chunks(columns) {
            ui.horizontal(|ui| {
                for &preset in row {
                    let label = if my_styles {
                        &preset.name
                    } else {
                        Self::style_name(&preset.name, chinese)
                    };
                    let selected = self.appearance.mix.source.as_ref() == Some(&preset.name);
                    let response = preset_card(
                        ui,
                        preset,
                        label,
                        selected,
                        card_width,
                        Sense::click_and_drag(),
                        watermark_endpoint
                            .as_deref()
                            .map(|url| (&mut self.appearance.watermarks, url)),
                    );
                    if response.drag_started() {
                        response.dnd_set_drag_payload(DraggedPreset {
                            collection,
                            name: preset.name.clone(),
                        });
                    }
                    if response.clicked() || response.drag_started() {
                        selected_name = Some(preset.name.clone());
                    }
                }
            });
        }
        if let Some(name) = selected_name {
            self.appearance.mix.source = Some(name);
            ui.ctx().request_repaint();
        }
        // Bring the targets back into reach when dragging from a long collection.
        if egui::DragAndDrop::has_payload_of_type::<DraggedPreset>(ui.ctx())
            && let Some(pos) = ui.ctx().pointer_interact_pos()
            && ui.clip_rect().contains(pos)
            && pos.y < ui.clip_rect().top() + 38.0
        {
            ui.scroll_with_delta(Vec2::new(0.0, 360.0 * ui.input(|i| i.stable_dt.min(0.05))));
            ui.ctx().request_repaint();
        }
        if let Some((category, name)) = action {
            self.edit(ui.ctx(), json!({"op":"style_mix", "collection":collection, "name":name, "category":category}));
        }
    }
}
