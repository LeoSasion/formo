//! Inference marks and live measurements shared by the desktop and Web canvases.
use super::*;

#[cfg(not(target_arch = "wasm32"))]
pub(super) const HALF_CIRCLE_INK: Color32 = Color32::from_rgb(22, 125, 149);

const TYPED: &str = "formo-viewport-measurement";

pub(crate) fn set_typed_value(ctx: &egui::Context, text: &str) {
    ctx.data_mut(|data| {
        let id = egui::Id::new(TYPED);
        if text.is_empty() {
            data.remove::<String>(id);
        } else {
            data.insert_temp(id, text.chars().take(64).collect::<String>());
        }
    });
}

// Same silhouettes as the snap_* glyphs in the Qt catalogue. An outer
// paper stroke keeps the open centre legible over both wood and dark glass.
fn mark(painter: &egui::Painter, p: Pos2, kind: Inference, color: Color32) {
    for (width, ink) in [(3.75_f32, Color32::from_white_alpha(223)), (1.7, color)] {
        let stroke = Stroke::new(width, ink);
        let line = |d: Vec2| painter.line_segment([p - d, p + d], stroke);
        match kind {
            Inference::Axis(_) => {}
            Inference::Midpoint | Inference::Quadrant => {
                let x = Vec2::X * 7.5;
                let y = Vec2::Y * 7.5;
                painter.add(egui::Shape::closed_line(
                    vec![p + x, p + y, p - x, p - y],
                    stroke,
                ));
            }
            Inference::Intersection | Inference::LinearCrossing(_) => {
                line(Vec2::new(5.5, 5.5));
                line(Vec2::new(-5.5, 5.5));
            }
            Inference::Face => {
                painter.circle_stroke(p, 5.0, stroke);
            }
            Inference::FaceCenter => {
                painter.circle_stroke(p, 6.0, stroke);
                line(Vec2::X * 5.5);
                line(Vec2::Y * 5.5);
            }
            Inference::CircleCenter => {
                painter.circle_filled(p, 3.0 + width * 0.6, ink);
            }
            Inference::Close => {
                let arc = (0..=24).map(|i| {
                    let (s, c) = (i as f32 * std::f32::consts::FRAC_PI_4 * 7.0 / 24.0).sin_cos();
                    p + Vec2::new(c, s) * 7.0
                });
                painter.add(egui::Shape::line(arc.collect(), stroke));
                let tip = p + Vec2::new(5.0, -5.0);
                painter.add(egui::Shape::line(
                    vec![tip - Vec2::Y * 4.0, tip, tip - Vec2::X * 4.0],
                    stroke,
                ));
                painter.circle_filled(p, 0.6 + width * 0.5, ink);
            }
            _ => {
                painter.rect_stroke(
                    Rect::from_center_size(p, Vec2::splat(11.0)),
                    0,
                    stroke,
                    egui::StrokeKind::Middle,
                );
            }
        }
    }
}

fn cue(kind: Inference, chinese: bool) -> Option<(&'static str, Color32)> {
    let green = Color32::from_rgb(30, 136, 76);
    let blue = Color32::from_rgb(67, 92, 191);
    let red = Color32::from_rgb(190, 50, 56);
    let (en, zh, ink) = match kind {
        // The coloured rubber band already conveys the active constraint.
        Inference::Axis(_) => return None,
        #[cfg(not(target_arch = "wasm32"))]
        Inference::OnAxis(axis) => ("On Axis", "在坐标轴上", axis.color()),
        Inference::Parallel => ("Parallel", "平行", super::axis::RELATIVE_INK),
        Inference::FaceNormal => (
            "Perpendicular to face",
            "垂直于面",
            super::axis::RELATIVE_INK,
        ),
        Inference::Perpendicular => ("Perpendicular", "垂直", super::axis::RELATIVE_INK),
        #[cfg(not(target_arch = "wasm32"))]
        Inference::Extension(_) => ("Extension", "延长线", super::axis::RELATIVE_INK),
        #[cfg(not(target_arch = "wasm32"))]
        Inference::Through(_) => ("Through Point", "穿过参考点", super::axis::RELATIVE_INK),
        #[cfg(not(target_arch = "wasm32"))]
        Inference::FromPair(..) => ("From Two Points", "双点对齐", green),
        #[cfg(not(target_arch = "wasm32"))]
        Inference::Aligned(..) => ("Aligned on face", "面上对齐", green),
        Inference::FromPoint(_) => ("From Point", "参考点对齐", green),
        Inference::Intersection | Inference::LinearCrossing(_) => ("Intersection", "交点", green),
        Inference::Close => ("Close", "闭合", blue),
        Inference::Endpoint => ("Endpoint", "端点", green),
        #[cfg(not(target_arch = "wasm32"))]
        Inference::HalfCircle => ("Half Circle", "半圆", HALF_CIRCLE_INK),
        #[cfg(not(target_arch = "wasm32"))]
        Inference::ArcTangent => ("Tangent", "相切", super::arc::TANGENT),
        #[cfg(not(target_arch = "wasm32"))]
        Inference::ArcCorner => ("Tangent to both edges", "与两边相切", super::arc::CORNER),
        Inference::Midpoint => ("Midpoint", "中点", Color32::from_rgb(22, 125, 149)),
        Inference::Edge => ("On Edge", "在边线上", red),
        Inference::Face => ("On Face", "在面上", blue),
        Inference::FaceCenter => ("Face Center", "面中心", blue),
        Inference::CircleCenter => ("Circle Center", "圆心", green),
        Inference::Quadrant => ("Quadrant", "象限点", Color32::from_rgb(22, 125, 149)),
        Inference::Tangent => ("Tangent", "切点", Color32::from_rgb(28, 135, 155)),
        Inference::Origin => ("Origin", "原点", MARKER),
        Inference::GuidePoint => ("Guide Point", "辅助点", green),
        Inference::GuideLine => ("On Guide", "在辅助线上", red),
    };
    Some((if chinese { zh } else { en }, ink))
}

// Start at the geometric midpoint. For a very short measurement (Qt #1262)
// try the sides of the pointer, then above or below the obstruction.
fn place(view: Rect, desired: Rect, obstacles: &[Rect]) -> Option<Rect> {
    let size = desired.size();
    if size.x > view.width() || size.y > view.height() {
        return None;
    }
    let fit = |p: Pos2| Rect::from_min_size(p.max(view.min).min(view.max - size), size);
    let free = |r: &Rect| obstacles.iter().all(|o| !o.intersects(*r));
    let first = fit(desired.min);
    if free(&first) {
        return Some(first);
    }
    obstacles
        .iter()
        .filter(|o| o.is_positive())
        .flat_map(|o| {
            let pos = first.min;
            [
                Pos2::new(o.right() + 4.0, pos.y),
                Pos2::new(pos.x, o.bottom() + 4.0),
                Pos2::new(pos.x, o.top() - size.y - 4.0),
                Pos2::new(o.left() - size.x - 4.0, pos.y),
            ]
            .map(fit)
        })
        .find(free)
}

fn caption(
    painter: &egui::Painter,
    at: Pos2,
    text: String,
    cue: Option<Color32>,
    typed: bool,
    obstacles: &[Rect],
) -> Rect {
    let colors = crate::chrome::context_colors(painter.ctx());
    let color = match cue {
        None => colors.ink,
        Some(ink) if ink == MARKER => colors.marker,
        // The original saturated ink stays on the snap glyph. Give its
        // caption a lighter tint of the same hue on a dark panel.
        Some(ink) if dark_workspace(painter.ctx()) => ink.lerp_to_gamma(Color32::WHITE, 0.5),
        Some(ink) => ink,
    };
    let font = if cue.is_some() {
        egui::FontId::proportional(13.0)
    } else {
        let mut font = egui::TextStyle::Heading.resolve(&painter.ctx().style());
        font.size = 15.0;
        font
    };
    let text = painter.layout_no_wrap(text, font, color);
    let size = text.size() + Vec2::new(12.0, 6.0);
    let offset = if cue.is_some() {
        Vec2::new(13.0, 9.0)
    } else {
        Vec2::new(10.0, -size.y - 6.0)
    };
    let desired = Rect::from_min_size(at + offset, size);
    let Some(area) = place(painter.clip_rect().shrink(4.0), desired, obstacles) else {
        return Rect::NOTHING;
    };
    if typed {
        crate::chrome::accent(painter, area);
    } else {
        painter.rect(
            area,
            2,
            colors.panel,
            egui::Stroke::new(1.0_f32, colors.line),
            egui::StrokeKind::Inside,
        );
    }
    painter.galley(area.min + Vec2::new(6.0, 3.0), text, color);
    area.expand(2.0)
}

#[allow(clippy::too_many_arguments)]
fn readout(
    tool: ViewportTool<'_>,
    point: Option<Vec3>,
    units: &LengthFormat,
    chinese: bool,
    height: Option<f32>,
    offset: Option<f32>,
    scale: Option<[f32; 3]>,
    drawing_frame: Option<[[f64; 3]; 4]>,
    baseline: Option<f64>,
) -> Option<(Option<Vec3>, String)> {
    let len = |d: f32| units.format(f64::from(d));
    let dist = |a: Vec3, b: Vec3| (Some(a.midpoint(b)), len(a.distance(b)));
    let pair = |a, b| format!("{} × {}", len(a), len(b));
    let signed = |d: f32| {
        let value = len(d);
        if value.starts_with('-') {
            value
        } else {
            format!("+{value}")
        }
    };
    let angle = |deg: f32| units.angle(f64::from(deg));
    Some(match tool {
        ViewportTool::MoveBoundary(grip) => {
            let p = point?;
            (
                Some(Vec3::from(grip.anchor.position).midpoint(p)),
                signed(grip.distance(p)),
            )
        }
        ViewportTool::Line { start: Some(a), .. } | ViewportTool::Move(Some(a)) => {
            dist(a.position.into(), point?)
        }
        ViewportTool::Tape {
            start: Some(a),
            end,
        } => dist(a.into(), end.map(Vec3::from).or(point)?),
        ViewportTool::TapeGuide { source, .. } => {
            let p = point?;
            let [a, b] = source.map(Vec3::from);
            let dir = (b - a).normalize_or_zero();
            dist(a + dir * dir.dot(p - a), p)
        }
        #[cfg(not(target_arch = "wasm32"))]
        ViewportTool::Dimension {
            b: Some(_),
            pull: Some(_),
            preview,
            ..
        } => {
            let placement = preview?;
            let [a, b] = placement.line.map(glam::DVec3::from_array);
            (
                Some(a.midpoint(b).as_vec3()),
                units.format(placement.length_m),
            )
        }
        ViewportTool::Dimension { a: Some(a), b, .. } => {
            let a = Vec3::from(a);
            let p = point?;
            let b = b.map(Vec3::from).unwrap_or(p);
            let dir = (b - a).normalize_or_zero();
            let offset = p - a - dir * dir.dot(p - a);
            (Some(a.midpoint(b) + offset), len(a.distance(b)))
        }
        ViewportTool::Rectangle(Some(start)) => {
            let [a, b, opposite, d] = rectangle_corners(start, point?);
            let (x, y) = (a.distance(b), a.distance(d));
            let mut text = pair(x, y);
            if x > 1e-5 && (x - y).abs() < x * 0.00001 {
                text.push_str(if chinese { "  正方形" } else { "  Square" });
            }
            (Some(a.midpoint(opposite)), text)
        }
        ViewportTool::GuideCircle(Some(start))
        | ViewportTool::Circle(Some(start))
        | ViewportTool::Polygon {
            center: Some(start),
            ..
        } => {
            let sides = match tool {
                ViewportTool::Polygon { sides, .. } => sides,
                _ => 24,
            };
            let radius = start.radius_at(point?);
            if matches!(tool, ViewportTool::GuideCircle(_)) {
                return Some((point, format!("R {}", len(radius))));
            }
            let suffix = if chinese { "边" } else { " sides" };
            (point, format!("R {}  ·  {sides}{suffix}", len(radius)))
        }
        ViewportTool::Arc {
            start: Some(start),
            through,
            ..
        } => {
            let a = Vec3::from(start.position);
            let p = point?;
            let Some(b) = through.map(Vec3::from) else {
                return Some(dist(a, p));
            };
            let cross = (b - a).cross(p - a).length();
            if cross <= 1e-8 {
                return None;
            }
            let radius = a.distance(b) * b.distance(p) * p.distance(a) / (2.0 * cross);
            (point, format!("R {}", len(radius)))
        }
        ViewportTool::Rotate {
            center: Some(center),
            arm: Some(arm),
        } => (
            point,
            units.angle(center.degrees(arm, point?.as_dvec3().to_array())),
        ),
        ViewportTool::Sketch {
            mode: SketchMode::Protractor | SketchMode::CenterArc | SketchMode::Pie,
            start: Some(center),
            second: Some(arm),
            ..
        } => (
            point,
            angle(center.rotation_angle(arm, point?.to_array()).to_degrees()),
        ),
        ViewportTool::Sketch {
            mode,
            start: Some(start),
            second,
            ..
        } => {
            let a = Vec3::from(start.position);
            let p = point?;
            match mode {
                SketchMode::RotatedRectangle => {
                    let degrees = dial::rectangle_degrees(start, second, p.to_array(), drawing_frame, baseline);
                    if let Some(b) = second.map(Vec3::from) {
                        let base = (b - a).normalize_or_zero();
                        let width = p - b - base * base.dot(p - b);
                        let mut text = pair(a.distance(b), width.length());
                        if degrees.abs() >= 0.05 {
                            text.push_str(&format!("  ·  {}", angle(degrees)));
                        }
                        (Some(a.midpoint(b + width)), text)
                    } else {
                        (
                            Some(a.midpoint(p)),
                            format!("{}  ·  {}", len(a.distance(p)), angle(degrees)),
                        )
                    }
                }
                SketchMode::TwoPointArc => {
                    let Some(b) = second.map(Vec3::from) else {
                        return Some(dist(a, p));
                    };
                    let chord = crate::sketch::ArcChord::new(start, b.as_dvec3());
                    let mid = a.midpoint(b);
                    let bulge = len(chord.bulge(p.to_array()).abs() as f32);
                    let label = if chinese { "弓高" } else { "Bulge" };
                    (Some(mid), format!("{label} {bulge}"))
                }
                SketchMode::Axes => {
                    let text = match (second.is_some(), chinese) {
                        (true, true) => "绿轴",
                        (true, false) => "Green axis",
                        (false, true) => "红轴",
                        (false, false) => "Red axis",
                    };
                    (point, text.into())
                }
                SketchMode::Protractor => return None,
                SketchMode::CenterArc | SketchMode::Pie => {
                    (point, format!("R {}", len(a.distance(p))))
                }
            }
        }
        ViewportTool::Extrude {
            face: Some(PullPreview { start, .. }),
        } => {
            let mid = Vec3::from(start.position) + Vec3::from(start.normal) * (0.5 * height?);
            (Some(mid), signed(height?))
        }
        ViewportTool::Offset {
            reference: Some(anchor),
        } => {
            let mid = Vec3::from(anchor.position) + Vec3::from(anchor.inward) * (0.5 * offset?);
            (Some(mid), signed(offset?))
        }
        ViewportTool::Scale { grip, .. } => {
            let f = scale?;
            let text = if f[0] == f[1] && f[1] == f[2] {
                format!("× {:.2}", f[0])
            } else {
                let mask = grip.map(|g| g.mask()).unwrap_or_else(|| f.map(|k| k != 1.0));
                ["X", "Y", "Z"]
                    .into_iter()
                    .enumerate()
                    .filter(|(i, _)| mask[*i])
                    .map(|(i, axis)| format!("{axis} {:.2}", f[i]))
                    .collect::<Vec<_>>()
                    .join("  ·  ")
            };
            (None, text)
        }
        _ => return None,
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw(
    painter: &egui::Painter,
    frame: Frame,
    rect: Rect,
    tool: ViewportTool<'_>,
    pointer: Option<Pos2>,
    hit: Option<ConstructionHit<'_>>,
    units: &LengthFormat,
    chinese: bool,
    height: Option<f32>,
    offset: Option<f32>,
    scale: Option<[f32; 3]>,
    geometry: &Geometry,
    baseline: Option<f64>,
) {
    if hit.is_none()
        && height.is_none()
        && scale.is_none()
        && offset.is_none()
        && !matches!(tool, ViewportTool::Tape { end: Some(_), .. })
    {
        return;
    }
    let point = hit.map(|h| Vec3::from(h.point.position));
    let dial = match tool {
        ViewportTool::North(center) => center.or(point),
        ViewportTool::Rotate { center, .. } => center.map(|c| Vec3::from(c.display().position)).or(point),
        ViewportTool::Sketch {
            mode: SketchMode::Protractor,
            start: center,
            ..
        } => center.map(|c| Vec3::from(c.position)).or(point),
        ViewportTool::Sketch {
            mode: SketchMode::RotatedRectangle,
            start: Some(start),
            second,
            ..
        } => Some(Vec3::from(second.unwrap_or(start.position))),
        _ => None,
    };
    let mut avoid = [
        pointer.map_or(Rect::NOTHING, |p| {
            Rect::from_center_size(p, Vec2::splat(62.0))
        }),
        dial.and_then(|v| frame.screen(rect, v))
            .map_or(Rect::NOTHING, |p| {
                let size = if matches!(tool, ViewportTool::North(_)) {
                    164.0
                } else {
                    126.0
                };
                Rect::from_center_size(p, Vec2::splat(size))
            }),
        OrientationCube::in_rect(rect).map_or(Rect::NOTHING, |cube| {
            Rect::from_center_size(cube.center, Vec2::splat(CUBE_HIT_RADIUS * 2.0))
        }),
        Rect::NOTHING,
        Rect::NOTHING,
    ];
    if !matches!(tool, ViewportTool::Paint | ViewportTool::Solid { .. })
        && let Some(hit) = hit
        && let Some(kind) = hit.inference
        && let Some((label, mut ink)) = cue(kind, chinese)
    {
        let world = Vec3::from(hit.point.position);
        let mut text = label.to_owned();
        // Native top-level meshes also have object IDs for selection and
        // rendering. A direct subelement hit is outside any closed group.
        let in_group = hit.object.is_some_and(|id| geometry.groups.contains(id));
        #[cfg(not(target_arch = "wasm32"))]
        let in_group = in_group
            && hit.source.face.is_none_or(|t| t.source_face.is_none())
            && hit.source.edge.is_none_or(|e| e.source_edge.is_none());
        if matches!(tool, ViewportTool::Extrude { face: None })
            && geometry.pull_boundaries(hit).is_some()
        {
            text = if chinese {
                "单击推拉此面"
            } else {
                "Click to push or pull this face"
            }
            .into();
            ink = MARKER;
        } else if in_group {
            text.push_str(if chinese { " · 组内" } else { " in group" });
            ink = Color32::from_rgb(166, 60, 148);
        }
        #[cfg(not(target_arch = "wasm32"))]
        match kind {
            Inference::Through(p) | Inference::Extension(p) => {
                draw_guide_segment(painter, frame, rect, [p, world], Stroke::new(1.25_f32, ink))
            }
            Inference::FromPair(a, b) => {
                for p in [a, b] {
                    draw_guide_segment(
                        painter,
                        frame,
                        rect,
                        [p, world],
                        Stroke::new(1.25_f32, ink),
                    );
                }
            }
            _ => {}
        }
        let guide = |from: Vec3, to: Vec3| {
            let dir = (to - from).normalize_or_zero();
            let color = [ModelAxis::X, ModelAxis::Y, ModelAxis::Z]
                .into_iter()
                .find(|a| geometry.drawing_direction(*a).as_vec3().dot(dir).abs() > 0.999)
                .map_or_else(|| crate::chrome::context_colors(painter.ctx()).muted, ModelAxis::color);
            draw_guide_segment(
                painter,
                frame,
                rect,
                [from, to],
                Stroke::new(1.25_f32, color),
            );
        };
        match kind {
            Inference::FromPoint(from) => guide(from, world),
            #[cfg(not(target_arch = "wasm32"))]
            Inference::Aligned(from, elbow) => {
                guide(from, elbow);
                guide(elbow, world);
            }
            _ => {}
        }
        if let ViewportTool::Extrude {
            face: Some(PullPreview { start, .. }),
        } = tool
            && let Some(h) = height
        {
            let cap = Vec3::from(start.position) + Vec3::from(start.normal) * h;
            draw_guide_segment(
                painter,
                frame,
                rect,
                [world, cap],
                Stroke::new(1.25_f32, ink),
            );
        }
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(tool, ViewportTool::Tape { start: None, .. })
            && matches!(kind, Inference::Edge | Inference::Midpoint)
            && let Some(edge) = hit.source.edge.filter(|e| e.source_edge.is_some())
        {
            let [a, b] = geometry.pick_edge(edge);
            text.push_str(" · ");
            text.push_str(&units.format(a.distance(b)));
        }
        if let Some(at) = frame.screen(rect, world).filter(|p| rect.contains(*p)) {
            mark(painter, at, kind, ink);
            avoid[3] = Rect::from_center_size(at, Vec2::splat(19.0));
            avoid[4] = caption(painter, at, text, Some(ink), false, &avoid[..4]);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    let units = if matches!(tool, ViewportTool::Dimension { .. }) {
        geometry.dimension_format.as_deref().unwrap_or(units)
    } else {
        units
    };
    if let Some((world, text)) = readout(tool, point, units, chinese, height, offset, scale, geometry.drawing_frame, baseline)
        && let Some(at) = world.and_then(|p| frame.screen(rect, p)).or(pointer)
    {
        let input = painter
            .ctx()
            .data(|d| d.get_temp::<String>(egui::Id::new(TYPED)));
        let typed = input.is_some();
        caption(painter, at, input.unwrap_or(text), None, typed, &avoid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: ConstructionPoint = ConstructionPoint {
        position: [0.0; 3],
        normal: [0.0, 0.0, 1.0],
    };

    #[test]
    fn dark_workspace_previews_keep_axis_ink_and_light_mode_geometry() {
        use crate::chrome::{InterfaceTheme, context_colors};
        let ctx = egui::Context::default();
        crate::chrome::setup(&ctx);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 600.));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        let frame = camera.frame(rect, Bounds::default());
        let geometry = Geometry::default();
        let end = ConstructionPoint { position: [1., 0.5, 0.], ..ORIGIN };
        let line = ViewportTool::Line {
            start: Some(ORIGIN), outline: &[], divide: None, close: None,
        };
        let render = |theme: InterfaceTheme, tool, ink| {
            theme.apply(&ctx);
            let output = ctx.run(Default::default(), |ctx| {
                draw_tool_preview(
                    &ctx.debug_painter(), frame, rect, &geometry, tool, Some(end),
                    ModelingInk::read(ctx), ink, None,
                );
            });
            output.shapes.into_iter().filter_map(|shape| match shape.shape {
                egui::Shape::Path(path) => Some(path),
                _ => None,
            }).collect::<Vec<_>>()
        };
        for (tool, ink) in [
            (line, None),
            (ViewportTool::Rectangle(Some(ORIGIN.into())), None),
            (line, Some(ModelAxis::X.color())),
            (line, Some(axis::RELATIVE_INK)),
        ] {
            let light = render(InterfaceTheme::Light, tool, ink);
            let dark = render(InterfaceTheme::Dark, tool, ink);
            assert_eq!((light.len(), dark.len()), (1, 2));
            let solid = |path: &egui::epaint::PathShape, ink| {
                matches!(path.stroke.color, egui::epaint::ColorMode::Solid(c) if c == ink)
            };
            assert!(solid(&light[0], ink.unwrap_or(MARKER)));
            assert_eq!(light[0].stroke.width, 1.5);
            assert!(solid(&dark[1], ink.unwrap_or(context_colors(&ctx).marker)));
            assert!(dark[0].stroke.width > dark[1].stroke.width);
            if ink.is_none() {
                assert!(solid(&dark[0], Color32::from_black_alpha(184)));
            }
            for path in &dark {
                assert_eq!(path.points, light[0].points);
                assert_eq!(path.closed, light[0].closed);
            }
        }
    }

    #[test]
    fn modeling_accent_colors_pending_segments_without_recoloring_a_locked_line() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 600.));
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Top);
        let frame = camera.frame(rect, Bounds::default());
        let geometry = Geometry::default();
        let corner = ConstructionPoint { position: [1., 0., 0.], ..ORIGIN };
        let end = ConstructionPoint { position: [1., 1., 0.], ..ORIGIN };
        let accent = Color32::from_rgb(24, 97, 173);
        let inks = ModelingInk { dark: false, accent: Some(accent) };
        let locked = ModelAxis::Y.color();
        let output = ctx.run(Default::default(), |ctx| {
            let line = ViewportTool::Line {
                start: Some(corner), outline: &[ORIGIN, corner], divide: None, close: None,
            };
            draw_tool_preview(
                &ctx.debug_painter(), frame, rect, &geometry, line, Some(end), inks, Some(locked), None,
            );
        });
        let colors = output.shapes.iter().filter_map(|shape| {
            if let egui::Shape::Path(path) = &shape.shape
                && let egui::epaint::ColorMode::Solid(color) = path.stroke.color
            {
                return Some(color);
            }
            None
        }).collect::<Vec<_>>();
        assert_eq!(colors, [accent, locked]);
    }

    #[test]
    fn dark_workspace_feedback_keeps_inference_and_typed_values_legible() {
        use crate::chrome::{InterfaceTheme, context_colors};
        let ctx = egui::Context::default();
        crate::chrome::setup(&ctx);
        let endpoint = cue(Inference::Endpoint, false).unwrap().1;
        for theme in [InterfaceTheme::Dark, InterfaceTheme::Light] {
            theme.apply(&ctx);
            let output = ctx.run(Default::default(), |ctx| {
                let painter = ctx.debug_painter();
                caption(&painter, egui::pos2(100., 80.), "Endpoint".into(), Some(endpoint), false, &[]);
                caption(&painter, egui::pos2(100., 180.), "2 m".into(), None, true, &[]);
            });
            let palette = context_colors(&ctx);
            let mut labels = output.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.job.sections[0].format.color),
                _ => None,
            });
            let ink = labels.next().unwrap();
            if theme == InterfaceTheme::Dark {
                assert!(ink.g() > ink.r() && ink.g() > ink.b() && ink.g() > endpoint.g());
            } else {
                assert_eq!(ink, endpoint);
            }
            assert_eq!(labels.next(), Some(palette.ink));
            let mut rects = output.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) => Some(r),
                _ => None,
            });
            assert!(
                rects
                    .clone()
                    .any(|r| r.fill == palette.panel && r.stroke.color == palette.line)
            );
            let typed = rects.clone().find(|r| r.fill == palette.active).unwrap();
            assert!(rects.any(|r| {
                r.fill == palette.marker
                    && r.rect.min == typed.rect.min
                    && r.rect.height() == typed.rect.height()
                    && r.rect.width() < typed.rect.width()
            }));
        }
    }

    #[test]
    fn short_dimensions_clear_cursor_and_stay_inside_view() {
        let view = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        for p in [
            Pos2::new(300.0, 300.0),
            Pos2::new(790.0, 590.0),
            Pos2::new(5.0, 8.0),
        ] {
            let cursor = Rect::from_center_size(p, Vec2::splat(62.0));
            let label = Rect::from_min_size(p + Vec2::new(10.0, -10.0), Vec2::new(105.0, 24.0));
            let first = place(view, label, &[cursor]).unwrap();
            let second = place(view, label, &[cursor, first]).unwrap();
            assert!(!first.intersects(second));
            for r in [first, second] {
                assert!(view.contains_rect(r));
                assert!(!cursor.intersects(r));
            }
        }
    }

    #[test]
    fn measurements_follow_projection_offsets_and_axis_sign() {
        let units = LengthFormat::default();
        let cursor = Vec3::new(3.0, 4.0, 12.0);
        let measure =
            |tool| readout(tool, Some(cursor), &units, false, Some(-1.25), None, None, None, None).unwrap();
        assert_eq!(measure(ViewportTool::Move(Some(ORIGIN))).1, "13.00 m");
        assert_eq!(
            measure(ViewportTool::GuideCircle(Some(ORIGIN))).1,
            "R 5.00 m"
        );
        assert_eq!(
            measure(ViewportTool::Circle(Some(ORIGIN))).1,
            "R 5.00 m  ·  24 sides"
        );
        assert_eq!(
            measure(ViewportTool::Rectangle(Some(ORIGIN.into()))),
            (Some(Vec3::new(1.5, 2.0, 0.0)), "3.00 m × 4.00 m".to_owned())
        );
        assert_eq!(
            measure(ViewportTool::Extrude {
                face: Some(PullPreview {
                    object: "wall",
                    start: ORIGIN,
                    region: None,
                    #[cfg(not(target_arch = "wasm32"))]
                    stop: None,
                    #[cfg(not(target_arch = "wasm32"))]
                    levels: &[],
                })
            }),
            (Some(Vec3::new(0.0, 0.0, -0.625)), "-1.25 m".to_owned())
        );
        assert_eq!(
            measure(ViewportTool::TapeGuide {
                start: [0.; 3],
                source: [Vec3::ZERO.to_array(), Vec3::Z.to_array()]
            })
            .1,
            "5.00 m"
        );
    }

    #[test]
    fn angle_uses_same_plane_and_sign_as_rotation() {
        let tool = ViewportTool::Rotate {
            center: Some(ORIGIN.into()),
            arm: Some(glam::DVec3::X.to_array()),
        };
        let text = readout(
            tool,
            Some(Vec3::NEG_Y),
            &LengthFormat::default(),
            false,
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap()
        .1;
        assert_eq!(text, "-90.0°");
        assert!(cue(Inference::Axis(ModelAxis::Z), false).is_none());
        assert_eq!(cue(Inference::Midpoint, true).unwrap().0, "中点");
    }

    #[test]
    fn rotated_axes_readout_uses_the_red_axis_as_zero() {
        let frame = [Vec3::ZERO, Vec3::Y, Vec3::NEG_X, Vec3::Z]
            .map(|p| p.as_dvec3().to_array());
        let tool = ViewportTool::Sketch {
            mode: SketchMode::RotatedRectangle,
            start: Some(ORIGIN),
            second: None,
            segments: 12,
        };
        for (cursor, angle) in [(Vec3::Y, 0.), (Vec3::NEG_X, 90.)] {
            let units = LengthFormat::default();
            let (_, text) = readout(
                tool, Some(cursor), &units, false, None, None, None, Some(frame), None,
            ).unwrap();
            assert_eq!(text, format!("1.00 m  ·  {}", units.angle(angle)));
        }
    }

    #[test]
    fn square_and_rotated_width_match_the_final_preview() {
        let units = LengthFormat::default();
        let target = ConstructionPoint {
            position: [2.0, 1.0, 0.0],
            ..ORIGIN
        };
        let far = plane::square(ORIGIN.into(), target.into(), true).unwrap().display().position;
        let centered = ORIGIN.rectangle_start(far, true);
        let (mid, text) = readout(
            ViewportTool::Rectangle(Some(centered.into())),
            Some(far.into()),
            &units,
            true,
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(mid, Some(Vec3::ZERO));
        assert_eq!(text, "4.00 m × 4.00 m  正方形");
        let rotated = ViewportTool::Sketch {
            mode: SketchMode::RotatedRectangle,
            start: Some(ORIGIN),
            second: Some(Vec3::X.to_array()),
            segments: 12,
        };
        let (_, text) = readout(
            rotated,
            Some(Vec3::X + Vec3::Z * 2.0),
            &units,
            false,
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(text, "1.00 m × 2.00 m  ·  90.0°");
        let (_, text) = readout(
            rotated, Some(Vec3::X + Vec3::Z * 2.0), &units, false,
            None, None, None, None, Some(30.0),
        ).unwrap();
        assert_eq!(text, "1.00 m × 2.00 m  ·  60.0°");
    }

    #[test]
    fn cancelling_input_removes_typed_override() {
        let ctx = egui::Context::default();
        let get = || ctx.data(|d| d.get_temp::<String>(egui::Id::new(TYPED)));
        set_typed_value(&ctx, "1200 mm");
        assert_eq!(get().as_deref(), Some("1200 mm"));
        set_typed_value(&ctx, "");
        assert_eq!(get(), None);
    }
}
