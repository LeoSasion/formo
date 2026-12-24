use eframe::egui::{self, Pos2};
use glam::{DQuat, DVec3, Vec3};

use crate::viewport::{ConstructionPoint, arc_samples};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct InferenceOptions {
    pub endpoint: bool,
    pub midpoint: bool,
    pub intersection: bool,
    pub edge: bool,
    pub face_center: bool,
    pub circle_center: bool,
    pub origin: bool,
}

impl Default for InferenceOptions {
    fn default() -> Self {
        Self {
            endpoint: true,
            midpoint: true,
            intersection: true,
            edge: true,
            face_center: false,
            circle_center: true,
            origin: true,
        }
    }
}

impl InferenceOptions {
    const KEY: &'static str = "drawing-inference-options";

    pub fn read(ui: &egui::Ui) -> Self {
        ui.data(|state| state.get_temp(egui::Id::new(Self::KEY)))
            .unwrap_or_default()
    }

    pub fn write(self, ui: &egui::Ui) {
        ui.data_mut(|state| state.insert_temp(egui::Id::new(Self::KEY), self));
    }
}

#[derive(Default)]
pub(crate) struct FreehandStroke {
    pub plane: Option<ConstructionPoint>,
    pub samples: Vec<(Pos2, Vec3)>,
}

impl FreehandStroke {
    pub fn add(&mut self, pixel: Pos2, point: Vec3) {
        if self
            .samples
            .last()
            .is_some_and(|(last, _)| last.distance(pixel) < 3.0)
        {
            return;
        }
        if self.samples.len() == 721 {
            self.samples.pop();
        }
        self.samples.push((pixel, point));
    }

    pub fn finish(&mut self) -> Vec<[f32; 3]> {
        let samples = std::mem::take(&mut self.samples);
        self.plane = None;
        if samples.len() < 3 {
            return Vec::new();
        }
        let first = samples[0];
        let last = samples[samples.len() - 1];
        let mut points = vec![first.1];
        simplify_stroke(&samples, &mut points);
        points.push(if first.0.distance(last.0) <= 10.0 && points.len() >= 3 {
            first.1
        } else {
            last.1
        });
        points.dedup_by(|a, b| a.distance_squared(*b) < 1e-12);
        points.into_iter().map(|point| point.to_array()).collect()
    }
}

fn simplify_stroke(samples: &[(Pos2, Vec3)], points: &mut Vec<Vec3>) {
    let [(start, _), between @ .., (end, _)] = samples else {
        return;
    };
    let span = *end - *start;
    let distance = |pixel: Pos2| {
        let ratio = (pixel - *start).dot(span) / span.length_sq().max(1e-6);
        pixel.distance_sq(*start + span * ratio.clamp(0.0, 1.0))
    };
    if let Some((index, (pixel, point))) = between
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| distance(a.0).total_cmp(&distance(b.0)))
        && distance(*pixel) > 2.5_f32.powi(2)
    {
        let index = index + 1;
        simplify_stroke(&samples[..=index], points);
        points.push(*point);
        simplify_stroke(&samples[index..], points);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SketchMode {
    RotatedRectangle,
    TwoPointArc,
    CenterArc,
    Pie,
    Protractor,
    Axes,
}

/// Keep the signed angle through sampling. Recovering it from a rounded
/// endpoint reverses a positive half-turn at the atan2 branch cut.
pub(crate) fn center_arc(
    start: ConstructionPoint,
    second: Vec3,
    sweep: f64,
    segments: usize,
) -> Vec<[f64; 3]> {
    let origin = Vec3::from_array(start.position).as_dvec3();
    let normal = Vec3::from_array(start.normal)
        .as_dvec3()
        .normalize_or_zero();
    let base = second.as_dvec3() - origin;
    let radial = base - normal * base.dot(normal);
    if normal.length_squared() < 0.5 || radial.length() < 0.0001 || sweep.abs() < 0.00001 {
        return Vec::new();
    }
    let count = segments.clamp(2, 720);
    (0..=count)
        .map(|i| {
            let angle = sweep * i as f64 / count as f64;
            (origin + DQuat::from_axis_angle(normal, angle) * radial).to_array()
        })
        .collect()
}

/// Retain both picked endpoints. The sign of the bulge is relative to the
/// drawing plane, even after the cursor has moved to the opposite side.
#[derive(Clone, Copy)]
pub(crate) struct ArcChord {
    first: DVec3,
    last: DVec3,
    perpendicular: DVec3,
}

impl ArcChord {
    pub fn new(start: ConstructionPoint, last: DVec3) -> Self {
        let first = Vec3::from(start.position).as_dvec3();
        let normal = Vec3::from(start.normal).as_dvec3();
        Self {
            first,
            last,
            perpendicular: normal.cross(last - first).normalize_or_zero(),
        }
    }

    pub fn bulge(self, cursor: [f32; 3]) -> f64 {
        (Vec3::from(cursor).as_dvec3() - self.first.midpoint(self.last)).dot(self.perpendicular)
    }

    pub fn half(self) -> f64 {
        self.first.distance(self.last) * 0.5
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn half_circle_handle(self, point: Vec3) -> Option<(Vec3, Vec3)> {
        let height = self.bulge(point.to_array());
        if height.abs() < 0.0001 || self.half() < 0.0001 {
            return None;
        }
        Some(self.bulge_handle(point, self.half().copysign(height)))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn bulge_handle(self, point: Vec3, height: f64) -> (Vec3, Vec3) {
        let foot = point.as_dvec3() - self.bulge(point.to_array()) * self.perpendicular;
        (
            (foot + height * self.perpendicular).as_vec3(),
            foot.as_vec3(),
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn tangent_bulge(self, mut tangent: DVec3, continuation: bool) -> Option<f64> {
        let direction = (self.last - self.first).try_normalize()?;
        if !continuation && tangent.dot(direction) < 0. {
            tangent = -tangent;
        }
        let x = tangent.dot(direction);
        let y = tangent.dot(self.perpendicular);
        // The supplied direction must lie in the current drawing plane.
        if (x * x + y * y - 1.).abs() > 1e-8 || x < -0.9999995 {
            return None;
        }
        let height = self.half() * y / (1. + x);
        (height.abs() >= 0.0001).then_some(height)
    }

    pub fn minor_bulge(self, radius: f64) -> Option<f64> {
        let h = self.half();
        if radius < h - 1e-12 || h <= 0. || !radius.is_finite() {
            return None;
        }
        let radius = radius.max(h);
        // Rationalized difference keeps shallow arcs accurate.
        Some(h * h / (radius + ((radius - h) * (radius + h)).sqrt()))
    }

    pub fn points(self, bulge: f64, segments: usize) -> Vec<[f64; 3]> {
        if !bulge.is_finite() || bulge.abs() < 0.0001 || self.perpendicular == DVec3::ZERO {
            return Vec::new();
        }
        let through = self.first.midpoint(self.last) + self.perpendicular * bulge;
        let points = arc_samples(self.first, through, self.last, segments);
        if points.len() != segments + 1 {
            return Vec::new();
        }
        points.into_iter().map(|p| p.to_array()).collect()
    }
}

impl SketchMode {
    pub(crate) fn contour(
        self,
        start: ConstructionPoint,
        second: Vec3,
        cursor: Vec3,
        segments: usize,
    ) -> Vec<Vec3> {
        let origin = Vec3::from_array(start.position);
        let normal = Vec3::from_array(start.normal);
        let base = second - origin;
        let direction = base.normalize_or_zero();
        if base.length() < 0.0001 {
            return Vec::new();
        }
        match self {
            Self::RotatedRectangle => {
                let offset = cursor - second;
                let width = offset - direction * offset.dot(direction);
                if width.length() < 0.0001 {
                    return Vec::new();
                }
                vec![origin, second, second + width, origin + width]
            }
            Self::TwoPointArc => {
                let chord = ArcChord::new(start, second.as_dvec3());
                chord
                    .points(chord.bulge(cursor.to_array()), segments)
                    .into_iter()
                    .map(|p| DVec3::from(p).as_vec3())
                    .collect()
            }
            Self::CenterArc | Self::Pie | Self::Protractor => {
                let radial = base - normal * base.dot(normal);
                let offset = cursor - origin;
                let tangent = normal.cross(radial);
                let sweep = tangent.dot(offset).atan2(radial.dot(offset));
                center_arc(start, second, f64::from(sweep), segments)
                    .into_iter()
                    .map(|p| Vec3::from_array(p.map(|x| x as f32)))
                    .collect()
            }
            Self::Axes => {
                let offset = cursor - origin;
                let green = offset - direction * offset.dot(direction);
                let length = base.length().min(green.length());
                if length < 0.0001 {
                    return Vec::new();
                }
                vec![
                    second,
                    origin + green,
                    origin + direction.cross(green).normalize() * length,
                ]
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin() -> ConstructionPoint {
        ConstructionPoint {
            position: [0.0; 3],
            normal: Vec3::Z.to_array(),
        }
    }

    #[test]
    fn rotated_rectangle_has_square_corners_and_equal_opposite_edges() {
        let p = SketchMode::RotatedRectangle.contour(
            origin(),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
            16,
        );
        assert_eq!(p.len(), 4);
        assert!((p[1] - p[0]).dot(p[2] - p[1]).abs() < 1e-6);
        assert!((p[2] - p[3] - p[1] + p[0]).length() < 1e-6);
    }

    #[test]
    fn arc_endpoints_match_the_chord_and_center_sweep() {
        let p =
            SketchMode::TwoPointArc.contour(origin(), Vec3::X * 2.0, Vec3::new(1.0, 1.0, 0.0), 16);
        assert_eq!(p.len(), 17);
        assert!(p[0].length() < 1e-6);
        assert!((p[8] - Vec3::new(1.0, 1.0, 0.0)).length() < 1e-6);
        assert!((p[16] - Vec3::X * 2.0).length() < 1e-6);
        let p = SketchMode::CenterArc.contour(origin(), Vec3::X * 2.0, Vec3::NEG_Y, 16);
        assert!((p[16] + Vec3::Y * 2.0).length() < 1e-6);
        assert!(p.iter().all(|point| (point.length() - 2.0).abs() < 1e-6));
    }
}
