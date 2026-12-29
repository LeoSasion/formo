//! North is clockwise from the green axis on the horizontal plane, not a view rotation.
use super::*;

const RADIUS: f32 = 70.0;
const TICK: f64 = 15.0;

fn bearing(delta: Vec3, near: bool, exact: bool) -> Option<f64> {
    let (x, y) = (f64::from(delta.x), f64::from(delta.y));
    if x.hypot(y) < 1e-9 {
        return None;
    }
    let angle = x.atan2(y).to_degrees();
    // Qt gives the inside of the dial priority, then exact model inferences.
    let angle = if near {
        (angle / TICK).round_ties_even() * TICK
    } else if exact {
        angle
    } else {
        (angle * 10.0).round_ties_even() / 10.0
    };
    Some(if angle <= -180.0 {
        180.0
    } else if angle == 0.0 {
        0.0
    } else {
        angle
    })
}

impl Viewport {
    pub(crate) fn north_compass(
        &self,
        painter: &egui::Painter,
        center: Option<Vec3>,
        point: Vec3,
        pointer: Pos2,
        exact: bool,
        current: f64,
    ) -> Option<f64> {
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let painter = painter.with_clip_rect(rect);
        let origin = center.unwrap_or(point);
        let (pixel, depth) = frame.project(rect, origin)?;
        let target = center.and_then(|_| {
            if exact {
                Some(Vec3::new(point.x, point.y, origin.z))
            } else {
                frame.ray(rect, pointer).plane(origin, Vec3::Z)
            }
        });
        let pending = target
            .and_then(|p| bearing(p - origin, pixel.distance(pointer) <= RADIUS * 1.25, exact));
        let (s, c) = (pending.unwrap_or(current).to_radians() as f32).sin_cos();
        let north = Vec3::new(s, c, 0.0);
        let east = Vec3::new(c, -s, 0.0);
        let pixels = (frame.transform * frame.up.extend(0.0)).y.abs() * rect.height() * 0.5;
        let radius = RADIUS * depth / pixels.max(1e-6);
        let at = |along: f32, across: f32| origin + (north * along + east * across) * radius;
        let red = Color32::from_rgb(185, 48, 28);
        if let Some(target) = target {
            draw_guide_segment(
                &painter,
                frame,
                rect,
                [origin, target],
                Stroke::new(1.1_f32, red),
            );
        }
        let rim = radial_points(origin, north * radius, east * radius, 72)
            .map(|p| frame.screen(rect, p))
            .collect::<Option<Vec<_>>>();
        let line = |a, b, stroke| {
            if let Some([(_, a, _), (_, b, _)]) = frame.project_segment(rect, [a, b]) {
                painter.line_segment([a, b], stroke);
            }
        };
        for (extra, ink) in [(1.8_f32, Color32::from_white_alpha(230)), (0.0, red)] {
            let fine = Stroke::new(1.25 + extra, ink);
            let bold = Stroke::new(2.15 + extra, ink);
            if let Some(rim) = &rim {
                painter.add(egui::Shape::closed_line(rim.clone(), fine));
            }
            for i in 0..24 {
                let (s, c) = (i as f32 * std::f32::consts::TAU / 24.0).sin_cos();
                let (inner, pen) = if i % 6 == 0 {
                    (0.78, bold)
                } else {
                    (0.90, fine)
                };
                line(at(inner * c, inner * s), at(c, s), pen);
            }
            let tip = at(1.15, 0.0);
            line(at(-0.5, 0.0), tip, bold);
            for side in [-1.0, 1.0] {
                line(tip, at(0.97, side * 0.108), bold);
                line(at(1.27, side * 0.11), at(1.57, side * 0.11), bold);
            }
            line(at(1.57, -0.11), at(1.27, 0.11), bold);
        }
        if let Some(degrees) = pending {
            let size = Vec2::new(77.0, 26.0);
            let safe = rect.shrink2(size * 0.5 + Vec2::splat(4.0));
            if safe.is_positive() {
                let at = safe
                    .clamp(pixel + Vec2::new(0.0, if pointer.y > pixel.y { -90.0 } else { 90.0 }));
                let label = Rect::from_center_size(at, size);
                if !label.expand(28.0).contains(pointer) {
                    let colors = crate::chrome::context_colors(painter.ctx());
                    painter.rect_filled(label, 2, colors.panel);
                    painter.text(
                        at,
                        egui::Align2::CENTER_CENTER,
                        format!("{degrees:.1}°"),
                        egui::FontId::proportional(15.0),
                        colors.ink,
                    );
                }
            }
        }
        pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn north_uses_the_horizontal_direction_ticks_and_exact_model_targets() {
        assert_eq!(bearing(Vec3::Y, false, true), Some(0.0));
        assert_eq!(bearing(Vec3::X, false, true), Some(90.0));
        assert_eq!(bearing(Vec3::NEG_Y, false, true), Some(180.0));
        assert_eq!(bearing(Vec3::NEG_X, false, true), Some(-90.0));
        assert_eq!(bearing(Vec3::Z, false, true), None);
        let d = Vec3::new(1.0, 3.0, 50.0);
        assert_eq!(bearing(d, true, true), Some(15.0));
        assert_eq!(bearing(d, false, false), Some(18.4));
        assert!((bearing(d, false, true).unwrap() - 18.43494882).abs() < 1e-7);
    }
}
