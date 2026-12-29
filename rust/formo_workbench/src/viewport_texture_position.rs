use super::*;
use crate::app::texture_position::{PIN_COLORS, Pointer, TexturePreview};

impl Geometry {
    pub(super) fn texture_pointer(
        &self,
        draft: TexturePreview<'_>,
        frame: Frame,
        rect: Rect,
        screen: Pos2,
        free: bool,
        grab_offset: Option<Vec3>,
    ) -> Option<Pointer> {
        let ray = frame.ray(rect, screen);
        let world = ray.plane(draft.origin, draft.normal)?;
        let on_face = self.first_hit(ray).is_some_and(|(_, hit)| {
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(face) = draft.face
                && hit.source_face.map(usize::from) != Some(face)
            {
                return false;
            }
            hit.object.as_deref() == Some(draft.id)
        });
        let pin = draft
            .pins
            .into_iter()
            .enumerate()
            .filter_map(|(pin, point)| {
                let distance = frame.screen(rect, point)?.distance(screen);
                (distance <= 12.0).then_some((distance, pin))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, pin)| pin);
        // The red pin translates with the grab offset. Its projected center
        // can be several pixels away from the cursor, especially in perspective.
        let center = match grab_offset {
            Some(offset) => frame.screen(rect, world + offset),
            None => Some(screen),
        };
        let close = |p: Vec3| Some(frame.screen(rect, p)?.distance(center?));
        let snapped = if free {
            None
        } else {
            draft.loops.or_else(||self.face_outlines.get(draft.id).map(Vec::as_slice)).and_then(|loops| {
                let nearest = |midpoints| {
                    loops
                        .iter()
                        .flat_map(|points| {
                            points.iter().zip(points.iter().cycle().skip(1)).map(
                                move |(&p, &next)| {
                                    if midpoints { (p + next) * 0.5 } else { p }
                                },
                            )
                        })
                        .filter_map(|point| {
                            let distance = close(point)?;
                            (distance <= 10.0).then_some((distance, point))
                        })
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|(_, point)| point)
                };
                nearest(false).or_else(|| nearest(true))
            })
        };
        Some(Pointer {
            world,
            screen,
            snapped,
            pin,
            on_face,
        })
    }
}

pub(super) fn draw(painter: &egui::Painter, frame: Frame, rect: Rect, draft: TexturePreview<'_>) {
    let colors = crate::chrome::context_colors(painter.ctx());
    let grid = Stroke::new(0.9_f32, colors.ink.gamma_multiply(0.65));
    let backing =
        dark_workspace(painter.ctx()).then(|| Stroke::new(2.5_f32, Color32::from_black_alpha(130)));
    for (first, second) in [
        (draft.axes[0], draft.axes[1]),
        (draft.axes[1], draft.axes[0]),
    ] {
        for line in -1..=2 {
            let start = draft.origin + first * line as f32 - second;
            let end = start + second * 3.0;
            if let (Some(a), Some(b)) = (frame.screen(rect, start), frame.screen(rect, end)) {
                let points = if line == 0 || line == 1 {
                    Some([a.lerp(b, 1.0 / 3.0), a.lerp(b, 2.0 / 3.0)])
                } else {
                    None
                };
                let visible = a.distance(b) <= rect.width().hypot(rect.height()) * 3.0;
                for stroke in backing.into_iter().chain([grid]) {
                    if visible {
                        painter.extend(egui::Shape::dashed_line(&[a, b], stroke, 4.0, 5.0));
                    }
                    if let Some(points) = points {
                        painter.line_segment(points, stroke);
                    }
                }
            }
        }
    }
    if let Some(start) = draft.rotation_start {
        dial::paint_texture(painter, frame, rect, draft, start, colors.ink, colors.panel);
    }
    for (index, point) in draft.pins.into_iter().enumerate() {
        if let Some(pixel) = frame.screen(rect, point) {
            if draft.lifted == Some(index) {
                painter.circle_stroke(pixel, 14.0, Stroke::new(1.5_f32, PIN_COLORS[index]));
            }
            painter.circle(
                pixel,
                8.5,
                PIN_COLORS[index],
                Stroke::new(1.25_f32, Color32::WHITE),
            );
            painter.text(
                pixel,
                egui::Align2::CENTER_CENTER,
                (index + 1).to_string(),
                egui::FontId::proportional(11.0),
                Color32::WHITE,
            );
        }
    }
}
