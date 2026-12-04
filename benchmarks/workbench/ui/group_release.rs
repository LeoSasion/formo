//! Real egui press/drag/release sequence appended to the fixed-delta protocol benchmark.
use super::*;
use egui::{Event as Input, PointerButton, Pos2};
use std::sync::atomic::AtomicBool;

pub(crate) static LOADED_PAINT: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
pub(super) struct Release {
    next_event: Option<usize>,
    endpoints: [Pos2; 2],
    released_at: Option<f64>,
    idle_frames: usize,
}

impl Workbench {
    pub(crate) fn trace_release_input(&mut self, ctx: &Context, raw: &mut egui::RawInput) {
        let release = &mut self.trace.release;
        let Some(step) = release.next_event else { return };
        let [from, to] = release.endpoints;
        let button = |pos, pressed| Input::PointerButton {
            pos, button: PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
        };
        raw.focused = true;
        let event = match step {
            0 => Input::PointerMoved(from),
            1 => button(from, true),
            2 => Input::PointerMoved(from.lerp(to, 0.5)),
            3 => Input::PointerMoved(to),
            4 => {
                assert_eq!(self.trace.cmds.len() + 1, self.trace.sent, "formal edit before release");
                release.released_at = Some(now());
                button(to, false)
            }
            _ => unreachable!(),
        };
        raw.events.push(event);
        release.next_event = (step < 4).then_some(step + 1);
        ctx.request_repaint();
    }

    pub(crate) fn trace_release_submit(&mut self, command: &Value) {
        if self.trace.release.released_at.is_some() && command["op"] == "move" {
            let ids = command["ids"].as_array().unwrap();
            assert_eq!(ids.len(), if FIRST_SINGLE_RELEASE { 1 } else { 68 });
            if FIRST_SINGLE_RELEASE {
                assert_eq!(ids[0].as_str(), Some(self.selected[0].as_str()));
            }
            self.trace.submitted_at = Some(now());
            TIMINGS.lock().unwrap().push(json!({
                "sample":self.trace.sent, "stage":"pointer_command", "delta":command["delta"],
            }));
        }
    }

    pub(in crate::app) fn trace_group_release(&mut self, ctx: &Context) -> bool {
        if self.error.is_some() {
            return false;
        }
        if FIRST_SINGLE_RELEASE {
            if !LOADED_PAINT.load(Ordering::Relaxed) {
                ctx.request_repaint();
                return true;
            }
        } else if self.trace.sent < 16 || self.trace.target_counts.last() != Some(&68) {
            return false;
        }
        if self.trace.release.next_event.is_some() {
            ctx.request_repaint();
            return true;
        }
        if let Some(released) = self.trace.release.released_at {
            if self.trace.cmds.len() < self.trace.sent {
                self.trace.release.idle_frames += 1;
                assert!(self.trace.release.idle_frames <= 3, "release did not produce a Move");
                ctx.request_repaint();
                return true;
            }
            record("release_to_ui_ready", released, None);
            self.trace.release.released_at = None;
        }
        if self.trace.sent >= if FIRST_SINGLE_RELEASE { 8 } else { 24 } {
            return false;
        }
        self.set_tool(Tool::Move);
        self.selected = self.objects.iter().filter(|o| o.editable && o.kind=="group" && (!FIRST_SINGLE_RELEASE || o.name=="Canopy"))
            .map(|o| o.id.clone()).collect();
        assert_eq!(self.selected.len(), if FIRST_SINGLE_RELEASE { 1 } else { 68 });
        let a = self.viewport.trace_release_center();
        let b = a + egui::vec2(82.,21.);
        self.trace.release.endpoints = if self.trace.sent % 2 == 0 { [a,b] } else { [b,a] };
        self.trace.release.idle_frames = 0;
        self.trace.release.next_event = Some(0);
        self.trace.sent += 1;
        self.trace.active = true;
        self.trace.target_counts.push(self.selected.len());
        CURRENT.store(self.trace.sent, Ordering::Relaxed);
        ctx.request_repaint();
        true
    }
}
