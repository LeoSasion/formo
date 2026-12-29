// SPDX-License-Identifier: GPL-3.0-or-later
//! Group a face with an explicitly added corner, then move only the reopened group.
use super::{Context, Event, Key, Modifiers, RawInput, Replay, Value, check, egui, json, key};
use crate::app::{
    Action,
    actions::{Dialog, NameTarget},
};

impl Replay {
    pub(super) fn endpoint_group_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "endpoint-group.fm";
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        let capture = |label: &str| {
            let path = self
                .path
                .with_file_name(format!("endpoint-group-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let remember = |name: &str, value: Value| {
            ctx.data_mut(|d| d.insert_temp(id.with(name), value));
        };
        let recall = |name: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(name)))
                .ok_or_else(|| format!("missing {name} at {n}"))
        };
        let picks = || {
            let p = self
                .app
                .part_selection
                .as_ref()
                .ok_or("missing local face")?;
            check(
                p.partial()
                    && p.matches(&self.app.selected)
                    && p.others.is_empty()
                    && p.faces == [0]
                    && p.counts() == [1, 0, 1]
                    && p.vertices[0].1.to_array() == [1., 0., 0.]
                    && self.app.selected_guides.is_empty(),
                "keep the left face and explicit corner on the shared divider",
            )?;
            Ok::<_, String>(json!([p.id, p.faces, p.vertices[0].0]))
        };
        let history = || {
            json!([
                self.app.modeling.revision(),
                self.app.dirty,
                self.app.can_undo,
                self.app.can_redo
            ])
        };
        let grouped = || {
            let scene = recall("grouped")?;
            let shell = &scene["groups"][1];
            check(
                self.app.selected.len() == 1
                    && !self.app.local_selection()
                    && shell["uid"] == self.app.selected[0]
                    && shell["component"] == false,
                "only the new closed group is selected",
            )
        };
        eprintln!(
            "{FILE} {n} parts={:?} selected={:?}",
            self.app.part_selection.as_ref().map(|p| p.counts()),
            self.app.selected
        );
        match n {
            // Two adjacent faces, a disconnected wire in the same owner and two guides.
            0..=6 => self.mixed_preview_cycle(ctx, raw, n, FILE)?,
            7..=9 => {
                if n == 7 {
                    check(
                        self.app
                            .part_selection
                            .as_ref()
                            .is_some_and(|p| p.faces == [0] && p.counts() == [0, 0, 1]),
                        "select just the face",
                    )?;
                }
                self.pointer(raw, [1., 0., 0.], button(n - 7))?;
                raw.modifiers = ctrl;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = ctrl;
                }
            }
            10 => {
                remember("picks", picks()?);
                remember("source", self.stored_view_scene()?);
                remember("history", history());
                key(raw, Key::G, plain);
            }
            11..=13 => {
                check(
                    matches!(
                        self.app.dialog,
                        Some(Dialog::Name {
                            target: NameTarget::LocalComponent { .. },
                            ..
                        })
                    ),
                    "G reviews a local component",
                )?;
                if n == 12 {
                    capture("name");
                } else if n == 13 {
                    key(raw, Key::Escape, plain);
                }
            }
            14 | 17 => {
                check(
                    self.app.dialog.is_none()
                        && picks()? == recall("picks")?
                        && self.stored_view_scene()? == recall("source")?,
                    "cancel and undo restore both picked elements and the entire original scene",
                )?;
                if n == 14 {
                    check(
                        history() == recall("history")?,
                        "cancel must not create history",
                    )?;
                    key(raw, Key::G, ctrl);
                } else {
                    check(self.app.can_redo, "group must be redoable")?;
                    capture("undo");
                }
            }
            15 => {
                let before = recall("source")?;
                let scene = self.stored_view_scene()?;
                let shell = &scene["groups"][1];
                let proto = shell["children"][0]["proto"]
                    .as_u64()
                    .ok_or("missing group member")?;
                let inner = &scene["protos"][proto as usize];
                let loose = &scene["protos"][0];
                let old = &before["protos"][0];
                check(
                    scene["groups"].as_array().is_some_and(|g| g.len() == 2)
                        && shell["children"].as_array().is_some_and(|g| g.len() == 1)
                        && scene["groups"][0]["uid"] == before["groups"][0]["uid"]
                        && scene["guides"] == before["guides"]
                        && loose["edges"].as_array().is_some_and(|e| {
                            e.len() == 8 && (0..8).all(|i| e.contains(&old["edges"][i]))
                        })
                        && loose["faces"] == json!([old["faces"][1]])
                        && inner["faces"] == json!([old["faces"][0]])
                        && inner["edges"].as_array().is_some_and(|e| e.len() == 4),
                    "group only the left face, retain the original edges, neighbor, wire and guides",
                )?;
                remember("grouped", scene);
                grouped()?;
            }
            16 => key(raw, Key::Z, ctrl),
            18 => key(raw, Key::Y, ctrl),
            19 => {
                check(
                    self.stored_view_scene()? == recall("grouped")?,
                    "redo exactly one group",
                )?;
                grouped()?;
                capture("grouped");
            }
            20 => key(raw, Key::S, ctrl),
            21 => {}
            22 | 38 => {
                check(
                    !self.app.dirty && self.stored_view_scene()? == recall("grouped")?,
                    "close only the unchanged saved group",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            23 | 39 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to the empty seed",
            )?,
            24..=26 => self.mixed_preview_cycle(ctx, raw, n + 14, FILE)?,
            27..=29 | 31..=33 => {
                if n == 27 {
                    check(
                        self.stored_view_scene()? == recall("grouped")? && !self.app.dirty,
                        "reopen the saved group",
                    )?;
                }
                self.pointer(raw, [0.5, 0.5, 0.], button((n - 27) % 4))?;
            }
            30 => {
                grouped()?;
                key(raw, Key::M, plain);
            }
            34 => raw.events.push(Event::Text("-1250mm,0,0".into())),
            35 => key(raw, Key::Enter, plain),
            36 => {
                key(raw, Key::Space, plain);
                capture("isolated");
            }
            37 => {
                let old = recall("grouped")?;
                let moved = self.stored_view_scene()?;
                check(
                    moved["groups"][0] == old["groups"][0]
                        && moved["protos"] == old["protos"]
                        && moved["guides"] == old["guides"]
                        && self.app.objects.iter().any(|o| {
                            old["groups"][1]["uid"] == o.id
                                && o.bounds == Some([[-1.25, 0., 0.], [-0.25, 1., 0.]])
                        }),
                    "only the closed group moves after reopening",
                )?;
                key(raw, Key::Z, ctrl);
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}
