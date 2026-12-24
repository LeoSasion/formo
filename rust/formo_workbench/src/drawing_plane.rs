//! Plane locks belong to the gesture, not to any one camera in a split view.
use super::*;
use crate::viewport::{ModelAxis, RectangleLock};

#[derive(Default)]
pub(in crate::app) struct DrawingPlane {
    axis: Option<ModelAxis>,
    reference: Option<[f64; 3]>,
    frozen: Option<[f64; 3]>,
    surface: Option<[f64; 3]>,
    edge: Option<[f64; 3]>,
    pub(in crate::app) rectangle: RectangleLock,
    pub(super) last_angle: Option<f32>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) live_side: Option<usize>,
    pub(in crate::app) typed_sides: [Option<f64>; 2],
    pub(in crate::app) typed_arc_end: Option<glam::DVec3>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) arc_start: Option<crate::viewport::ArcStart>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) arc_corner: Option<crate::viewport::ArcCornerPick>,
}

impl DrawingPlane {
    pub(in crate::app) fn locked(&self) -> bool {
        self.axis.is_some() || self.reference.is_some()
    }

    pub(in crate::app) fn hint(&self, viewport: &crate::viewport::Viewport) -> Option<[f64; 3]> {
        self.axis
            .map(|a| viewport.drawing_direction(a))
            .or(self.reference)
            .or(self.frozen)
    }

    pub(super) fn observe(
        &mut self,
        surface: Option<[f64; 3]>,
        edge: Option<[f64; 3]>,
        clicked: bool,
    ) {
        self.surface = surface;
        self.edge = edge;
        if clicked {
            self.last_angle = None;
            self.frozen = None;
        }
    }

    pub(super) fn label(&self, zh: bool) -> Option<&'static str> {
        if self.rectangle == RectangleLock::Square {
            return Some(if zh { "正方形已锁定" } else { "Square locked" });
        }
        if matches!(self.rectangle, RectangleLock::Direction(_)) {
            return Some(if zh { "方向已锁定" } else { "Direction locked" });
        }
        match self.axis {
            Some(ModelAxis::X) => Some(if zh { "锁定 YZ 平面" } else { "YZ plane" }),
            Some(ModelAxis::Y) => Some(if zh { "锁定 XZ 平面" } else { "XZ plane" }),
            Some(ModelAxis::Z) => Some(if zh { "锁定 XY 平面" } else { "XY plane" }),
            None if self.reference.is_some() => Some(if zh {
                "参照平面"
            } else {
                "Reference plane"
            }),
            _ => None,
        }
    }
}

impl Tool {
    pub(in crate::app) fn has_plane(self) -> bool {
        matches!(
            self,
            Self::Rotate
                | Self::Protractor
                | Self::Rectangle
                | Self::Circle
                | Self::GuideCircle
                | Self::Polygon
                | Self::Arc
                | Self::RotatedRectangle
                | Self::CenterArc
                | Self::Pie
                | Self::TwoPointArc
        )
    }
}

impl Workbench {
    pub(in crate::app) fn plane_input(&mut self, input: &mut egui::InputState) {
        if self.tool == Tool::RotatedRectangle
            && let Gesture::Sketch { start, second } = self.gesture
        {
            self.plane.rectangle.hold_direction(
                input.modifiers.shift,
                start,
                second,
                self.value_point.map(|p| p.display()),
            );
        }
        if input.modifiers.shift && matches!(self.gesture, Gesture::Idle) {
            let p = &mut self.plane;
            if !p.locked() && p.frozen.is_none() {
                p.frozen = if matches!(self.tool, Tool::Rotate | Tool::Protractor) {
                    p.surface
                } else {
                    p.edge.or(p.surface)
                };
            }
        } else {
            self.plane.frozen = None;
        }
        // Shift can still be held when ↓ takes over the square constraint.
        let shift_square = input.modifiers == egui::Modifiers::SHIFT
            && self.tool == Tool::Rectangle
            && matches!(self.gesture, Gesture::Drawing(..));
        if input.modifiers != egui::Modifiers::NONE && !shift_square {
            return;
        }
        input.events.retain(|event| {
            let egui::Event::Key {
                key,
                pressed: true,
                repeat,
                ..
            } = event
            else {
                return true;
            };
            if shift_square && *key != Key::ArrowDown {
                return true;
            }
            let next = match key {
                Key::ArrowRight => Some(ModelAxis::X),
                Key::ArrowLeft => Some(ModelAxis::Y),
                Key::ArrowUp => Some(ModelAxis::Z),
                Key::ArrowDown => None,
                _ => return true,
            };
            if *repeat {
                return false;
            }
            if next.is_none() && self.tool == Tool::Rectangle
                && let Gesture::Drawing(start, _) = self.gesture
                && self.plane.rectangle.toggle_square(start, self.value_point)
            {
                return false;
            }
            if shift_square {
                return false;
            }
            if self.tool == Tool::RotatedRectangle
                && matches!(
                    self.gesture,
                    Gesture::Sketch {
                        second: Some(_),
                        ..
                    }
                )
            {
                self.viewport.axis_lock = next.filter(|a| Some(*a) != self.viewport.axis_lock);
                return false;
            }
            let p = &mut self.plane;
            if next.is_some() {
                p.axis = next.filter(|a| Some(*a) != p.axis);
                p.reference = None;
            } else if p.reference.take().is_none() {
                let Some(reference) = p.edge.or(p.surface) else {
                    return false;
                };
                p.reference = Some(reference);
                p.axis = None;
            }
            // A different plane cannot inherit a radial arm off that plane.
            // Keep the first click and take a fresh reference on the new plane.
            let normal = p.hint(&self.viewport).or(p.surface);
            match &mut self.gesture {
                Gesture::Rotate { center, arm, preview_angle, .. } => {
                    *arm = None;
                    *preview_angle = None;
                    self.transform_preview = None;
                    if let Some(n) = normal {
                        center.normal = n;
                    }
                }
                Gesture::Drawing(start, _) => {
                    if let Some(n) = normal {
                        start.normal = n;
                        self.viewport.orient_rectangle(start);
                    }
                }
                Gesture::Arc { start, through }
                | Gesture::Sketch {
                    start,
                    second: through,
                } => {
                    *through = None;
                    if let Some(n) = normal {
                        start.normal = n.map(|v| v as f32);
                    }
                }
                _ => return false,
            }
            self.value_point = None;
            self.value_text.clear();
            false
        });
    }
}
