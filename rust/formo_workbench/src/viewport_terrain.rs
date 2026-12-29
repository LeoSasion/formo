use super::*;

#[derive(Default)]
pub(super) struct Brush {
    pub(super) slots: HashMap<String, usize>,
    pub(super) cuts: formo_core::model::display::SectionVolume,
}

// The vertical plane through the picked point faces the camera. A plan
// view cannot measure rise, even away from the center of a perspective view.
pub(super) fn lift_normal(eye: Vec3) -> Option<Vec3> {
    let n = eye.with_z(0.);
    (n.length_squared() >= 1e-5).then(|| n.normalize())
}

impl Viewport {
    pub(crate) fn terrain_lift_available(&self) -> bool {
        lift_normal(self.camera.view_axes().0).is_some()
    }

    // Use original corners in world metres. A horizontal top triangle alone
    // cannot identify an independent footprint. Commit rechecks the mesh.
    pub(crate) fn terrain_footprint(&self, id: &str) -> bool {
        let Some(source) = self.geometry.editable_sources.get(id)
            .and_then(|&slot| self.geometry.pick_sources.get(slot))
        else {
            return false;
        };
        let mut corners = source.face_corners(0);
        let Some([_, _, z]) = corners.next() else { return false };
        let mut count = 1;
        for p in corners {
            if p[2] != z {
                return false;
            }
            count += 1;
        }
        source.selection_covers_mesh(count, 1)
            && !source.face_attributes(0).is_some_and(|a| a.hidden || a.protected)
            && (0..count).all(|edge| source.visible_edge_softness(edge).is_some())
    }

    // Resolve once at the pick. The same immutable source supplies triple
    // click connectivity and original edge positions, including placements.
    pub(crate) fn terrain_contour(&self, id: &str, edge: usize) -> Option<Vec<[[f32; 3]; 2]>> {
        let geometry = &self.geometry;
        let source = geometry.pick_sources.get(*geometry.editable_sources.get(id)?)?;
        if !source.is_wire() {
            return None;
        }
        let z = source.edge(edge)?[0][2];
        let chain = source.all_connected(&[], &[edge], &[])?;
        chain.edges.into_iter().map(|i| {
            source.visible_edge_softness(i)?;
            let line = source.edge(i)?;
            line.iter().all(|p| p[2] == z).then(|| line.map(|p| p.map(|v| v as f32)))
        }).collect()
    }

    pub(crate) fn terrain_preview(
        &self,
        painter: &egui::Painter,
        mode: &str,
        start: Option<[f64; 3]>,
        cursor: Option<[f64; 3]>,
        size: f64,
        object: Option<&str>,
        contour: &[[[f32; 3]; 2]],
    ) {
        let Some(end) = cursor.or(start) else { return };
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let p = painter.with_clip_rect(rect);
        let b = Vec3::from(end.map(|v| v as f32));
        let a = start.map_or(b, |p| Vec3::from(p.map(|v| v as f32)));
        let marker = crate::chrome::context_colors(painter.ctx()).marker;
        let stroke = Stroke::new(1.5_f32, marker);
        let ring = |center| radial_points(center, Vec3::X * size as f32, Vec3::Y * size as f32, 64);
        // In plan there is no vertical cursor reading. Keep the picked
        // geometry visible at its stored elevation until a rise is known.
        if matches!(mode, "terrain_stamp" | "terrain_height") {
            for line in contour {
                let points = line.map(|[x, y, z]| [x, y, if cursor.is_some() { b.z } else { z }]);
                if let Some(clipped) = self.geometry.terrain_brush.cuts.segment(points)
                    && let [Some(u), Some(v)] = clipped.map(|q| frame.screen(rect, Vec3::from(q)))
                {
                    p.line_segment([u, v], stroke);
                }
            }
            if let Some(outline) = object
                .and_then(|id| self.geometry.face_outlines.get(id))
                .and_then(|v| v.first())
            {
                draw_path(
                    &p,
                    frame,
                    rect,
                    outline.iter().map(|point| {
                        if cursor.is_some() { point.with_z(b.z) } else { *point }
                    }),
                    true,
                    stroke,
                );
            }
        }
        if cursor.is_none() {
            // Keep the pick visible without suggesting a zero displacement.
            if mode == "terrain_deform" {
                draw_path(&p, frame, rect, ring(a), true, stroke);
            }
            if let Some(pixel) = frame.screen(rect, a) {
                p.circle_stroke(pixel, 4., stroke);
            }
            return;
        }
        let length = |n: f64| self.length_format.format(n);
        let label = match mode {
            "terrain_grid" if start.is_some() => {
                let origin = start.unwrap();
                let w = end[0] - origin[0];
                let h = end[1] - origin[1];
                let u = Vec3::X * w as f32;
                let v = Vec3::Y * h as f32;
                let grid = Stroke::new(1.0_f32, marker.gamma_multiply(0.55));
                for (span, cross, extent) in [(u, v, w), (v, u, h)] {
                    let n = formo_core::model::terrain::cells(extent, size);
                    for i in (1..n).step_by(n.div_ceil(50)) {
                        let base = a + span * (i as f32 / n as f32);
                        draw_path(&p, frame, rect, [base, base + cross], false, grid);
                    }
                }
                draw_path(&p, frame, rect, [a, a + u, a + u + v, a + v], true, stroke);
                format!("{} × {}", length(w), length(h))
            }
            "terrain_deform" => {
                let brush = &self.geometry.terrain_brush;
                if let Some(origin) = start
                    && let Some(slot) = object.and_then(|id| brush.slots.get(id))
                    && let Some(source) = self.geometry.pick_sources.get(*slot)
                {
                    let ink = Stroke::new(1_f32, marker.gamma_multiply(0.72));
                    source.terrain_brush(origin, size, end[2] - origin[2], &brush.cuts, |line| {
                        if let [Some(u), Some(v)] = line.map(|q| frame.screen(rect, Vec3::from(q)))
                        {
                            p.line_segment([u, v], ink);
                        }
                    });
                }
                draw_path(&p, frame, rect, ring(a), true, stroke);
                if let Some(origin) = start {
                    draw_path(&p, frame, rect, [a, b], false, stroke);
                    draw_path(
                        &p,
                        frame,
                        rect,
                        ring(b),
                        true,
                        Stroke::new(1.0_f32, marker.gamma_multiply(0.55)),
                    );
                    length(end[2] - origin[2])
                } else {
                    format!("R {}", length(size))
                }
            }
            "terrain_stamp" | "terrain_height" if start.is_some() || object.is_some() => {
                draw_path(&p, frame, rect, [a, b], false, stroke);
                format!("Z {}", length(end[2]))
            }
            _ => return,
        };
        if let Some(pixel) = frame.screen(rect, b) {
            draw_note(&p, pixel + Vec2::new(18., -25.), &label);
        }
    }
}
