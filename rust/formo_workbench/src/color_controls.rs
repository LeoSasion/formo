use super::*;
use egui::{
    Align, Align2, FontId, Layout, Mesh, Rect, RichText, Sense, StrokeKind, Ui,
    ecolor::{Hsva, HsvaGamma},
};

#[derive(Clone)]
struct Draft {
    hsv: HsvaGamma,
    hex: String,
    opacity: u8,
    hsv_mode: bool,
}

fn rgb(hsv: HsvaGamma) -> [u8; 3] {
    let [r, g, b, _] = Hsva::from(hsv).to_srgba_unmultiplied();
    [r, g, b]
}

pub(crate) fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

pub(crate) fn read_hex(value: &str) -> Option<[u8; 3]> {
    let value = value.trim().trim_start_matches('#');
    if value.len() != 6 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let number = u32::from_str_radix(value, 16).ok()?;
    Some([(number >> 16) as u8, (number >> 8) as u8, number as u8])
}

fn color([r, g, b]: [u8; 3], opacity: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, ((u16::from(opacity) * 255 + 50) / 100) as u8)
}

pub(crate) fn color_edit(
    ui: &mut Ui,
    value: &mut [u8; 3],
    opacity: Option<&mut u8>,
    label: &str,
    chinese: bool,
) -> egui::Response {
    let alpha = opacity.as_deref().copied().unwrap_or(100);
    let text = hex(*value);
    // Keep the swatch and the first digit aligned even when the hex digits
    // have different widths or the surrounding form stretches the button.
    let font = egui::TextStyle::Button.resolve(ui.style());
    let ink = colors(ui).ink;
    let code = ui.painter().layout_no_wrap(text.clone(), font, ink);
    let width = (code.size().x + 40.).max(104.);
    let mut button = ui.add(egui::Button::new("").min_size(Vec2::new(width, 32.)));
    button.widget_info(|| egui::WidgetInfo::labeled(
        egui::WidgetType::Button, button.enabled(), format!("{label} {text}"),
    ));
    ui.painter().galley(
        button.rect.left_center() + Vec2::new(32., -code.size().y * 0.5), code, ink,
    );
    let swatch = Rect::from_center_size(
        button.rect.left_center() + Vec2::new(14.0, 0.0),
        Vec2::splat(16.0),
    );
    egui::color_picker::show_color_at(ui.painter(), color(*value, alpha), swatch);
    button = button.on_hover_text(label);
    #[cfg(feature = "qa-benchmark")]
    if ui.is_rect_visible(button.rect) {
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                egui::Id::new(format!("qa-swatch-{label}")),
                button.rect.center(),
            )
        });
    }
    let id = button.id.with("color-draft");
    if button.clicked() {
        ui.data_mut(|data| {
            data.insert_temp(
                id,
                Draft {
                    hsv: Hsva::from_srgb(*value).into(),
                    hex: text,
                    opacity: alpha,
                    hsv_mode: false,
                },
            )
        });
    }
    let Some(mut draft) = ui.data(|data| data.get_temp::<Draft>(id)) else {
        return button;
    };
    let t = |en, zh| if chinese { zh } else { en };
    let has_alpha = opacity.is_some();
    let mut apply = false;
    let mut cancel = false;
    let shown = modal(ui.ctx(), "shared-color-editor", |ui| {
        ui.set_width(dialog_width(ui.ctx(), 384.0));
        ui.horizontal(|ui| {
            dialog_title(ui, label);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                cancel = ui.button("×").on_hover_text(t("Close", "关闭")).clicked();
            });
        });
        let mut valid = false;
        egui::ScrollArea::vertical()
            .max_height((ui.ctx().content_rect().height() - 157.0).max(95.0))
            .show(ui, |ui| {
                let original = rgb(draft.hsv);
                let base = draft.hsv;
                let (sv, response) = spectrum(ui, 136.0, [12, 12], false, |s, y| {
                    HsvaGamma {
                        s,
                        v: 1.0 - y,
                        a: 1.0,
                        ..base
                    }
                    .into()
                });
                if let Some(pos) = response.interact_pointer_pos() {
                    draft.hsv.s = ((pos.x - sv.left()) / sv.width()).clamp(0.0, 1.0);
                    draft.hsv.v = (1.0 - (pos.y - sv.top()) / sv.height()).clamp(0.0, 1.0);
                }
                let cursor = sv.lerp_inside(Vec2::new(draft.hsv.s, 1.0 - draft.hsv.v));
                ui.painter()
                    .circle_stroke(cursor, 6.0, Stroke::new(2.0_f32, Color32::WHITE));
                ui.painter()
                    .circle_stroke(cursor, 7.0, Stroke::new(1.0_f32, INK));
                let (hue, response) = spectrum(ui, 12.0, [24, 1], false, |h, _| {
                    HsvaGamma {
                        h,
                        s: 1.0,
                        v: 1.0,
                        a: 1.0,
                    }
                    .into()
                });
                if let Some(pos) = response.interact_pointer_pos() {
                    draft.hsv.h = ((pos.x - hue.left()) / hue.width()).clamp(0.0, 1.0);
                }
                ui.painter().vline(
                    hue.left() + hue.width() * draft.hsv.h,
                    hue.y_range(),
                    Stroke::new(2.0_f32, INK),
                );
                ui.horizontal(|ui| {
                    for (mode, name) in [(false, "RGB"), (true, "HSV")] {
                        if state_button(ui, name, draft.hsv_mode == mode).clicked() {
                            draft.hsv_mode = mode;
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if rgb(draft.hsv) != original {
                            draft.hex = hex(rgb(draft.hsv));
                        }
                        let edit = ui.add(
                            dialog_input(egui::TextEdit::singleline(&mut draft.hex))
                                .desired_width(92.0),
                        );
                        #[cfg(feature = "qa-benchmark")]
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(egui::Id::new("qa-color-hex"), edit.rect.center())
                        });
                        valid = read_hex(&draft.hex).is_some();
                        if edit.changed()
                            && let Some(color) = read_hex(&draft.hex)
                        {
                            draft.hsv = Hsva::from_srgb(color).into();
                        }
                    });
                });
                let before = rgb(draft.hsv);
                ui.columns(3, |columns| {
                    if draft.hsv_mode {
                        let mut values = [
                            draft.hsv.h * 360.0,
                            draft.hsv.s * 100.0,
                            draft.hsv.v * 100.0,
                        ];
                        for (i, column) in columns.iter_mut().enumerate() {
                            column.label(["H", "S", "V"][i]);
                            column.add(
                                egui::DragValue::new(&mut values[i])
                                    .range(if i == 0 { 0.0..=360.0 } else { 0.0..=100.0 })
                                    .max_decimals(1),
                            );
                        }
                        [draft.hsv.h, draft.hsv.s, draft.hsv.v] =
                            [values[0] / 360.0, values[1] / 100.0, values[2] / 100.0];
                    } else {
                        let mut values = before;
                        for (i, column) in columns.iter_mut().enumerate() {
                            column.label(["R", "G", "B"][i]);
                            column.add(egui::DragValue::new(&mut values[i]).range(0..=255));
                        }
                        if values != before {
                            draft.hsv = Hsva::from_srgb(values).into();
                        }
                    }
                });
                if rgb(draft.hsv) != before {
                    draft.hex = hex(rgb(draft.hsv));
                    valid = true;
                }
                if has_alpha {
                    ui.label(t("Opacity", "不透明度"));
                    opacity_control(ui, rgb(draft.hsv), &mut draft.opacity);
                }
                ui.columns(2, |columns| {
                    for (column, name, rgb, opacity) in [
                        (0, t("Current", "当前"), *value, alpha),
                        (1, t("Preview", "预览"), rgb(draft.hsv), draft.opacity),
                    ] {
                        let ui = &mut columns[column];
                        let label = if has_alpha {
                            format!("{name} · {opacity}%")
                        } else {
                            name.to_owned()
                        };
                        ui.label(RichText::new(label).color(colors(ui).muted));
                        egui::color_picker::show_color(
                            ui,
                            color(rgb, opacity),
                            Vec2::new(ui.available_width(), 25.0),
                        );
                    }
                });
                if !valid {
                    ui.colored_label(
                        colors(ui).error,
                        t("Enter six hexadecimal digits.", "请输入六位十六进制颜色。"),
                    );
                }
            });
        dialog_actions(ui, |ui| {
            let ok = ui.add_enabled(valid, dialog_primary(t("Apply", "确定")));
            #[cfg(feature = "qa-benchmark")]
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new("qa-color-apply"), ok.rect.center()));
            apply = ok.clicked();
            cancel |= ui.add(dialog_secondary(t("Cancel", "取消"))).clicked();
        });
    });
    if apply {
        *value = rgb(draft.hsv);
        if let Some(opacity) = opacity {
            *opacity = draft.opacity;
        }
        button.mark_changed();
    }
    let close = apply || cancel || shown.should_close();
    ui.data_mut(|data| {
        if close {
            data.remove::<Draft>(id);
        } else {
            data.insert_temp(id, draft);
        }
    });
    button
}

pub(crate) fn state_button(ui: &mut Ui, label: &str, selected: bool) -> egui::Response {
    let (_, rect) = ui.allocate_space(Vec2::new(40.0, 32.0));
    let response = ui.interact(rect, ui.id().with(label), Sense::click());
    paint_control(ui, &response, rect, selected);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(16.0),
        colors(ui).ink,
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            response.enabled(),
            selected,
            label,
        )
    });
    response
}

fn spectrum(
    ui: &mut Ui,
    height: f32,
    divisions: [u32; 2],
    checkered: bool,
    sample: impl Fn(f32, f32) -> Color32,
) -> (Rect, egui::Response) {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), height),
        Sense::click_and_drag(),
    );
    if checkered {
        egui::color_picker::show_color_at(ui.painter(), Color32::TRANSPARENT, rect);
    }
    let [nx, ny] = divisions;
    let mut mesh = Mesh::default();
    for y in 0..=ny {
        for x in 0..=nx {
            let (u, v) = (x as f32 / nx as f32, y as f32 / ny as f32);
            mesh.colored_vertex(rect.lerp_inside(Vec2::new(u, v)), sample(u, v));
            if x < nx && y < ny {
                let i = y * (nx + 1) + x;
                mesh.add_triangle(i, i + 1, i + nx + 1);
                mesh.add_triangle(i + 1, i + nx + 2, i + nx + 1);
            }
        }
    }
    ui.painter().add(egui::Shape::mesh(mesh));
    ui.painter()
        .rect_stroke(rect, 0.0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
    (rect, response)
}

fn opacity_control(ui: &mut Ui, rgb: [u8; 3], opacity: &mut u8) {
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 74.0).max(70.0);
        ui.allocate_ui(Vec2::new(width, 26.0), |ui| {
            ui.set_width(width);
            let (rail, response) = spectrum(ui, 22.0, [1, 1], true, |alpha, _| {
                color(rgb, (alpha * 100.0).round() as u8)
            });
            if let Some(pointer) = response.interact_pointer_pos() {
                let value = ((pointer.x - rail.left()) / rail.width()).clamp(0.0, 1.0);
                *opacity = (value * 100.0).round() as u8;
            }
            let x = rail.left() + rail.width() * f32::from(*opacity) / 100.0;
            let handle = Rect::from_center_size(
                egui::pos2(
                    x.clamp(rail.left() + 4.0, rail.right() - 4.0),
                    rail.center().y,
                ),
                Vec2::new(8.0, rail.height()),
            );
            ui.painter().rect_filled(handle, 1, Color32::WHITE);
            ui.painter()
                .rect_stroke(handle, 1, Stroke::new(1.0_f32, INK), StrokeKind::Inside);
        });
        ui.add(egui::DragValue::new(opacity).range(0..=100).suffix("%"));
    });
}
