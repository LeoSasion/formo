// SPDX-License-Identifier: GPL-3.0-or-later
//! Paper pens are independent of model edge widths and of hatch strokes.
use super::{StyleTargets, Ui, Workbench, chrome, egui, field_row, json, layer_folders::qa};
use crate::api::Layer;
use formo_api::LayerPen;

fn key(pen: LayerPen) -> &'static str {
    match pen {
        LayerPen::Normal => "normal",
        LayerPen::Cut => "cut",
    }
}

impl StyleTargets {
    fn pen(&self, layer: &Layer, pen: LayerPen) -> (Option<f64>, bool) {
        match pen {
            LayerPen::Normal => (layer.drafting.lineweight, self.mixed_normal),
            LayerPen::Cut => (layer.drafting.cut_weight, self.mixed_cut),
        }
    }
}

impl Workbench {
    fn apply_layer_pen(
        &mut self,
        ui: &Ui,
        layer: &Layer,
        targets: &StyleTargets,
        pen: LayerPen,
        mm: Option<f64>,
    ) {
        if !targets.enabled || self.layer_style_targets(layer).binding != targets.binding {
            return;
        }
        let (current, mixed) = targets.pen(layer, pen);
        if mixed || current != mm {
            self.edit_layer_rows(
                ui.ctx(),
                json!({
                    "op":"layer_pen","layer":layer.name,"pen":pen,"mm":mm,
                }),
            );
        }
    }

    fn pen_presets(
        &mut self,
        ui: &mut Ui,
        layer: &Layer,
        targets: &StyleTargets,
        pen: LayerPen,
        prefix: &str,
    ) {
        let (current, mixed) = targets.pen(layer, pen);
        ui.set_min_width(154.);
        let reset = chrome::menu_row(
            ui,
            self.t("From sheet", "随图纸"),
            "",
            !mixed && current.is_none(),
            targets.enabled,
        );
        qa(ui, &format!("{prefix}-default"), &reset);
        if reset.clicked() {
            self.apply_layer_pen(ui, layer, targets, pen, None);
            ui.close();
        }
        for hundredths in [13, 18, 25, 35, 50, 70, 100] {
            let mm = f64::from(hundredths) / 100.;
            let item = chrome::menu_row(
                ui,
                &format!("{mm:.2} mm"),
                "",
                !mixed && current == Some(mm),
                targets.enabled,
            );
            // Preview only: the actual section stroke follows the viewport style.
            let x = item.rect.right() - 12.;
            ui.painter().hline(
                (x - 38.)..=x,
                item.rect.center().y,
                egui::Stroke::new((mm as f32 * 6.).clamp(1., 6.), ui.visuals().text_color()),
            );
            qa(ui, &format!("{prefix}-{hundredths:03}"), &item);
            if item.clicked() {
                self.apply_layer_pen(ui, layer, targets, pen, Some(mm));
                ui.close();
            }
        }
    }

    pub(super) fn layer_pen_menu(&mut self, ui: &mut Ui, layer: &Layer, targets: &StyleTargets) {
        for (pen, label) in [
            (LayerPen::Normal, self.t("Paper line width", "纸面线宽")),
            (LayerPen::Cut, self.t("Cut width", "剖切线宽")),
        ] {
            let name = key(pen);
            let menu = ui.menu_button(label, |ui| {
                self.pen_presets(
                    ui,
                    layer,
                    targets,
                    pen,
                    &format!("qa-layer-menu-pen-{name}"),
                )
            });
            qa(ui, &format!("qa-layer-pen-{name}-menu"), &menu.response);
        }
    }

    pub(super) fn layer_pen_controls(
        &mut self,
        ui: &mut Ui,
        layer: &Layer,
        targets: &StyleTargets,
    ) {
        if ui.available_width() >= 342. {
            ui.columns(2, |cols| {
                self.layer_pen_field(&mut cols[0], layer, targets, LayerPen::Normal, true);
                self.layer_pen_field(&mut cols[1], layer, targets, LayerPen::Cut, true);
            });
        } else {
            for pen in [LayerPen::Normal, LayerPen::Cut] {
                self.layer_pen_field(ui, layer, targets, pen, false);
            }
        }
    }

    fn layer_pen_field(
        &mut self,
        ui: &mut Ui,
        layer: &Layer,
        targets: &StyleTargets,
        pen: LayerPen,
        paired: bool,
    ) {
        let name = key(pen);
        let prefix = format!("qa-layer-pen-{name}");
        let (width, mixed) = targets.pen(layer, pen);
        let (label, hint) = match pen {
            LayerPen::Normal => (
                if paired {
                    self.t("Paper", "纸面线宽")
                } else {
                    self.t("Paper width", "纸面线宽")
                },
                self.t(
                    "Paper line width in mm. Model edges keep their screen width.",
                    "纸面线宽，单位毫米。建模视口的普通边线宽度保持不变。",
                ),
            ),
            LayerPen::Cut => (
                if paired {
                    self.t("Cut", "剖切线宽")
                } else {
                    self.t("Cut width", "剖切线宽")
                },
                self.t(
                    "Section cut width in mm. Affects model cut lines only with layer hatches.",
                    "剖切线宽，单位毫米。仅按图层填充时影响视口剖切线。",
                ),
            ),
        };
        let tip = if targets.enabled {
            let guide = self.t(
                "0.05–5 mm, up to three decimal places. Enter applies, Esc cancels. Clear to follow the sheet.",
                "0.05–5 毫米，最多三位小数。回车应用，Esc 取消。清空恢复随图纸。",
            );
            format!("{hint}\n{guide}")
        } else {
            self.t(
                "Select up to 256 visible, unlocked layers outside group editing.",
                "请在组编辑外选择最多 256 个可见、未锁定的图层。",
            )
            .into()
        };
        field_row(ui, label, |ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            let original = width
                .filter(|_| !mixed)
                .map(|v| v.to_string())
                .unwrap_or_default();
            let hint = if mixed {
                self.t("Mixed", "混合")
            } else {
                self.t("Sheet", "随图纸")
            };
            let (input, submitted) =
                targets.number(ui, name, original, hint, if paired { 49. } else { 72. });
            qa(ui, &prefix, &input);
            #[cfg(any(test, feature = "qa-benchmark"))]
            ui.ctx().data_mut(|d| {
                d.insert_temp(egui::Id::new(format!("{prefix}-enabled")), targets.enabled);
                d.insert_temp(egui::Id::new(format!("{prefix}-mixed")), mixed);
            });
            input.on_hover_text(tip.as_str()).on_disabled_hover_text(tip.as_str());
            if let Some(text) = submitted {
                let raw = text.trim().replace(',', ".");
                if raw.is_empty() {
                    self.apply_layer_pen(ui, layer, targets, pen, None);
                } else if let Ok(mm) = raw.parse::<f64>()
                    && formo_api::Layer::valid_pen_mm(mm)
                {
                    self.apply_layer_pen(ui, layer, targets, pen, Some(mm));
                } else {
                    self.command_notice = Some((
                        ui.input(|i| i.time) + 4.,
                        self.t(
                            "Enter 0.05–5 mm with up to three decimal places.",
                            "请输入 0.05 至 5 毫米，最多三位小数。",
                        )
                        .into(),
                    ));
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_secs(4));
                }
            }
            ui.add_enabled_ui(targets.enabled, |ui| {
                let picker = chrome::combo_box(targets.binding.with(("pen", name)))
                    .width(if paired { 50. } else { 64. })
                    .height(chrome::menu_list_height(352.))
                    .selected_text("mm")
                    .show_ui(ui, |ui| self.pen_presets(ui, layer, targets, pen, &prefix));
                qa(ui, &format!("{prefix}-presets"), &picker.response);
                picker
                    .response
                    .on_hover_text(tip.as_str())
                    .on_disabled_hover_text(tip.as_str());
            });
        });
    }
}
