// SPDX-License-Identifier: GPL-3.0-or-later
//! Whole-layer face transparency is independent of the palette colour's alpha.
use super::{StyleTargets, Ui, Workbench, chrome, egui, json, layer_folders::qa};
use crate::api::Layer;

pub(super) fn percent(opacity: f64) -> f64 {
    ((1. - opacity) * 100_000_000.).round() / 1_000_000.
}

impl Workbench {
    fn apply_transparency(&mut self, ui: &Ui, layer: &Layer, targets: &StyleTargets, value: f64) {
        if !targets.enabled || self.layer_style_targets(layer).binding != targets.binding {
            return;
        }
        let opacity = (100. - value) / 100.;
        if targets.mixed_opacity || opacity != layer.opacity {
            self.edit_layer_rows(
                ui.ctx(),
                json!({
                    "op":"layer_face_opacity", "layer":layer.name, "opacity":opacity,
                }),
            );
        }
    }

    fn transparency_presets(
        &mut self,
        ui: &mut Ui,
        layer: &Layer,
        targets: &StyleTargets,
        prefix: &str,
    ) {
        ui.set_min_width(112.);
        let [r, g, b, _] = layer.rgba.unwrap_or([0, 0, 0, 255]);
        for value in [0, 25, 50, 75] {
            let current = !targets.mixed_opacity && percent(layer.opacity) == f64::from(value);
            let item = chrome::menu_row(ui, &format!("{value} %"), "", current, targets.enabled);
            let rect = egui::Rect::from_center_size(
                item.rect.right_center() - egui::vec2(21., 0.),
                egui::vec2(24., 16.),
            );
            let alpha = ((100 - value) * 255 + 50) / 100;
            egui::color_picker::show_color_at(
                ui.painter(),
                egui::Color32::from_rgba_unmultiplied(r, g, b, alpha as u8),
                rect,
            );
            qa(ui, &format!("{prefix}-{value}"), &item);
            if item.clicked() {
                self.apply_transparency(ui, layer, targets, f64::from(value));
                ui.close();
            }
        }
    }

    pub(super) fn layer_transparency_menu(
        &mut self,
        ui: &mut Ui,
        layer: &Layer,
        targets: &StyleTargets,
    ) {
        let menu = ui.menu_button(self.t("Transparency", "透明度"), |ui| {
            self.transparency_presets(ui, layer, targets, "qa-layer-menu-face")
        });
        qa(ui, "qa-layer-face-menu", &menu.response);
    }

    pub(super) fn layer_transparency_control(
        &mut self,
        ui: &mut Ui,
        layer: &Layer,
        targets: &StyleTargets,
        compact: bool,
    ) {
        let hint = self.t(
            "Face transparency (0–90%). Enter applies, Esc cancels. Layer color alpha is separate.",
            "图层面透明度（0–90%）。回车应用，Esc 取消。与图层颜色的不透明度相互独立。",
        );
        let blocked = self.t(
            "Select up to 256 visible, unlocked layers outside group editing.",
            "请在组编辑外选择最多 256 个可见、未锁定的图层。",
        );

        let original = if targets.mixed_opacity {
            String::new()
        } else {
            percent(layer.opacity).to_string()
        };

        let (number, submitted) = targets.number(
            ui,
            "value",
            original,
            self.t("Mixed", "混合"),
            if compact { 41. } else { 58. },
        );
        qa(ui, "qa-layer-face-transparency", &number);
        #[cfg(any(test, feature = "qa-benchmark"))]
        ui.ctx().data_mut(|d| {
            d.insert_temp(egui::Id::new("qa-layer-face-enabled"), targets.enabled);
            d.insert_temp(egui::Id::new("qa-layer-face-mixed"), targets.mixed_opacity);
        });

        if let Some(text) = submitted {
            let raw = text.trim().trim_end_matches('%').trim().replace(',', ".");
            if let Ok(value) = raw.parse::<f64>()
                && (0.0..=90.).contains(&value)
            {
                self.apply_transparency(ui, layer, targets, value);
            } else {
                self.command_notice = Some((
                    ui.input(|i| i.time) + 4.,
                    self.t(
                        "Enter a transparency from 0 to 90%.",
                        "透明度请输入 0 至 90%。",
                    )
                    .into(),
                ));
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(4));
            }
        }
        number.on_hover_text(hint).on_disabled_hover_text(blocked);
        ui.add_enabled_ui(targets.enabled, |ui| {
            let picker = chrome::combo_box(targets.binding.with("presets"))
                .width(if compact { 40. } else { 48. })
                .selected_text("%")
                .show_ui(ui, |ui| {
                    self.transparency_presets(ui, layer, targets, "qa-layer-face")
                });
            qa(ui, "qa-layer-face-presets", &picker.response);
            picker
                .response
                .on_hover_text(hint)
                .on_disabled_hover_text(blocked);
        });
    }
}
