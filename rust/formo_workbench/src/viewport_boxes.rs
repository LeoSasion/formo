use eframe::egui::{self, Pos2, Rect, Stroke, Vec2};
use glam::Vec3;
use serde::Deserialize;

use super::{Frame, draw_path};
use crate::chrome;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct SectionBoxFrame {
    pub uid: u64,
    pub lo: [f32; 3],
    pub hi: [f32; 3],
}

#[derive(Clone, Copy)]
pub struct BoxDrag {
    pub(crate) initial: SectionBoxFrame,
    pub(crate) face: usize,
    pub(crate) value: f32,
    phase: GripPhase,
    press: Pos2,
    station: Option<f32>,
    moved: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum GripPhase {
    Pressed,
    Waiting,
    Dropping,
    Complete,
}

impl BoxDrag {
    pub(crate) fn complete(self) -> bool {
        self.phase == GripPhase::Complete
    }

    pub(crate) fn displacement(self) -> f32 {
        self.value - self.initial.value(self.face)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl super::Viewport {
    pub(crate) fn section_box_at(
        &self,
        pointer: Pos2,
        editing: Option<SectionBoxFrame>,
    ) -> Option<u64> {
        let boxes = &self.geometry.section_boxes;
        let rect = self.last_rect;
        if (boxes.is_empty() && editing.is_none()) || !rect.contains(pointer) {
            return None;
        }
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let cursor = super::CursorProjection {
            pointer,
            rect,
            frame,
        };
        let ray = cursor.ray();
        if let Some(b) = editing {
            let bounds = super::Bounds {
                min: b.lo.into(),
                max: b.hi.into(),
            };
            if bounds.intersects_ray(ray, ray.direction.recip()) {
                return Some(b.uid);
            }
        }
        // Use exactly the projected strokes, including clipped segments.
        let mut best = None::<(u64, f32)>;
        let mut ambiguous = false;
        for b in boxes.iter().chain(
            editing
                .as_ref()
                .filter(|e| !boxes.iter().any(|b| b.uid == e.uid)),
        ) {
            let Some(distance) = b
                .edges()
                .filter_map(|edge| {
                    let (_, pixel) = cursor.nearest_on_segment(edge)?;
                    Some(pixel.distance(pointer))
                })
                .min_by(f32::total_cmp)
                .filter(|d| *d <= 5.)
            else {
                continue;
            };
            if best.is_none_or(|(_, old)| distance < old - 0.25) {
                best = Some((b.uid, distance));
                ambiguous = false;
            } else if best.is_some_and(|(_, old)| (distance - old).abs() <= 0.25) {
                ambiguous = true;
            }
        }
        best.filter(|_| !ambiguous).map(|(id, _)| id)
    }
}

impl SectionBoxFrame {
    fn with_value(mut self, face: usize, value: f32) -> Self {
        let axis = face / 2;
        if face % 2 == 1 {
            self.hi[axis] = value.max(self.lo[axis] + 0.01);
        } else {
            self.lo[axis] = value.min(self.hi[axis] - 0.01);
        }
        self
    }

    pub fn value(self, face: usize) -> f32 {
        let axis = face / 2;
        if face % 2 == 1 {
            self.hi[axis]
        } else {
            self.lo[axis]
        }
    }

    fn point(self, face: usize) -> Vec3 {
        let mut center = Vec3::from_array(self.lo).midpoint(Vec3::from_array(self.hi));
        center[face / 2] = self.value(face);
        center
    }

    fn edges(self) -> impl Iterator<Item = [Vec3; 2]> {
        let points = std::array::from_fn::<_, 8, _>(|index| {
            Vec3::from_array(std::array::from_fn(|axis| {
                if index & (1 << axis) == 0 {
                    self.lo[axis]
                } else {
                    self.hi[axis]
                }
            }))
        });
        (0..8).flat_map(move |index| {
            [1, 2, 4].into_iter().filter_map(move |axis| {
                (index & axis == 0).then(|| [points[index], points[index | axis]])
            })
        })
    }

    pub(super) fn paint(self, painter: &egui::Painter, frame: Frame, rect: Rect, ink: egui::Color32) {
        let stroke = Stroke::new(1.2_f32, ink);
        for edge in self.edges() {
            draw_path(painter, frame, rect, edge, false, stroke);
        }
    }

    // Grips have priority. Else take the first visible face, including
    // the exit face when the camera is inside the clipping volume.
    fn first_face(self, ray: super::Ray) -> Option<usize> {
        (0..6)
            .filter_map(|face| {
                let axis = face / 2;
                let d = ray.direction[axis];
                if d.abs() < 1e-8 {
                    return None;
                }
                let t = (self.value(face) - ray.origin[axis]) / d;
                if t <= 0. || t > ray.limit {
                    return None;
                }
                let hit = ray.origin + t * ray.direction;
                (0..3)
                    .all(|i| i == axis || (self.lo[i]..=self.hi[i]).contains(&hit[i]))
                    .then_some((face, t))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(face, _)| face)
    }

    pub(super) fn edit(
        self,
        painter: &egui::Painter,
        frame: Frame,
        rect: Rect,
        input: [Option<Pos2>; 3],
        current: Option<BoxDrag>,
        snap: Option<Vec3>,
    ) -> Option<BoxDrag> {
        let [press, cursor, release] = input;
        let positions = |geometry: Self, face| frame.screen(rect, geometry.point(face));
        // Use the same screen segment for painting and picking. Shorten
        // both arrows when the two opposite grips project close together.
        let arrow = |geometry: Self, face: usize, center: Pos2| {
            let Some(opposite) = positions(geometry, face ^ 1) else {
                return Vec2::ZERO;
            };
            let axis = center - opposite;
            let length = (axis.length() * 0.35).min(22.);
            if length < 10. {
                Vec2::ZERO
            } else {
                axis.normalized() * length
            }
        };
        let hovered = |pointer: Pos2| {
            let ray = frame.ray(rect, pointer);
            (0..6)
                .filter_map(|face| {
                    let center = positions(self, face)?;
                    let span = arrow(self, face, center);
                    let along =
                        ((pointer - center).dot(span) / span.length_sq().max(1.)).clamp(-1., 1.);
                    let distance = (center + span * along).distance(pointer);
                    let depth = ray.direction.dot(self.point(face) - ray.origin);
                    (distance <= 8. || center.distance(pointer) <= 12.)
                        .then_some((face, distance, depth))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.2.total_cmp(&b.2)))
                .map(|value| value.0)
                .or_else(|| self.first_face(ray))
        };
        let station = |face: usize, pixel: Pos2| {
            let axis = [Vec3::X, Vec3::Y, Vec3::Z][face / 2];
            frame.ray(rect, pixel).axis_distance(self.point(face), axis)
        };
        let mut drag = current.filter(|g| g.initial == self).or_else(|| {
            let press = press?;
            let face = hovered(press)?;
            Some(BoxDrag {
                initial: self,
                face,
                value: self.value(face),
                press,
                station: station(face, press),
                moved: false,
                phase: GripPhase::Pressed,
            })
        });
        let mut preview = self;
        if let Some(g) = drag.as_mut() {
            let face = g.face;
            if g.phase == GripPhase::Waiting && press.is_some() {
                g.phase = GripPhase::Dropping;
            }
            if let Some(point) = release.or(cursor) {
                g.moved |= point.distance(g.press) >= 4.;
                if g.moved
                    && let Some((base, next)) = g.station.zip(station(face, point))
                {
                    preview = self.with_value(face, self.value(face) + (next - base));
                    if let Some(target) = snap {
                        let candidate = self.with_value(face, target[face / 2]);
                        if let Some((a, b)) =
                            positions(candidate, face).zip(positions(preview, face))
                            && a.distance(b) < 7.
                            && (next - base).abs() > 0.0001
                        {
                            preview = candidate;
                        }
                    }
                    g.value = preview.value(face);
                }
                if release.is_some() {
                    g.phase = match g.phase {
                        GripPhase::Pressed if !g.moved => GripPhase::Waiting,
                        GripPhase::Pressed | GripPhase::Dropping => GripPhase::Complete,
                        other => other,
                    };
                }
            }
            preview = self.with_value(face, g.value);
        }
        let palette = chrome::context_colors(painter.ctx());
        preview.paint(painter, frame, rect, palette.marker);
        let hot = drag.map(|g| g.face).or_else(|| cursor.and_then(hovered));
        for face in (0..6).filter(|&i| Some(i) != hot).chain(hot) {
            if let Some(center) = positions(preview, face) {
                let span = arrow(preview, face, center);
                if span != Vec2::ZERO {
                    let stroke =
                        Stroke::new(if hot == Some(face) { 2.0_f32 } else { 1.35_f32 }, palette.marker);
                    painter.arrow(center, span, stroke);
                    painter.arrow(center, -span, stroke);
                }
                painter.rect(
                    Rect::from_center_size(center, Vec2::splat(10.0)),
                    0.0,
                    if hot == Some(face) { palette.marker } else { palette.panel },
                    Stroke::new(1.0_f32, palette.marker),
                    egui::StrokeKind::Inside,
                );
            }
        }
        drag
    }
}
