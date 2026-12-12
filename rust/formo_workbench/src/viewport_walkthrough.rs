use super::*;

const CLEARANCE: f32 = 0.35;
const KNEE: f32 = 0.55;
const STEP_UP: f32 = 0.5;

impl Viewport {
    pub(crate) fn walkthrough_cube_hit(&self, point: Pos2) -> bool {
        let rect = self.last_rect;
        OrientationCube::in_rect(rect).is_some_and(|cube| {
            cube.hit(self.camera.frame(rect, self.geometry.bounds), point).is_some()
        })
    }

    pub(crate) fn walkthrough_pick(&self, screen: Pos2) -> Option<Vec3> {
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let ray = frame.ray(rect, screen.clamp(rect.min, rect.max));
        self.geometry
            .surface_at(ray)
            .or_else(|| ray.plane(Vec3::ZERO, Vec3::Z))
    }

    pub(crate) fn walkthrough_place(&mut self, base: Vec3, at: Option<Vec3>, height: f32) {
        let eye = base + Vec3::Z * height;
        let direction = at
            .map(|p| (p - eye).normalize_or_zero())
            .filter(|p| *p != Vec3::ZERO)
            .unwrap_or_else(|| level(&self.camera));
        let mut pose = self.camera_pose();
        pose.perspective = true;
        pose.lens.two_point = false;
        pose.roll_deg = 0.0;
        pose.place(eye.to_array(), (eye + direction).to_array());
        self.apply_pose(&pose);
    }

    pub(crate) fn walkthrough_turn(&mut self, yaw: f32, down: f32) {
        let eye = self
            .camera
            .frame(self.last_rect, self.geometry.bounds)
            .eye_position;
        let limit = 89.9_f32.to_radians();
        self.camera.yaw -= yaw.to_radians();
        self.camera.pitch = (self.camera.pitch + down.to_radians()).clamp(-limit, limit);
        self.camera.standard = None;
        self.camera.orthographic = false;
        self.camera.lens.two_point = false;
        self.camera.roll = 0.0;
        let distance = self
            .camera
            .distance(self.last_rect.aspect_ratio(), self.geometry.bounds);
        self.camera.home_distance = Some(distance);
        self.camera.zoom = 1.0;
        self.camera.target = eye - self.camera.axes().0 * distance;
        self.wheel_focus = None;
    }

    pub(crate) fn walkthrough_ready(&mut self) {
        if !self.camera.is_perspective() || self.camera.lens.two_point {
            self.walkthrough_turn(0.0, 0.0);
        }
    }

    pub(crate) fn walkthrough_move(
        &mut self,
        local: Vec3,
        height: f32,
        through: bool,
        ground: bool,
    ) -> bool {
        if local == Vec3::ZERO {
            return false;
        }
        self.walkthrough_ready();
        let forward = level(&self.camera);
        let delta = forward * local.x + forward.cross(Vec3::Z) * local.y + Vec3::Z * local.z;
        let eye = self
            .camera
            .frame(self.last_rect, self.geometry.bounds)
            .eye_position;
        if !through && self.geometry.walk_blocked(eye, delta, height) {
            return false;
        }
        self.camera.target += delta;
        if !through && ground {
            let eye = eye + delta;
            let from = eye - Vec3::Z * (height - STEP_UP);
            let floor = self
                .geometry
                .first_hit(Ray {
                    origin: from,
                    direction: Vec3::NEG_Z,
                    limit: self.geometry.bounds.radius() * 8.0 + height,
                })
                .map_or_else(
                    || (eye.z - height).min(0.0),
                    |(distance, _)| from.z - distance,
                );
            self.camera.target.z += floor + height - eye.z;
        }
        self.wheel_focus = None;
        true
    }

    pub(crate) fn walkthrough_height(&mut self, delta: f32) {
        self.camera.target.z += delta;
        self.wheel_focus = None;
    }

    pub(crate) fn draw_walkthrough_aim(
        &self,
        painter: &egui::Painter,
        base: Vec3,
        at: Option<Vec3>,
        height: f32,
    ) {
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let painter = painter.with_clip_rect(rect);
        let eye = base + Vec3::Z * height;
        let stroke = Stroke::new(1.4_f32, MARKER);
        draw_path(&painter, frame, rect, [base, eye], false, stroke);
        if let Some(at) = at {
            draw_path(&painter, frame, rect, [eye, at], false, stroke);
        }
        if let Some(pixel) = frame.screen(rect, base) {
            painter.circle(pixel, 3.8, PANEL, stroke);
        }
    }
}

impl Geometry {
    fn walk_blocked(&self, eye: Vec3, delta: Vec3, height: f32) -> bool {
        let reach = delta.length() + CLEARANCE;
        let direction = delta.normalize_or_zero();
        [eye, eye - Vec3::Z * (height - KNEE).max(0.0)]
            .into_iter()
            .any(|origin| {
                self.first_hit(Ray {
                    origin,
                    direction,
                    limit: reach,
                })
                .is_some()
            })
    }
}

fn level(camera: &Camera) -> Vec3 {
    let heading = -camera.axes().0.with_z(0.0);
    if heading.length_squared() <= 1e-12 {
        Vec3::Y
    } else {
        heading.normalize()
    }
}
