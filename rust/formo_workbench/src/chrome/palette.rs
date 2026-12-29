//! Local workbench colors. Material swatches, viewport styles and drawing
//! output keep their own colors even when the system changes theme.
use super::{ACTIVE, INK, InterfaceTheme, LINE, MARKER, MUTED, PANEL, PAPER};
use crate::viewport::NavigationPreferences;
use eframe::egui::{Color32, Context, Id, Theme, ThemePreference, Ui, Visuals};

impl InterfaceTheme {
    pub(crate) fn apply(self, ctx: &Context) {
        ctx.set_theme(match self {
            Self::Light => ThemePreference::Light,
            Self::Dark => ThemePreference::Dark,
            Self::System => ThemePreference::System,
        });
        ctx.request_repaint();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Palette {
    pub canvas: Color32,
    pub paper: Color32,
    pub panel: Color32,
    pub field: Color32,
    pub field_edge: Color32,
    pub splitter: Color32,
    pub line: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub active: Color32,
    pub marker: Color32,
    pub hover: Color32,
    // Keep errors and cautions distinct from the user's selection colour.
    pub error: Color32,
    pub warning: Color32,
}

const LIGHT: Palette = Palette {
    canvas: super::CANVAS,
    paper: PAPER,
    panel: PANEL,
    field: Color32::from_rgb(251, 250, 248),
    field_edge: Color32::from_rgb(184, 181, 175),
    splitter: Color32::from_rgb(212, 209, 203),
    line: LINE,
    ink: INK,
    muted: MUTED,
    active: ACTIVE,
    marker: MARKER,
    hover: Color32::from_rgb(236, 233, 228),
    error: Color32::from_rgb(158, 39, 46),
    warning: Color32::from_rgb(128, 73, 9),
};

const DARK: Palette = Palette {
    canvas: super::DARK_CANVAS,
    paper: Color32::from_gray(24),
    panel: Color32::from_gray(30),
    field: Color32::from_gray(20),
    field_edge: Color32::from_gray(116),
    splitter: Color32::from_gray(68),
    line: Color32::from_gray(52),
    ink: Color32::from_gray(227),
    muted: Color32::from_gray(188),
    active: Color32::from_gray(51),
    marker: Color32::from_rgb(255, 160, 107),
    hover: Color32::from_gray(40),
    error: Color32::from_rgb(255, 151, 146),
    warning: Color32::from_rgb(246, 195, 117),
};

pub(super) fn palette(dark: bool) -> &'static Palette {
    if dark { &DARK } else { &LIGHT }
}

fn palette_id(dark: bool) -> Id {
    Id::new(("workbench-palette", dark))
}

fn local_colors(ctx: &Context, dark: bool) -> Palette {
    ctx.data(|d| d.get_temp::<Palette>(palette_id(dark)))
        .unwrap_or(*palette(dark))
}

pub(crate) fn colors(ui: &Ui) -> Palette {
    local_colors(ui.ctx(), ui.visuals().dark_mode)
}

pub(crate) fn context_colors(ctx: &Context) -> Palette {
    local_colors(ctx, ctx.theme() == Theme::Dark)
}

pub(crate) fn modeling_accent(ctx: &Context) -> Option<Color32> {
    let dark = ctx.theme() == Theme::Dark;
    let marker = local_colors(ctx, dark).marker;
    (dark || marker != MARKER).then_some(marker)
}

pub(crate) fn system_swatch(ctx: &Context, refresh: bool) -> Option<Color32> {
    let id = Id::new("workbench-system-accent");
    if !refresh && let Some(sample) = ctx.data(|d| d.get_temp::<Option<Color32>>(id)) {
        return sample;
    }
    let sample = super::tones::system_accent();
    ctx.data_mut(|d| d.insert_temp(id, sample));
    sample
}

// Install both variants so a system light/dark switch keeps the same choices.
// This also works for an uncommitted preview without changing the navigation state.
pub(crate) fn apply_appearance(ctx: &Context, prefs: NavigationPreferences) {
    let system = if prefs.accent == super::Accent::System {
        system_swatch(ctx, false)
    } else {
        None
    };
    for (theme, visuals) in [
        (Theme::Light, Visuals::light()),
        (Theme::Dark, Visuals::dark()),
    ] {
        let dark = theme == Theme::Dark;
        let colors =
            super::tones::configured(dark, prefs.window_temperature_kelvin, prefs.accent, system);
        ctx.data_mut(|d| d.insert_temp(palette_id(dark), colors));
        ctx.set_style_of(theme, super::workbench_style(visuals, &colors));
    }
    prefs.interface_theme.apply(ctx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;

    #[test]
    fn dark_chrome_reserves_color_for_the_canvas_and_marker() {
        for color in [
            DARK.paper,
            DARK.panel,
            DARK.field,
            DARK.field_edge,
            DARK.splitter,
            DARK.line,
            DARK.ink,
            DARK.muted,
            DARK.active,
            DARK.hover,
        ] {
            assert_eq!(color, Color32::from_gray(color.r()));
        }
        assert_eq!(DARK.canvas, Color32::from_rgb(16, 18, 21));
        assert_eq!(DARK.marker, Color32::from_rgb(255, 160, 107));
    }

    #[test]
    fn dark_chrome_keeps_text_and_field_edges_legible() {
        fn luminance(color: Color32) -> f32 {
            let [r, g, b, _] = egui::Rgba::from(color).to_array();
            0.2126 * r + 0.7152 * g + 0.0722 * b
        }
        let contrast = |fg, bg| (luminance(fg) + 0.05) / (luminance(bg) + 0.05);
        for bg in [
            DARK.canvas,
            DARK.field,
            DARK.paper,
            DARK.panel,
            DARK.hover,
            DARK.line,
            DARK.active,
        ] {
            for fg in [DARK.ink, DARK.muted, DARK.marker] {
                assert!(contrast(fg, bg) >= 4.5, "{fg:?} on {bg:?}");
            }
        }
        for bg in [DARK.field, DARK.paper, DARK.panel] {
            assert!(contrast(DARK.field_edge, bg) >= 3.0);
        }
        assert!(contrast(DARK.hover, DARK.panel) >= 1.1);
        assert!(contrast(DARK.active, DARK.hover) >= 1.1);
        assert!(contrast(DARK.active, DARK.panel) >= 1.3);
        assert!(contrast(DARK.marker, DARK.active) >= 6.0);
    }

    #[test]
    fn preview_survives_system_mode_changes_and_stays_local() {
        let ctx = Context::default();
        let other = Context::default();
        crate::chrome::setup(&ctx);
        crate::chrome::setup(&other);
        let mut icons = crate::chrome::Icons::new(&ctx);
        let original = icons.textures["layer_active"].id();
        apply_appearance(
            &ctx,
            NavigationPreferences {
                interface_theme: InterfaceTheme::System,
                accent: crate::chrome::Accent::Blue,
                window_temperature_kelvin: 7500,
                ..Default::default()
            },
        );
        for system in [Theme::Dark, Theme::Light, Theme::Dark] {
            let args = egui::RawInput {
                system_theme: Some(system),
                ..Default::default()
            };
            let _ = ctx.run(args, |ctx| {
                icons.sync_theme(ctx);
                let colors = context_colors(ctx);
                assert_eq!(ctx.theme(), system);
                assert_eq!(ctx.style().visuals.window_fill, colors.paper);
                assert_eq!(ctx.style().visuals.selection.stroke.color, colors.marker);
                assert_eq!(modeling_accent(ctx), Some(colors.marker));
                assert_eq!(icons.marker, colors.marker);
                assert_eq!(icons.textures["layer_active"].id(), original);
                assert!(colors.marker.b() > colors.marker.r());
                assert!(colors.paper.b() > colors.paper.r());
                assert_eq!(context_colors(&other), LIGHT);
                assert_eq!(modeling_accent(&other), None);
            });
        }
        apply_appearance(&ctx, NavigationPreferences::default());
        assert_eq!(context_colors(&ctx), LIGHT);
        assert_eq!(modeling_accent(&ctx), None);
    }

    #[test]
    fn toolbar_colors_are_local_and_follow_system_until_overridden() {
        let ctx = Context::default();
        let other = Context::default();
        crate::chrome::setup(&ctx);
        crate::chrome::setup(&other);
        let mut icons = crate::chrome::Icons::new(&ctx);
        let original = icons.textures["select"].id();
        InterfaceTheme::System.apply(&ctx);
        for (system, dark) in [(Theme::Dark, true), (Theme::Light, false)] {
            let raw = egui::RawInput {
                system_theme: Some(system),
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                icons.sync_theme(ctx);
                assert_eq!(icons.ink, palette(dark).ink);
                assert_eq!(icons.marker, palette(dark).marker);
                let texture = icons.textures["select"].id();
                assert_eq!(texture, original);
                icons.sync_theme(ctx);
                assert_eq!(icons.textures["select"].id(), texture);
                let style = ctx.style();
                assert_eq!(
                    context_colors(ctx).canvas,
                    if dark {
                        crate::chrome::DARK_CANVAS
                    } else {
                        crate::chrome::CANVAS
                    }
                );
                assert_eq!(style.visuals.window_fill, palette(dark).paper);
                assert_eq!(style.visuals.text_color(), palette(dark).ink);
                assert_eq!(style.visuals.selection.bg_fill, palette(dark).active);
                if dark {
                    assert_eq!(style.visuals.selection.stroke.color, DARK.marker);
                    assert_eq!(style.visuals.widgets.hovered.bg_fill, DARK.line);
                    assert_eq!(style.visuals.widgets.active.weak_bg_fill, DARK.active);
                    assert_eq!(style.visuals.weak_text_color, Some(DARK.muted));
                }
                assert_eq!(other.style().visuals.window_fill, LIGHT.paper);
            });
        }
        InterfaceTheme::Dark.apply(&ctx);
        assert_eq!(ctx.theme(), Theme::Dark);
        InterfaceTheme::Light.apply(&ctx);
        assert_eq!(ctx.theme(), Theme::Light);
    }
}
