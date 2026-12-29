// SPDX-License-Identifier: GPL-3.0-or-later
//! Resolve a display pick in the same snapshot. A transform never has to
//! look up another edge by its position, object name or current selection.
use super::*;
use glam::DVec3;

#[derive(Debug, Clone, Copy)]
pub struct PlaneAnchor {
    pub(crate) position: [f64; 3],
    pub(crate) normal: [f64; 3],
    pub(crate) x_hint: Option<[f64; 3]>,
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct MoveTurn {
    pub id: String,
    pub center: PlaneAnchor,
    pub arm: [f64; 3],
}

#[cfg(not(target_arch = "wasm32"))]
impl Viewport {
    pub(crate) fn has_turn_grips(&self) -> bool {
        self.turn_owner.is_some()
    }

    // A closed group's own frame defines the pivot and zero arm. Keep the
    // f64 placement through commit and project only for drawing and picking.
    pub(crate) fn move_turn_grip(
        &mut self,
        painter: &egui::Painter,
        pointer: Option<Pos2>,
        eligible: impl Fn(&str) -> bool,
        selection: &[String],
    ) -> Option<MoveTurn> {
        let previous = self.turn_owner.take();
        if self.geometry.scale_boxes.is_empty() || selection.len() > 1 {
            return None;
        }
        let pointer = pointer?;
        let rect = self.last_rect;
        let frame = self.camera.frame(rect, self.geometry.bounds);
        if OrientationCube::in_rect(rect)
            .is_some_and(|c| c.hit(self.camera.cube_frame(frame), pointer).is_some())
        {
            return None;
        }
        let cursor = CursorProjection {
            frame,
            rect,
            pointer,
        };
        let hit = self.geometry.pick_target(Some(cursor), Some(cursor.ray()));
        let id = hit.as_ref().or(previous.as_ref())?;
        if selection.first().is_some_and(|s| s != id) {
            return None;
        }
        let cage = self.geometry.scale_boxes.get(id)?;
        let [lo, hi] = cage.limits;
        let project = |p| frame.screen(rect, DVec3::from_array(p).as_vec3());
        // Narrow groups can have a grip over empty space. Only keep a
        // previously acquired box there, never cross to a different owner.
        if hit.is_none() {
            let mut area = Rect::NOTHING;
            for mask in 0..8 {
                let p = std::array::from_fn(|i| if mask & (1 << i) == 0 { lo[i] } else { hi[i] });
                area.extend_with(project(cage.frame.transform_point(p))?);
            }
            if !area.expand(9.).contains(pointer) {
                return None;
            }
        }
        if !eligible(id) {
            return None;
        }
        let axes = cage.frame.frame.transposed().0.map(DVec3::from_array);
        let mut hot = None;
        let mut nearest = 9.;
        for i in 0..3 {
            for side in [-1., 1.] {
                let mut middle = std::array::from_fn(|k| (lo[k] + hi[k]) * 0.5);
                middle[i] = if side > 0. { hi[i] } else { lo[i] };
                let position = cage.frame.transform_point(middle);
                let normal = axes[i].normalize() * side;
                let eye = if frame.perspective {
                    frame.eye_position.as_dvec3() - DVec3::from_array(position)
                } else {
                    frame.eye.as_dvec3()
                };
                if normal.dot(eye) <= 1e-8 {
                    continue;
                }
                let Some(center) = project(position) else {
                    continue;
                };
                for j in 0..3 {
                    if i == j || hi[j] - lo[j] <= 1e-6 {
                        continue;
                    }
                    for sign in [-1., 1.] {
                        let mut local = middle;
                        local[j] += sign * 0.3 * (hi[j] - lo[j]);
                        let arm = cage.frame.transform_point(local);
                        let Some(pixel) = project(arm) else { continue };
                        if !rect.contains(pixel) || pixel.distance(center) < 14. {
                            continue;
                        }
                        if self.turn_owner.is_none() {
                            self.turn_owner = Some(id.clone());
                        }
                        let distance = pointer.distance(pixel);
                        if distance < nearest {
                            nearest = distance;
                            hot = Some((
                                pixel,
                                MoveTurn {
                                    id: id.clone(),
                                    center: PlaneAnchor {
                                        position,
                                        normal: normal.to_array(),
                                        x_hint: None,
                                    },
                                    arm,
                                },
                            ));
                        }
                        for d in [egui::vec2(4., 0.), egui::vec2(0., 4.)] {
                            let line = [pixel - d, pixel + d];
                            painter.line_segment(
                                line,
                                egui::Stroke::new(3.5_f32, crate::chrome::PANEL),
                            );
                            painter.line_segment(
                                line,
                                egui::Stroke::new(1.8_f32, crate::chrome::MARKER),
                            );
                        }
                    }
                }
            }
        }
        let (pixel, grip) = hot?;
        painter.circle_stroke(pixel, 7., egui::Stroke::new(1.5_f32, crate::chrome::MARKER));
        Some(grip)
    }
}

impl From<ConstructionPoint> for PlaneAnchor {
    fn from(p: ConstructionPoint) -> Self {
        Self {
            position: p.position.map(f64::from),
            normal: p.normal.map(f64::from),
            x_hint: None,
        }
    }
}

impl Viewport {
    pub(crate) fn drawing_direction(&self, axis: ModelAxis) -> [f64; 3] {
        self.geometry.drawing_direction(axis).to_array()
    }

    pub(crate) fn linked_delta(&self, start: PlaneAnchor, end: PlaneAnchor) -> DVec3 {
        let delta = DVec3::from(end.position) - DVec3::from(start.position);
        if let Some(axis) = self.axis_lock {
            let direction = self.geometry.drawing_direction(axis);
            direction * direction.dot(delta)
        } else {
            delta
        }
    }

    pub(crate) fn orient_rectangle(&self, start: &mut PlaneAnchor) {
        let Some([_, x, y, z]) = self.geometry.drawing_frame else {
            return;
        };
        // Restore the precise local base plane after a display-space pick.
        if start.normal == z.map(|n| f64::from(n as f32)) {
            start.normal = z;
        }
        let n = DVec3::from(start.normal).normalize_or_zero();
        start.x_hint = Some(if n.cross(x.into()).length_squared() >= 0.01 {
            x
        } else {
            y
        });
    }
}

impl PlaneAnchor {
    pub(crate) fn display(self) -> ConstructionPoint {
        ConstructionPoint {
            position: self.position.map(|v| v as f32),
            normal: self.normal.map(|v| v as f32),
        }
    }

    pub(super) fn opposite(self, end: [f32; 3]) -> Self {
        let end = Vec3::from(end).as_dvec3();
        Self {
            position: (2. * DVec3::from(self.position) - end).to_array(),
            ..self
        }
    }

    pub(super) fn outline(self, end: [f64; 3]) -> [DVec3; 4] {
        #[cfg(not(target_arch = "wasm32"))]
        {
            // The same f64 normal must select the same in-plane axis even at
            // the X/Y fallback threshold. Suppress an unrepresentable outline.
            formo_core::model::display::sketch_rectangle_on_plane(
                self.position,
                end,
                formo_api::WorkPlane {
                    normal: self.normal,
                    x_hint: self.x_hint,
                },
                None,
                false,
            )
            .unwrap_or([self.position; 4])
            .map(DVec3::from)
        }
        #[cfg(target_arch = "wasm32")]
        {
            let center = DVec3::from(self.position);
            let [u, v] = rectangle_axes(self.display().normal).map(|p| p.as_dvec3());
            let span = DVec3::from(end) - center;
            let (du, dv) = (u * span.dot(u), v * span.dot(v));
            [center, center + du, center + du + dv, center + dv]
        }
    }

    pub(crate) fn degrees(self, arm: [f64; 3], target: [f64; 3]) -> f64 {
        let axis = DVec3::from(self.normal).normalize_or_zero();
        let radial = |position| {
            let v = DVec3::from_array(position) - DVec3::from(self.position);
            v - axis * v.dot(axis)
        };
        let (a, b) = (radial(arm), radial(target));
        axis.dot(a.cross(b)).atan2(a.dot(b)).to_degrees()
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Default)]
pub(super) struct PickKey {
    slot: u32,
    index: u32,
}

#[cfg(not(target_arch = "wasm32"))]
impl PickKey {
    // Native drawing limits bound the occurrence, edge and triangle counts.
    // Slot zero is reserved for synthetic and deserialized display geometry.
    pub(super) fn new(slot: usize, index: usize) -> Self {
        Self {
            slot: u32::try_from(slot).expect("bounded native placements"),
            index: u32::try_from(index).expect("bounded native geometry"),
        }
    }

    pub(super) fn source_slot(self) -> Option<usize> {
        Some(self.slot.checked_sub(1)? as usize)
    }

    pub(super) fn source(
        self,
        scene: &Geometry,
    ) -> Option<(&formo_core::model::display::PickSource, usize)> {
        let slot = self.source_slot()?;
        Some((scene.pick_sources.get(slot)?, self.index as usize))
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct PickRefs<'a> {
    pub(super) edge: Option<&'a Edge>,
    pub(super) face: Option<&'a Triangle>,
}

impl Geometry {
    pub(super) fn pick_edge(&self, edge: &Edge) -> [DVec3; 2] {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((source, index)) = edge.pick_key.source(self)
            && let Some(points) = source.edge(index)
        {
            return points.map(DVec3::from);
        }
        edge.points.map(|p| Vec3::from(p).as_dvec3())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn pick_plane(&self, tri: &Triangle) -> Option<[[f64; 3]; 2]> {
        let (source, index) = tri.pick_key.source(self)?;
        source.plane(index)
    }

    /// Keep the winning inference. A free cursor position remains approximate,
    /// but a surface pick must stay on the original plane at any world offset.
    pub(super) fn resolve_pick(&self, hit: ConstructionHit<'_>) -> PlaneAnchor {
        let mut anchor = PlaneAnchor::from(hit.point);
        if let Some(Inference::LinearCrossing(world)) = hit.inference {
            anchor.position = world;
        }
        if matches!(hit.inference, Some(Inference::Origin))
            && let Some([origin, ..]) = self.drawing_frame
        {
            anchor.position = origin;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some([origin, normal]) = hit.source.face.and_then(|t| self.pick_plane(t)) {
            anchor.normal = normal;
            // The area-weighted face center is also computed in display
            // precision. Keep its in-plane position on the picked occurrence.
            if matches!(hit.inference, Some(Inference::Face | Inference::FaceCenter)) {
                let p = DVec3::from(anchor.position);
                let n = DVec3::from(normal);
                anchor.position = (p - n * (p - DVec3::from(origin)).dot(n)).to_array();
            }
        }
        if let Some(edge) = hit.source.edge {
            let [a, b] = self.pick_edge(edge);
            let p = match hit.inference {
                Some(Inference::Endpoint) if edge.points[0] == hit.point.position => a,
                Some(Inference::Endpoint) if edge.points[1] == hit.point.position => b,
                Some(Inference::Midpoint) => a.midpoint(b),
                Some(Inference::Edge) if a != b => {
                    let t = (DVec3::from(anchor.position) - a).dot(b - a) / a.distance_squared(b);
                    a.lerp(b, t.clamp(0., 1.))
                }
                _ => return anchor,
            };
            anchor.position = p.to_array();
        }
        anchor
    }

    pub(super) fn plane_edge(&self, hit: ConstructionHit<'_>) -> Option<[f64; 3]> {
        let shown = hit.edge?;
        let [a, b] = hit
            .source
            .edge
            .map(|e| self.pick_edge(e))
            .unwrap_or_else(|| shown.map(|p| Vec3::from(p).as_dvec3()));
        (b - a).try_normalize().map(|v| v.to_array())
    }
}
