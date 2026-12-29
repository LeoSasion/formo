//! Plane locks belong to the gesture, not to any one camera in a split view.
use super::*;
use crate::viewport::{ModelAxis, RectangleLock};

#[derive(Clone, Copy, Default)]
pub(in crate::app) struct RotatedAlt {
    down: bool,
    since: Option<f64>,
    origin: Option<egui::Pos2>,
    motion: egui::Vec2,
}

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
    pub(in crate::app) rotated_alt: RotatedAlt,
    pub(in crate::app) rotated_pinned: bool,
    pub(in crate::app) rotated_baseline: Option<f64>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) rotated_start: Option<Box<super::rotated_support::RotatedStart>>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) rotated_tilt: Option<f64>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) rotated_bearing: Option<[f64; 3]>,
    pub(in crate::app) typed_arc_end: Option<glam::DVec3>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) arc_start: Option<crate::viewport::ArcStart>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) arc_corner: Option<crate::viewport::ArcCornerPick>,
}

impl DrawingPlane {
    /// Consume the rest of this hold if the tool, focus or dial changed.
    pub(in crate::app) fn cancel_rotated_alt(&mut self) {
        self.rotated_alt.since = None;
    }

    /// Observe Alt without consuming events. Holding it still bypasses
    /// inference, including when the cursor is moved and then brought back.
    pub(in crate::app) fn rotated_alt_tap(
        &mut self,
        input: &egui::InputState,
        pressed: bool,
    ) -> bool {
        use egui::Event;
        let tap = &mut self.rotated_alt;
        let held = input.modifiers.alt;
        if !tap.down && (pressed || held) {
            tap.since = Some(input.time);
            tap.origin = input
                .pointer
                .latest_pos()
                .map(|p| p - input.pointer.delta());
            tap.motion = egui::Vec2::ZERO;
        }
        tap.down = held;
        let Some(since) = tap.since else {
            return false;
        };
        let cancelled = !input.focused
            || !(since..=since + 0.4).contains(&input.time)
            || (input.modifiers != egui::Modifiers::NONE
                && input.modifiers != egui::Modifiers::ALT)
            || !input.keys_down.is_empty()
            || input.pointer.any_down()
            || input.pointer.any_released()
            || input.events.iter().any(|event| match event {
                Event::PointerMoved(p) => tap.origin.get_or_insert(*p).distance(*p) > 4.,
                Event::MouseMoved(delta) => {
                    tap.motion += *delta;
                    tap.motion.length_sq() > 16.
                }
                Event::Key { .. }
                | Event::Text(_)
                | Event::Copy
                | Event::Cut
                | Event::Paste(_)
                | Event::Ime(_)
                | Event::PointerButton { .. }
                | Event::PointerGone
                | Event::MouseWheel { .. }
                | Event::Zoom(_)
                | Event::Touch { .. }
                | Event::WindowFocused(_) => true,
                _ => false,
            });
        if cancelled || !held {
            tap.since = None;
        }
        !held && !cancelled
    }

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
            return Some(if zh {
                "正方形已锁定"
            } else {
                "Square locked"
            });
        }
        if matches!(self.rectangle, RectangleLock::Direction(_)) {
            return Some(if zh {
                "方向已锁定"
            } else {
                "Direction locked"
            });
        }
        if self.rotated_baseline.is_some() {
            return Some(if zh {
                "基线已锁定"
            } else {
                "Baseline locked"
            });
        }
        if self.rotated_pinned {
            return Some(if zh {
                "绘图平面已固定"
            } else {
                "Drawing plane pinned"
            });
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
            if next.is_none()
                && self.tool == Tool::Rectangle
                && let Gesture::Drawing(start, _) = self.gesture
                && self.plane.rectangle.toggle_square(start, self.value_point)
            {
                return false;
            }
            if shift_square {
                return false;
            }
            if self.tool == Tool::RotatedRectangle
                && self.plane.rotated_pinned
                && let Gesture::Sketch {
                    start,
                    second: None,
                } = self.gesture
            {
                if let Some(axis) = next.filter(|&axis| self.viewport.axis_lock != Some(axis)) {
                    // The existing lock or original hit may still have the
                    // precise normal of a rotated drawing frame.
                    let normal = self
                        .plane
                        .hint(&self.viewport)
                        .filter(|n| n.map(|x| x as f32) == start.normal)
                        .unwrap_or_else(|| start.normal.map(f64::from));
                    #[cfg(not(target_arch = "wasm32"))]
                    let normal = self
                        .plane
                        .rotated_start
                        .as_ref()
                        .map(|p| p.anchor.normal)
                        .filter(|n| n.map(|x| x as f32) == start.normal)
                        .unwrap_or(normal);
                    let direction = glam::DVec3::from(self.viewport.drawing_direction(axis));
                    if glam::DVec3::from(normal)
                        .try_normalize()
                        .is_some_and(|n| n.dot(direction).abs() <= 8. * f64::EPSILON)
                    {
                        self.viewport.axis_lock = Some(axis);
                    }
                } else {
                    self.viewport.axis_lock = None;
                }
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
                Gesture::Rotate {
                    center,
                    arm,
                    preview_angle,
                    ..
                } => {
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
                        #[cfg(not(target_arch = "wasm32"))]
                        if let Some(pick) = &mut p.rotated_start {
                            pick.anchor.normal = n;
                        }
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

#[cfg(test)]
mod tests {
    use super::DrawingPlane;
    use eframe::egui::{self, Event, InputState, Key, Modifiers, PointerButton, Pos2, pos2, vec2};

    fn frame(time: f64, modifiers: Modifiers, events: Vec<Event>) -> InputState {
        let mut input = InputState::default();
        input.time = time;
        input.focused = true;
        input.modifiers = modifiers;
        input.events = events;
        input
    }

    #[test]
    fn rotated_alt_accepts_a_short_release_once_with_or_without_a_native_press() {
        let mut p = DrawingPlane::default();
        let up = frame(0., Modifiers::NONE, vec![]);
        assert!(p.rotated_alt_tap(&up, true));
        assert!(!p.rotated_alt_tap(&up, false));
        for pressed in [true, false] {
            let moved = |x| Event::PointerMoved(pos2(x, 10.));
            let down = frame(1., Modifiers::ALT, vec![moved(20.)]);
            let up = frame(1.4, Modifiers::NONE, vec![moved(24.)]);
            assert!(!p.rotated_alt_tap(&down, pressed));
            assert!(p.rotated_alt_tap(&up, false));
            assert!(!p.rotated_alt_tap(&up, false));
        }
    }

    #[test]
    fn rotated_alt_hold_motion_and_cancel_do_not_become_a_new_tap() {
        let mut p = DrawingPlane::default();
        let down = frame(0., Modifiers::ALT, vec![Event::PointerMoved(Pos2::ZERO)]);
        let up = frame(0.3, Modifiers::NONE, vec![]);
        assert!(!p.rotated_alt_tap(&down, true));
        assert!(!p.rotated_alt_tap(&frame(0.401, Modifiers::NONE, vec![]), false));
        for events in [
            vec![
                Event::PointerMoved(pos2(3., 3.)),
                Event::PointerMoved(Pos2::ZERO),
            ],
            vec![
                Event::MouseMoved(vec2(3., 0.)),
                Event::MouseMoved(vec2(2., 0.)),
            ],
            vec![],
        ] {
            assert!(!p.rotated_alt_tap(&down, false));
            if events.is_empty() {
                p.cancel_rotated_alt();
            }
            assert!(!p.rotated_alt_tap(&frame(0.1, Modifiers::ALT, events), false));
            assert!(!p.rotated_alt_tap(&frame(0.2, Modifiers::ALT, vec![]), false));
            assert!(!p.rotated_alt_tap(&up, false));
        }
    }

    #[test]
    fn rotated_alt_rejects_shortcuts_pointer_actions_and_focus_changes() {
        let mut p = DrawingPlane::default();
        let down = frame(0., Modifiers::ALT, vec![]);
        for event in [
            Event::PointerButton {
                pos: Pos2::ZERO,
                button: PointerButton::Middle,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., 1.),
                modifiers: Modifiers::ALT,
            },
            Event::Key {
                key: Key::ArrowRight,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::ALT,
            },
            Event::WindowFocused(false),
            Event::PointerGone,
        ] {
            let up = frame(0.1, Modifiers::NONE, vec![event]);
            assert!(!p.rotated_alt_tap(&up, true));
            assert!(!p.rotated_alt_tap(&down, false));
            assert!(!p.rotated_alt_tap(&up, false));
        }
        let mut unfocused = frame(0.1, Modifiers::NONE, vec![]);
        unfocused.focused = false;
        assert!(!p.rotated_alt_tap(&down, false));
        assert!(!p.rotated_alt_tap(&unfocused, false));
        for modifier in [Modifiers::CTRL, Modifiers::SHIFT, Modifiers::COMMAND] {
            let chord = frame(0., Modifiers::ALT | modifier, vec![]);
            assert!(!p.rotated_alt_tap(&chord, true));
            assert!(!p.rotated_alt_tap(&frame(0.1, Modifiers::NONE, vec![]), false));
        }
    }
}
