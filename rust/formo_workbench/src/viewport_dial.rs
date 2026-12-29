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
    fn new(
        tool: ViewportTool<'_>,
        hover: Option<ConstructionPoint>,
        frame: Option<[[f64; 3]; 4]>,
    ) -> Option<Self> {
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
            } => Self::rectangle(start, second, frame),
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

    // Match the ordinary rectangle's projected red axis, switching to
    // green when red nearly faces the plane. A displayed axis lock still
    // refers to the original drawing direction, including its sign.
    fn length_axes(normal: [f32; 3], [_, x, y, z]: [[f64; 3]; 4]) -> Option<[DVec3; 2]> {
        let shown = Vec3::from(normal);
        let n = [x, y, z]
            .map(DVec3::from)
            .into_iter()
            .flat_map(|axis| [axis, -axis])
            .find(|axis| axis.as_vec3() == shown)
            .unwrap_or_else(|| shown.as_dvec3())
            .try_normalize()?;
        let hint = if n.cross(x.into()).length_squared() >= 0.01 {
            x
        } else {
            y
        };
        let v = n.cross(hint.into()).try_normalize()?;
        Some([v.cross(n).try_normalize()?, v])
    }

    fn rectangle(
        start: ConstructionPoint,
        second: Option<[f32; 3]>,
        frame: Option<[[f64; 3]; 4]>,
    ) -> Option<Self> {
        let Some(second) = second else {
            let Some(frame) = frame else {
                return Self::at(start, Step::Length);
            };
            let [u, v] = Self::length_axes(start.normal, frame)?;
            return Some(Self {
                origin: start.position.into(),
                normal: Vec3::from(start.normal).try_normalize()?,
                u: u.as_vec3(),
                v: v.as_vec3(),
                step: Step::Length,
            });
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

    // Keep square angles free of sin(π) / cos(π/2) remainders.
    fn quarter_turn<T: std::ops::Neg<Output = T>>(u: T, v: T, turns: i32) -> (T, T) {
        match turns.rem_euclid(4) {
            0 => (u, v),
            1 => (v, -u),
            2 => (-u, -v),
            _ => (-v, u),
        }
    }

    fn bearing(u: DVec3, v: DVec3, degrees: f64) -> Option<DVec3> {
        let angle = degrees % 360.;
        let turns = (angle / 90.).round();
        let (u, v) = Self::quarter_turn(u, v, turns as i32);
        // Evaluate only the residual, keeping even a tiny typed offset from 90°.
        let (s, c) = (angle - turns * 90.).to_radians().sin_cos();
        let u = u.try_normalize()?;
        let v = v.try_normalize()?;
        (u * c + v * s).try_normalize()
    }

    fn with_baseline(mut self, baseline: Option<f64>) -> Self {
        if self.step == Step::Width
            && let Some(degrees) = baseline
            && let Some(zero) = Self::bearing(self.u.as_dvec3(), self.v.as_dvec3(), degrees)
        {
            self.u = zero.as_vec3();
            self.v = self.normal.cross(self.u);
        }
        self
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
        let direction = if snapped % 90.0 == 0.0 {
            Self::quarter_turn(self.u, self.v, (snapped / 90.0) as i32).0
        } else {
            self.direction(snapped.to_radians())
        };
        // A snapped angle is a command parameter, not a displacement
        // to be recovered from two rounded world-space endpoints.
        let sweep =
            matches!(self.step, Step::Sweep(_)).then(|| f64::from((snapped * 10.).round()) / 10.);
        (self.origin + direction * planar.length(), sweep)
    }

    fn colors(&self, ctx: &egui::Context) -> (Color32, Color32) {
        let axis = AXES
            .into_iter()
            .find(|axis| axis.direction().dot(self.normal).abs() > 0.999);
        plane::plane_ink(ctx, axis)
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

/// Invert the active rectangle dial without the pointer's tick or axis magnets.
pub(crate) fn rotated_rectangle_direction(
    start: ConstructionPoint,
    second: Option<[f32; 3]>,
    degrees: f64,
    frame: Option<[[f64; 3]; 4]>,
) -> Option<DVec3> {
    let origin = Vec3::from(start.position);
    let normal = Vec3::from(start.normal);
    if !degrees.is_finite() || !origin.is_finite() || !normal.is_finite() {
        return None;
    }
    if let Some(end) = second {
        // Check parallel input before the dial normalizes the base in f32.
        let base = Vec3::from(end).as_dvec3() - origin.as_dvec3();
        if !base.is_finite() || base.cross(normal.as_dvec3()) == DVec3::ZERO {
            return None;
        }
    }
    // Keep the original axis precision for typed bearings. Rounding to
    // the on-screen dial first can turn an exact parallel into a near miss.
    let [u, v] = if let (None, Some(frame)) = (second, frame) {
        Dial::length_axes(start.normal, frame)?
    } else {
        let dial = Dial::rectangle(start, second, frame)?;
        [dial.u.as_dvec3(), dial.v.as_dvec3()]
    };
    Dial::bearing(u, v, degrees)
}

/// Absolute angle about the base, even if an earlier Alt tap changed zero.
/// Project before measuring so motion along the base cannot set a direction.
pub(crate) fn width_baseline(
    start: ConstructionPoint,
    base: [f32; 3],
    cursor: [f32; 3],
) -> Option<f64> {
    let origin = Vec3::from(base).as_dvec3();
    let axis = origin - Vec3::from(start.position).as_dvec3();
    let offset = Vec3::from(cursor).as_dvec3() - origin;
    let radial = axis.cross(offset).cross(axis).try_normalize()?;
    let flat = Vec3::from(start.normal)
        .as_dvec3()
        .cross(axis)
        .try_normalize()?;
    let upright = axis.cross(flat).try_normalize()?;
    Some(radial.dot(upright).atan2(radial.dot(flat)).to_degrees())
}

pub(super) fn rectangle_degrees(
    start: ConstructionPoint,
    second: Option<[f32; 3]>,
    target: [f32; 3],
    frame: Option<[[f64; 3]; 4]>,
    baseline: Option<f64>,
) -> f32 {
    let Some(dial) = Dial::rectangle(start, second, frame) else {
        return 0.0;
    };
    let degrees = dial
        .with_baseline(baseline)
        .angle(target.into())
        .to_degrees();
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
    frame: Option<[[f64; 3]; 4]>,
    baseline: Option<f64>,
) -> (ConstructionPoint, Option<f64>) {
    // Never quantize an inferred point. Missing an endpoint by even a
    // fraction of a degree opens up a seam in the transformed geometry.
    if !exact && let Some(dial) = Dial::new(tool, None, frame) {
        let dial = dial.with_baseline(baseline);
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
    drawing_frame: Option<[[f64; 3]; 4]>,
    baseline: Option<f64>,
) -> bool {
    let Some(dial) = Dial::new(tool, point, drawing_frame) else {
        return false;
    };
    let dial = dial.with_baseline(baseline);
    let handles_arms = !matches!(dial.step, Step::Length | Step::Width);
    let Some((center, depth)) = frame.project(rect, dial.origin) else {
        return handles_arms;
    };
    let (color, backing) = dial.colors(painter.ctx());
    let r = radius(frame, rect, depth);
    let at = |direction: Vec3, fraction: f32| {
        frame.screen(rect, dial.origin + direction * (fraction * r))
    };
    let halo = backing.gamma_multiply_u8(176);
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
            backing.gamma_multiply_u8(38),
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
    if dial.step == Step::Width
        && baseline.is_some_and(f64::is_finite)
        && let Some(end) = at(dial.u, 1.4)
        && (1.0..rect.size().length() * 3.0).contains(&end.distance(center))
    {
        for stroke in [Stroke::new(3.0_f32, halo), Stroke::new(1.5_f32, color)] {
            painter.extend(egui::Shape::dashed_line(&[center, end], stroke, 5.0, 3.0));
        }
    }
    painter.circle(center, 2.75, color, Stroke::new(1.1_f32, backing));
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
    note_ink: Color32,
    note_panel: Color32,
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
        draw_note_with_colors(
            painter,
            pin,
            &format!("{:.1}°", sweep.to_degrees()),
            note_ink,
            note_panel,
        );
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
    fn dial_theme_keeps_axis_colors_and_contrasts_oblique_planes() {
        let ctx = egui::Context::default();
        let rect = canvas();
        let frame = Camera::default().frame(rect, Bounds::default());
        let tool = ViewportTool::Rotate {
            center: None,
            arm: None,
        };
        let center_mark = |theme: egui::Theme, normal: Vec3| {
            ctx.set_theme(theme);
            let hover = ConstructionPoint {
                normal: normal.into(),
                ..point(Vec3::ZERO)
            };
            let out = ctx.run(Default::default(), |ctx| {
                assert!(paint(
                    &ctx.debug_painter(),
                    frame,
                    rect,
                    tool,
                    Some(hover),
                    None,
                    None
                ));
            });
            out.shapes
                .into_iter()
                .find_map(|s| match s.shape {
                    egui::Shape::Circle(c) => Some((c.center, c.radius, c.fill, c.stroke.color)),
                    _ => None,
                })
                .unwrap()
        };
        for normal in [Vec3::Z, Vec3::ONE.normalize()] {
            let light = center_mark(egui::Theme::Light, normal);
            let dark = center_mark(egui::Theme::Dark, normal);
            if normal == Vec3::Z {
                assert_eq!(light, dark);
                assert_eq!((dark.2, dark.3), (ModelAxis::Z.color(), Color32::WHITE));
            } else {
                assert_eq!((light.0, light.1), (dark.0, dark.1));
                assert_eq!((light.2, light.3), (INK, Color32::WHITE));
                assert_eq!(
                    (dark.2, dark.3),
                    (crate::chrome::context_colors(&ctx).ink, Color32::BLACK)
                );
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
        let ctx = egui::Context::default();
        ctx.set_theme(egui::Theme::Light);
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
            let dial = Dial::new(tool, None, None).unwrap();
            assert_eq!(dial.colors(&ctx), (INK, Color32::WHITE));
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
                    let (result, sweep) = snap(tool, cursor, p, exact, None, None);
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
        assert_eq!(
            dial.colors(&egui::Context::default()),
            (ModelAxis::Z.color(), Color32::WHITE)
        );
    }

    #[test]
    fn rotated_alt_measures_absolute_width_without_the_component_along_the_base() {
        let start = point(Vec3::new(1., 2., 3.));
        let base = [4., 6., 3.];
        // +3,+4 along the edge and -4,+3 across it. The sign of Z
        // distinguishes the two sides of the construction plane.
        for sign in [-1., 1.] {
            let cursor = [3., 13., 3. + sign * 5.];
            let degrees = width_baseline(start, base, cursor).unwrap();
            assert!((degrees - 45. * f64::from(sign)).abs() < 1e-12);
        }
        assert!(width_baseline(start, base, base).is_none());
        assert!(width_baseline(start, base, [7., 10., 3.]).is_none());
        assert!(width_baseline(start, start.position, base).is_none());
        assert!(width_baseline(start, base, [f32::NAN; 3]).is_none());
        assert!(width_baseline(start, [1., 2., 4.], base).is_none());
    }

    #[test]
    fn rotated_alt_ticks_and_signed_readout_share_the_new_zero_without_moving_inferences() {
        let start = point(-Vec3::X);
        let base = Some([0.; 3]);
        let tool = ViewportTool::Sketch {
            mode: SketchMode::RotatedRectangle,
            start: Some(start),
            second: base,
            segments: 24,
        };
        let rect = canvas();
        let frame = Camera::default().frame(rect, Bounds::default());
        let width = |degrees| {
            rotated_rectangle_direction(start, base, degrees, None)
                .unwrap()
                .as_vec3()
        };
        let zero = Some(17.);
        for (distance, angle, exact, expected) in [
            (60., 34., false, 32.),
            (60., 34., true, 34.),
            (110., 18., false, 17.),
            (110., 38., false, 38.),
        ] {
            let cursor = CursorProjection {
                rect,
                frame,
                pointer: frame.screen(rect, Vec3::ZERO).unwrap() + Vec2::X * distance,
            };
            let target = point(width(angle));
            let (result, _) = snap(tool, cursor, target, exact, None, zero);
            if exact {
                assert_eq!(result.position, target.position);
            }
            assert!(Vec3::from(result.position).distance(width(expected)) < 1e-5);
            let relative = rectangle_degrees(start, base, result.position, None, zero);
            assert!((f64::from(relative) - (expected - 17.)).abs() < 1e-4);
        }
        let read = |a, b| rectangle_degrees(start, base, width(a).into(), None, Some(b));
        assert!((read(-175., 175.) - 10.).abs() < 1e-4);
        assert!((read(175., -175.) + 10.).abs() < 1e-4);
        assert_eq!(rectangle_degrees(start, None, [0.; 3], None, zero), 0.);
    }

    #[test]
    fn rotated_alt_paints_a_dashed_ray_only_on_the_width_dial() {
        let mut camera = Camera::default();
        camera.look_at(CubeFace::Right);
        let rect = canvas();
        let frame = camera.frame(rect, Bounds::default());
        let ctx = egui::Context::default();
        let shapes = |second, baseline| {
            let tool = ViewportTool::Sketch {
                mode: SketchMode::RotatedRectangle,
                start: Some(point(-Vec3::X)),
                second,
                segments: 24,
            };
            ctx.run(egui::RawInput::default(), |ctx| {
                paint(
                    &ctx.debug_painter(),
                    frame,
                    rect,
                    tool,
                    None,
                    None,
                    baseline,
                );
            })
            .shapes
            .len()
        };
        let width = Some([0.; 3]);
        assert!(shapes(width, Some(45.)) > shapes(width, None) + 5);
        assert_eq!(shapes(None, Some(45.)), shapes(None, None));
    }

    #[test]
    fn rotated_axes_ticks_and_readout_follow_the_drawing_red_without_moving_snaps() {
        let axes = Some([
            [10., -2., 4.],
            [0.8, 0.6, 0.],
            [-0.6, 0.8, 0.],
            [0., 0., 1.],
        ]);
        let start = point(Vec3::ZERO);
        let tool = ViewportTool::Sketch {
            mode: SketchMode::RotatedRectangle,
            start: Some(start),
            second: None,
            segments: 24,
        };
        let rect = canvas();
        let cursor = CursorProjection {
            rect,
            frame: Camera::default().frame(rect, Bounds::default()),
            pointer: rect.center() + Vec2::X * RADIUS,
        };
        let red = Vec3::new(0.8, 0.6, 0.);
        let green = Vec3::new(-0.6, 0.8, 0.);
        let dial = Dial::new(tool, None, axes).unwrap();
        assert_eq!((dial.u, dial.v), (red, green));
        let p = point((red + green * 0.04).normalize());
        let (snapped, _) = snap(tool, cursor, p, false, axes, None);
        assert!(Vec3::from(snapped.position).distance(red) < 1e-6);
        assert_eq!(
            snap(tool, cursor, p, true, axes, None).0.position,
            p.position
        );
        let far = CursorProjection {
            pointer: rect.center() + Vec2::X * 120.,
            ..cursor
        };
        assert_eq!(snap(tool, far, p, false, axes, None).0.position, p.position);
        let typed = rotated_rectangle_direction(start, None, -90., axes).unwrap();
        assert!(typed.distance(DVec3::new(0.6, -0.8, 0.)) < 1e-14);
        assert!(
            (rectangle_degrees(start, None, typed.as_vec3().into(), axes, None) - 270.).abs()
                < 1e-4
        );
    }

    #[test]
    fn rotated_axes_first_dial_projects_red_or_falls_back_to_green() {
        let axes = Some([[0.; 3], [0., 1., 0.], [-1., 0., 0.], [0., 0., 1.]]);
        for z in [0.05_f32, 0.12] {
            let y = (1. - z * z).sqrt();
            let start = ConstructionPoint {
                normal: [0., y, z],
                ..point(Vec3::ZERO)
            };
            let zero = rotated_rectangle_direction(start, None, 0., axes).unwrap();
            let expected = if z < 0.1 {
                -Vec3::X
            } else {
                Vec3::new(0., z, -y)
            };
            assert!(zero.as_vec3().distance(expected) < 1e-6);
            let dir = rotated_rectangle_direction(start, None, 37.25, axes).unwrap();
            assert!(dir.dot(Vec3::from(start.normal).as_dvec3()).abs() < 1e-14);
            assert!(
                (rectangle_degrees(start, None, dir.as_vec3().into(), axes, None) - 37.25).abs()
                    < 1e-4
            );
        }
    }

    #[test]
    fn rotated_axes_preserve_the_locked_normal_and_leave_the_width_dial_on_the_base() {
        let x = DVec3::new(0.8, 0., -0.6);
        let z = DVec3::new(0.6, 0., 0.8);
        let axes = Some([[0.; 3], x.into(), DVec3::Y.into(), z.into()]);
        for sign in [-1., 1.] {
            let start = ConstructionPoint {
                normal: (z * sign).as_vec3().into(),
                ..point(Vec3::ZERO)
            };
            let zero = rotated_rectangle_direction(start, None, 0., axes).unwrap();
            assert!(zero.distance(x) < 1e-14);
            let quarter = rotated_rectangle_direction(start, None, 90., axes).unwrap();
            assert!(quarter.distance(DVec3::Y * sign) < 1e-14);
            let base = Some(x.as_vec3().into());
            for angle in [-30., 0., 90.] {
                assert_eq!(
                    rotated_rectangle_direction(start, base, angle, axes),
                    rotated_rectangle_direction(start, base, angle, None)
                );
            }
        }
    }

    #[test]
    fn rotated_rectangle_direction_uses_both_dials_and_exact_quarter_turns() {
        let start = point(Vec3::new(2., 3., 1.));
        let base = Some([2., 5., 1.]);
        let first = |deg| rotated_rectangle_direction(start, None, deg, None).unwrap();
        let width = |deg| rotated_rectangle_direction(start, base, deg, None).unwrap();
        assert_eq!(first(0.), DVec3::X);
        assert_eq!(first(90.), DVec3::Y);
        assert_eq!(first(-450.), -DVec3::Y);
        assert_eq!(width(0.), -DVec3::X);
        assert_eq!(width(90.), DVec3::Z);
        assert_eq!(width(-90.), -DVec3::Z);
        assert_eq!(width(180.), DVec3::X);
        assert_eq!(width(1_800_000_270.), -DVec3::Z);
        assert_eq!(width(-270.), DVec3::Z);
        assert!((first(1e-10).y - 1e-10_f64.to_radians()).abs() < 1e-24);
        assert!(width(89.999_999_9).x < 0.);
        assert!(width(90.000_000_1).x > 0.);
    }

    #[test]
    fn rotated_rectangle_direction_matches_the_readout_on_inclined_planes() {
        for normal in [Vec3::X, Vec3::new(1., -2., 3.).normalize()] {
            let start = ConstructionPoint {
                normal: normal.to_array(),
                ..point(Vec3::ZERO)
            };
            let edge = rotated_rectangle_direction(start, None, 37.125, None)
                .unwrap()
                .as_vec3();
            assert!(edge.dot(normal).abs() < 1e-6);
            assert!(
                (rectangle_degrees(start, None, edge.into(), None, None) - 37.125).abs() < 1e-4
            );
            let base = Some(edge.into());
            for degrees in [-72.125, 0., 43.375, 90.] {
                let width = rotated_rectangle_direction(start, base, degrees, None).unwrap();
                assert!((width.length() - 1.).abs() < 1e-6);
                assert!(width.dot(edge.as_dvec3()).abs() < 1e-6);
                let readout =
                    rectangle_degrees(start, base, (edge + width.as_vec3()).into(), None, None);
                assert!((f64::from(readout) - degrees).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn rotated_rectangle_direction_rejects_invalid_dials_and_angles() {
        let start = point(Vec3::ZERO);
        let direction = |a, b, angle| rotated_rectangle_direction(a, b, angle, None);
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(direction(start, None, bad).is_none());
        }
        assert!(direction(point(Vec3::NAN), None, 0.).is_none());
        let mut invalid = start;
        invalid.normal = [0.; 3];
        assert!(direction(invalid, None, 0.).is_none());
        invalid.normal = [1., 2., 3.];
        assert!(direction(invalid, Some(invalid.normal), 0.).is_none());
        for end in [Vec3::ZERO, Vec3::Z, Vec3::NAN] {
            assert!(direction(start, Some(end.into()), 90.).is_none());
        }
    }

    #[test]
    fn rectangle_second_dial_turns_about_base_from_flat_to_vertical() {
        let start = point(Vec3::ZERO);
        let first = Dial::rectangle(start, None, None).unwrap();
        let edge = first
            .constrain(first.direction(37.0_f32.to_radians()), true)
            .0;
        assert!((rectangle_degrees(start, None, edge.into(), None, None) - 30.0).abs() < 1e-4);
        let base = Some(edge.to_array());
        let width = Dial::rectangle(start, base, None).unwrap();
        assert_eq!(width.origin, edge);
        assert!(width.normal.distance(edge) < 1e-6);
        assert!(width.v.distance(Vec3::Z) < 1e-6);
        for (near, input, expected) in [
            (true, 41.0_f32, 45.0),
            (false, 41.0, 41.0),
            (false, 87.5, 90.0),
        ] {
            let p = width
                .constrain(edge + width.direction(input.to_radians()), near)
                .0;
            assert!((rectangle_degrees(start, base, p.into(), None, None) - expected).abs() < 1e-4);
            assert!((p - edge).dot(edge).abs() < 1e-5);
        }
    }
}
