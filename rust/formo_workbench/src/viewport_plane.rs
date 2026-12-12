//! Construction at the pointer. Every preview uses the same world-space
//! sample passed to the command, including the dial and centered rectangle.
use super::*;

impl ViewportTool<'_> {
    pub(super) fn places_dial(self) -> bool {
        matches!(
            self,
            Self::Rotate { center: None, .. }
                | Self::Sketch {
                    mode: SketchMode::Protractor,
                    start: None,
                    ..
                }
        )
    }

    pub(super) fn is_planar(self) -> bool {
        matches!(
            self,
            Self::Rotate { .. }
                | Self::Circle(_)
                | Self::Polygon { .. }
                | Self::Rectangle(_)
                | Self::Arc { .. }
                | Self::Sketch { .. }
        )
    }

    pub(super) fn placing_origin(self) -> bool {
        matches!(
            self,
            Self::Rotate { center: None, .. }
                | Self::Circle(None)
                | Self::Polygon { center: None, .. }
                | Self::Rectangle(None)
                | Self::Arc { start: None, .. }
                | Self::Sketch { start: None, .. }
        )
    }
}

impl ConstructionPoint {
    pub(crate) fn rectangle_start(self, end: [f32; 3], centered: bool) -> Self {
        if centered {
            Self {
                position: (2.0 * Vec3::from(self.position) - Vec3::from(end)).to_array(),
                ..self
            }
        } else {
            self
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum RectangleLock {
    #[default]
    Free,
    Square,
    Direction(Vec3),
}

impl RectangleLock {
    /// Down takes precedence over a plane reference only at a square inference.
    pub(crate) fn toggle_square(
        &mut self,
        start: ConstructionPoint,
        hover: Option<ConstructionPoint>,
    ) -> bool {
        if *self == Self::Square {
            *self = Self::Free;
        } else if hover.and_then(|end| square(start, end, false)).is_some() {
            *self = Self::Square;
        } else {
            return false;
        }
        true
    }

    /// Hold the direction already displayed by the current protractor.
    /// On the width step its normal is the base edge, not the original face.
    pub(crate) fn hold_direction(
        &mut self,
        shift: bool,
        start: ConstructionPoint,
        second: Option<[f32; 3]>,
        hover: Option<ConstructionPoint>,
    ) {
        if !shift {
            *self = Self::Free;
            return;
        }
        if matches!(self, Self::Direction(_)) {
            return;
        }
        let a = Vec3::from(start.position);
        let n = Vec3::from(start.normal).normalize_or_zero();
        let origin = second.map_or(a, Vec3::from);
        let axis = if second.is_some() { (origin - a).normalize_or_zero() } else { n };
        let offset = hover.map_or(Vec3::ZERO, |p| Vec3::from(p.position) - origin);
        let along = offset - axis * offset.dot(axis);
        // Shift may still be down immediately after placing the base.
        // Qt's width protractor starts flat at zero degrees.
        if let Some(dir) = along.try_normalize().or_else(|| n.cross(axis).try_normalize()) {
            *self = Self::Direction(dir);
        }
    }

    pub(super) fn project(self, origin: [f32; 3], point: [f32; 3]) -> Option<[f32; 3]> {
        let Self::Direction(dir) = self else { return None };
        let origin = Vec3::from(origin);
        Some((origin + dir * dir.dot(Vec3::from(point) - origin)).to_array())
    }
}

pub(super) fn square(
    start: ConstructionPoint,
    end: ConstructionPoint,
    force: bool,
) -> Option<[f32; 3]> {
    let [a, b, _, d] = rectangle_corners(start, end.position.into());
    let (u, v) = (b - a, d - a);
    let (w, h) = (u.length(), v.length());
    let side = w.max(h);
    if w.min(h) < 1e-6 || (!force && (w - h).abs() > 0.04 * side) {
        return None;
    }
    Some((a + (u / w + v / h) * side).to_array())
}

pub(super) fn hover(
    painter: &egui::Painter,
    frame: Frame,
    rect: Rect,
    tool: ViewportTool<'_>,
    hit: ConstructionHit<'_>,
    centered: bool,
    geometry: &Geometry,
) {
    let point = hit.point;
    let origin = Vec3::from(point.position);
    if matches!(
        tool,
        ViewportTool::Paint | ViewportTool::Extrude { face: None }
    ) {
        if let Some(boundaries) = hit.object.and_then(|id| geometry.face_outlines.get(id)) {
            for boundary in boundaries {
                draw_path(
                    painter,
                    frame,
                    rect,
                    boundary.iter().copied(),
                    true,
                    Stroke::new(1.7_f32, MARKER),
                );
            }
        }
        return;
    }
    if !tool.placing_origin() || tool.places_dial() {
        return;
    }
    let Some((_, depth)) = frame.project(rect, origin) else {
        return;
    };
    let world_px = depth / ((frame.transform * frame.up.extend(0.0)).y.abs() * rect.height() * 0.5);
    if !world_px.is_finite() {
        return;
    }
    let Some(n) = Vec3::from(point.normal).try_normalize() else {
        return;
    };
    let x = Vec3::X - n * n.x;
    let u = if x.length() < 0.1 {
        (Vec3::Y - n * n.y).normalize()
    } else {
        x.normalize()
    } * (22.0 * world_px);
    let v = n.cross(u);
    let axes = [ModelAxis::X, ModelAxis::Y, ModelAxis::Z];
    let ink = axes
        .into_iter()
        .find(|a| a.direction().dot(n).abs() > 0.999)
        .map_or(INK, ModelAxis::color);
    let stroke = Stroke::new(1.45_f32, ink);
    let halo = Stroke::new(3.0_f32, Color32::from_white_alpha(184));
    let outline = |points: Vec<Vec3>, closed| {
        for style in [halo, stroke] {
            draw_path(painter, frame, rect, points.iter().copied(), closed, style)
        }
    };
    match tool {
        ViewportTool::Rectangle(None)
        | ViewportTool::Sketch {
            mode: SketchMode::RotatedRectangle,
            ..
        } => {
            // The pencil occupies the upper-right quadrant. Keep the
            // little first-corner frame on the opposite side of the tip.
            let away = |axis: Vec3| {
                let dir = frame.up - frame.right;
                if axis.dot(dir) > 0.0 { -axis } else { axis }
            };
            let (u, v) = (away(u), away(v));
            let a = if centered {
                origin - (u + v) * 0.5
            } else {
                origin
            };
            outline(vec![a, a + u, a + u + v, a + v], true);
        }
        ViewportTool::Circle(_) | ViewportTool::Polygon { .. } => {
            let sides = if let ViewportTool::Polygon { sides, .. } = tool {
                sides.clamp(3, 96)
            } else {
                24
            };
            outline(radial_points(origin, u, v, sides).collect(), true);
        }
        ViewportTool::Sketch {
            mode: SketchMode::Axes,
            ..
        } => {
            for a in axes {
                draw_path(
                    painter,
                    frame,
                    rect,
                    [origin, origin + a.direction() * world_px * 36.0],
                    false,
                    Stroke::new(1.8_f32, a.color()),
                );
            }
        }
        ViewportTool::Sketch { .. } | ViewportTool::Arc { .. } => {
            let pie = matches!(
                tool,
                ViewportTool::Sketch {
                    mode: SketchMode::Pie,
                    ..
                }
            );
            let radial = matches!(
                tool,
                ViewportTool::Sketch {
                    mode: SketchMode::Pie | SketchMode::CenterArc,
                    ..
                }
            );
            let mut points = Vec::with_capacity(22);
            if pie {
                points.push(origin);
            }
            let c = if radial { origin } else { origin + u };
            for i in 0..=20 {
                let a = if radial {
                    i as f32 * std::f32::consts::FRAC_PI_2 / 20.0
                } else {
                    std::f32::consts::PI * (1.0 - i as f32 / 20.0)
                };
                points.push(c + u * a.cos() + v * a.sin());
            }
            outline(points, pie);
        }
        _ => {}
    }
}

impl Geometry {
    pub(super) fn extrusion_height(
        &self,
        cursor: CursorProjection,
        object: &str,
        start: ConstructionPoint,
        snapping: InferenceOptions,
    ) -> Option<(f32, Option<ConstructionHit<'_>>)> {
        let ray = cursor.ray();
        let normal = Vec3::from(start.normal).try_normalize()?;
        let origin = Vec3::from(start.position);
        // Level to an actual feature. A sloping surface under the cursor
        // must not cause a continuous jump away from the normal drag.
        let reference = self
            .edge_at(cursor, EdgePick::Construction(None, snapping))
            .map(|hit| ConstructionHit {
                point: ConstructionPoint {
                    position: hit.point.to_array(),
                    ..start
                },
                inference: Some(hit.inference),
                object: hit.edge.object.as_deref(),
                edge: None,
            })
            .or_else(|| {
                self.surface(ray).filter(|hit| {
                    hit.object != Some(object)
                        && Vec3::from(hit.point.normal).dot(normal).abs() > 0.9999
                })
            });
        if let Some(hit) = reference {
            let height = (Vec3::from(hit.point.position) - origin).dot(normal);
            if height.abs() >= 0.0002 {
                return Some((height, Some(hit)));
            }
        }
        Some((ray.height_along(start)?, None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn centered_rectangle_preserves_size_and_plane() {
        let center = ConstructionPoint {
            position: [1., 2., 3.],
            normal: Vec3::X.to_array(),
        };
        let far = [1., -2., 7.];
        let a = center.rectangle_start(far, true);
        assert_eq!(a.position, [1., 6., -1.]);
        assert_eq!(a.normal, center.normal);
        assert_eq!(center.rectangle_start(far, false).position, center.position);
        let end = ConstructionPoint {
            position: [1., -2., 6.9],
            ..center
        };
        assert_eq!(square(center, end, false), Some(far));
        let wide = ConstructionPoint {
            position: [1., -2., 5.],
            ..center
        };
        assert!(square(center, wide, false).is_none());
        assert_eq!(square(center, wide, true), Some(far));
    }

    #[test]
    fn down_locks_near_a_square_and_unlocks_anywhere_without_changing_the_plane() {
        let start = ConstructionPoint {
            position: [1., 2., 3.],
            normal: Vec3::X.to_array(),
        };
        let near = ConstructionPoint { position: [1., -2., 6.85], ..start };
        let wide = ConstructionPoint { position: [1., -2., 4.], ..start };
        let mut lock = RectangleLock::Free;
        assert!(!lock.toggle_square(start, Some(wide)));
        assert!(!lock.toggle_square(start, Some(start)));
        assert!(lock.toggle_square(start, Some(near)));
        assert_eq!(lock, RectangleLock::Square);
        assert_eq!(square(start, wide, lock == RectangleLock::Square), Some([1., -2., 7.]));
        assert!(lock.toggle_square(start, Some(wide)));
        assert_eq!(lock, RectangleLock::Free);
        assert!(square(start, wide, lock == RectangleLock::Square).is_none());
    }

    #[test]
    fn rotated_rectangle_shift_holds_each_dial_and_allows_signed_lengths() {
        let start = ConstructionPoint {
            position: [1., 2., 3.],
            normal: Vec3::Z.to_array(),
        };
        let base = ConstructionPoint { position: [4., 6., 3.], ..start };
        let mut lock = RectangleLock::Free;
        lock.hold_direction(true, start, None, Some(base));
        let hover = ConstructionPoint { position: [2., -5., 8.], ..start };
        lock.hold_direction(true, start, None, Some(hover));
        let p = lock.project(start.position, hover.position).unwrap();
        // (1,-7,5) projects to (-3,-4,0) on the original 3:4 line.
        assert!(Vec3::from(p).distance(Vec3::new(-2., -2., 3.)) < 1e-5);
        lock.hold_direction(false, start, None, Some(hover));
        assert_eq!(lock, RectangleLock::Free);

        let b = Some(base.position);
        let width = ConstructionPoint { position: [0., 9., 8.], ..start };
        lock.hold_direction(true, start, b, Some(width));
        // A tilted width at 45°, with a cursor offset along the edge.
        let p = lock.project(base.position, [7., 10., 13.]).unwrap();
        assert!(Vec3::from(p).distance(Vec3::from(width.position)) < 1e-5);
        lock.hold_direction(false, start, b, Some(width));
        assert_eq!(lock.project(base.position, width.position), None);

        // Holding Shift through the second click begins with a flat width.
        lock.hold_direction(true, start, b, Some(base));
        let p = lock.project(base.position, width.position).unwrap();
        assert!(Vec3::from(p).distance(Vec3::new(0., 9., 3.)) < 1e-5);
    }
}
