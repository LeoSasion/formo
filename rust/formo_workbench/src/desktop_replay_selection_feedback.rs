// SPDX-License-Identifier: GPL-3.0-or-later
//! An unrelated vertex blocks copy and cut. Clear the pick without leaving its scope.
use super::{
    Context, Event, Key, Modifiers, PointerButton, RawInput, Replay, Value, check, egui, json, key,
    preferences::click,
};
use crate::app::Action;

impl Replay {
    pub(super) fn selection_feedback_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "selection-feedback.fm";
        const CLEAR: &str = "qa-context-clear-selection";
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        let capture = |label: &str| {
            let path = self
                .path
                .with_file_name(format!("selection-feedback-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let remember = |label: &str, value: Value| {
            ctx.data_mut(|d| d.insert_temp(id.with(label), value));
        };
        let recall = |label: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(label)))
                .ok_or_else(|| format!("{FILE} {n} missing {label}"))
        };
        let state = || -> Result<Value, String> {
            let scene = self.stored_view_scene()?;
            Ok(json!([
                self.app.modeling.revision(),
                self.app.can_undo,
                self.app.can_redo,
                self.app.dirty,
                self.app.python_console.edit_ids,
                self.app.edit_path,
                scene
            ]))
        };
        let face = |with_vertex: bool| {
            check(
                self.app.selected_guides.is_empty()
                    && self.app.part_selection.as_ref().is_some_and(|p| {
                        p.partial()
                            && p.matches(&self.app.selected)
                            && p.others.is_empty()
                            && p.faces == [0]
                            && p.counts() == [usize::from(with_vertex), 0, 1]
                            && (!with_vertex || p.vertices[0].1.to_array() == [2., 0., 0.])
                    }),
                "left face and only the requested corner of the right face",
            )
        };
        let wire = || {
            let clip = self
                .app
                .current_clip()
                .ok_or("missing original wire clip")?;
            check(
                clip.frozen.is_some() && clip.mesh.len() == 1 && clip.reference[0] < -1.,
                "only the disconnected wire was copied",
            )?;
            Ok::<_, String>(json!([
                clip.session,
                clip.revision,
                clip.reference,
                clip.mesh
            ]))
        };
        let blocked = || {
            face(true)?;
            check(
                json!(self.app.selected) == recall("owner")?
                    && state()? == recall("root")?
                    && self.app.pending_cut.is_none()
                    && self.app.dialog.is_none()
                    && self.app.confirm.is_none()
                    && self.app.error.is_none()
                    && !self.app.paste_pending
                    && !self.app.enabled(Action::Copy, ctx)
                    && !self.app.enabled(Action::Cut, ctx),
                "keep the exact pick and history without opening a deletion review",
            )
        };
        eprintln!(
            "{FILE} {n} depth={} parts={:?} clip={:?}",
            self.app.edit_path.len(),
            self.app.part_selection.as_ref().map(|p| p.counts()),
            self.app.current_clip().map(|c| c.mesh.len())
        );
        match n {
            // Use only the workbench's private clip. Test Cut first so Copy's
            // refusal must actually clear a known previous selection.
            0..=3 => {
                self.mixed_preview_cycle(ctx, raw, n, FILE)?;
                if n == 2 {
                    check(
                        self.app.viewport.standard_view() == Some(crate::viewport::CubeFace::Top),
                        "Ctrl+1 reaches the selection viewport after a document change",
                    )?;
                }
            }
            4..=6 => self.pointer(raw, [-1.6, 0.5, 0.], button(n - 4))?,
            7 => {
                remember("root", state()?);
                key(raw, Key::C, ctrl);
            }
            8..=10 => {
                if n == 8 {
                    remember("wire", wire()?);
                }
                self.mixed_preview_cycle(ctx, raw, n - 4, FILE)?;
            }
            11..=13 => {
                if n == 11 {
                    face(false)?;
                    remember("owner", json!(self.app.selected));
                }
                self.pointer(raw, [2., 0., 0.], button(n - 11))?;
                raw.modifiers = ctrl;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = ctrl;
                }
            }
            14 => {
                blocked()?;
                check(wire()? == recall("wire")?, "keep the seeded wire")?;
                key(raw, Key::X, ctrl);
            }
            15 | 17 => {
                blocked()?;
                let cut = n == 15;
                let (verb, effect) = match (self.app.chinese, cut) {
                    (true, true) => ("剪切", "内部几何剪贴板内容未变。"),
                    (true, false) => ("复制", "已清空内部几何剪贴板。"),
                    (false, true) => ("cut", "the internal geometry clipboard is unchanged."),
                    (false, false) => ("cop", "the internal geometry clipboard was cleared."),
                };
                let (until, message) =
                    self.app.command_notice.as_ref().ok_or("no vertex notice")?;
                let text = message.to_ascii_lowercase();
                check(
                    *until > ctx.input(|i| i.time)
                        && text.contains(if self.app.chinese { "顶点" } else { "vert" })
                        && text.contains(verb)
                        && text.ends_with(effect),
                    &format!(
                        "explain the vertex restriction and clipboard state at {n}: {message}"
                    ),
                )?;
                if cut {
                    check(
                        wire()? == recall("wire")?,
                        "rejected Cut preserves the wire",
                    )?;
                } else {
                    check(
                        self.app.clip.is_none() && !self.app.enabled(Action::Paste, ctx),
                        "rejected Copy clears the old wire",
                    )?;
                }
                capture(if cut { "cut" } else { "copy" });
            }
            16 => key(raw, Key::C, ctrl),
            18..=20 | 35..=37 => {
                let step = if n < 21 { n - 18 } else { n - 35 };
                if step == 0 {
                    ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new(CLEAR)));
                }
                self.pointer(raw, [0.5, 0.5, 0.], button(step))?;
                if let Some(Event::PointerButton { button, .. }) = raw.events.last_mut() {
                    *button = PointerButton::Secondary;
                }
            }
            21 | 38 => {
                if n == 21 {
                    blocked()?;
                } else {
                    face(false)?;
                    check(state()? == recall("group")?, "same open group and member")?;
                }
                check(
                    self.app.enabled(Action::SelectNone, ctx)
                        && ctx
                            .data(|d| d.get_temp::<egui::Pos2>(egui::Id::new(CLEAR)))
                            .is_some(),
                    "Deselect All is available on the current geometry menu",
                )?;
                capture(if n == 21 { "root-menu" } else { "group-menu" });
            }
            22..=24 | 39..=41 => click(ctx, raw, if n < 25 { n - 22 } else { n - 39 }, CLEAR)?,
            25 | 42 => {
                check(
                    self.app.selected.is_empty()
                        && self.app.part_selection.is_none()
                        && !self.app.enabled(Action::SelectNone, ctx)
                        && self.app.dialog.is_none()
                        && self.app.clip.is_none()
                        && state()? == recall(if n == 25 { "root" } else { "group" })?,
                    "clearing the pick does not edit the document, view, history or parent path",
                )?;
                if n == 42 {
                    self.app.run(ctx, Action::LeaveGroup);
                }
            }
            26..=28 | 31..=33 => self.pointer(
                raw,
                [0.5, 0.5, 0.],
                button(if n < 29 { n - 26 } else { n - 31 }),
            )?,
            29 => {
                face(false)?;
                key(raw, Key::G, ctrl);
            }
            30 => {
                check(
                    self.app.selected.len() == 1 && self.app.enabled(Action::EnterGroup, ctx),
                    "group just the picked face",
                )?;
                remember("parent", json!(self.app.selected));
                self.app.run(ctx, Action::EnterGroup);
            }
            34 => {
                face(false)?;
                check(
                    self.app.edit_path.len() == 1
                        && self.app.edit_instances.is_none()
                        && json!(self.app.python_console.edit_ids) == recall("parent")?,
                    "pick a face inside the same ordinary group",
                )?;
                remember("group", state()?);
            }
            43 => {
                check(
                    self.app.edit_path.is_empty(),
                    "leave the group only on request",
                )?;
                key(raw, Key::S, ctrl);
            }
            44 => {}
            45 => {
                check(
                    !self.app.dirty
                        && self.app.document_path.as_ref() == Some(&self.path.with_file_name(FILE)),
                    "only close the saved feedback fixture",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            46 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to the untouched seed",
            )?,
            _ => unreachable!(),
        }
        Ok(())
    }
}
