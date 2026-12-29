//! Window colours only. The modelling canvas, drawing output and material colours
//! have their own palettes.
use super::palette::{Palette, palette};
use eframe::egui::{Color32, Rgba};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Accent {
    #[default]
    Orange,
    Blue,
    Green,
    Red,
    Purple,
    Yellow,
    White,
    LightGrey,
    System,
}

impl Accent {
    pub(crate) const ALL: [Self; 9] = [
        Self::Orange,
        Self::Blue,
        Self::Green,
        Self::Red,
        Self::Purple,
        Self::Yellow,
        Self::White,
        Self::LightGrey,
        Self::System,
    ];

    pub(crate) fn label(self, chinese: bool) -> &'static str {
        let (en, zh) = match self {
            Self::Orange => ("FORMO orange", "方墨橙"),
            Self::Blue => ("Blue", "蓝色"),
            Self::Green => ("Green", "绿色"),
            Self::Red => ("Red", "红色"),
            Self::Purple => ("Purple", "紫色"),
            Self::Yellow => ("Yellow", "黄色"),
            Self::White => ("White", "白色"),
            Self::LightGrey => ("Light grey", "浅灰色"),
            Self::System => ("System", "跟随系统"),
        };
        if chinese { zh } else { en }
    }

    // Keep the original views/theme.py swatches independent of the contrast
    // correction applied to small selection marks and text.
    pub(crate) fn swatch(self, system: Option<Color32>) -> Color32 {
        match self {
            Self::Orange => Color32::from_rgb(243, 115, 41),
            Self::Blue => Color32::from_rgb(53, 132, 228),
            Self::Green => Color32::from_rgb(46, 160, 67),
            Self::Red => Color32::from_rgb(224, 27, 36),
            Self::Purple => Color32::from_rgb(145, 65, 172),
            Self::Yellow => Color32::from_rgb(229, 165, 10),
            Self::White => Color32::from_gray(245),
            Self::LightGrey => Color32::from_rgb(184, 188, 194),
            Self::System => system.unwrap_or(Color32::from_rgb(42, 93, 143)),
        }
    }
}

#[cfg(windows)]
pub(super) fn system_accent() -> Option<Color32> {
    use windows::UI::ViewManagement::{UIColorType, UISettings};
    let color = UISettings::new()
        .ok()?
        .GetColorValue(UIColorType::Accent)
        .ok()?;
    Some(Color32::from_rgb(color.R, color.G, color.B))
}

#[cfg(not(windows))]
pub(super) fn system_accent() -> Option<Color32> {
    None
}

fn luminance(color: Color32) -> f32 {
    let [r, g, b, _] = Rgba::from(color).to_array();
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn readable_marker(color: Color32, dark: bool, background: Color32) -> Color32 {
    let target = if dark { Color32::WHITE } else { Color32::BLACK };
    let bg = luminance(background) + 0.05;
    for step in 0..20 {
        let candidate = color.lerp_to_gamma(target, step as f32 / 20.0);
        let fg = luminance(candidate) + 0.05;
        let contrast = if dark { fg / bg } else { bg / fg };
        if contrast >= 4.5 {
            return candidate;
        }
    }
    target
}

pub(super) fn configured(
    dark: bool,
    kelvin: u16,
    accent: Accent,
    system: Option<Color32>,
) -> Palette {
    let mut colors = *palette(dark);
    // As in the Qt workbench, shift red and blue by at most eight steps
    // around the surface's green channel. Preserve the exact native midpoint.
    let amount = f32::from(kelvin.clamp(3500, 8500).abs_diff(6000)) / 2500.0;
    for surface in [
        &mut colors.paper,
        &mut colors.panel,
        &mut colors.field,
        &mut colors.field_edge,
        &mut colors.splitter,
        &mut colors.hover,
    ] {
        let g = surface.g();
        let span = 8.min(g).min(255 - g);
        let (r, b) = if kelvin < 6000 {
            (g + span, g - span)
        } else {
            (g - span, g + span)
        };
        *surface = surface.lerp_to_gamma(Color32::from_rgb(r, g, b), amount);
    }
    // The pressed control is the limiting background for bright accents.
    // Keep its shade and the corrected marker stable as temperature changes.
    if accent != Accent::Orange {
        colors.marker = readable_marker(accent.swatch(system), dark, colors.line);
        if !dark {
            colors.active = colors.field.lerp_to_gamma(colors.marker, 0.12);
        }
    }
    colors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_temperature_preserves_the_native_midpoint_and_canvas() {
        for dark in [false, true] {
            let at = |kelvin| configured(dark, kelvin, Accent::default(), None);
            assert_eq!(at(6000), *palette(dark));
            let warm = at(3500);
            let cool = at(8500);
            assert_eq!(at(0), warm);
            assert_eq!(at(u16::MAX), cool);
            assert!(warm.paper.r() > warm.paper.b());
            assert!(cool.paper.r() < cool.paper.b());
            assert!(warm.panel.r() > at(5000).panel.r());
            assert!(cool.panel.b() > at(7000).panel.b());
        }
    }

    #[test]
    fn accents_keep_their_settings_keys_and_system_swatch() {
        let keys = [
            "orange",
            "blue",
            "green",
            "red",
            "purple",
            "yellow",
            "white",
            "light_grey",
            "system",
        ];
        for (accent, key) in Accent::ALL.into_iter().zip(keys) {
            assert_eq!(serde_json::to_value(accent).unwrap(), key);
            assert_eq!(
                serde_json::from_value::<Accent>(key.into()).unwrap(),
                accent
            );
        }
        let custom = Color32::from_rgb(13, 98, 197);
        assert_eq!(Accent::System.swatch(Some(custom)), custom);
        assert_eq!(Accent::System.swatch(None), Color32::from_rgb(42, 93, 143));
        assert_eq!(
            Accent::Orange.swatch(Some(custom)),
            Color32::from_rgb(243, 115, 41)
        );
    }

    #[test]
    fn selection_and_text_keep_contrast_across_temperature_and_accent_choices() {
        let systems = [None, Some(Color32::BLACK), Some(Color32::WHITE)];
        for dark in [false, true] {
            for kelvin in [3500, 5000, 6000, 7000, 8500] {
                for accent in Accent::ALL {
                    for system in systems {
                        let p = configured(dark, kelvin, accent, system);
                        assert_eq!(p.canvas, palette(dark).canvas);
                        if dark {
                            assert_eq!(p.active, Color32::from_gray(51));
                        } else if accent != Accent::Orange {
                            assert_ne!(p.active, palette(false).active);
                        }
                        for bg in [p.paper, p.panel, p.field, p.hover, p.line, p.active] {
                            for fg in [p.ink, p.muted, p.marker, p.error, p.warning] {
                                let a = luminance(fg) + 0.05;
                                let b = luminance(bg) + 0.05;
                                let ratio = if dark { a / b } else { b / a };
                                assert!(ratio >= 4.5, "{accent:?} {kelvin}K {fg:?} on {bg:?}");
                            }
                        }
                    }
                }
            }
        }
    }
}
