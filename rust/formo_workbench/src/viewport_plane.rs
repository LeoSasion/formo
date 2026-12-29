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
                | Self::GuideCircle(_)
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
                | Self::GuideCircle(None)
                | Self::Circle(None)
                | Self::Polygon { center: None, .. }
                | Self::Rectangle(None)
                | Self::Arc { start: None, .. }
                | Self::Sketch { start: None, .. }
        )
    }
}

impl ConstructionPoint {
    pub(crate) fn radius_at(self, point: Vec3) -> f32 {
        let normal = Vec3::from(self.normal).normalize_or_zero();
        normal.cross(point - Vec3::from(self.position)).length()
    }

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
        start: PlaneAnchor,
        hover: Option<PlaneAnchor>,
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
    start: PlaneAnchor,
    end: PlaneAnchor,
    force: bool,
) -> Option<PlaneAnchor> {
    let [a, b, _, d] = start.outline(end.position);
    let (u, v) = (b - a, d - a);
    let (w, h) = (u.length(), v.length());
    let side = w.max(h);
    if w.min(h) < 1e-6 || (!force && (w - h).abs() > 0.04 * side) {
        return None;
    }
    Some(PlaneAnchor {
        position: (a + (u / w + v / h) * side).to_array(),
        ..start
    })
}

// Principal planes retain their axis colours over a white stroke. Only the
// neutral oblique-plane outline and its contrasting backing swap in dark mode.
pub(super) fn plane_ink(ctx: &egui::Context, axis: Option<ModelAxis>) -> (Color32, Color32) {
    if let Some(axis) = axis {
        return (axis.color(), Color32::WHITE);
    }
    let backing = if dark_workspace(ctx) {
        Color32::BLACK
    } else {
        Color32::WHITE
    };
    (crate::chrome::context_colors(ctx).ink, backing)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn hover(
    painter: &egui::Painter,
    frame: Frame,
    rect: Rect,
    tool: ViewportTool<'_>,
    hit: ConstructionHit<'_>,
    centered: bool,
    geometry: &Geometry,
    marker: Color32,
) {
    let point = hit.point;
    let origin = Vec3::from(point.position);
    if matches!(
        tool,
        ViewportTool::Paint | ViewportTool::Extrude { face: None }
    ) {
        let pull = matches!(tool, ViewportTool::Extrude { .. });
        let boundaries = if pull {
            geometry.pull_boundaries(hit)
        } else {
            hit.object.and_then(|id| geometry.face_boundaries(id, None))
        };
        if let Some(boundaries) = boundaries {
            let backing = if dark_workspace(painter.ctx()) {
                Some(Color32::from_black_alpha(184))
            } else {
                pull.then(|| Color32::from_white_alpha(210))
            };
            for boundary in boundaries {
                let outline = |stroke| {
                    draw_path(painter, frame, rect, boundary.iter().copied(), true, stroke)
                };
                if let Some(color) = backing {
                    outline(Stroke::new(if pull { 4.5_f32 } else { 3.45_f32 }, color));
                }
                outline(Stroke::new(if pull { 2.3_f32 } else { 1.7 }, marker));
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
    let red = geometry.drawing_direction(ModelAxis::X).as_vec3();
    let green = geometry.drawing_direction(ModelAxis::Y).as_vec3();
    let x = red - n * red.dot(n);
    let u = if x.length() < 0.1 {
        (green - n * green.dot(n)).normalize()
    } else {
        x.normalize()
    } * (22.0 * world_px);
    let v = n.cross(u);
    let axes = [ModelAxis::X, ModelAxis::Y, ModelAxis::Z];
    let axis = axes
        .into_iter()
        .find(|a| geometry.drawing_direction(*a).as_vec3().dot(n).abs() > 0.999);
    let (ink, backing) = plane_ink(painter.ctx(), axis);
    let stroke = Stroke::new(1.45_f32, ink);
    let halo = Stroke::new(3.0_f32, backing.gamma_multiply_u8(184));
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
        ViewportTool::GuideCircle(_) | ViewportTool::Circle(_) | ViewportTool::Polygon { .. } => {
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
        pull: PullPreview<'_>,
        snapping: InferenceOptions,
    ) -> Option<(f64, Option<ConstructionHit<'_>>)> {
        let PullPreview { object, start, .. } = pull;
        let ray = cursor.ray();
        let normal = Vec3::from(start.normal).try_normalize()?;
        let origin = Vec3::from(start.position);
        let visible = self.surface_depth(ray);
        // The active gesture owns this hint, including when two unrelated
        // panels on the same object have different depths.
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(formo_api::PullStop { opposite, depth_m: depth, .. }) = pull.stop {
            let target = origin - normal * depth as f32;
            let opposite_hit = visible.is_some_and(|(_, hit)| {
                hit.object == Some(object)
                    && hit.source.face.and_then(|t| t.source_face).map(usize::from) == Some(opposite)
            });
            let near_stop = cursor.frame.screen(cursor.rect, target)
                .zip(cursor.frame.screen(cursor.rect, origin))
                .is_some_and(|(end, start)| {
                    let distance = cursor.pointer.distance(end);
                    distance <= ENDPOINT_PICK_RADIUS && distance < start.distance(end) * 0.5
                });
            if opposite_hit || (snapping.intersection && near_stop) {
                if !formo_core::model::display::placement_fits(0., depth) {
                    return None;
                }
                return Some((-depth, Some(ConstructionHit {
                    source: Default::default(),
                    region: None,
                    point: ConstructionPoint {position:target.to_array(), ..start},
                    inference: Some(Inference::Intersection),
                    object: None,
                    edge: None,
                })));
            }
        }
        // An original adjacent cap is a signed reference even when the
        // viewing ray is parallel to the extrusion axis. Never infer this
        // from the depth of an arbitrary triangle on the same object.
        #[cfg(not(target_arch = "wasm32"))]
        if !pull.levels.is_empty()
            && let Some((depth, hit)) = visible
            && hit.object == Some(object)
            && let Some(face) = hit.source.face.and_then(|t| t.source_face)
            && let Ok(i) = pull.levels.binary_search_by_key(&usize::from(face), |p| p.face)
        {
            if self.covers(ray, depth, |t| {
                t.object.as_deref() == Some(object) && t.source_face == Some(face)
            }) {
                return None;
            }
            return Some((pull.levels[i].distance_m, Some(hit)));
        }
        // Level to an actual feature. A sloping surface under the cursor
        // must not cause a continuous jump away from the normal drag.
        let reference = self
            .edge_at(cursor, EdgePick::Construction(None, snapping))
            .map(|hit| ConstructionHit {
                source: Default::default(),
                region: None,
                point: ConstructionPoint {
                    position: hit.point.to_array(),
                    ..start
                },
                inference: Some(hit.inference),
                object: hit.edge.object.as_deref(),
                edge: None,
            })
            .or_else(|| {
                visible.map(|(_, hit)| hit).filter(|hit| {
                    hit.object != Some(object)
                        && Vec3::from(hit.point.normal).dot(normal).abs() > 0.9999
                })
            });
        if let Some(hit) = reference {
            let height = (Vec3::from(hit.point.position) - origin).dot(normal);
            if height.abs() >= 0.0002 {
                return Some((f64::from(height), Some(hit)));
            }
        }
        Some((f64::from(ray.height_along(start)?), None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn rectangle_preview_uses_the_selected_side_of_the_axis_threshold() {
        for s in [0.1 - 1e-10_f64, 0.1 + 1e-10_f64] {
            let normal = [(1.-s*s).sqrt(), 0.6*s, 0.8*s];
            let start = PlaneAnchor { normal, position: [0.; 3],x_hint:None };
            let end = [0., 1., 2.];
            let drawn = rectangle_corners(start, Vec3::from(end));
            let submitted = formo_core::model::display::sketch_rectangle(
                start.position, end.map(f64::from), normal, None, false,
            ).unwrap();
            for (a,b) in drawn.into_iter().zip(submitted) {
                assert!(a.as_dvec3().distance(glam::DVec3::from(b)) < 1e-6, "{s} {a:?} {b:?}");
            }
        }
    }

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
        assert_eq!(square(center.into(), end.into(), false).map(|p| p.display().position), Some(far));
        let wide = ConstructionPoint {
            position: [1., -2., 5.],
            ..center
        };
        assert!(square(center.into(), wide.into(), false).is_none());
        assert_eq!(square(center.into(), wide.into(), true).map(|p| p.display().position), Some(far));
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
        assert!(!lock.toggle_square(start.into(), Some(wide.into())));
        assert!(!lock.toggle_square(start.into(), Some(start.into())));
        assert!(lock.toggle_square(start.into(), Some(near.into())));
        assert_eq!(lock, RectangleLock::Square);
        assert_eq!(square(start.into(), wide.into(), lock == RectangleLock::Square).map(|p| p.display().position), Some([1., -2., 7.]));
        assert!(lock.toggle_square(start.into(), Some(wide.into())));
        assert_eq!(lock, RectangleLock::Free);
        assert!(square(start.into(), wide.into(), lock == RectangleLock::Square).is_none());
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
