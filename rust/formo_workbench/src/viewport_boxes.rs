use eframe::egui::{self, Pos2, Rect, Stroke, Ui, Vec2};
use glam::Vec3;
use serde::Deserialize;

use super::{Frame, draw_path};
use crate::chrome::{MARKER, PANEL};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct SectionBoxFrame {
    pub uid: u64,
    pub lo: [f32; 3],
    pub hi: [f32; 3],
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

    pub(super) fn paint(self, painter: &egui::Painter, frame: Frame, rect: Rect) {
        let points = std::array::from_fn::<_, 8, _>(|index| {
            Vec3::from_array(std::array::from_fn(|axis| {
                if index & (1 << axis) == 0 {
                    self.lo[axis]
                } else {
                    self.hi[axis]
                }
            }))
        });
        let stroke = Stroke::new(1.2_f32, MARKER);
        for (index, start) in points.iter().enumerate() {
            for axis in [1, 2, 4] {
                if index & axis == 0 {
                    draw_path(
                        painter,
                        frame,
                        rect,
                        [*start, points[index | axis]],
                        false,
                        stroke,
                    );
                }
            }
        }
    }

    pub(super) fn edit(
        self,
        ui: &Ui,
        painter: &egui::Painter,
        frame: Frame,
        rect: Rect,
        input: [Option<Pos2>; 3],
    ) -> Option<(u64, usize, f32)> {
        let [press, cursor, release] = input;
        let id = ui.id().with(("section-box-drag", self.uid));
        let positions = |geometry: Self, face| frame.screen(rect, geometry.point(face));
        let hovered = |pointer: Pos2| {
            (0..6)
                .filter_map(|face| {
                    let distance = positions(self, face)?.distance(pointer);
                    (distance <= 12.0).then_some((face, distance))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|value| value.0)
        };
        let drag = press
            .and_then(hovered)
            .and_then(|face| {
                let ray = frame.ray(rect, press?);
                let direction = [Vec3::X, Vec3::Y, Vec3::Z][face / 2];
                let station = ray.axis_distance(self.point(face), direction)?;
                ui.data_mut(|data| data.insert_temp(id, (face, station)));
                Some((face, station))
            })
            .or_else(|| ui.data(|data| data.get_temp::<(usize, f32)>(id)));
        let mut preview = self;
        let mut result = None;
        if let Some((face, base)) = drag
            && let Some(point) = release.or(cursor)
        {
            let direction = [Vec3::X, Vec3::Y, Vec3::Z][face / 2];
            if let Some(station) = frame
                .ray(rect, point)
                .axis_distance(self.point(face), direction)
            {
                let initial = self.value(face);
                preview = self.with_value(face, initial + station - base);
                if release.is_some() && (initial - preview.value(face)).abs() >= 0.0001 {
                    result = Some((self.uid, face, preview.value(face)));
                }
            }
        }
        if release.is_some() || cursor.is_none() {
            ui.data_mut(|data| data.remove::<(usize, f32)>(id));
        }
        preview.paint(painter, frame, rect);
        for face in 0..6 {
            if let Some(center) = positions(preview, face) {
                let active = drag.is_some_and(|(current, _)| current == face)
                    || cursor.and_then(hovered) == Some(face);
                painter.rect(
                    Rect::from_center_size(center, Vec2::splat(10.0)),
                    0.0,
                    if active { MARKER } else { PANEL },
                    Stroke::new(1.0_f32, MARKER),
                    egui::StrokeKind::Inside,
                );
            }
        }
        result
    }
}
