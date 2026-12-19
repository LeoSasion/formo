// SPDX-License-Identifier: GPL-3.0-or-later
//! Keep the host's pick separate from the potentially inferred drawing point.
//! This adapter is only active during a desktop Rust tool interaction.
use super::*;
use formo_api::ModelRay;
use formo_plugin_host::{Feedback, Handle, InferenceKind, InputPoint, Pick, PickKind, Pointer};

/// Copy only the active pointer frame, never a viewport or geometry buffer.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct ToolProjection {
    clip: Mat4,
    rect: Rect,
}

impl ToolProjection {
    pub(super) fn capture(cursor: CursorProjection) -> Self {
        Self {
            clip: cursor.frame.transform,
            rect: cursor.rect,
        }
    }

    pub(crate) fn project(self, world: [f64; 3]) -> Option<[f64; 2]> {
        let (pixel, _) = Frame::project_clip(self.rect, self.clip * display(world).extend(1.))?;
        self.rect.contains(pixel).then(|| {
            let p = pixel - self.rect.min;
            [f64::from(p.x), f64::from(p.y)]
        })
    }
}

fn kind(value: Option<Inference>) -> InferenceKind {
    use Inference::*;
    match value {
        None => InferenceKind::Plane,
        Some(Close) => InferenceKind::Close,
        Some(Endpoint) => InferenceKind::Endpoint,
        Some(Midpoint) => InferenceKind::Midpoint,
        Some(Edge) => InferenceKind::Edge,
        Some(Face) => InferenceKind::Face,
        Some(FaceCenter) => InferenceKind::FaceCenter,
        Some(CircleCenter) => InferenceKind::CircleCenter,
        Some(Quadrant) => InferenceKind::Quadrant,
        Some(Tangent) => InferenceKind::Tangent,
        Some(Origin) => InferenceKind::Origin,
        Some(GuidePoint) => InferenceKind::GuidePoint,
        Some(GuideLine) => InferenceKind::GuideLine,
        Some(FromPoint(_)) => InferenceKind::FromPoint,
        Some(Intersection) => InferenceKind::Intersection,
        Some(Axis(_)) => InferenceKind::Axis,
    }
}

fn world(p: [f32; 3]) -> [f64; 3] {
    p.map(f64::from)
}

fn display(p: [f64; 3]) -> Vec3 {
    Vec3::from_array(p.map(|v| v as f32))
}

impl Viewport {
    pub(super) fn tool_pointer(
        &self,
        cursor: CursorProjection,
        inference: Option<ConstructionHit<'_>>,
    ) -> Pointer {
        let pick = |id: &str| Pick {
            key: id.to_owned(),
            kind: if self.geometry.groups.contains(id) {
                PickKind::Group
            } else if self.geometry.face_outlines.contains_key(id) {
                PickKind::Face
            } else if id.starts_with("edge-") {
                PickKind::Edge
            } else {
                PickKind::Other
            },
            target: None,
        };
        let ray = cursor.ray();
        let hit = self
            .geometry
            .edge_at(cursor, EdgePick::Snap(None))
            .and_then(|h| h.edge.id.as_deref().map(pick))
            .or_else(|| {
                self.geometry
                    .first_hit(ray)
                    .and_then(|(_, t)| t.object.as_deref().map(pick))
            });
        let point = inference.map(|h| InputPoint {
            world: world(h.point.position),
            normal: world(h.point.normal),
            kind: kind(h.inference),
            source: h.object.map(pick),
            edge: h.edge.map(|e| e.map(world)),
        });
        Pointer {
            screen: [
                f64::from(cursor.pointer.x - cursor.rect.min.x),
                f64::from(cursor.pointer.y - cursor.rect.min.y),
            ],
            ray: Some(ModelRay {
                origin: world(ray.origin.to_array()),
                direction: world(ray.direction.to_array()),
                max_distance: ray.limit.is_finite().then_some(f64::from(ray.limit)),
            }),
            hit,
            point,
            ..Default::default()
        }
    }

    pub(crate) fn paint_plugin(
        &self,
        painter: &egui::Painter,
        feedback: &Feedback,
        active: bool,
        pointer: Option<&mut Pointer>,
    ) {
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let painter = painter.with_clip_rect(rect);
        for segment in &feedback.segments {
            draw_path(
                &painter,
                frame,
                rect,
                segment.map(display),
                false,
                Stroke::new(1.5_f32, MARKER),
            );
        }
        if active && !feedback.prompt.is_empty() {
            draw_note(
                &painter,
                rect.left_top() + Vec2::new(8., 40.),
                &feedback.prompt,
            );
        }
        let pixel = pointer
            .as_ref()
            .map(|p| rect.min + Vec2::new(p.screen[0] as f32, p.screen[1] as f32));
        let closest = |items: &[Handle], handle: bool| {
            let mut best = 8.;
            let mut index = None;
            for (i, item) in items.iter().enumerate() {
                let Some(pos) = frame
                    .screen(rect, display(item.world))
                    .filter(|p| rect.contains(*p))
                else {
                    continue;
                };
                if handle {
                    painter.circle_filled(pos, 4., Color32::WHITE);
                    painter.circle_stroke(pos, 4., Stroke::new(1.5_f32, MARKER));
                }
                if let Some(pixel) = pixel {
                    let distance = pixel.distance(pos);
                    if distance < best {
                        best = distance;
                        index = Some((i, pos));
                    }
                }
            }
            index
        };
        let handle = closest(&feedback.handles, true);
        if let Some(pointer) = pointer {
            if let Some((i, _)) = handle {
                pointer.handle = Some(feedback.handles[i].id.clone());
            } else if let Some((i, pos)) = closest(&feedback.snaps, false) {
                let h = &feedback.snaps[i];
                painter.circle_filled(pos, 3., MARKER);
                pointer.point = Some(InputPoint {
                    world: h.world,
                    normal: pointer.point.as_ref().map_or([0., 0., 1.], |p| p.normal),
                    kind: InferenceKind::Custom,
                    source: Some(Pick {
                        key: h.id.clone(),
                        kind: PickKind::Other,
                        target: None,
                    }),
                    edge: None,
                });
            }
        }
    }
}

#[cfg(test)]
impl Viewport {
    pub(crate) fn tool_pixel(&self, point: [f32; 3]) -> Pos2 {
        self.camera
            .frame(self.last_rect, self.geometry.bounds)
            .screen(self.last_rect, Vec3::from_array(point))
            .unwrap()
    }
}
