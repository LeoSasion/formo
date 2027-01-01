//! Window colours are transient until the preferences document is saved.
use super::{NavigationPreferences, Workbench, preference_row};
use crate::chrome::{self, Accent, InterfaceTheme, NEUTRAL_TEMPERATURE, TEMPERATURE_RANGE};
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2,
};

#[cfg(feature = "qa-benchmark")]
fn target(ui: &Ui, key: &str, point: Pos2) {
    ui.ctx()
        .data_mut(|data| data.insert_temp(egui::Id::new(key), point));
}

impl Workbench {
    pub(super) fn appearance_preferences(&self, ui: &mut Ui, draft: &mut NavigationPreferences) {
        let colors = chrome::colors(ui);
        ui.horizontal(|ui| {
            ui.label(RichText::new(self.t("Appearance", "外观")).font(chrome::medium(19.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = RichText::new(self.t("Reset colors", "重置配色"))
                    .color(colors.muted)
                    .size(14.0);
                let reset = if let Some(icon) = self.icons.image("refresh", 16.0) {
                    egui::Button::image_and_text(icon.tint(colors.muted), label)
                } else {
                    egui::Button::new(label)
                };
                let reset = ui
                    .add(reset.frame_when_inactive(false))
                    .on_hover_text(self.t(
                        "Restore 6000 K and FORMO orange. Keep the theme.",
                        "恢复 6000 K 和方墨橙，保留当前明暗主题。",
                    ));
                #[cfg(feature = "qa-benchmark")]
                target(ui, "qa-tones-reset", reset.rect.center());
                if reset.clicked() {
                    draft.window_temperature_kelvin = NEUTRAL_TEMPERATURE;
                    draft.accent = Accent::default();
                }
            });
        });
        preference_row(
            ui,
            self.t("Interface theme", "界面主题"),
            |ui, caption| {
                self.theme_segments(ui, caption, &mut draft.interface_theme);
            },
        );
        let label = self.t("Window temperature", "窗口色温");
        preference_row(ui, label, |ui, caption| {
            self.temperature_control(ui, caption, label, &mut draft.window_temperature_kelvin);
        });
        preference_row(ui, self.t("Accent color", "强调色"), |ui, caption| {
            self.accent_swatches(ui, caption, &mut draft.accent);
        });
    }

    fn theme_segments(&self, ui: &mut Ui, caption: egui::Id, theme: &mut InterfaceTheme) {
        use InterfaceTheme::*;
        let colors = chrome::colors(ui);
        let (bounds, group) =
            ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
        let painter = ui.painter();
        painter.rect(
            bounds,
            3,
            colors.field,
            (1.0, colors.line),
            StrokeKind::Inside,
        );
        let slot = bounds.width() / 3.0;
        for (i, (value, label)) in [
            (Light, self.t("Light", "浅色")),
            (Dark, self.t("Dark", "深色")),
            (System, self.t("System", "跟随系统")),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = Rect::from_min_size(
                bounds.min + vec2(slot * i as f32, 0.0),
                vec2(slot, bounds.height()),
            );
            let mut response = ui
                .interact(rect, group.id.with(i), Sense::click())
                .labelled_by(caption)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            #[cfg(feature = "qa-benchmark")]
            target(
                ui,
                ["qa-theme-light", "qa-theme-dark", "qa-theme-system"][i],
                rect.center(),
            );
            if response.clicked() && value != *theme {
                *theme = value;
                response.mark_changed();
            }
            let selected = *theme == value;
            response.widget_info(|| {
                WidgetInfo::selected(WidgetType::RadioButton, ui.is_enabled(), selected, label)
            });
            let fill = if selected {
                colors.paper.lerp_to_gamma(colors.active, 0.42)
            } else if response.hovered() {
                colors.hover
            } else {
                colors.field
            };
            if selected || response.hovered() {
                painter.rect_filled(rect.shrink(1.0), 2, fill);
            }
            if selected {
                painter.rect_filled(
                    Rect::from_min_size(rect.min, vec2(slot, 3.)),
                    0,
                    colors.marker,
                );
            }
            if response.has_focus() {
                painter.rect_stroke(rect, 3, (1.0, colors.marker), StrokeKind::Inside);
            }
            let color = if selected || response.hovered() {
                colors.ink
            } else {
                colors.muted
            };
            let galley = painter.layout_no_wrap(label.to_owned(), FontId::proportional(15.), color);
            let show_icon = slot >= galley.size().x + 37.;
            let text =
                rect.center() - galley.size() * 0.5 + vec2(if show_icon { 13. } else { 0. }, 0.);
            if show_icon {
                theme_icon(
                    painter,
                    pos2(text.x - 17., rect.center().y),
                    value,
                    color,
                    fill,
                );
            }
            painter.galley(text, galley, color);
        }
    }

    fn accent_swatches(&self, ui: &mut Ui, caption: egui::Id, accent: &mut Accent) {
        let colors = chrome::colors(ui);
        let system = chrome::system_swatch(ui.ctx(), false);
        let (bounds, group) =
            ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
        let painter = ui.painter();
        let slot = bounds.width() / 9.4;
        let radius = (slot * 0.30).min(12.);
        for (i, value) in Accent::ALL.into_iter().enumerate() {
            let is_system = value == Accent::System;
            let offset = if is_system { 0.4 } else { 0. };
            let center = bounds.left_center() + vec2(slot * (i as f32 + 0.5 + offset), 0.);
            let rect = Rect::from_center_size(center, vec2(slot, bounds.height()));
            let label = value.label(self.chinese);
            let mut response = ui
                .interact(rect, group.id.with(i), Sense::click())
                .labelled_by(caption)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(label);
            #[cfg(feature = "qa-benchmark")]
            match value {
                Accent::Blue => target(ui, "qa-accent-blue", center),
                Accent::Orange => target(ui, "qa-accent-orange", center),
                Accent::System => target(ui, "qa-accent-system", center),
                _ => {}
            }
            if response.clicked() && value != *accent {
                *accent = value;
                response.mark_changed();
            }
            let selected = *accent == value;
            response.widget_info(|| {
                WidgetInfo::selected(WidgetType::RadioButton, ui.is_enabled(), selected, label)
            });
            let color = value.swatch(system);
            let stroke = if color == Color32::from_gray(245) || is_system {
                Stroke::new(1.0_f32, colors.field_edge)
            } else {
                Stroke::NONE
            };
            painter.circle(center, radius, color, stroke);
            if selected || response.has_focus() || response.hovered() {
                let line = if selected {
                    Stroke::new(1.8_f32, colors.ink)
                } else {
                    Stroke::new(1.0_f32, colors.muted)
                };
                painter.circle_stroke(center, radius + 3.5, line);
            }
            let [r, g, b, _] = egui::Rgba::from(color).to_array();
            let contrast = if 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.18 {
                Color32::BLACK
            } else {
                Color32::WHITE
            };
            if is_system {
                painter.vline(
                    rect.left() - 0.2 * slot,
                    center.y - 11. ..=center.y + 11.,
                    (1., colors.line),
                );
                monitor_icon(painter, center, radius * 0.54, contrast);
            } else if selected {
                painter.line_segment(
                    [
                        center + vec2(-0.44, -0.02) * radius,
                        center + vec2(-0.12, 0.31) * radius,
                    ],
                    (1.7, contrast),
                );
                painter.line_segment(
                    [
                        center + vec2(-0.12, 0.31) * radius,
                        center + vec2(0.44, -0.31) * radius,
                    ],
                    (1.7, contrast),
                );
            }
        }
    }
    fn temperature_control(&self, ui: &mut Ui, caption: egui::Id, label: &str, kelvin: &mut u16) {
        let colors = chrome::colors(ui);
        let number_width = 84.;
        ui.spacing_mut().item_spacing.x = 18.;
        let width = (ui.available_width() - number_width - ui.spacing().item_spacing.x).max(64.);
        let (rect, mut response) =
            ui.allocate_exact_size(vec2(width, 60.), Sense::click_and_drag());
        response = response
            .labelled_by(caption)
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        // The lower part of the hit area holds the scale, outside the 38 pt control row.
        let track =
            Rect::from_center_size(rect.center_top() + vec2(0., 19.), vec2(rect.width() - 20., 6.));
        let x = |t: f32| egui::lerp(track.x_range(), t);
        let before = *kelvin;
        if response.double_clicked() {
            *kelvin = NEUTRAL_TEMPERATURE;
        } else if let Some(pos) = response.interact_pointer_pos() {
            let t = egui::remap_clamp(pos.x, track.x_range(), 0.0..=1.0);
            *kelvin = 3500 + (100. * t).round() as u16 * 50;
        }
        if response.has_focus() {
            let step = ui.input_mut(|input| {
                let mut step = 0;
                for (key, amount) in [(egui::Key::ArrowLeft, -50), (egui::Key::ArrowRight, 50)] {
                    if input.consume_key(egui::Modifiers::NONE, key) {
                        step += amount;
                    }
                }
                step
            });
            *kelvin = kelvin.saturating_add_signed(step).clamp(3500, 8500);
        }
        if *kelvin != before {
            response.mark_changed();
        }
        response.widget_info(|| WidgetInfo::slider(ui.is_enabled(), f64::from(*kelvin), label));
        #[cfg(feature = "qa-benchmark")]
        {
            target(ui, "qa-temp-warm", pos2(x(0.2), track.center().y));
            target(ui, "qa-temp-cool", pos2(x(0.8), track.center().y));
        }

        let painter = ui.painter();
        let mut gradient = egui::Mesh::default();
        for (t, color) in [
            (0., Color32::from_rgb(236, 161, 94)),
            (
                0.5,
                if ui.visuals().dark_mode {
                    Color32::from_gray(208)
                } else {
                    Color32::from_gray(190)
                },
            ),
            (1., Color32::from_rgb(102, 164, 224)),
        ] {
            gradient.colored_vertex(pos2(x(t), track.top()), color);
            gradient.colored_vertex(pos2(x(t), track.bottom()), color);
        }
        for a in [0, 2] {
            gradient.add_triangle(a, a + 1, a + 2);
            gradient.add_triangle(a + 2, a + 1, a + 3);
        }
        painter.add(egui::Shape::mesh(gradient));
        for (t, text) in [
            (0., self.t("Warm", "暖")),
            (0.5, self.t("Neutral", "中性")),
            (1., self.t("Cool", "冷")),
        ] {
            let align = if t == 0. {
                Align2::LEFT_CENTER
            } else if t == 1. {
                Align2::RIGHT_CENTER
            } else {
                Align2::CENTER_CENTER
            };
            painter.text(
                pos2(egui::lerp(rect.x_range(), t), track.center().y + 22.),
                align,
                text,
                FontId::proportional(13.),
                colors.muted,
            );
        }
        let thumb = pos2(x((f32::from(*kelvin) - 3500.) / 5000.), track.center().y);
        if response.has_focus() || response.dragged() {
            painter.circle_stroke(thumb, 11., (1., colors.marker));
        }
        painter.circle(
            thumb,
            if response.hovered() { 8.5 } else { 8. },
            colors.paper,
            (2., colors.ink),
        );
        let inactive = &mut ui.visuals_mut().widgets.inactive;
        inactive.bg_fill = colors.field;
        inactive.weak_bg_fill = colors.field;
        inactive.bg_stroke = Stroke::new(1.0_f32, colors.line);
        ui.spacing_mut().interact_size = vec2(number_width, 34.);
        let center = pos2(ui.next_widget_position().x + number_width * 0.5, track.center().y);
        ui.put(
            Rect::from_center_size(center, ui.spacing().interact_size),
            egui::DragValue::new(kelvin)
                .speed(50.)
                .range(TEMPERATURE_RANGE)
                .suffix(" K")
                .update_while_editing(false),
        )
        .labelled_by(caption)
        .on_hover_text(self.t(
            "3500–8500 K. Click to type a value.",
            "3500–8500 K，点击输入数值。",
        ));
    }
}

fn monitor_icon(p: &egui::Painter, c: Pos2, half_width: f32, color: Color32) {
    let stroke = Stroke::new(1.35_f32, color);
    p.rect_stroke(
        Rect::from_center_size(c - vec2(0., 1.5), vec2(2. * half_width, 1.32 * half_width)),
        1,
        stroke,
        StrokeKind::Middle,
    );
    p.hline(
        c.x - half_width * 0.48..=c.x + half_width * 0.48,
        c.y + 1.5 + half_width * 0.66,
        stroke,
    );
}

fn theme_icon(p: &egui::Painter, c: Pos2, theme: InterfaceTheme, color: Color32, fill: Color32) {
    let stroke = Stroke::new(1.4_f32, color);
    match theme {
        InterfaceTheme::Light => {
            p.circle_stroke(c, 4., stroke);
            for i in 0..8 {
                let d = Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4);
                p.line_segment([c + d * 6., c + d * 8.5], stroke);
            }
        }
        InterfaceTheme::Dark => {
            p.circle_filled(c, 7.5, color);
            p.circle_filled(c + vec2(3.6, -3.), 6.8, fill);
        }
        InterfaceTheme::System => monitor_icon(p, c, 8., color),
    }
}
