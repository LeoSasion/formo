use super::*;

impl Viewport {
    pub(crate) fn terrain_preview(
        &self,
        painter: &egui::Painter,
        mode: &str,
        start: Option<[f32; 3]>,
        end: [f32; 3],
        size: f32,
        footprint: Option<&str>,
    ) {
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let p = painter.with_clip_rect(rect);
        let b = Vec3::from(end);
        let a = start.map_or(b, Vec3::from);
        let stroke = Stroke::new(1.5_f32, MARKER);
        let length = |n: f32| self.length_format.format(n.into());
        let label = match mode {
            "terrain_grid" if start.is_some() => {
                let w = b.x - a.x;
                let h = b.y - a.y;
                let u = Vec3::X * w;
                let v = Vec3::Y * h;
                let grid = Stroke::new(1.0_f32, MARKER.gamma_multiply(0.55));
                for (span, cross) in [(u, v), (v, u)] {
                    let n = (span.length() / size).round_ties_even().clamp(1., 200.) as usize;
                    for i in (1..n).step_by(n.div_ceil(50)) {
                        let base = a + span * (i as f32 / n as f32);
                        draw_path(&p, frame, rect, [base, base + cross], false, grid);
                    }
                }
                draw_path(&p, frame, rect, [a, a + u, a + u + v, a + v], true, stroke);
                format!("{} × {}", length(w.abs()), length(h.abs()))
            }
            "terrain_deform" => {
                let ring = |center| radial_points(center, Vec3::X * size, Vec3::Y * size, 64);
                draw_path(&p, frame, rect, ring(a), true, stroke);
                if start.is_some() {
                    draw_path(&p, frame, rect, [a, b], false, stroke);
                    draw_path(
                        &p,
                        frame,
                        rect,
                        ring(b),
                        true,
                        Stroke::new(1.0_f32, MARKER.gamma_multiply(0.55)),
                    );
                    length(b.z - a.z)
                } else {
                    format!("R {}", length(size))
                }
            }
            "terrain_stamp" | "terrain_height" if start.is_some() || footprint.is_some() => {
                if let Some(outline) = footprint
                    .and_then(|id| self.geometry.face_outlines.get(id))
                    .and_then(|v| v.first())
                {
                    draw_path(
                        &p,
                        frame,
                        rect,
                        outline.iter().map(|point| point.with_z(b.z)),
                        true,
                        stroke,
                    );
                }
                draw_path(&p, frame, rect, [a, b], false, stroke);
                format!("Z {}", length(b.z))
            }
            _ => return,
        };
        if let Some(pixel) = frame.screen(rect, b) {
            draw_note(&p, pixel + Vec2::new(18., -25.), &label);
        }
    }
}
