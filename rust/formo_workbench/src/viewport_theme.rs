//! Local presentation only. Captures, printed sheets and stored styles use
//! Uniform::view directly and never inherit a workbench preference.
use super::{DisplayOptions, ModelingAids, Uniform};
use crate::chrome::{DARK_CANVAS, MARKER, modeling_accent};
use eframe::egui::{self, Color32, Stroke};

pub(super) const WIRE: Color32 = Color32::from_rgb(225, 229, 233);
const FACE_EDGE: Color32 = Color32::from_rgb(35, 38, 42);
const SOFT_FRONT: f32 = 196. / 255.;
const SOFT_BACK: f32 = 136. / 255.;

pub(super) fn dark_workspace(ctx: &egui::Context) -> bool {
    ctx.theme() == egui::Theme::Dark
}

// Snapshot once per pane. Pull previews can draw a path per boundary edge.
#[derive(Clone, Copy)]
pub(super) struct ModelingInk {
    pub dark: bool,
    pub accent: Option<Color32>,
}

#[derive(Clone, Copy)]
pub(super) struct PreviewStroke {
    pub line: Stroke,
    pub backing: Option<Stroke>,
}

impl ModelingInk {
    pub(super) fn read(ctx: &egui::Context) -> Self {
        Self { dark: dark_workspace(ctx), accent: modeling_accent(ctx) }
    }

    pub(super) fn marker(self) -> Color32 {
        self.accent.unwrap_or(MARKER)
    }

    pub(super) fn guide(self) -> Stroke {
        match self.accent {
            Some(ink) => Stroke::new(1.5_f32, ink),
            None => Stroke::new(1.0_f32, Color32::from_rgb(70, 90, 120)),
        }
    }

    pub(super) fn preview(self, width: f32, constraint: Option<Color32>) -> PreviewStroke {
        let mut line = Stroke::new(width, constraint.unwrap_or_else(|| self.marker()));
        let backing = self.dark.then(|| {
            // Keep the live stroke visible on both light faces and empty space.
            // Locked axes and relative constraints retain their own ink.
            let halo = if constraint.is_some() {
                Color32::from_white_alpha(184)
            } else {
                Color32::from_black_alpha(184)
            };
            line.width = line.width.max(2.0);
            Stroke::new(line.width + 1.75, halo)
        });
        PreviewStroke { line, backing }
    }
}

impl Uniform {
    pub(super) fn apply_model_selection(&mut self, aids: &ModelingAids, accent: Option<Color32>) {
        // Keep authored colors at file precision. No override preserves the
        // original, distinct shader defaults for faces, strokes and contours.
        if aids.selected_explicit {
            self.model_selection = aids.selected;
        } else if let Some(marker) = accent {
            let [r, g, b, _] = marker.to_normalized_gamma_f32();
            self.model_selection = [r, g, b];
        } else {
            return;
        }
        self.model_selection_enabled = 1.;
    }

    pub(super) fn apply_dark_workspace(&mut self, display: DisplayOptions) {
        // A photo, sky/ground or user-defined backdrop belongs to the scene.
        // Only replace the plain factory background. Keep explicit pen colors.
        let base = formo_api::SceneStyle::default();
        if self.selection[2] > 0.5
            || display
                .appearance
                .is_some_and(|s| s.sky || s.ground || s.background != base.background)
        {
            return;
        }
        self.background = DARK_CANVAS.to_normalized_gamma_f32();
        if display
            .appearance
            .is_none_or(|s| s.front_color == base.front_color)
        {
            // The native matte lights a horizontal default face to 57/64.
            // Scale its baked shading without rebuilding meshes on a theme switch.
            self.front = [SOFT_FRONT, SOFT_FRONT, SOFT_FRONT, SOFT_FRONT / (57. / 64.)];
        }
        if display
            .appearance
            .is_none_or(|s| s.back_color_auto && s.back_color == base.back_color)
        {
            self.back = [SOFT_BACK, SOFT_BACK, SOFT_BACK, 0.];
        }
        if display
            .appearance
            .is_none_or(|s| s.edge_color == base.edge_color)
        {
            self.edge = FACE_EDGE.to_normalized_gamma_f32();
            self.workspace_wire = WIRE.to_normalized_gamma_f32();
        } else {
            self.workspace_wire = self.edge;
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::app::appearance::PaneAppearance;
    use crate::viewport::{Bounds, Camera};
    use egui::{Pos2, Rect, Vec2};
    use formo_api::SceneStyle;

    fn display(style: SceneStyle) -> DisplayOptions {
        DisplayOptions::default()
            .with_appearance(PaneAppearance::from_style(style, None, 0., 2026).render)
    }

    fn render(display: DisplayOptions, photo: bool) -> Uniform {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(880., 650.));
        let frame = Camera::default().frame(rect, Bounds::default());
        Uniform::view(frame, display, 0., photo)
    }

    #[test]
    fn modeling_accent_changes_only_live_selection_and_respects_authored_ink() {
        let accent = Color32::from_rgb(24, 97, 173);
        let [r, g, b, _] = accent.to_normalized_gamma_f32();
        let mut geometry = crate::viewport::Geometry::default();
        let options = display(SceneStyle::default());
        for dark in [false, true] {
            let mut original = render(options, false);
            if dark {
                original.apply_dark_workspace(options);
            }
            for explicit in [false, true] {
                let authored = [0.39125, 0.51371, 0.10984];
                geometry.modeling_aids.selected = authored;
                geometry.modeling_aids.selected_explicit = explicit;
                let mut live = original;
                live.apply_model_selection(&geometry.modeling_aids, Some(accent));
                let mut expected = original;
                expected.model_selection = if explicit { authored } else { [r, g, b] };
                expected.model_selection_enabled = 1.;
                assert_eq!(bytemuck::bytes_of(&live), bytemuck::bytes_of(&expected));
                assert_eq!(
                    geometry.selection_ink(accent),
                    if explicit { crate::viewport::aid_color(authored) } else { accent },
                );
            }
        }
        let original = render(options, false);
        let mut light = original;
        light.apply_model_selection(&ModelingAids::default(), None);
        assert_eq!(bytemuck::bytes_of(&light), bytemuck::bytes_of(&original));
    }

    #[test]
    fn modeling_accent_keeps_constraints_and_guide_defaults_distinct() {
        let light = ModelingInk { dark: false, accent: None };
        assert_eq!(light.guide(), Stroke::new(1.0_f32, Color32::from_rgb(70, 90, 120)));
        for dark in [false, true] {
            let accent = Color32::from_rgb(25, 125, 180);
            let inks = ModelingInk { dark, accent: Some(accent) };
            assert_eq!(inks.guide().color, accent);
            for constraint in [None, Some(crate::viewport::ModelAxis::X.color()), Some(accent)] {
                let stroke = inks.preview(1.5, constraint);
                assert_eq!(stroke.line.color, constraint.unwrap_or(accent));
                assert_eq!(
                    stroke.backing.map(|back| back.color),
                    dark.then_some(if constraint.is_some() {
                        Color32::from_white_alpha(184)
                    } else {
                        Color32::from_black_alpha(184)
                    }),
                );
            }
        }
    }

    #[test]
    fn dark_workspace_tints_only_the_live_default_canvas() {
        for options in [DisplayOptions::default(), display(SceneStyle::default())] {
            let capture = render(options, false);
            let mut live = capture;
            live.apply_dark_workspace(options);
            assert_eq!(live.background, DARK_CANVAS.to_normalized_gamma_f32());
            assert_eq!(live.edge, FACE_EDGE.to_normalized_gamma_f32());
            assert_eq!(live.workspace_wire, WIRE.to_normalized_gamma_f32());
            assert_eq!(live.front[..3], [SOFT_FRONT; 3]);
            assert_eq!(live.back, [SOFT_BACK, SOFT_BACK, SOFT_BACK, 0.]);
            assert_eq!(capture.front[3], 0.);
            assert!(live.front[3] > 0. && live.front[3] < 1.);
            assert_ne!(live.background, capture.background);
            assert_eq!(capture.workspace_wire, [0.; 4]);
            assert_eq!(
                bytemuck::bytes_of(&capture),
                bytemuck::bytes_of(&render(options, false))
            );
        }
    }

    #[test]
    fn dark_workspace_preserves_custom_pen_photos_sky_and_scene_backgrounds() {
        let style = SceneStyle::default();
        for (style, photo) in [
            (
                SceneStyle {
                    background: [0.6, 0.71, 0.82],
                    ..style
                },
                false,
            ),
            (SceneStyle { sky: true, ..style }, false),
            (
                SceneStyle {
                    ground: true,
                    ..style
                },
                false,
            ),
            (style, true),
        ] {
            let display = display(style);
            let mut view = render(display, photo);
            let before = view;
            view.apply_dark_workspace(display);
            assert_eq!(view.background, before.background);
            assert_eq!(view.workspace_wire, [0.; 4]);
            assert_eq!(view.edge, before.edge);
            assert_eq!(view.front, before.front);
            assert_eq!(view.back, before.back);
        }
        let display = display(SceneStyle {
            edge_color: [0.88, 0.28, 0.4],
            ..style
        });
        let mut view = render(display, false);
        view.apply_dark_workspace(display);
        assert_eq!(view.edge, [0.88, 0.28, 0.4, 1.]);
        assert_eq!(view.workspace_wire, view.edge);
    }

    #[test]
    fn dark_workspace_keeps_authored_face_colors_and_manual_back() {
        let base = SceneStyle::default();
        for back_color in [base.back_color, [0.16, 0.27, 0.44]] {
            let options = display(SceneStyle {
                front_color: [0.9, 0.85, 0.76],
                back_color,
                back_color_auto: false,
                ..base
            });
            let mut live = render(options, false);
            let before = live;
            live.apply_dark_workspace(options);
            assert_eq!(live.front, before.front);
            assert_eq!(live.back, before.back);
            assert_ne!(live.background, before.background);
        }
    }
}
