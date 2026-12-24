use super::*;

#[derive(Default)]
pub(super) struct Brush {
    pub(super) slots: HashMap<String, usize>,
    pub(super) cuts: formo_core::model::display::SectionVolume,
}

impl Viewport {
    pub(crate) fn terrain_preview(
        &self,
        painter: &egui::Painter,
        mode: &str,
        start: Option<[f64; 3]>,
        end: [f64; 3],
        size: f64,
        object: Option<&str>,
    ) {
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let p = painter.with_clip_rect(rect);
        let b = Vec3::from(end.map(|v| v as f32));
        let a = start.map_or(b, |p| Vec3::from(p.map(|v| v as f32)));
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
                    let n = formo_core::model::terrain::cells(span.length().into(), size);
                    for i in (1..n).step_by(n.div_ceil(50)) {
                        let base = a + span * (i as f32 / n as f32);
                        draw_path(&p, frame, rect, [base, base + cross], false, grid);
                    }
                }
                draw_path(&p, frame, rect, [a, a + u, a + u + v, a + v], true, stroke);
                format!("{} × {}", length(w.abs()), length(h.abs()))
            }
            "terrain_deform" => {
                let brush = &self.geometry.terrain_brush;
                if let Some(origin) = start
                    && let Some(slot) = object.and_then(|id| brush.slots.get(id))
                    && let Some(source) = self.geometry.pick_sources.get(*slot)
                {
                    let ink = Stroke::new(1_f32, MARKER.gamma_multiply(0.72));
                    source.terrain_brush(origin, size, end[2] - origin[2], &brush.cuts, |line| {
                        if let [Some(u), Some(v)] = line.map(|q| frame.screen(rect, Vec3::from(q)))
                        {
                            p.line_segment([u, v], ink);
                        }
                    });
                }
                let size = size as f32;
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
            "terrain_stamp" | "terrain_height" if start.is_some() || object.is_some() => {
                if let Some(outline) = object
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
