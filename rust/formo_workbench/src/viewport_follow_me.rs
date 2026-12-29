use super::*;

impl Viewport {
    pub(crate) fn sweep_face(&self, pointer: Pos2) -> Option<String> {
        let frame = self.camera.frame(self.last_rect, self.geometry.bounds);
        #[cfg(not(target_arch = "wasm32"))]
        if !self.geometry.pick_sources.is_empty() {
            let cursor = CursorProjection {
                frame,
                rect: self.last_rect,
                pointer,
            };
            let hit = self.geometry.surface(cursor.ray())?;
            let BoundaryPick::Linked(id, grip) =
                self.geometry.pick_element(cursor, &[], hit, true)?
            else {
                return None;
            };
            return (grip.kind == "face").then(|| format!("f{}/{id}", grip.index));
        }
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
        #[cfg(not(target_arch = "wasm32"))]
        if !self.geometry.pick_sources.is_empty() {
            let hit = self
                .geometry
                .linked_hit(cursor, InferenceOptions::default())?;
            let [a, b] = self.geometry.pick_edge(hit.source.edge?);
            let point = glam::DVec3::from(self.geometry.resolve_pick(hit).position);
            let BoundaryPick::Linked(id, grip) =
                self.geometry.pick_element(cursor, &[], hit, true)?
            else {
                return None;
            };
            if grip.kind != "edge" {
                return None;
            }
            let (index, owner) = profile.strip_prefix('f')?.split_once('/')?;
            if !self
                .copy_source(owner)?
                .can_trace_edge(index.parse().ok()?, [a.to_array(), b.to_array()])
            {
                return None;
            }
            return Some((
                format!("e{}/{id}", grip.index),
                point.distance_squared(b) < point.distance_squared(a),
            ));
        }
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
        let inks = ModelingInk::read(painter.ctx());
        let profile_stroke = inks.preview(2.0, None);
        #[cfg(not(target_arch = "wasm32"))]
        if !self.geometry.pick_sources.is_empty()
            && let Some((index, id)) =
                profile.and_then(|key| key.strip_prefix('f')?.split_once('/'))
            && let Some(rings) = self
                .copy_source(id)
                .and_then(|p| p.follow_rings(index.parse().ok()?))
        {
            for ring in rings {
                draw_preview_path(
                    &painter,
                    frame,
                    rect,
                    ring.into_iter()
                        .map(|p| Vec3::from_array(p.map(|x| x as f32))),
                    true,
                    profile_stroke,
                );
            }
        }
        if let Some(rings) = profile.and_then(|id| self.geometry.face_outlines.get(id)) {
            for ring in rings {
                draw_preview_path(
                    &painter,
                    frame,
                    rect,
                    ring.iter().copied(),
                    true,
                    profile_stroke,
                );
            }
        }
        // Keep intermediate sections fainter than the profile and the chosen path.
        let section = inks.accent.unwrap_or(Color32::from_rgb(177, 81, 34));
        let section_stroke = theme::PreviewStroke {
            line: Stroke::new(1.15_f32, section.gamma_multiply_u8(130)),
            backing: inks
                .dark
                .then(|| Stroke::new(2.9_f32, Color32::from_black_alpha(100))),
        };
        for ring in loops {
            draw_preview_path(
                &painter,
                frame,
                rect,
                ring.iter().copied().map(Vec3::from_array),
                true,
                section_stroke,
            );
        }
        if path.len() >= 2 {
            let mut route = inks.preview(3.0, None);
            if inks.accent.is_none() {
                route.line.color = Color32::from_rgb(208, 61, 34);
            }
            draw_preview_path(
                &painter,
                frame,
                rect,
                path.iter().copied().map(Vec3::from_array),
                closed,
                route,
            );
        }
    }
}
