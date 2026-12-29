// SPDX-License-Identifier: GPL-3.0-or-later
//! Interaction colours and reusable controls. Layout metrics stay with the workspace.
use super::{DIALOG_BUTTON_HEIGHT, colors, medium, palette::Palette};
use eframe::egui::{
    self, Color32, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, Visuals, Widget,
    WidgetInfo, WidgetType, pos2, vec2,
};

pub(super) fn apply_visuals(v: &mut Visuals, c: &Palette) {
    v.weak_text_color = Some(c.muted);
    v.error_fg_color = c.error;
    v.warn_fg_color = c.warning;
    v.hyperlink_color = c.marker;
    v.text_cursor.stroke = Stroke::new(1.5_f32, c.marker);
    v.faint_bg_color = c.hover;
    v.code_bg_color = c.field;
    v.window_stroke = Stroke::new(1.0_f32, c.line);
    v.window_corner_radius = 5.into();
    v.popup_shadow = egui::Shadow {
        offset: [0, 4],
        blur: 12,
        spread: 0,
        color: Color32::from_black_alpha(if v.dark_mode { 72 } else { 32 }),
    };
    let w = &mut v.widgets;
    // A field has a permanent edge. Buttons and menu rows stay quiet until used.
    for (widget, fill, border) in [
        (&mut w.noninteractive, c.paper, c.line),
        (&mut w.inactive, c.hover, c.line),
        (&mut w.hovered, c.line, c.field_edge),
        (&mut w.active, c.active, c.marker),
        (&mut w.open, c.panel, c.field_edge),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::new(1.0_f32, border);
        widget.fg_stroke.color = c.ink;
        widget.corner_radius = 2.into();
        widget.expansion = 0.;
    }
}

// Resolve colours when the button is drawn, including in disabled parents and
// preference previews. Use egui's button for sizing, activation and accessibility.
pub(crate) struct Primary<'a> {
    label: &'a str,
    size: Vec2,
}

pub(crate) fn dialog_primary(label: &str) -> Primary<'_> {
    Primary {
        label,
        size: vec2(104., DIALOG_BUTTON_HEIGHT),
    }
}

impl Primary<'_> {
    pub(crate) fn min_size(mut self, size: Vec2) -> Self {
        self.size = size;
        self
    }
}

impl Widget for Primary<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let c = colors(ui);
        let background = ui.painter().add(Shape::Noop);
        let response = egui::Button::new(
            egui::RichText::new(self.label)
                .font(medium(16.))
                .color(c.paper),
        )
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .min_size(self.size)
        .ui(ui);
        let fill = if response.is_pointer_button_down_on() {
            c.ink.lerp_to_gamma(c.paper, 0.21)
        } else if response.hovered() {
            c.ink.lerp_to_gamma(c.paper, 0.12)
        } else {
            c.ink
        };
        ui.painter()
            .set(background, Shape::rect_filled(response.rect, 2, fill));
        if response.has_focus() {
            ui.painter().rect_stroke(
                response.rect.expand(2.),
                3,
                (1.5, c.marker),
                StrokeKind::Outside,
            );
        }
        response
    }
}

/// Local tabs share the inspector's active fill and full-width top marker.
pub(crate) fn text_tab(ui: &mut Ui, label: &str, selected: bool, size: Vec2) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::SelectableLabel,
            response.enabled(),
            selected,
            label,
        )
    });
    let c = colors(ui);
    let ink = if selected || response.hovered() { c.ink } else { c.muted };
    let mut job = egui::text::LayoutJob::simple_singleline(
        label.to_owned(),
        if selected { medium(15.) } else { egui::FontId::proportional(15.) },
        ink,
    );
    job.wrap.max_width = (rect.width() - 4.).max(1.);
    job.wrap.max_rows = 1;
    let caption = ui.painter().layout_job(job);
    let clipped = caption.elided;
    ui.painter().add(super::horizontal_control_background(
        &response, rect, selected,
    ));
    ui.painter()
        .galley(rect.center() - caption.size() * 0.5, caption, ink);
    if clipped {
        response.on_hover_text(label)
    } else {
        response
    }
}

/// One full-width disclosure row. The body stays flush with adjacent controls,
/// even when it contains another disclosure or a long translated field label.
pub(crate) fn section(
    ui: &mut Ui,
    salt: impl std::hash::Hash,
    title: &str,
    default_open: bool,
    body: impl FnOnce(&mut Ui),
) {
    section_at_height(ui, salt, title, default_open, 38., body);
}

pub(crate) fn section_at_height(
    ui: &mut Ui,
    salt: impl std::hash::Hash,
    title: &str,
    default_open: bool,
    height: f32,
    body: impl FnOnce(&mut Ui),
) {
    let id = ui.make_persistent_id(salt);
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        id,
        default_open,
    );
    // The same section keeps keyboard focus when a sibling expands or disappears.
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), height));
    let mut response = ui.interact(rect, id, Sense::click());
    if response.clicked() {
        state.toggle(ui);
        response.mark_changed();
    }
    response.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::CollapsingHeader,
            ui.is_enabled(),
            state.is_open(),
            title,
        )
    });
    super::paint_control(ui, &response, rect, false);
    let c = colors(ui);
    let mut text = egui::text::LayoutJob::simple_singleline(title.to_owned(), medium(17.), c.ink);
    text.wrap.max_width = (rect.width() - 28.).max(1.);
    text.wrap.max_rows = 1;
    let galley = ui.painter().layout_job(text);
    if galley.elided {
        response.on_hover_text(title);
    }
    let at = pos2(rect.left(), rect.center().y - galley.size().y * 0.5);
    ui.painter().galley(at, galley, c.ink);
    let center = rect.right_center() - vec2(11., 0.);
    let chevron = if state.is_open() {
        [vec2(-4., -2.), vec2(0., 2.), vec2(4., -2.)]
    } else {
        [vec2(-2., -4.), vec2(2., 0.), vec2(-2., 4.)]
    };
    ui.painter().add(Shape::line(
        chevron.map(|v| center + v).to_vec(),
        Stroke::new(1.5_f32, c.muted),
    ));
    state.show_body_unindented(ui, body);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{chrome, viewport::NavigationPreferences};
    use egui::{CentralPanel, Context, Event, Id, Key, Modifiers, PointerButton, RawInput};

    fn press(pos: egui::Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn primary_uses_the_local_palette_without_resizing_or_enabling_a_disabled_action() {
        let ctx = Context::default();
        chrome::setup(&ctx);
        for theme in [chrome::InterfaceTheme::Light, chrome::InterfaceTheme::Dark] {
            chrome::apply_appearance(
                &ctx,
                NavigationPreferences {
                    interface_theme: theme,
                    accent: chrome::Accent::Blue,
                    window_temperature_kelvin: 7500,
                    ..Default::default()
                },
            );
            let render = |enabled, events| {
                let mut button = None;
                let output = ctx.run(
                    RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            button = Some(ui.add_enabled(enabled, dialog_primary("Apply")));
                        });
                    },
                );
                let button = button.unwrap();
                let fill = output
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        Shape::Rect(r)
                            if r.rect == button.rect && r.fill != Color32::TRANSPARENT =>
                        {
                            Some(r.fill)
                        }
                        _ => None,
                    })
                    .expect("primary fill");
                (button, fill)
            };
            let (rest, fill) = render(true, vec![Event::PointerGone]);
            let colors = chrome::context_colors(&ctx);
            assert_eq!(fill, colors.ink);
            assert_eq!(rest.rect.size(), vec2(104., DIALOG_BUTTON_HEIGHT));
            let at = rest.rect.center();
            let (hover, light) = render(true, vec![Event::PointerMoved(at)]);
            let (down, dark) = render(true, vec![press(at, true)]);
            let (clicked, _) = render(true, vec![press(at, false)]);
            assert!(hover.hovered() && down.is_pointer_button_down_on() && clicked.clicked());
            assert_ne!(light, fill);
            assert_ne!(dark, light);
            let (disabled, muted) = render(false, vec![press(at, true), press(at, false)]);
            assert_ne!(muted, fill);
            assert!(!disabled.clicked() && !disabled.enabled());
            for response in [hover, down, clicked, disabled] {
                assert_eq!(response.rect, rest.rect);
            }
        }
    }

    #[test]
    fn disclosure_responds_across_the_row_and_keeps_focus_when_a_sibling_appears() {
        let ctx = Context::default();
        chrome::setup(&ctx);
        ctx.style_mut(|s| s.animation_time = 0.);
        let render = |sibling, events| {
            let mut id = Id::NULL;
            let mut open = false;
            let mut at = egui::Pos2::ZERO;
            let _ = ctx.run(
                RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(256., 400.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        ui.set_width(240.);
                        if sibling {
                            ui.button("Another setting").on_hover_text("Help");
                        }
                        id = ui.make_persistent_id("group");
                        at = ui.available_rect_before_wrap().left_top() + vec2(186., 17.);
                        section(ui, "group", "Section", false, |ui| {
                            open = true;
                            assert_eq!(ui.available_width(), 240.);
                            ui.label("Value");
                        });
                    });
                },
            );
            (id, at, open)
        };
        let (id, at, open) = render(false, vec![]);
        assert!(!open);
        render(false, vec![Event::PointerMoved(at), press(at, true)]);
        render(false, vec![press(at, false)]);
        assert!(render(false, vec![]).2);
        ctx.memory_mut(|m| m.request_focus(id));
        assert_eq!(render(true, vec![]).0, id);
        let toggle = Event::Key {
            key: Key::Space,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        render(true, vec![toggle]);
        assert!(!render(true, vec![]).2);
    }
}
