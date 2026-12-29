// SPDX-License-Identifier: GPL-3.0-or-later
//! Keep the host's pick separate from the potentially inferred drawing point.
//! This adapter is only active during a desktop Rust tool interaction.
use super::*;
use formo_api::ModelRay;
use formo_plugin_host::{
    Feedback, Handle, InferenceKind, InputPoint, Pick, PickKind, Pointer, PointerPhase,
};

pub(crate) struct PointerSample {
    pub ordinal: usize,
    pub phase: PointerPhase,
    pub modifiers: egui::Modifiers,
    pub pointer: Pointer,
}

pub(crate) fn raw_pointer(event: &egui::Event) -> Option<(Pos2, PointerPhase)> {
    match event {
        egui::Event::PointerMoved(pos) => Some((*pos, PointerPhase::Move)),
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            ..
        } => Some((
            *pos,
            if *pressed {
                PointerPhase::Press
            } else {
                PointerPhase::Release
            },
        )),
        _ => None,
    }
}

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
        Some(Tangent | ArcTangent | ArcCorner) => InferenceKind::Tangent,
        Some(Origin) => InferenceKind::Origin,
        Some(GuidePoint) => InferenceKind::GuidePoint,
        Some(GuideLine) => InferenceKind::GuideLine,
        Some(FromPoint(_) | FromPair(..) | Aligned(..)) => InferenceKind::FromPoint,
        Some(Through(_) | Extension(_)) => InferenceKind::Custom,
        Some(Intersection | LinearCrossing(_)) => InferenceKind::Intersection,
        Some(Axis(_) | OnAxis(_)) => InferenceKind::Axis,
        Some(Parallel | Perpendicular | FaceNormal | HalfCircle) => InferenceKind::Custom,
    }
}

fn world(p: [f32; 3]) -> [f64; 3] {
    p.map(f64::from)
}

fn display(p: [f64; 3]) -> Vec3 {
    Vec3::from_array(p.map(|v| v as f32))
}

impl Viewport {
    pub(super) fn tool_samples(
        &self,
        ui: &egui::Ui,
        cursor: CursorProjection,
        inference: Option<ConstructionHit<'_>>,
        snapping: InferenceOptions,
    ) -> Vec<PointerSample> {
        // Keep picking outside egui's input lock. An ordinal counts only
        // pointer events so other widgets consuming keys cannot shift it.
        let raw = ui.input(|input| {
            let mut mods = input.modifiers;
            let mut raw = Vec::new();
            for event in &input.events {
                if let egui::Event::PointerButton { modifiers, .. }
                | egui::Event::Key { modifiers, .. } = event
                {
                    mods = *modifiers;
                }
                if let Some((pos, phase)) = raw_pointer(event) {
                    raw.push((pos, phase, mods));
                }
            }
            if raw.is_empty() {
                // Re-evaluate a stationary pointer after changes to the
                // camera or plugin feedback. Deliver it after key events.
                raw.push((cursor.pointer, PointerPhase::Move, input.modifiers));
            }
            raw
        });
        let mut previous = None;
        let mut samples = Vec::<PointerSample>::with_capacity(raw.len());
        for (ordinal, (pos, phase, modifiers)) in raw.into_iter().enumerate() {
            if !cursor.rect.contains(pos) {
                continue;
            }
            let pointer = if let Some(prior) = samples.last()
                && previous == Some(pos)
            {
                prior.pointer.clone()
            } else {
                let projected = CursorProjection {
                    pointer: pos,
                    ..cursor
                };
                let hit = if pos == cursor.pointer {
                    inference
                } else {
                    self.geometry
                        .construction_with(projected, ViewportTool::GuidePoint, snapping)
                };
                self.tool_pointer(projected, hit)
            };
            previous = Some(pos);
            samples.push(PointerSample {
                ordinal,
                phase,
                modifiers,
                pointer,
            });
        }
        samples
    }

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
        // Native outlines use an owner ID rather than a loose-edge ID.
        // A locked outline must also consume the hit before the face behind it.
        let hit = self
            .geometry
            .pick_target(Some(cursor), Some(ray))
            .as_deref()
            .map(pick);
        let point = inference.map(|h| InputPoint {
            world: match h.inference {
                Some(Inference::LinearCrossing(p)) => p,
                _ => world(h.point.position),
            },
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
        pointers: &mut [PointerSample],
    ) {
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        let painter = painter.with_clip_rect(rect);
        let colors = crate::chrome::context_colors(painter.ctx());
        for segment in &feedback.segments {
            draw_path(
                &painter,
                frame,
                rect,
                segment.map(display),
                false,
                Stroke::new(1.5_f32, colors.marker),
            );
        }
        if active && !feedback.prompt.is_empty() {
            draw_note_with_colors(
                &painter,
                rect.left_top() + Vec2::new(8., 40.),
                &feedback.prompt,
                colors.ink,
                colors.panel,
            );
        }
        let handle_fill = if dark_workspace(painter.ctx()) {
            colors.panel
        } else {
            Color32::WHITE
        };
        let project = |items: &[Handle], handle: bool| {
            items
                .iter()
                .enumerate()
                .filter_map(|(i, item)| {
                    let pos = frame
                        .screen(rect, display(item.world))
                        .filter(|p| rect.contains(*p))?;
                    if handle {
                        painter.circle_filled(pos, 4., handle_fill);
                        painter.circle_stroke(pos, 4., Stroke::new(1.5_f32, colors.marker));
                    }
                    Some((i, pos))
                })
                .collect::<Vec<_>>()
        };
        let handles = project(&feedback.handles, true);
        if pointers.is_empty() || handles.is_empty() && feedback.snaps.is_empty() {
            return;
        }
        let snaps = project(&feedback.snaps, false);
        let count = pointers.len();
        for (i, sample) in pointers.iter_mut().enumerate() {
            let pointer = &mut sample.pointer;
            let pixel = rect.min + Vec2::new(pointer.screen[0] as f32, pointer.screen[1] as f32);
            let closest = |items: &[(usize, Pos2)]| {
                let mut best = 8.;
                let mut index = None;
                for (i, (_, pos)) in items.iter().enumerate() {
                    let distance = pixel.distance(*pos);
                    if distance < best {
                        best = distance;
                        index = Some(i);
                    }
                }
                index
            };
            if let Some(j) = closest(&handles) {
                pointer.handle = Some(feedback.handles[handles[j].0].id.clone());
            } else if let Some(j) = closest(&snaps) {
                let (index, pos) = snaps[j];
                let h = &feedback.snaps[index];
                if i + 1 == count {
                    painter.circle_filled(pos, 3., colors.marker);
                }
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
