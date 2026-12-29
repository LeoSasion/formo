use eframe::egui::{Context, Vec2};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum InterfaceTheme {
    #[default]
    Light,
    Dark,
    System,
}

// Use the window's logical size before application zoom. Snap to sixteenths
// so a live resize does not rebuild the font atlas at every pixel.
fn workspace_scale(size: Vec2) -> f32 {
    let width = size.x.round();
    let height = size.y.round();
    let scale = if width < 1680.0 {
        // Keep the normal 1500-wide launch window at 100%.
        0.875 + 0.125 * ((width - 1280.0) / 220.0).clamp(0.0, 1.0)
    } else {
        // Allow for the taskbar on maximized windows. Constrain ultrawides
        // by height while preserving the approved large-screen minimum.
        (width / 1680.0)
            .min((height + 48.0) / 960.0)
            .clamp(1.0, 2.25)
    };
    (scale * 16.0).round() / 16.0
}

pub(crate) fn fit_workspace(ctx: &Context) {
    let Some(size) = ctx.input(|input| {
        if input.pointer.any_down() {
            return None;
        }
        input.raw.screen_rect.map(|rect| rect.size())
    }) else {
        return;
    };
    if !size.is_finite() || size.x <= 0.0 || size.y <= 0.0 {
        return;
    }
    let zoom = ctx.zoom_factor();
    let next = workspace_scale(size * zoom);
    // Preserve any explicit keyboard zoom, including across monitors.
    let previous = ctx.data_mut(|data| {
        let last = data.get_temp_mut_or(eframe::egui::Id::new("workspace-scale"), 1.0_f32);
        std::mem::replace(last, next)
    });
    if next != previous {
        ctx.set_zoom_factor(zoom * next / previous);
    }
}

// Compact windows must still collapse the inspector and hide captions at
// 820 logical pixels, even when the smaller toolbar frees up extra points.
pub(crate) fn layout_width(ctx: &Context) -> f32 {
    let width = ctx.content_rect().width();
    let logical = (width * ctx.zoom_factor()).round();
    if super::narrow_workspace(logical) {
        width.min(logical)
    } else {
        width
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Pos2, RawInput, Rect, ViewportId};

    #[test]
    fn workbench_resizes_without_double_applying_dpi_or_losing_manual_zoom() {
        let ctx = Context::default();
        let frame = |size: Vec2, dpi: f32| {
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size / ctx.zoom_factor())),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(dpi);
            let _ = ctx.run(input, fit_workspace);
        };
        for (width, height, expected) in [
            (1280., 720., 0.875),
            (1500., 880., 1.0),
            (1680., 960., 1.0),
            (1920., 1080., 1.125),
            (1920., 1032., 1.125),
            (3840., 2160., 2.25),
            (760., 640., 0.875),
        ] {
            for dpi in [1.0, 1.25] {
                for _ in 0..4 {
                    frame(Vec2::new(width, height), dpi);
                }
                assert_eq!(ctx.zoom_factor(), expected);
                assert_eq!(ctx.pixels_per_point(), expected * dpi);
                assert_eq!(
                    super::super::narrow_workspace(layout_width(&ctx)),
                    width < 820.
                );
            }
        }
        ctx.set_zoom_factor(0.875 * 1.25);
        frame(Vec2::new(760., 640.), 1.);
        for _ in 0..3 {
            frame(Vec2::new(1920., 1080.), 1.);
        }
        assert_eq!(ctx.zoom_factor(), 1.125 * 1.25);
    }
}
