use super::*;

impl Viewport {
    pub(crate) fn sweep_face(&self, pointer: Pos2) -> Option<String> {
        let frame = self.camera.frame(self.last_rect, self.geometry.bounds);
        let id = self
            .geometry
            .surface(frame.ray(self.last_rect, pointer))?
            .object?;
        self.geometry
            .face_outlines
            .contains_key(id)
            .then(|| id.to_owned())
    }

    pub(crate) fn sweep_edge(&self, pointer: Pos2, profile: &str) -> Option<(String, bool)> {
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let cursor = CursorProjection {
            frame,
            rect,
            pointer,
        };
        let hit = self.geometry.edge_at(cursor, EdgePick::Bevel)?;
        let ring = self.geometry.face_outlines.get(profile)?.first()?;
        let origin = *ring.first()?;
        let normal = loop_segments(ring)
            .fold(Vec3::ZERO, |n, [a, b]| n + (a - origin).cross(b - origin))
            .normalize_or_zero();
        let [a, b] = hit.edge.points.map(Vec3::from_array);
        if [a, b].iter().all(|p| normal.dot(*p - origin).abs() < 1e-6) {
            return None;
        }
        Some((
            hit.edge.id.clone()?,
            hit.point.distance_squared(b) < hit.point.distance_squared(a),
        ))
    }

    pub(crate) fn draw_follow_me(
        &self,
        painter: &egui::Painter,
        profile: Option<&str>,
        path: &[[f32; 3]],
        closed: bool,
        loops: &[Vec<[f32; 3]>],
    ) {
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let painter = painter.with_clip_rect(rect);
        if let Some(rings) = profile.and_then(|id| self.geometry.face_outlines.get(id)) {
            for ring in rings {
                draw_path(
                    &painter,
                    frame,
                    rect,
                    ring.iter().copied(),
                    true,
                    Stroke::new(2.0_f32, MARKER),
                );
            }
        }
        for ring in loops {
            draw_path(
                &painter,
                frame,
                rect,
                ring.iter().copied().map(Vec3::from_array),
                true,
                Stroke::new(1.15_f32, Color32::from_rgba_unmultiplied(177, 81, 34, 130)),
            );
        }
        if path.len() >= 2 {
            draw_path(
                &painter,
                frame,
                rect,
                path.iter().copied().map(Vec3::from_array),
                closed,
                Stroke::new(3.0_f32, Color32::from_rgb(208, 61, 34)),
            );
        }
    }
}
