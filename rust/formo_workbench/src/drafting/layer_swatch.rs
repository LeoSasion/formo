// SPDX-License-Identifier: GPL-3.0-or-later
//! A visible legend row uses the current drafting library. The three samples
//! are independent of drawing order, layer selection and viewport shading.
use super::{
    INK, LINE, Library, PAPER, Pattern, Workbench, paint_dashes, paint_hatch, section_library,
};
use crate::api::Layer;
use eframe::egui::{self, Color32, Rect, Stroke, Ui, Vec2};
use formo_api::{HatchPattern, LayerHatch};

fn rgb(channels: [f64; 3]) -> Color32 {
    let [r, g, b] = channels.map(|x| (x * 255.).round_ties_even() as u8);
    Color32::from_rgb(r, g, b)
}

fn paper(ink: Color32) -> Color32 {
    if egui::Rgba::from(ink).intensity() > 0.2 {
        INK
    } else {
        PAPER
    }
}

fn caption(ui: &Ui, area: Rect, text: &str) {
    let ink = crate::chrome::colors(ui).ink;
    let mut job = egui::text::LayoutJob::simple(
        text.to_owned(),
        egui::FontId::proportional(11.),
        ink,
        area.width() - 2.,
    );
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let painter = ui.painter().with_clip_rect(area);
    let galley = painter.layout_job(job);
    painter.galley(area.center() - galley.size() * 0.5, galley, ink);
}

// The chooser's tiles describe the basic pattern only. Never substitute the
// standard running bond for a project-sized brick or a custom PAT definition.
fn tile(library: &Library, h: LayerHatch) -> Option<&'static str> {
    if h.pattern == HatchPattern::Solid {
        return Some("solid");
    }
    if h.angle != 0.
        || h.scale != 1.
        || h.cross
        || h.offset_mm.is_some()
        || h.joints.is_some()
        || h.mortar
        || h.on_paper.is_some()
        || library.bricks.resolve(h).brick_mm.is_some()
    {
        return None;
    }
    match h.pattern {
        HatchPattern::Diagonal => Some("diagonal"),
        HatchPattern::Crosshatch => Some("crosshatch"),
        HatchPattern::Brick => Some("brick"),
        _ => None,
    }
}

fn draw_hatch(ui: &Ui, area: Rect, library: &Library, h: LayerHatch, layer: [u8; 3]) -> bool {
    let Some(key) = tile(library, h) else {
        return false;
    };
    let (ink, ground) = formo_core::model::cuts::hatch_colors(
        h,
        layer.map(|c| f64::from(c) / 255.),
        [INK.r(), INK.g(), INK.b()].map(|c| f64::from(c) / 255.),
    );
    let mut ink = rgb(ink);
    if key == "solid" {
        paint_hatch(ui, area, &[], ink, ink);
        return true;
    }
    let Some(lines) = section_library().swatches.get(key) else {
        return false;
    };
    let ground = if h.ground.is_some() {
        rgb(ground)
    } else {
        paper(ink)
    };
    if h.ink.is_none() && h.ground.is_some() {
        ink = paper(ground);
    }
    paint_hatch(ui, area, lines, ink, ground);
    true
}

fn draw_line(ui: &Ui, area: Rect, pattern: &Pattern, ink: Color32) {
    ui.painter().rect_filled(area, 2., paper(ink));
    let mut sample = area.shrink(3.);
    if pattern.lettering.is_some() {
        sample.max.x -= 18.;
        let marks = Rect::from_min_max(egui::pos2(sample.right(), area.top()), area.max);
        ui.painter().text(
            marks.center(),
            egui::Align2::CENTER_CENTER,
            "Aa",
            egui::FontId::proportional(11.),
            ink,
        );
    }
    // Fit long LIN repeats into the strip without turning the first dash
    // into an apparent continuous line.
    let period = pattern.pattern.iter().sum::<f32>();
    let scale = 2.6_f32.min(0.75 * sample.width() / period.max(1.));
    paint_dashes(
        ui.painter(),
        sample,
        &pattern.pattern,
        Stroke::new(1.5_f32, ink),
        scale,
    );
}

pub(super) fn paint(app: &Workbench, ui: &mut Ui, layer: &Layer) {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(130., 24.), egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    #[cfg(any(test, feature = "qa-benchmark"))]
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            egui::Id::new(format!("qa-layer-legend-sample-{}", layer.name)),
            rect,
        )
    });
    let cell = |x, width| Rect::from_min_size(rect.min + Vec2::new(x, 2.), Vec2::new(width, 20.));
    let color = cell(0., 20.);
    let stroke = cell(26., 60.);
    let fill = cell(92., 38.);
    let [r, g, b, _] = layer.rgba.unwrap_or([255; 4]);
    ui.painter().rect(
        color,
        2.,
        Color32::from_rgb(r, g, b),
        Stroke::new(1.0_f32, LINE),
        egui::StrokeKind::Inside,
    );

    let layer_style = &layer.drafting;
    let builtins = section_library();
    let library = &app.drafting.library;
    let line = library
        .lines
        .iter()
        .chain(&builtins.lines)
        .find(|p| p.key == layer_style.linetype);
    if let Some(pattern) = line {
        draw_line(ui, stroke, pattern, layer_style.line_color.map_or(INK, rgb));
    } else {
        caption(ui, stroke, &layer_style.linetype);
    }
    let key = layer_style.hatch.as_deref();
    let label = key.map(|k| {
        library
            .hatches
            .iter()
            .chain(&builtins.hatches)
            .find(|p| p.key == k)
            .map_or(k, |p| p.label(app.chinese))
    });
    let shown = layer_style
        .native_hatch
        .is_some_and(|h| draw_hatch(ui, fill, library, h, [r, g, b]));
    if !shown {
        let short = match key {
            None => app.t("Auto", "随剖面"),
            Some(k) if k.starts_with("pat:") => "PAT",
            Some(k) => label.unwrap_or(k),
        };
        caption(ui, fill, short);
    }
    response.on_hover_ui(|ui| {
        ui.label(format!(
            "{}  #{r:02X}{g:02X}{b:02X}",
            app.t("Layer colour", "图层颜色")
        ));
        ui.label(format!(
            "{}  {}",
            app.t("Line type", "线型"),
            line.map_or(layer_style.linetype.as_str(), |p| p.label(app.chinese))
        ));
        if let Some(text) = line.and_then(|p| p.lettering.as_ref()) {
            ui.label(format!(
                "{}  {}",
                app.t("Text omitted from sample", "样例省略的文字"),
                text.text
            ));
        }
        ui.label(format!(
            "{}  {}",
            app.t("Section hatch", "剖面填充"),
            label.unwrap_or_else(|| app.t("From section", "随剖面"))
        ));
        if label.is_some() && !shown {
            ui.label(app.t(
                "This pattern or its settings require a section preview.",
                "此图案或其设置需在剖面中预览。",
            ));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::super::LayerDrafting;
    use super::*;
    use egui::Shape;
    use serde_json::json;

    fn hatch(pattern: HatchPattern) -> LayerHatch {
        serde_json::from_value(json!({"pattern":pattern})).unwrap()
    }

    fn sample(ly: &formo_api::Layer, library: Library, line_color: Option<[f64; 3]>) -> Vec<Shape> {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = Workbench::build(&cc, "native:".into()).unwrap();
        app.drafting.library = library;
        let layer = Layer {
            name: ly.name.clone(),
            folder: None,
            visible: true,
            locked: false,
            printable: true,
            opacity: 0.5,
            rgba: Some([55, 105, 166, 65]),
            custom_color: true,
            drafting: LayerDrafting::native(ly, line_color),
        };
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.layer_legend_swatch(ui, &layer);
            });
        });
        let rect = ctx
            .data(|d| d.get_temp::<Rect>(egui::Id::new("qa-layer-legend-sample-Walls")))
            .unwrap();
        assert_eq!(rect.size(), Vec2::new(130., 24.));
        output.shapes.into_iter().map(|s| s.shape).collect()
    }

    #[test]
    fn layer_legend_swatch_labels_follow_the_interface_theme() {
        let ctx = egui::Context::default();
        for theme in [
            crate::chrome::InterfaceTheme::Light,
            crate::chrome::InterfaceTheme::Dark,
        ] {
            theme.apply(&ctx);
            let frame = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let area = Rect::from_min_size(ui.min_rect().min, Vec2::new(38., 20.));
                    caption(ui, area, "Auto");
                });
            });
            assert!(frame.shapes.iter().any(|s| matches!(&s.shape,
                Shape::Text(t) if t.galley.text() == "Auto"
                    && t.galley.job.sections[0].format.color == crate::chrome::context_colors(&ctx).ink
            )));
        }
    }

    #[test]
    fn layer_legend_swatch_custom_lin_uses_project_dashes_and_ink_with_hatch_ground() {
        let lines =
            serde_json::from_value(json!({"Road":{"label":"Road","pattern":[100.,-25.,0.,-10.]}}))
                .unwrap();
        let library = Library::native(&Default::default(), &lines, &Default::default());
        let mut layer = formo_api::Layer::new("Walls".into());
        layer.lin = Some("Road".into());
        layer.hatch = Some(
            serde_json::from_value(
                json!({"pattern":"diagonal","ink":[0.0,0.0,1.0],"ground":[0.5,0.75,0.125]}),
            )
            .unwrap(),
        );
        let shapes = sample(&layer, library, Some([1., 1., 1.]));
        for color in [
            Color32::from_rgb(55, 105, 166),
            INK,
            rgb([0.5, 0.75, 0.125]),
        ] {
            assert!(
                shapes
                    .iter()
                    .any(|s| matches!(s,Shape::Rect(r) if r.fill==color)),
                "{color:?}"
            );
        }
        let count = |color| {
            shapes
                .iter()
                .filter(|s| matches!(s,Shape::LineSegment{stroke,..} if stroke.color==color))
                .count()
        };
        assert!(count(Color32::WHITE) >= 2);
        assert!(count(Color32::BLUE) > 1);
    }

    #[test]
    fn layer_legend_swatch_marks_unsupported_patterns_instead_of_using_an_unrelated_tile() {
        let mut lib = Library::default();
        let mut h = hatch(HatchPattern::Brick);
        assert_eq!(tile(&lib, h), Some("brick"));
        lib.bricks = serde_json::from_value(json!({"brick":[290,140,71,8,12]})).unwrap();
        assert_eq!(tile(&lib, h), None);
        h = hatch(HatchPattern::Crosshatch);
        assert_eq!(tile(&lib, h), Some("crosshatch"));
        h.angle = 30.;
        assert_eq!(tile(&lib, h), None);
        let mut layer = formo_api::Layer::new("Walls".into());
        layer.hatch = Some(hatch(HatchPattern::Pat));
        layer.pat = Some("Slate".into());
        let shapes = sample(&layer, lib, None);
        assert!(
            shapes
                .iter()
                .any(|s| matches!(s,Shape::Text(t) if t.galley.text()=="PAT"))
        );
    }
}
