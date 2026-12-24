//! The floating protractor and the angular constraint share a plane and zero.
//! Distances to the ticks are in logical screen pixels, angles in model space.
use super::*;

const RADIUS: f32 = 60.0;
const TICK: f32 = 15.0;
const AXIS_TOLERANCE: f32 = 3.0;
const AXES: [ModelAxis; 3] = [ModelAxis::X, ModelAxis::Y, ModelAxis::Z];

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Hover,
    Base,
    Sweep(Vec3),
    Length,
    Width,
}

struct Dial {
    origin: Vec3,
    normal: Vec3,
    u: Vec3,
    v: Vec3,
    step: Step,
}

impl Dial {
    fn new(tool: ViewportTool<'_>, hover: Option<ConstructionPoint>) -> Option<Self> {
        let protractor = |center: Option<ConstructionPoint>, arm: Option<Vec3>| {
            let step = match (center, arm) {
                (None, _) => Step::Hover,
                (_, None) => Step::Base,
                (_, Some(p)) => Step::Sweep(p),
            };
            Self::at(center.or(hover)?, step)
        };
        match tool {
            ViewportTool::Rotate { center, arm } => protractor(
                center.map(PlaneAnchor::display),
                arm.map(|p| glam::DVec3::from(p).as_vec3()),
            ),
            ViewportTool::Sketch {
                mode: SketchMode::Protractor,
                start,
                second,
                ..
            } => protractor(start, second.map(Vec3::from)),
            ViewportTool::Sketch {
                mode: SketchMode::RotatedRectangle,
                start: Some(start),
                second,
                ..
            } => Self::rectangle(start, second),
            _ => None,
        }
    }

    fn at(point: ConstructionPoint, step: Step) -> Option<Self> {
        let origin = Vec3::from(point.position);
        let normal = Vec3::from(point.normal).try_normalize()?;
        let flat = |a: Vec3| a - normal * normal.dot(a);
        let u = if let Step::Sweep(arm) = step {
            flat(arm - origin).try_normalize()?
        } else if flat(Vec3::X).length() < 0.1 {
            flat(Vec3::Y).normalize()
        } else {
            flat(Vec3::X).normalize()
        };
        Some(Self {
            origin,
            normal,
            u,
            v: normal.cross(u),
            step,
        })
    }

    fn rectangle(start: ConstructionPoint, second: Option<[f32; 3]>) -> Option<Self> {
        let Some(second) = second else {
            return Self::at(start, Step::Length);
        };
        // At the end of the base, the second dial turns *around* the
        // base. Zero is flat on the original face, +90° is upright.
        let origin = Vec3::from(second);
        let normal = (origin - Vec3::from(start.position)).try_normalize()?;
        let u = Vec3::from(start.normal).cross(normal).try_normalize()?;
        Some(Self {
            origin,
            normal,
            u,
            v: normal.cross(u),
            step: Step::Width,
        })
    }

    fn angle(&self, target: Vec3) -> f32 {
        let d = target - self.origin;
        d.dot(self.v).atan2(d.dot(self.u))
    }

    fn direction(&self, angle: f32) -> Vec3 {
        let (s, c) = angle.sin_cos();
        self.u * c + self.v * s
    }

    fn constrain(&self, point: Vec3, near: bool) -> (Vec3, Option<f64>) {
        let delta = point - self.origin;
        let planar = delta - self.normal * delta.dot(self.normal);
        let angle = self.angle(point).to_degrees();
        let snapped = match self.step {
            Step::Hover => return (point, None),
            Step::Base => {
                // A reference can start at any angle, including on the
                // rim. Magnetise only axes contained in the working plane.
                let dir = planar.normalize_or_zero();
                for axis in AXES.map(ModelAxis::direction) {
                    let cos = axis.dot(dir);
                    if axis.dot(self.normal).abs() < 1e-5
                        && cos.abs() >= AXIS_TOLERANCE.to_radians().cos()
                    {
                        return (self.origin + axis * (planar.length() * cos.signum()), None);
                    }
                }
                return (point, None);
            }
            _ if near => (angle / TICK).round_ties_even() * TICK,
            Step::Sweep(_) => (angle * 10.0).round_ties_even() / 10.0,
            Step::Width => {
                let square = (angle / 90.0).round() * 90.0;
                if (angle - square).abs() > AXIS_TOLERANCE {
                    return (point, None);
                }
                square
            }
            Step::Length => return (point, None),
        };
        // Avoid the tiny sin(π) / cos(π/2) remainders at square angles.
        let direction = match snapped {
            0.0 => self.u,
            90.0 => self.v,
            -90.0 => -self.v,
            180.0 | -180.0 => -self.u,
            _ => self.direction(snapped.to_radians()),
        };
        // A snapped angle is a command parameter, not a displacement
        // to be recovered from two rounded world-space endpoints.
        let sweep = matches!(self.step, Step::Sweep(_))
            .then(|| f64::from((snapped * 10.).round()) / 10.);
        (self.origin + direction * planar.length(), sweep)
    }

    fn color(&self) -> Color32 {
        AXES.into_iter()
            .find(|axis| axis.direction().dot(self.normal).abs() > 0.999)
            .map_or(INK, ModelAxis::color)
    }

    fn sector(
        &self,
        painter: &egui::Painter,
        center: Pos2,
        color: Color32,
        sweep: f32,
        project: impl Fn(Vec3) -> Option<Pos2>,
    ) {
        let steps = (sweep.abs().to_degrees() / 5.0).ceil().max(2.0) as usize;
        if sweep.abs() > 0.005
            && let Some(arc) = (0..=steps)
                .map(|i| project(self.direction(sweep * i as f32 / steps as f32)))
                .collect::<Option<Vec<_>>>()
        {
            let sector = std::iter::once(center).chain(arc.iter().copied()).collect();
            painter.add(egui::Shape::convex_polygon(
                sector,
                color.gamma_multiply(0.15),
                Stroke::NONE,
            ));
            painter.add(egui::Shape::line(arc, Stroke::new(1.75_f32, color)));
        }
    }
}

pub(super) fn rectangle_degrees(
    start: ConstructionPoint,
    second: Option<[f32; 3]>,
    target: [f32; 3],
) -> f32 {
    let Some(dial) = Dial::rectangle(start, second) else {
        return 0.0;
    };
    let degrees = dial.angle(target.into()).to_degrees();
    if second.is_none() {
        degrees.rem_euclid(360.0)
    } else {
        degrees
    }
}

pub(super) fn near_ticks(cursor: CursorProjection, origin: Vec3) -> bool {
    cursor
        .frame
        .screen(cursor.rect, origin)
        .is_some_and(|pixel| pixel.distance(cursor.pointer) <= RADIUS * 1.25)
}

pub(super) fn snap(
    tool: ViewportTool<'_>,
    cursor: CursorProjection,
    mut point: ConstructionPoint,
    exact: bool,
) -> (ConstructionPoint, Option<f64>) {
    // Never quantize an inferred point. Missing an endpoint by even a
    // fraction of a degree opens up a seam in the transformed geometry.
    if !exact && let Some(dial) = Dial::new(tool, None) {
        let near = near_ticks(cursor, dial.origin);
        let (position, sweep) = dial.constrain(point.position.into(), near);
        point.position = position.to_array();
        return (point, sweep);
    }
    (point, None)
}

/// Radius measured along a direction parallel to the image plane. Unlike
/// measuring one of the dial axes this is stable even when seen edge-on.
fn radius(frame: Frame, rect: Rect, depth: f32) -> f32 {
    let pixel_scale = (frame.transform * frame.up.extend(0.0)).y.abs() * rect.height() * 0.5;
    RADIUS * depth / pixel_scale
}

/// Returns true when the entire tool preview has been painted. The
/// rectangle keeps its ordinary four-sided contour on top of its dial.
pub(super) fn paint(
    painter: &egui::Painter,
    frame: Frame,
    rect: Rect,
    tool: ViewportTool<'_>,
    point: Option<ConstructionPoint>,
) -> bool {
    let Some(dial) = Dial::new(tool, point) else {
        return false;
    };
    let handles_arms = !matches!(dial.step, Step::Length | Step::Width);
    let Some((center, depth)) = frame.project(rect, dial.origin) else {
        return handles_arms;
    };
    let color = dial.color();
    let r = radius(frame, rect, depth);
    let at = |direction: Vec3, fraction: f32| {
        frame.screen(rect, dial.origin + direction * (fraction * r))
    };
    let halo = Color32::from_white_alpha(176);
    let rim = radial_points(dial.origin, dial.u * r, dial.v * r, 72)
        .map(|p| frame.screen(rect, p))
        .collect::<Option<Vec<_>>>();
    if let Some(rim) = rim {
        painter.add(egui::Shape::closed_line(
            rim.clone(),
            Stroke::new(3.0_f32, halo),
        ));
        painter.add(egui::Shape::convex_polygon(
            rim,
            Color32::from_white_alpha(38),
            Stroke::new(1.25_f32, color),
        ));
        for i in 0..24 {
            let major = i % 6 == 0;
            let direction = dial.direction((TICK * i as f32).to_radians());
            if let (Some(a), Some(b)) = (
                at(direction, if major { 0.75 } else { 0.86 }),
                at(direction, 1.0),
            ) && a.distance_sq(b) >= 1.0
            {
                painter.line_segment(
                    [a, b],
                    Stroke::new(if major { 1.8_f32 } else { 1.0_f32 }, color),
                );
            }
        }
    }
    let arm = |target: Vec3, width: f32| {
        if let Some(end) = frame.screen(rect, target)
            && end.distance_sq(center) > 1.0
        {
            painter.line_segment([center, end], Stroke::new(width + 1.75, halo));
            painter.line_segment([center, end], Stroke::new(width, color));
        }
    };
    if let Step::Sweep(base) = dial.step {
        arm(base, 1.1);
    }
    if let Some(point) = point
        && dial.step != Step::Hover
    {
        let target = Vec3::from(point.position);
        if matches!(dial.step, Step::Sweep(_) | Step::Width) {
            dial.sector(painter, center, color, dial.angle(target), |d| at(d, 0.68));
        }
        if handles_arms {
            arm(target, 1.6);
        }
    }
    painter.circle(center, 2.75, color, Stroke::new(1.1_f32, Color32::WHITE));
    handles_arms
}

/// Dragging the green texture pin uses a smaller ungraduated protractor
/// around the red pin. Its zero is the original UV arm, even after re-pinning.
pub(super) fn paint_texture(
    painter: &egui::Painter,
    frame: Frame,
    rect: Rect,
    draft: TexturePreview<'_>,
    start: Vec3,
) {
    let origin = draft.pins[0];
    let point = ConstructionPoint {
        position: origin.into(),
        normal: draft.normal.into(),
    };
    let Some(dial) = Dial::at(point, Step::Sweep(start)) else {
        return;
    };
    let Some((center, depth)) = frame.project(rect, origin) else {
        return;
    };
    let r = radius(frame, rect, depth) * 0.5;
    let color = ModelAxis::Z.color();
    let stroke = Stroke::new(1.3_f32, color);
    let sweep = dial.angle(draft.pins[1]);
    let current = dial.direction(sweep);
    let project = |d: Vec3| frame.screen(rect, origin + d * r);
    draw_path(
        painter,
        frame,
        rect,
        radial_points(origin, dial.u * r, dial.v * r, 48),
        true,
        stroke,
    );
    draw_path(
        painter,
        frame,
        rect,
        [origin - dial.u * r, origin + dial.u * r],
        false,
        stroke,
    );
    dial.sector(painter, center, color, sweep, project);
    let reach = (draft.pins[1].distance(origin) * 1.3 / r).max(1.7);
    for d in [dial.u * 1.7, current * reach] {
        if let Some(end) = project(d)
            && end.distance(center) < rect.size().length() * 3.0
        {
            painter.extend(egui::Shape::dashed_line(&[center, end], stroke, 5.0, 3.0));
        }
    }
    if let (Some(a), Some(b)) = (project(dial.u * 1.7), project(current * 1.7)) {
        painter.line_segment([a, b], Stroke::new(1.0_f32, color));
        for tip in [a, b] {
            painter.rect_filled(Rect::from_center_size(tip, Vec2::splat(5.0)), 0, color);
        }
    }
    if let Some(pin) = frame.screen(rect, draft.pins[1]) {
        draw_note(painter, pin, &format!("{:.1}°", sweep.to_degrees()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(p: Vec3) -> ConstructionPoint {
        ConstructionPoint {
            position: p.into(),
            normal: Vec3::Z.into(),
        }
    }

    fn canvas() -> Rect {
        Rect::from_min_size(Pos2::new(90.0, 60.0), Vec2::new(800.0, 500.0))
    }

    #[test]
    fn constant_screen_radius_in_perspective_and_parallel_even_when_zooming() {
        let rect = canvas();
        for orthographic in [false, true] {
            for zoom in [0.3, 1.0, 3.0] {
                let camera = Camera {
                    orthographic,
                    zoom,
                    ..Camera::default()
                };
                let frame = camera.frame(rect, Bounds::default());
                let (center, depth) = frame.project(rect, camera.target).unwrap();
                let r = radius(frame, rect, depth);
                for axis in [frame.right, frame.up] {
                    let rim = frame.screen(rect, camera.target + axis * r).unwrap();
                    assert!((rim.distance(center) - 60.0).abs() < 0.001);
                }
            }
        }
    }

    #[test]
    fn full_turns_do_not_change_a_typed_rotation_preview() {
        let center = point(Vec3::new(1.5, 1., 0.));
        for degrees in [30., -30., 90., -90., 12.5] {
            let preview = |value| TransformPreview::rotation(center.into(), value);
            assert_eq!(preview(1_800_000_000. + degrees), preview(degrees));
            assert_eq!(preview(-1_800_000_000. + degrees), preview(degrees));
        }
    }

    #[test]
    fn ticks_follow_arm_and_keep_exact_inferences_on_oblique_faces() {
        let rect = canvas();
        let frame = Camera::default().frame(rect, Bounds::default());
        let center = ConstructionPoint {
            normal: Vec3::new(1.0, 1.0, 0.0).normalize().into(),
            ..point(Vec3::ZERO)
        };
        let arm = Vec3::Z.to_array();
        let tools = [
            ViewportTool::Rotate {
                center: Some(center.into()),
                arm: Some(arm.map(f64::from)),
            },
            ViewportTool::Sketch {
                mode: SketchMode::Protractor,
                start: Some(center),
                second: Some(arm),
                segments: 24,
            },
        ];
        for tool in tools {
            let dial = Dial::new(tool, None).unwrap();
            assert_eq!(dial.color(), INK);
            assert_eq!(dial.u, Vec3::Z);
            for sign in [-1.0, 1.0] {
                let p = point(dial.direction((sign * 37.142_f32).to_radians()) * 2.0);
                for (dist, exact, degrees) in [
                    (74.9, false, 30.0),
                    (75.1, false, 37.1),
                    (60.0, true, 37.142),
                    (150.0, true, 37.142),
                ] {
                    let cursor = CursorProjection {
                        rect,
                        frame,
                        pointer: rect.center() + Vec2::X * dist,
                    };
                    let (result, sweep) = snap(tool, cursor, p, exact);
                    if exact {
                        assert_eq!(sweep, None);
                    } else {
                        let expected = if dist < 75. { 30. } else { 37.1 };
                        assert_eq!(sweep, Some(expected * f64::from(sign)));
                    }
                    let angle = center.rotation_angle(arm, result.position).to_degrees();
                    assert!((angle - degrees * sign).abs() < 1e-4);
                    assert!((Vec3::from(result.position).length() - 2.0).abs() < 1e-5);
                    if exact {
                        assert_eq!(result.position, p.position);
                    }
                }
            }
        }
    }

    #[test]
    fn first_arm_only_magnetises_to_an_axis_in_the_plane() {
        let dial = Dial::at(point(Vec3::ZERO), Step::Base).unwrap();
        let near = dial.direction(88.0_f32.to_radians());
        assert!(dial.constrain(near, false).0.distance(Vec3::Y) < 1e-6);
        let free = dial.direction(43.0_f32.to_radians());
        assert_eq!(dial.constrain(free, true).0, free);
        assert_eq!(dial.color(), ModelAxis::Z.color());
    }

    #[test]
    fn rectangle_second_dial_turns_about_base_from_flat_to_vertical() {
        let start = point(Vec3::ZERO);
        let first = Dial::rectangle(start, None).unwrap();
        let edge = first.constrain(first.direction(37.0_f32.to_radians()), true).0;
        assert!((rectangle_degrees(start, None, edge.into()) - 30.0).abs() < 1e-4);
        let base = Some(edge.to_array());
        let width = Dial::rectangle(start, base).unwrap();
        assert_eq!(width.origin, edge);
        assert!(width.normal.distance(edge) < 1e-6);
        assert!(width.v.distance(Vec3::Z) < 1e-6);
        for (near, input, expected) in [
            (true, 41.0_f32, 45.0),
            (false, 41.0, 41.0),
            (false, 87.5, 90.0),
        ] {
            let p = width.constrain(edge + width.direction(input.to_radians()), near).0;
            assert!((rectangle_degrees(start, base, p.into()) - expected).abs() < 1e-4);
            assert!((p - edge).dot(edge).abs() < 1e-5);
        }
    }
}
