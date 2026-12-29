//! Site tracing uses the base-map plane. Mesh hits only supply an elevation.
use super::*;

pub(crate) struct PathPointer {
    pub(crate) pixel: Pos2,
    pub(crate) drag_from: Option<Pos2>,
    pub(crate) dropped: bool,
}

impl Viewport {
    pub(crate) fn path_pixel(&self, point: Vec3) -> Option<Pos2> {
        self.camera
            .frame(self.last_rect, self.geometry.bounds)
            .screen(self.last_rect, point)
    }

    pub(crate) fn path_point(&self, at: Pos2, z: f32) -> Option<Vec3> {
        if !self.last_rect.contains(at) {
            return None;
        }
        let frame = self.camera.frame(self.last_rect, self.geometry.bounds);
        frame.ray(self.last_rect, at).plane(Vec3::Z * z, Vec3::Z).map(|p| p.with_z(z))
    }

    pub(crate) fn path_elevation(
        &self,
        point: Vec3,
        offsets: &HashMap<String, f64>,
    ) -> Option<f32> {
        if offsets.is_empty() {
            return None;
        }
        let frame = self.camera.frame(self.last_rect, self.geometry.bounds);
        let hit = self
            .geometry
            .surface(frame.ray(self.last_rect, frame.screen(self.last_rect, point)?))?;
        let p = Vec3::from(hit.point.position);
        // In a tilted view the ray can strike an unrelated point uphill.
        if p.truncate().distance(point.truncate()) > 0.005 {
            return None;
        }
        Some(*offsets.get(hit.object?)? as f32 + p.z)
    }

    pub(crate) fn restore_path_view(&mut self, mut original: HomeCamera) {
        let current = self.camera_pose();
        original.target = current.target;
        original.distance = current.distance;
        self.apply_pose(&original);
    }
}
