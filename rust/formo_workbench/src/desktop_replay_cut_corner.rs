// SPDX-License-Identifier: GPL-3.0-or-later
//! Cut a face with both endpoints of its shared seam explicitly selected.
use super::{
    Context, Event, Key, Modifiers, RawInput, Replay, Value, check, egui, json, key,
    preferences::click,
};
use crate::app::{Action, actions::Dialog};

impl Replay {
    pub(super) fn cut_corner_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "cut-corner.fm";
        const REVIEW: &str = "qa-review-deletion";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let id = egui::Id::new(FILE);
        let capture = |label: &str| {
            let path = self.path.with_file_name(format!("cut-corner-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let remember = |name: &str, value: Value| {
            ctx.data_mut(|d| d.insert_temp(id.with(name), value));
        };
        let recall = |name: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(name)))
                .ok_or_else(|| format!("missing {name} at {n}"))
        };
        let picked = |count: usize| -> Result<Value, String> {
            let p = self
                .app
                .part_selection
                .as_ref()
                .ok_or("missing left panel")?;
            check(
                self.app.edit_path.is_empty()
                    && self.app.selected_guides.is_empty()
                    && p.matches(&self.app.selected)
                    && p.others.is_empty()
                    && p.partial()
                    && p.counts() == [count, 0, 1]
                    && p.faces == [0]
                    && (0..count).all(|i| {
                        p.vertices
                            .iter()
                            .any(|(_, v)| v.to_array() == [1., i as f32, 0.])
                    }),
                "one left face plus only the explicit seam endpoints",
            )?;
            Ok(json!([p.split_owners(), p.grip.anchor.position]))
        };
        let history = || {
            json!([
                self.app.modeling.revision(),
                self.app.can_undo,
                self.app.can_redo,
                self.app.dirty
            ])
        };
        let unchanged = || -> Result<(), String> {
            check(
                self.stored_view_scene()? == recall("before")?
                    && history() == recall("history")?
                    && picked(2)? == recall("pick")?
                    && self.app.pending_cut.is_none()
                    && self.app.current_clip().is_none(),
                "review and cancellation leave the original pick, history and clipboard untouched",
            )
        };
        let clip = || {
            check(
                self.app
                    .current_clip()
                    .is_some_and(|c| c.frozen.is_some() && c.mesh.len() == 4),
                "the internal clipboard has a single four-sided face",
            )
        };
        eprintln!(
            "{FILE} {n} parts={:?} clip={} review={}",
            self.app.part_selection.as_ref().map(|p| p.counts()),
            self.app.current_clip().is_some(),
            matches!(self.app.dialog, Some(Dialog::Remove(_)))
        );
        match n {
            0..=6 => self.mixed_preview_cycle(ctx, raw, n, FILE)?,
            7..=12 => {
                let i = (n - 7) / 3;
                let step = (n - 7) % 3;
                if step == 0 {
                    picked(usize::from(i))?;
                }
                self.pointer(
                    raw,
                    [1., f32::from(i), 0.],
                    [None, Some(true), Some(false)][usize::from(step)],
                )?;
                raw.modifiers = ctrl;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = ctrl;
                }
            }
            13 | 18 => {
                if n == 13 {
                    let scene = self.stored_view_scene()?;
                    check(
                        scene["protos"][0]["edges"]
                            .as_array()
                            .is_some_and(|e| e.len() == 8)
                            && scene["protos"][0]["faces"]
                                .as_array()
                                .is_some_and(|f| f.len() == 2)
                            && scene["guides"].as_array().is_some_and(|g| g.len() == 2),
                        "two adjacent panels, one disconnected wire and two guides",
                    )?;
                    remember("before", scene);
                    remember("history", history());
                    remember("pick", picked(2)?);
                }
                unchanged()?;
                check(
                    self.app.dialog.is_none() && self.app.enabled(Action::Cut, ctx),
                    "enable cut for both selected corners on their own face",
                )?;
                ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new(REVIEW)));
                key(raw, Key::X, ctrl);
            }
            14..=16 | 19..=23 => {
                unchanged()?;
                check(
                    matches!(self.app.dialog, Some(Dialog::Remove(_))),
                    "review before publishing any geometry",
                )?;
                match n {
                    15 => capture("review"),
                    16 => key(raw, Key::Escape, Modifiers::NONE),
                    21..=23 => click(ctx, raw, n - 21, REVIEW)?,
                    _ => {}
                }
            }
            17 => {
                unchanged()?;
                check(
                    self.app.dialog.is_none(),
                    "Escape dismissed the first cut review",
                )?;
                capture("cancel");
            }
            24 | 28 => {
                let before = recall("before")?;
                let scene = self.stored_view_scene()?;
                let old = &before["protos"][0];
                let mesh = &scene["protos"][0];
                check(
                    self.app.dialog.is_none()
                        && self.app.selected.is_empty()
                        && self.app.part_selection.is_none()
                        && self.app.can_paste_in_place()
                        && scene["groups"].as_array().is_some_and(|g| g.len() == 1)
                        && scene["groups"][0]["uid"] == before["groups"][0]["uid"]
                        && scene["guides"] == before["guides"]
                        && mesh["edges"] == old["edges"]
                        && mesh["faces"] == json!([old["faces"][1]]),
                    "only the left face leaves, with every rim, neighbor, wire and guide in place",
                )?;
                clip()?;
                if n == 24 {
                    remember("cut", scene);
                    capture("cut");
                } else {
                    check(scene == recall("cut")?, "redo the reviewed cut")?;
                }
            }
            25 | 31 => key(raw, Key::Z, ctrl),
            26 => {
                check(
                    self.app.can_redo
                        && self.stored_view_scene()? == recall("before")?
                        && picked(2)? == recall("pick")?,
                    "one undo restores the original face, both explicit corner rows and the grip anchor",
                )?;
                clip()?;
                capture("undo");
            }
            27 | 33 => key(raw, Key::Y, ctrl),
            29 => key(raw, Key::V, ctrl | Modifiers::ALT),
            30 => {
                let scene = self.stored_view_scene()?;
                let before = recall("before")?;
                let old = &before["protos"][0];
                let mesh = &scene["protos"][0];
                let edges = mesh["edges"].as_array().ok_or("missing edges")?;
                let faces = mesh["faces"].as_array().ok_or("missing faces")?;
                check(
                    !self.app.paste_pending
                        && scene["guides"] == before["guides"]
                        && scene["groups"].as_array().is_some_and(|g| g.len() == 1)
                        && edges.len() == 8
                        && (0..8).all(|i| edges.contains(&old["edges"][i]))
                        && faces.len() == 2
                        && (0..2).all(|i| faces.contains(&old["faces"][i])),
                    "paste in place restores both panels without duplicating the seam",
                )?;
                remember("pasted", scene);
                capture("pasted");
            }
            32 => check(
                self.stored_view_scene()? == recall("cut")?,
                "undo the paste independently",
            )?,
            34 => {
                check(
                    self.stored_view_scene()? == recall("pasted")?,
                    "redo only the paste",
                )?;
                key(raw, Key::S, ctrl);
            }
            35 => {}
            36 | 39 => {
                check(
                    !self.app.dirty && self.stored_view_scene()? == recall("pasted")?,
                    "save and reopen the verified original-location paste",
                )?;
                if n == 39 {
                    check(
                        self.app.current_clip().is_none(),
                        "no stale cut after reopen",
                    )?;
                    capture("reopened");
                }
            }
            37 | 40 => self.app.run(ctx, Action::CloseProject),
            38 | 41 => {
                check(
                    self.app.document_path.as_ref() == Some(&self.path)
                        && self.app.objects.is_empty()
                        && self.app.current_clip().is_none(),
                    "return to the empty seed",
                )?;
                if n == 38 {
                    self.mixed_preview_cycle(ctx, raw, 38, FILE)?;
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}
