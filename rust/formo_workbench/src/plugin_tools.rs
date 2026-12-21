// SPDX-License-Identifier: GPL-3.0-or-later
//! Public Rust tools on the desktop. Only the UI thread can forward a
//! confirmed request, after rechecking the displayed document and revision.
use super::{model_reply, plugins};
use crate::{
    app::{Tool, Workbench},
    viewport::{ToolProjection, ViewportResponse},
};
use eframe::egui::{self, Context, Key};
use formo_api::{Failure, Request, Target};
use formo_core::model::RequestControl;
use formo_plugin_host::{
    Cancellation, Feedback, Modifiers, Pick, PickKind, Pointer, PointerPhase, ToolContext,
    ToolEvent, ToolStep,
};
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Launch {
    tool: String,
    base: String,
    #[serde(default = "empty_options")]
    options: Value,
    #[serde(default)]
    providers: Vec<formo_plugin_host::ProviderBinding>,
}

fn empty_options() -> Value {
    serde_json::json!({})
}

enum Frame {
    Preview(Feedback, bool, bool),
    Submit(Request),
    Cancelled,
}

type Input = (ToolEvent, Option<ToolProjection>);

// The UI owns the pending move. No worker lock, wakeup or extra channel is
// needed: a preview acknowledges one input and releases the newest sample.
#[derive(Default)]
struct Motion {
    enabled: bool,
    outstanding: usize,
    latest: Option<Input>,
}

fn replaceable(event: &ToolEvent) -> Option<Modifiers> {
    match event {
        ToolEvent::Pointer {
            phase: PointerPhase::Move,
            sample,
        } if sample.handle.is_none() && sample.point.is_some() => Some(sample.modifiers),
        _ => None,
    }
}

// After the guest returns Submit the preview and event queue are gone,
// but the host may still be waiting for a backup or staging a transaction.
pub(super) struct Pending {
    control: Arc<RequestControl>,
    context: ToolContext,
}

impl Pending {
    fn new(context: ToolContext) -> Self {
        Self {
            control: Arc::default(),
            context,
        }
    }

    fn interrupt(
        &self,
        ctx: &Context,
        blocked: bool,
        doc: Option<&str>,
        revision: Option<&str>,
        path: &[String],
    ) {
        if blocked
            || Some(self.context.document_id.as_str()) != doc
            || Some(self.context.revision.as_str()) != revision
            || self.context.path != path
            || interrupted(ctx)
            || ctx.input(|i| i.key_pressed(Key::Escape))
        {
            self.control.cancel();
        }
    }

    pub(super) fn cancelled(&self) -> bool {
        self.control.is_cancelled()
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.control.cancel();
    }
}

pub(super) struct Interaction {
    stop: Cancellation,
    name: String,
    writable: Option<bool>,
    context: ToolContext,
    providers: Vec<String>,
    events: SyncSender<Input>,
    keys: FrameKeys,
    motion: Motion,
    replies: Receiver<Result<Frame, Failure>>,
    feedback: Feedback,
    previous: Option<Pointer>,
    previous_projection: Option<ToolProjection>,
}

impl Drop for Interaction {
    fn drop(&mut self) {
        // A queued Deactivate cannot interrupt an in-flight guest or get
        // through a full input channel. Invalidate the worker independently.
        self.stop.cancel();
    }
}

impl Interaction {
    pub(super) fn command(&self) -> &str {
        &self.name
    }

    fn start(ctx: &Context, context: ToolContext, launch: Launch) -> Result<Self, Failure> {
        if launch.base != context.revision {
            return Err(Failure::new(
                "conflict",
                "The displayed model changed. Activate this tool again.",
            ));
        }
        if launch.providers.len() > formo_plugin_host::MAX_PROVIDERS {
            return Err(Failure::new(
                "limit",
                "Activate at most four pointer providers.",
            ));
        }
        let providers = launch.providers.iter().map(|b| b.name.clone()).collect();
        let (events, inbox) = mpsc::sync_channel::<Input>(32);
        let (outbox, replies) = mpsc::sync_channel(32);
        let name = launch.tool.clone();
        let ctx = ctx.clone();
        let origin = context.clone();
        let stop = Cancellation::default();
        let cancel = stop.clone();
        std::thread::spawn(move || {
            let send = |event| {
                let delivered = outbox.send(event).is_ok();
                ctx.request_repaint();
                delivered
            };
            let run = || -> Result<(), Failure> {
                cancel.check()?;
                let (registry, writable) = plugins::registry()?;
                let check = || {
                    cancel.check()?;
                    plugins::check_grant(writable)
                };
                let mut tool = registry.activate_tool_checked(
                    &launch.tool,
                    origin.clone(),
                    launch.options,
                    writable,
                    launch.providers,
                    &check,
                )?;
                let coalesce = tool.coalesces_moves();
                while send(Ok(Frame::Preview(
                    tool.feedback().clone(),
                    writable,
                    coalesce,
                ))) {
                    let Ok((event, projection)) = inbox.recv() else {
                        break;
                    };
                    let current = plugins::registry()?.1;
                    let step = match projection {
                        Some(frame) => tool
                            .event_projected(&origin, event, current, |point| frame.project(point)),
                        None => tool.event(&origin, event, current),
                    }?;
                    match step {
                        ToolStep::Preview => {}
                        ToolStep::Cancelled => {
                            send(Ok(Frame::Cancelled));
                            break;
                        }
                        ToolStep::Submit { request, .. } => {
                            send(Ok(Frame::Submit(request)));
                            break;
                        }
                    }
                }
                Ok(())
            };
            if let Err(error) = run() {
                send(Err(error));
            }
        });
        Ok(Self {
            stop,
            name,
            providers,
            previous_projection: None,
            writable: None,
            context,
            events,
            motion: Motion::default(),
            keys: Vec::new(),
            replies,
            feedback: Feedback::default(),
            previous: None,
        })
    }

    fn matches(&self, doc: Option<&str>, revision: Option<&str>, path: &[String]) -> bool {
        Some(self.context.document_id.as_str()) == doc
            && Some(self.context.revision.as_str()) == revision
            && self.context.path == path
            && self
                .writable
                .is_none_or(|write| plugins::available(&self.name, write, &self.providers))
    }

    fn input(&mut self, event: ToolEvent) -> bool {
        self.input_at(event, None)
    }

    fn input_at(&mut self, event: ToolEvent, projection: Option<ToolProjection>) -> bool {
        let projection = projection.filter(|_| !self.providers.is_empty());
        // A stationary pointer must not start an endless repaint/guest loop.
        if let ToolEvent::Pointer { phase, sample } = &event {
            if *phase == PointerPhase::Move
                && self.previous.as_ref() == Some(sample)
                && self.previous_projection == projection
            {
                return true;
            }
            self.previous = Some(*sample.clone());
            self.previous_projection = projection;
        }
        if self.motion.enabled && self.motion.outstanding != 0 {
            let replace = replaceable(&event);
            if let Some((previous, _)) = &self.motion.latest
                && replaceable(previous) != replace
                && !self.flush_motion()
            {
                return false;
            }
            if replace.is_some() {
                // Keep the sample and its exact projection together. A
                // modifier change, missing point, handle or discrete input
                // must observe the last position from the previous run.
                self.motion.latest = Some((event, projection));
                return true;
            }
        }
        self.deliver((event, projection))
    }

    fn flush_motion(&mut self) -> bool {
        self.motion
            .latest
            .take()
            .is_none_or(|packet| self.deliver(packet))
    }

    fn deliver(&mut self, packet: Input) -> bool {
        // A completed worker may close its input before the UI receives the
        // result. A trailing key-up must not discard the pending submission.
        match self.events.try_send(packet) {
            Ok(()) => {
                self.motion.outstanding += 1;
                true
            }
            Err(mpsc::TrySendError::Disconnected(_)) => true,
            Err(mpsc::TrySendError::Full(_)) => false,
        }
    }

    fn preview(&mut self, feedback: Feedback, write: bool, coalesce: bool) -> Result<(), Failure> {
        // Only the initial activation preview has no matching input.
        if self.writable.is_some() {
            self.motion.outstanding = self
                .motion
                .outstanding
                .checked_sub(1)
                .ok_or_else(|| Failure::new("tool_queue", "Unexpected tool preview."))?;
        }
        self.writable = Some(write);
        self.feedback = feedback;
        self.motion.enabled = coalesce;
        if self.motion.outstanding == 0 && !self.flush_motion() {
            return Err(Failure::new("tool_queue", "Tool input was interrupted."));
        }
        Ok(())
    }

    fn poll(&mut self, ctx: &Context) -> Result<Option<Request>, Failure> {
        if interrupted(ctx) {
            return Err(Failure::new("tool_cancelled", ""));
        }
        loop {
            match self.replies.try_recv() {
                Ok(Ok(Frame::Preview(feedback, write, coalesce))) => {
                    self.preview(feedback, write, coalesce)?;
                }
                Ok(Ok(Frame::Submit(request))) => return Ok(Some(request)),
                Ok(Ok(Frame::Cancelled)) => return Err(Failure::new("tool_cancelled", "")),
                Ok(Err(error)) => return Err(error),
                Err(TryRecvError::Empty) => return Ok(None),
                Err(TryRecvError::Disconnected) => {
                    return Err(Failure::new("tool_closed", "Tool disconnected."));
                }
            }
        }
    }
}

// A focus loss followed by a focus gain within a single frame must
// still discard any confirmation queued before the interruption.
fn interrupted(ctx: &Context) -> bool {
    ctx.input(|i| {
        !i.focused
            || i.viewport().close_requested()
            || i.events
                .iter()
                .any(|event| matches!(event, egui::Event::WindowFocused(false)))
    })
}

fn modifiers(m: egui::Modifiers) -> Modifiers {
    Modifiers {
        ctrl: m.ctrl,
        shift: m.shift,
        alt: m.alt,
        command: m.command,
    }
}

fn key_event(event: &egui::Event) -> Option<ToolEvent> {
    match event {
        egui::Event::Key {
            key: Key::Escape,
            pressed: true,
            ..
        } => Some(ToolEvent::Cancel),
        egui::Event::Key {
            key: Key::Enter,
            pressed: true,
            repeat: false,
            ..
        } => Some(ToolEvent::Confirm),
        egui::Event::Key {
            key,
            pressed,
            modifiers: m,
            repeat,
            ..
        } if !repeat || *key == Key::Backspace => Some(ToolEvent::Key {
            key: key.name().to_owned(),
            pressed: *pressed,
            modifiers: modifiers(*m),
        }),
        egui::Event::Text(text) if text.len() <= 256 => {
            Some(ToolEvent::Text { text: text.clone() })
        }
        _ => None,
    }
}

fn resolve(pick: &mut Pick, path: &[String]) {
    if pick.kind != PickKind::Group {
        return;
    }
    pick.target = Some(match path.split_first() {
        None => Target::Id {
            id: pick.key.clone(),
        },
        Some((root, tail)) => Target::Member {
            root_id: root.clone(),
            path: tail.iter().cloned().chain([pick.key.clone()]).collect(),
        },
    });
}

type FrameKeys = Vec<(usize, ToolEvent)>;

// Bound the work before picking or dispatching any part of a frame. Keep
// Escape terminal even when Enter has already arrived in the same frame.
fn frame_keys(ctx: &Context, keyboard: bool) -> Option<FrameKeys> {
    ctx.input(|i| {
        let mut keys = Vec::new();
        let mut positions = 0;
        for event in &i.events {
            if crate::viewport::raw_pointer(event).is_some() {
                positions += 1;
            } else if keyboard && let Some(key) = key_event(event) {
                if matches!(key, ToolEvent::Cancel) {
                    return None;
                }
                keys.push((positions, key));
            }
            if positions + keys.len() > 256 {
                return None;
            }
        }
        Some(keys)
    })
}

fn pointer_events(
    keys: FrameKeys,
    response: ViewportResponse,
    path: &[String],
    mut send: impl FnMut(ToolEvent),
) {
    let mut keys = keys.into_iter().peekable();
    let clicked = response
        .clicked
        .then(|| {
            response
                .plugin_pointers
                .iter()
                .rev()
                .find(|item| item.phase == PointerPhase::Release)
                .map(|item| item.ordinal)
        })
        .flatten();
    for item in response.plugin_pointers {
        while let Some((_, key)) = keys.next_if(|(before, _)| *before <= item.ordinal) {
            send(key);
        }
        let mut sample = item.pointer;
        if let Some(pick) = sample.hit.as_mut() {
            resolve(pick, path);
        }
        if let Some(pick) = sample.point.as_mut().and_then(|p| p.source.as_mut()) {
            resolve(pick, path);
        }
        sample.modifiers = modifiers(item.modifiers);
        if Some(item.ordinal) == clicked {
            send(ToolEvent::pointer(item.phase, sample.clone()));
            send(ToolEvent::pointer(PointerPhase::Click, sample));
        } else {
            send(ToolEvent::pointer(item.phase, sample));
        }
    }
    for (_, key) in keys {
        send(key);
    }
}

impl Workbench {
    pub(super) fn start_plugin_tool(&mut self, ctx: &Context, body: Value) {
        let start = || {
            let invalid = || {
                Failure::new(
                    "plugin_tool",
                    "Open a model and supply a registered tool and its options.",
                )
            };
            let launch: Launch = serde_json::from_value(body).map_err(|_| invalid())?;
            let context = ToolContext {
                document_id: self.modeling.document_id().ok_or_else(invalid)?.to_owned(),
                revision: self.modeling.revision().ok_or_else(invalid)?.to_owned(),
                path: self.python_console.edit_ids.clone(),
            };
            if self.edit_path.len() != context.path.len() {
                return Err(invalid());
            }
            Interaction::start(ctx, context, launch)
        };
        match start() {
            Ok(tool) => {
                self.set_tool(Tool::GuidePoint);
                self.python_console.open = false;
                self.python_console.tool = Some(tool);
            }
            Err(e) => self.python_console.current.push(e.message),
        }
    }

    pub(in crate::app) fn plugin_tool_active(&self) -> bool {
        self.python_console.tool.is_some()
    }

    #[cfg(all(feature = "qa-benchmark", feature = "standalone"))]
    pub(in crate::app) fn replay_pending_tool(&self) -> Option<bool> {
        self.python_console
            .pending_tool
            .as_ref()
            .map(Pending::cancelled)
    }

    #[cfg(all(feature = "qa-benchmark", feature = "standalone"))]
    pub(in crate::app) fn replay_plugin_feedback(&self) -> Option<&Feedback> {
        let tool = self.python_console.tool.as_ref()?;
        tool.writable.map(|_| &tool.feedback)
    }

    pub(in crate::app) fn end_plugin_tool(&mut self) {
        if let Some(pending) = &self.python_console.pending_tool {
            pending.control.cancel();
        }
        if let Some(tool) = self.python_console.tool.take() {
            let _ = tool.events.try_send((ToolEvent::Deactivate, None));
        }
    }

    pub(in crate::app) fn plugin_snapshot(&mut self, path: Vec<String>, replaced: bool) {
        if replaced || !path.is_empty() {
            self.python_console.watches.release();
        }
        self.python_console.edit_ids = path;
        if self.plugin_tool_active() && (replaced || !self.tool_current()) {
            self.set_tool(Tool::Select);
        }
    }

    fn tool_current(&self) -> bool {
        self.python_console.tool.as_ref().is_some_and(|tool| {
            tool.matches(
                self.modeling.document_id(),
                self.modeling.revision(),
                &self.python_console.edit_ids,
            )
        })
    }

    fn send_plugin_input(&mut self, event: ToolEvent) {
        let ending = matches!(event, ToolEvent::Cancel);
        if let Some(tool) = self.python_console.tool.as_mut() {
            if ending {
                let _ = tool.events.try_send((ToolEvent::Cancel, None));
                self.set_tool(Tool::Select);
            } else if !tool.input(event) {
                self.set_tool(Tool::Select);
                self.error = Some("Tool input interrupted. Activate the tool again.".into());
            }
        }
    }

    fn tool_blocked(&self) -> bool {
        self.closing
            || self.confirm.is_some()
            || self.document_modal()
            || self.delivery.modal()
            || self.dialog.is_some()
            || self.tools_open
    }

    fn tool_interrupted(&self, ctx: &Context) -> bool {
        self.busy || self.tool_blocked() || interrupted(ctx) || !self.tool_current()
    }

    pub(in crate::app) fn plugin_keyboard(&mut self, ctx: &Context, editing_text: bool) -> bool {
        if !self.plugin_tool_active() {
            return false;
        }
        if self.tool_interrupted(ctx) {
            self.set_tool(Tool::Select);
            return false;
        }
        let keyboard = !editing_text && !egui::Popup::is_any_open(ctx);
        if let Some(keys) = frame_keys(ctx, keyboard) {
            self.python_console.tool.as_mut().unwrap().keys = keys;
        } else {
            self.send_plugin_input(ToolEvent::Cancel);
        }
        keyboard
    }

    // If no model pane owned input, preserve keyboard-only interactions
    // (e.g. numeric entry while the pointer is over a side panel).
    pub(in crate::app) fn finish_plugin_input(&mut self, ctx: &Context) {
        if let Some(tool) = self.python_console.tool.as_mut()
            && !tool.keys.is_empty()
        {
            let keys = std::mem::take(&mut tool.keys);
            if self.tool_interrupted(ctx) {
                self.set_tool(Tool::Select);
            } else if !egui::Popup::is_any_open(ctx) {
                for (_, key) in keys {
                    self.send_plugin_input(key);
                }
            }
        }
    }

    pub(in crate::app) fn plugin_overlay(
        &self,
        ui: &egui::Ui,
        mut response: ViewportResponse,
        active: bool,
    ) -> ViewportResponse {
        if let Some(tool) = &self.python_console.tool {
            self.viewport.paint_plugin(
                ui.painter(),
                &tool.feedback,
                active,
                &mut response.plugin_pointers,
            );
        }
        response
    }

    pub(in crate::app) fn plugin_pointer(&mut self, ctx: &Context, response: ViewportResponse) {
        if self.tool_interrupted(ctx) {
            self.set_tool(Tool::Select);
            return;
        }
        if egui::Popup::is_any_open(ctx) {
            return;
        }
        let path = &self.python_console.edit_ids;
        let Some(tool) = self.python_console.tool.as_mut() else {
            return;
        };
        let mut ok = true;
        let projection = response.plugin_projection;
        pointer_events(std::mem::take(&mut tool.keys), response, path, |event| {
            ok = ok && tool.input_at(event, projection)
        });
        if !ok {
            self.set_tool(Tool::Select);
            self.error = Some("Tool input queue is full. Activate the tool again.".into());
        }
    }

    pub(in crate::app) fn check_pending_tool(&self, ctx: &Context) {
        if let Some(pending) = &self.python_console.pending_tool {
            pending.interrupt(
                ctx,
                self.tool_blocked(),
                self.modeling.document_id(),
                self.modeling.revision(),
                &self.python_console.edit_ids,
            );
        }
    }

    pub(in crate::app) fn poll_plugin_tool(&mut self, ctx: &Context) {
        if !self.plugin_tool_active() {
            return;
        }
        if self.tool_interrupted(ctx) {
            self.set_tool(Tool::Select);
            return;
        }
        let tool = self.python_console.tool.as_mut().unwrap();
        let outcome = tool.poll(ctx);
        if matches!(outcome, Ok(None)) {
            return;
        }
        let name = tool.name.clone();
        let context = tool.context.clone();
        let providers = std::mem::take(&mut tool.providers);
        self.set_tool(Tool::Select);
        let request = match outcome {
            Ok(Some(req)) => req,
            Err(error) if !error.message.is_empty() => {
                self.error = Some(error.message);
                return;
            }
            _ => return,
        };
        let Some(endpoint) = self.model_endpoint() else {
            self.error = Some("The bound document is no longer active.".into());
            return;
        };
        self.begin();
        self.python_console.waiting = true;
        let tx = self.python_console.replies.0.clone();
        let ctx = ctx.clone();
        let pending = Pending::new(context);
        let control = pending.control.clone();
        self.python_console.pending_tool = Some(pending);
        plugins::confirm(endpoint, name, providers, request, control, move |result| {
            if tx.send(result.and_then(model_reply)).is_ok() {
                ctx.request_repaint();
            }
        });
    }
}

#[cfg(test)]
#[path = "plugin_tool_motion_tests.rs"]
mod motion_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewport::{Viewport, ViewportTool};
    use egui::{Event, Pos2, Rect};
    use serde_json::json;
    use std::time::Duration;

    fn key(key: Key, pressed: bool) -> Event {
        Event::Key {
            key,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
            physical_key: None,
        }
    }

    fn frame(
        view: &mut Viewport,
        ctx: &Context,
        raw: Vec<Event>,
        feedback: &Feedback,
    ) -> Vec<ToolEvent> {
        frame_projected(view, ctx, raw, feedback).0
    }

    pub(super) fn frame_projected(
        view: &mut Viewport,
        ctx: &Context,
        raw: Vec<Event>,
        feedback: &Feedback,
    ) -> (Vec<ToolEvent>, Option<ToolProjection>) {
        let mut sent = Vec::new();
        let mut projection = None;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(960., 640.))),
                events: raw,
                ..Default::default()
            },
            |ctx| {
                sent.clear();
                let Some(keys) = frame_keys(ctx, true) else {
                    sent.push(ToolEvent::Cancel);
                    return;
                };
                egui::CentralPanel::default()
                    .frame(egui::Frame::new())
                    .show(ctx, |ui| {
                        let mut response = view.show_selection(ui, &[], ViewportTool::GuidePoint);
                        view.paint_plugin(
                            ui.painter(),
                            feedback,
                            true,
                            &mut response.plugin_pointers,
                        );
                        projection = response.plugin_projection;
                        pointer_events(keys, response, &[], |event| sent.push(event));
                    });
            },
        );
        (sent, projection)
    }

    pub(super) fn input(ctx: &Context) -> (Viewport, Vec<ToolEvent>) {
        let mut view = Viewport::empty(0);
        view.plugin_input = true;
        let feedback = Feedback::default();
        frame(&mut view, ctx, vec![], &feedback);
        let pos = view.tool_pixel([0.; 3]);
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut sequence = frame(&mut view, ctx, vec![Event::PointerMoved(pos)], &feedback);
        sequence.extend(frame(&mut view, ctx, vec![button(true)], &feedback));
        sequence.extend(frame(&mut view, ctx, vec![button(false)], &feedback));
        let clicks: Vec<_> = sequence
            .iter()
            .filter_map(|event| match event {
                ToolEvent::Pointer {
                    phase: PointerPhase::Click,
                    sample,
                } => Some(sample),
                _ => None,
            })
            .collect();
        assert_eq!(clicks.len(), 1);
        assert!(clicks[0].ray.is_some() && clicks[0].hit.is_none());
        let point = clicks[0].point.as_ref().unwrap();
        assert_eq!(point.world, [0.; 3]);
        assert_eq!(point.kind, formo_plugin_host::InferenceKind::Origin);
        (view, sequence)
    }

    #[test]
    fn viewport_distinguishes_handles_snaps_and_picks() {
        let ctx = Context::default();
        let (mut view, _) = input(&ctx);
        let pos = view.tool_pixel([1., 0., 0.]);
        let mut feedback = Feedback::default();
        let h = formo_plugin_host::Handle {
            id: "metric".into(),
            world: [1., 0., 0.],
        };
        feedback.snaps.push(h.clone());
        let movement = |view: &mut Viewport, feedback: &Feedback| {
            let events = frame(view, &ctx, vec![Event::PointerMoved(pos)], feedback);
            let Some(ToolEvent::Pointer { sample, .. }) = events.into_iter().last() else {
                panic!()
            };
            sample
        };
        let sample = movement(&mut view, &feedback);
        let point = sample.point.unwrap();
        assert_eq!(point.world, h.world);
        assert_eq!(point.kind, formo_plugin_host::InferenceKind::Custom);
        assert!(sample.hit.is_none() && sample.handle.is_none());
        feedback.handles.push(h);
        assert_eq!(
            movement(&mut view, &feedback).handle.as_deref(),
            Some("metric")
        );
        let mut picked = Pick {
            key: "wall".into(),
            kind: PickKind::Group,
            target: None,
        };
        resolve(&mut picked, &["root".into(), "parent".into()]);
        assert_eq!(
            picked.target,
            Some(Target::Member {
                root_id: "root".into(),
                path: vec!["parent".into(), "wall".into()]
            })
        );
    }

    #[test]
    fn a_frame_keeps_the_order_of_pointer_motion_text_and_confirmation() {
        let ctx = Context::default();
        let (mut view, _) = input(&ctx);
        let a = view.tool_pixel([0.25, 0., 0.]);
        let b = view.tool_pixel([0., 0.5, 0.]);
        let c = view.tool_pixel([0.7, 0., 0.]);
        let mut feedback = Feedback::default();
        for (id, world) in [
            ("a", [0.25, 0., 0.]),
            ("b", [0., 0.5, 0.]),
            ("c", [0.7, 0., 0.]),
        ] {
            feedback.snaps.push(formo_plugin_host::Handle {
                id: id.into(),
                world,
            });
        }
        let raw = vec![
            Event::PointerMoved(a),
            Event::PointerMoved(b),
            Event::Text("2m".into()),
            key(Key::Enter, true),
            Event::PointerMoved(c),
        ];
        let events = frame(&mut view, &ctx, raw, &feedback);
        let seen: Vec<_> = events
            .into_iter()
            .map(|event| match event {
                ToolEvent::Pointer { sample, .. } => sample.point.unwrap().source.unwrap().key,
                ToolEvent::Text { text } => text,
                ToolEvent::Confirm => "confirm".into(),
                _ => panic!("unexpected event"),
            })
            .collect();
        assert_eq!(seen, ["a", "b", "2m", "confirm", "c"]);
    }

    #[test]
    fn same_frame_click_keeps_the_release_position_and_modifiers() {
        let ctx = Context::default();
        let (mut view, _) = input(&ctx);
        let pos = view.tool_pixel([0.25, 0., 0.]);
        let other = view.tool_pixel([0., 0.5, 0.]);
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::SHIFT,
        };
        let raw = vec![
            button(true),
            Event::Text("3".into()),
            button(false),
            Event::PointerMoved(other),
        ];
        let events = frame(&mut view, &ctx, raw, &Feedback::default());
        let [
            ToolEvent::Pointer {
                phase: PointerPhase::Press,
                sample: press,
            },
            ToolEvent::Text { text },
            ToolEvent::Pointer {
                phase: PointerPhase::Release,
                sample: release,
            },
            ToolEvent::Pointer {
                phase: PointerPhase::Click,
                sample: click,
            },
            ToolEvent::Pointer {
                phase: PointerPhase::Move,
                sample: moved,
            },
        ] = events.as_slice()
        else {
            panic!("{events:?}")
        };
        assert_eq!(text, "3");
        assert_eq!(press, release);
        assert_eq!(release, click);
        assert!(click.modifiers.shift);
        assert_ne!(click.screen, moved.screen);
    }

    #[test]
    fn cancelled_or_oversized_frames_cannot_confirm_a_partial_input() {
        let ctx = Context::default();
        let (mut view, _) = input(&ctx);
        let pos = view.tool_pixel([0.25, 0., 0.]);
        for mut raw in [
            vec![key(Key::Enter, true), key(Key::Escape, true)],
            vec![Event::PointerMoved(pos); 256],
        ] {
            raw.push(Event::Text("2".into()));
            let events = frame(&mut view, &ctx, raw, &Feedback::default());
            assert!(matches!(events.as_slice(), [ToolEvent::Cancel]));
        }
    }

    pub(super) fn isolated(
        capacity: usize,
    ) -> (
        Interaction,
        Receiver<Input>,
        mpsc::Sender<Result<Frame, Failure>>,
    ) {
        let (tx, replies) = mpsc::channel();
        let (events, inbox) = mpsc::sync_channel(capacity);
        let interaction = Interaction {
            stop: Cancellation::default(),
            name: "formo.tools.wall".into(),
            providers: vec![],
            previous_projection: None,
            writable: None,
            context: ToolContext {
                document_id: "a".into(),
                revision: "r".into(),
                path: vec![],
            },
            events,
            motion: Motion::default(),
            keys: Vec::new(),
            replies,
            feedback: Feedback::default(),
            previous: None,
        };
        (interaction, inbox, tx)
    }

    #[test]
    fn a_trailing_key_release_cannot_discard_a_queued_result() {
        let (mut tool, inbox, tx) = isolated(1);
        drop(inbox);
        let request =
            serde_json::from_value(json!({"version":1,"action":"apply","base":"r","steps":[]}))
                .unwrap();
        tx.send(Ok(Frame::Submit(request))).unwrap();
        assert!(tool.input(key_event(&key(Key::Enter, false)).unwrap()));
        let ctx = Context::default();
        let _ = ctx.run(
            egui::RawInput {
                focused: true,
                ..Default::default()
            },
            |_| {},
        );
        assert_eq!(tool.poll(&ctx).unwrap().unwrap().base.as_deref(), Some("r"));
        assert!(tool.poll(&ctx).unwrap().is_none());
        assert!(!tool.matches(Some("a"), Some("changed"), &[]));
    }

    #[test]
    fn a_submitted_tool_remains_cancellable_until_publication() {
        for reason in [
            "escape", "blur", "close", "revision", "tab", "path", "drop", "late",
        ] {
            let ctx = Context::default();
            let mut input = egui::RawInput {
                focused: true,
                ..Default::default()
            };
            if matches!(reason, "escape" | "late") {
                input.events.push(key(Key::Escape, true));
            } else if reason == "blur" {
                input
                    .events
                    .extend([Event::WindowFocused(false), Event::WindowFocused(true)]);
            }
            let pending = Pending::new(ToolContext {
                document_id: "a".into(),
                revision: "r".into(),
                path: vec![],
            });
            let control = pending.control.clone();
            if reason == "late" {
                control.begin_commit().unwrap();
            }
            let _ = ctx.run(input, |ctx| {
                let path: Vec<String> = if reason == "path" {
                    vec!["nested".into()]
                } else {
                    vec![]
                };
                pending.interrupt(
                    ctx,
                    reason == "close",
                    Some(if reason == "tab" { "b" } else { "a" }),
                    Some(if reason == "revision" { "r2" } else { "r" }),
                    &path,
                );
            });
            assert_eq!(
                pending.cancelled(),
                !matches!(reason, "late" | "drop"),
                "{reason}"
            );
            drop(pending);
            assert_eq!(control.is_cancelled(), reason != "late", "{reason}");
        }
    }

    #[test]
    fn focus_loss_and_close_win_over_a_queued_confirmation() {
        for (focused, events, closing) in [
            (false, vec![], false),
            (
                true,
                vec![Event::WindowFocused(false), Event::WindowFocused(true)],
                false,
            ),
            (true, vec![], true),
        ] {
            let ctx = Context::default();
            let mut raw = egui::RawInput {
                focused,
                events,
                ..Default::default()
            };
            if closing {
                raw.viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .events
                    .push(egui::ViewportEvent::Close);
            }
            let _ = ctx.run(raw, |ctx| {
                let (mut tool, inbox, tx) = isolated(1);
                tool.preview(Feedback::default(), true, false).unwrap();
                let request = serde_json::from_value(
                    json!({"version":1,"action":"apply","base":"r","steps":[]}),
                )
                .unwrap();
                tx.send(Ok(Frame::Submit(request))).unwrap();
                assert!(tool.input(ToolEvent::Confirm));
                assert!(!tool.input(ToolEvent::Deactivate));
                let stop = tool.stop.clone();
                assert!(matches!(tool.poll(ctx),Err(err) if err.code=="tool_cancelled"));
                drop(tool);
                assert!(matches!(stop.check(), Err(e) if e.code == "cancelled"));
                assert!(matches!(inbox.try_recv(), Ok((ToolEvent::Confirm, _))));
            });
        }
    }

    #[test]
    #[ignore = "requires a bound workbench, wall and independent survey plugins"]
    fn live_desktop_grid() {
        let (base, endpoint, call) = plugins::live_tests::desktop_session();
        let list = call(json!({"plugin":"list"}), &base);
        assert_eq!(list["providers"][0]["name"], "formo.survey.grid");
        assert_eq!(list["tools"].as_array().unwrap().len(), 1);
        let read = json!({"version":1,"action":"query","steps":[{"op":"list"}]});
        let empty = call(read.clone(), &base);
        let ctx = Context::default();
        let doc = empty["document_id"].as_str().unwrap();
        let launch = |revision: &str| {
            let context = ToolContext {
                document_id: doc.into(),
                revision: revision.into(),
                path: vec![],
            };
            let body = super::super::model_input(
                r#"{"tool":"formo.tools.wall","options":{"name":"绘制墙体"},"providers":[{"name":"formo.survey.grid","features":["pick","snap"],"options":{"spacing_mm":500}}]}"#,
                Some(revision),
            ).unwrap();
            Interaction::start(&ctx, context, serde_json::from_value(body).unwrap()).unwrap()
        };
        let next = |tool: &mut Interaction| {
            tool.replies
                .recv_timeout(Duration::from_secs(15))
                .unwrap()
                .unwrap()
        };
        let preview = |tool: &mut Interaction| {
            let Frame::Preview(feedback, writable, coalesce) = next(tool) else {
                panic!("expected preview")
            };
            assert!(coalesce);
            tool.preview(feedback, writable, coalesce).unwrap();
        };
        let draw = |tool: &mut Interaction| {
            let (mut view, _) = input(&ctx);
            preview(tool);
            let pos = view.tool_pixel([0.; 3]);
            let click = |pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            for raw in [vec![click(true)], vec![click(false)]] {
                let (events, projection) = frame_projected(&mut view, &ctx, raw, &tool.feedback);
                assert!(projection.is_some());
                for event in events {
                    assert!(tool.input_at(event, projection));
                    preview(tool);
                }
            }
            assert!(tool.feedback.prompt.contains("formo.survey.grid / 0,0"));
            let pixel = view.tool_pixel([0.5, 0.5, 0.]) + egui::vec2(2., -1.);
            let (events, projection) = frame_projected(
                &mut view,
                &ctx,
                vec![Event::PointerMoved(pixel)],
                &tool.feedback,
            );
            assert!(projection.is_some() && !events.is_empty());
            for event in events {
                let ToolEvent::Pointer { sample, .. } = &event else {
                    panic!()
                };
                assert_ne!(sample.point.as_ref().unwrap().world, [0.5, 0.5, 0.]);
                assert!(tool.input_at(event, projection));
                preview(tool);
            }
            assert!(
                tool.feedback.prompt.contains("formo.survey.grid / 1,1"),
                "{}",
                tool.feedback.prompt
            );
            assert_eq!(tool.feedback.segments[0], [[0.; 3], [0.5, 0.5, 0.]]);
            assert!(tool.input(ToolEvent::Confirm));
            let Frame::Submit(req) = next(tool) else {
                panic!()
            };
            req
        };
        let mut current = launch(&base);
        let req = draw(&mut current);
        assert_eq!(call(read.clone(), &base), empty);
        assert!(plugins::permit_tool(&current.name, true, &current.providers).is_ok());
        let made = plugins::live_tests::submit(&endpoint, &current.name, &current.providers, req);
        assert_eq!(made["events"].as_array().unwrap().len(), 1);
        let undo = call(
            json!({"version":1,"action":"undo"}),
            made["revision"].as_str().unwrap(),
        );
        let rev = undo["revision"].as_str().unwrap();
        assert_eq!(call(read.clone(), rev)["results"], empty["results"]);
        let redo = call(json!({"version":1,"action":"redo"}), rev);
        assert_eq!(redo["events"][0]["changes"], made["events"][0]["changes"]);
        let revision = redo["revision"].as_str().unwrap();
        let before = call(read.clone(), revision);
        let mut pending = launch(revision);
        let queued = draw(&mut pending);
        assert!(pending.matches(Some(doc), Some(revision), &[]));
        let unloaded = call(json!({"plugin":"unload","id":"formo.survey"}), revision);
        assert_eq!(unloaded["unloaded"], "formo.survey");
        assert!(!pending.matches(Some(doc), Some(revision), &[]));
        assert!(
            matches!(plugins::permit_tool(&pending.name,true,&pending.providers),Err(e) if e.code=="plugin_unloaded")
        );
        assert!(plugins::permit(&pending.name, true).is_ok());
        assert_eq!(
            plugins::live_tests::submit(&endpoint, &pending.name, &pending.providers, queued)["error"]
                ["code"],
            "plugin_unloaded"
        );
        assert_eq!(call(read, revision), before);
    }

    #[test]
    #[ignore = "started by test_formo_rust_tools with a temporary document"]
    fn live_desktop_tool() {
        let (base, endpoint, call) = plugins::live_tests::desktop_session();
        let read = json!({"version":1,"action":"query","steps":[{"op":"list"}]});
        let empty = call(read.clone(), &base);
        let context = ToolContext {
            document_id: empty["document_id"].as_str().unwrap().into(),
            revision: base.clone(),
            path: vec![],
        };
        let ctx = Context::default();
        let (mut view, click) = input(&ctx);
        let launch = || {
            let body = super::super::model_input(
                r#"{"tool":"formo.tools.wall","options":{"name":"绘制墙体"}}"#,
                Some(&base),
            )
            .unwrap();
            Interaction::start(&ctx, context.clone(), serde_json::from_value(body).unwrap())
                .unwrap()
        };
        let wait = |tool: &mut Interaction| {
            tool.replies
                .recv_timeout(Duration::from_secs(15))
                .unwrap()
                .unwrap()
        };
        let preview = |tool: &mut Interaction| {
            let Frame::Preview(feedback, write, coalesce) = wait(tool) else {
                panic!("expected a non-mutating preview")
            };
            assert!(coalesce);
            tool.preview(feedback, write, coalesce).unwrap();
        };
        let interrupted = launch();
        let handle = interrupted.stop.clone();
        drop(interrupted);
        assert!(matches!(handle.check(), Err(e) if e.code == "cancelled"));
        let mut cancelled = launch();
        preview(&mut cancelled);
        for event in click.iter().cloned() {
            assert!(cancelled.input(event));
            preview(&mut cancelled);
        }
        assert!(cancelled.input(key_event(&key(Key::Escape, true)).unwrap()));
        assert!(matches!(wait(&mut cancelled), Frame::Cancelled));
        assert_eq!(call(read.clone(), &base), empty);

        // A key press delivered in the same frame as motion must use the
        // latest point before the key, never a later one or the prior frame.
        for moved_first in [true, false] {
            let mut attempt = launch();
            preview(&mut attempt);
            for event in click.iter().cloned() {
                assert!(attempt.input(event));
                preview(&mut attempt);
            }
            let mut snaps = Feedback::default();
            for (id, world) in [("x", [1., 0., 0.]), ("y", [0., 1., 0.])] {
                snaps.snaps.push(formo_plugin_host::Handle {
                    id: id.into(),
                    world,
                });
            }
            // Leave the X preview outstanding. Queue the rest in one pass
            // as in the desktop, including the trailing key release.
            let x = view.tool_pixel([1., 0., 0.]);
            let movement = Event::PointerMoved(view.tool_pixel([0., 1., 0.]));
            let mut raw = vec![
                Event::PointerMoved(x),
                Event::Text("2m".into()),
                key(Key::Enter, true),
            ];
            raw.insert(if moved_first { 1 } else { 3 }, movement);
            raw.push(key(Key::Enter, false));
            for event in frame(&mut view, &ctx, raw, &snaps) {
                assert!(attempt.input(event));
            }
            let request = loop {
                match wait(&mut attempt) {
                    Frame::Preview(f, w, c) => attempt.preview(f, w, c).unwrap(),
                    Frame::Submit(request) => break request,
                    Frame::Cancelled => panic!("lost confirmation"),
                }
            };
            let profile = serde_json::to_value(request).unwrap();
            let end = if moved_first {
                [0., 2000.]
            } else {
                [2000., 0.]
            };
            assert_eq!(profile["steps"][0]["vertices"][1], json!(end));
            assert_eq!(call(read.clone(), &base), empty);
        }

        let mut tool = launch();
        preview(&mut tool);
        for event in click {
            assert!(tool.input(event));
            preview(&mut tool);
        }
        let pos = view.tool_pixel([1., 0., 0.]);
        let events = frame(
            &mut view,
            &ctx,
            vec![
                Event::PointerMoved(pos),
                key(Key::X, true),
                Event::Text("3750".into()),
            ],
            &tool.feedback,
        );
        for event in events {
            if matches!(&event,ToolEvent::Pointer{sample,..} if Some(&**sample)==tool.previous.as_ref())
            {
                continue;
            }
            assert!(tool.input(event));
            preview(&mut tool);
        }
        assert_eq!(tool.feedback.segments.len(), 12);
        assert_eq!(tool.feedback.segments[0], [[0., 0., 0.], [3.75, 0., 0.]]);
        assert_eq!(call(read.clone(), &base), empty);
        assert!(tool.input(key_event(&key(Key::Enter, true)).unwrap()));
        let Frame::Submit(request) = wait(&mut tool) else {
            panic!()
        };
        assert_eq!(request.base.as_deref(), Some(&*base));
        let made =
            plugins::live_tests::submit(&endpoint, &tool.name, &tool.providers, request.clone());
        assert!(made["ok"].as_bool().unwrap(), "{:?}", made["error"]["code"]);
        let rev = made["revision"].as_str().unwrap();
        assert_eq!(made["events"].as_array().unwrap().len(), 1);
        let undo = call(json!({"version":1,"action":"undo"}), rev);
        let back = undo["revision"].as_str().unwrap();
        assert_eq!(call(read.clone(), back)["results"], empty["results"]);
        let redo = call(json!({"version":1,"action":"redo"}), back);
        assert_eq!(redo["events"][0]["changes"], made["events"][0]["changes"]);
        let last = redo["revision"].as_str().unwrap();
        let before = call(read.clone(), last);
        let mut fresh = context.clone();
        fresh.revision = last.to_owned();
        let mut pending = Interaction::start(
            &ctx,
            fresh,
            Launch {
                tool: "formo.tools.wall".into(),
                providers: vec![],
                base: last.to_owned(),
                options: json!({}),
            },
        )
        .unwrap();
        preview(&mut pending);
        assert!(pending.matches(Some(&context.document_id), Some(last), &[]));
        assert!(plugins::permit(&pending.name, true).is_ok());
        let revoked = call(json!({"plugin":"revoke_modeling"}), last);
        assert_eq!(revoked["modeling"], false);
        assert!(!pending.matches(Some(&context.document_id), Some(last), &[]));
        assert!(matches!(plugins::permit(&pending.name,true),Err(e) if e.code=="permission"));
        assert!(pending.input(ToolEvent::Confirm));
        assert!(
            matches!(pending.replies.recv_timeout(Duration::from_secs(10)),Ok(Err(e)) if e.code=="permission")
        );
        assert!(plugins::permit(&pending.name, false).is_ok());
        assert_eq!(
            plugins::live_tests::submit(&endpoint, &pending.name, &[], request)["error"]["code"],
            "permission"
        );
        let unloaded = call(json!({"plugin":"unload","id":"formo.tools"}), last);
        assert_eq!(unloaded["unloaded"], "formo.tools");
        assert!(matches!(plugins::permit(&pending.name,false),Err(e) if e.code=="plugin_unloaded"));
        assert_eq!(call(json!({"plugin":"list"}), last)["tools"], json!([]));
        assert_eq!(call(read, last), before);
    }
}
