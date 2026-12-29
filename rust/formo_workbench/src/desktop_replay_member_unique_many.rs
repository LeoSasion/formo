// SPDX-License-Identifier: GPL-3.0-or-later
//! Fork two siblings in model order even when the third is picked first.
use super::{
    Context, Event, Key, Modifiers, PointerButton, RawInput, Replay, Value, check, egui, json, key,
    preferences::click,
};
use crate::app::Action;

fn verify(before: &Value, scene: &Value, moved: bool) -> Result<(), String> {
    let rows = scene["groups"][1]["children"]
        .as_array()
        .ok_or("missing members")?;
    let outside = &scene["groups"][0]["proto"];
    check(
        rows.len() == 3
            && rows[0]["proto"] == *outside
            && rows[1]["proto"] != *outside
            && rows[2]["proto"] != *outside
            && rows[1]["proto"] != rows[2]["proto"],
        "two private definitions and two remaining instances of the original",
    )?;
    let mut expected = before["groups"].clone();
    let index = before["groups"][0]["proto"]
        .as_u64()
        .ok_or("original definition")?;
    let mesh = before["protos"]
        .get(index as usize)
        .ok_or("original panel")?;
    for (i, row) in rows.iter().enumerate() {
        let next = row["proto"].as_u64().ok_or("missing panel index")?;
        check(
            scene["protos"].get(next as usize) == Some(mesh),
            "keep every panel unchanged",
        )?;
        if i != 0 {
            let target = &mut expected[1]["children"][i];
            target["proto"] = row["proto"].clone();
            target["name"] = json!(format!("Panel #{}", i + 1));
            if moved {
                let x = target["xform"][12].as_f64().ok_or("panel placement")?;
                target["xform"][12] = json!(x + 0.125);
            }
        }
    }
    check(
        scene["groups"] == expected,
        "name in model order, preserve all identities and move only the selected siblings",
    )
}

impl Replay {
    pub(super) fn member_unique_many_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "member-unique-many.fm";
        const ITEM: &str = "qa-context-unique";
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        let remember = |label: &str, value: Value| {
            ctx.data_mut(|d| d.insert_temp(id.with(label), value));
        };
        let recall = |label: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(label)))
                .ok_or_else(|| format!("missing {label} at {n}"))
        };
        let capture = |label: &str| {
            let path = self
                .path
                .with_file_name(format!("member-unique-many-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let selected = |scene: &Value| {
            let group = &scene["groups"][1];
            check(
                self.app.edit_path.len() == 1
                    && self.app.python_console.edit_ids.len() == 1
                    && group["uid"] == self.app.python_console.edit_ids[0]
                    && self.app.objects.len() == 3
                    && !self.app.local_selection()
                    && self.app.selected.len() == 2
                    && self.app.editable_child_selection(2)
                    && [1_usize, 2].into_iter().all(|i| {
                        self.app
                            .selected
                            .iter()
                            .any(|uid| group["children"][i]["uid"].as_str() == Some(uid.as_str()))
                    }),
                "exactly the second and third closed siblings in their ordinary group",
            )
        };
        eprintln!(
            "{FILE} {n} depth={} selected={:?}",
            self.app.edit_path.len(),
            self.app.selected
        );
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, FILE)?,
            // Reuse just the fixture step. This run has its own project path.
            1 => self.member_unique_cycle(ctx, raw, 1)?,
            4..=6 => self.pointer(raw, [2.5, 0.5, 0.], button(n - 4))?,
            7 => self.app.run(ctx, Action::EnterGroup),
            8..=10 => self.pointer(raw, [6.5, 0.5, 0.], button(n - 8))?,
            11..=13 | 15..=17 => {
                if n == 11 {
                    let scene = self.stored_view_scene()?;
                    let rows = scene["groups"][1]["children"].as_array().ok_or("Room")?;
                    check(
                        rows.len() == 3
                            && self.app.selected.len() == 1
                            && rows[2]["uid"] == self.app.selected[0]
                            && rows.iter().all(|r| {
                                r["name"] == "Panel" && r["proto"] == scene["groups"][0]["proto"]
                            }),
                        "pick the last of three shared members first",
                    )?;
                    remember("before", scene);
                }
                let add = n < 14;
                self.pointer(
                    raw,
                    [4.5, 0.5, 0.],
                    button(if add { n - 11 } else { n - 15 }),
                )?;
                if add {
                    raw.modifiers = ctrl;
                }
                if let Some(Event::PointerButton {
                    button, modifiers, ..
                }) = raw.events.last_mut()
                {
                    if add {
                        *modifiers = ctrl;
                    } else {
                        *button = PointerButton::Secondary;
                    }
                }
            }
            14 | 18 | 24 => {
                let scene = self.stored_view_scene()?;
                selected(&scene)?;
                check(
                    scene == recall("before")? && self.app.enabled(Action::MakeUnique, ctx),
                    "one action available for the entire pair before the edit and after undo",
                )?;
                if n == 14 {
                    ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new(ITEM)));
                } else {
                    check(
                        n != 24 || self.app.can_redo,
                        "one undo for both occurrences",
                    )?;
                    capture(if n == 18 { "menu" } else { "undo" });
                }
            }
            19..=21 => click(ctx, raw, n - 19, ITEM)?,
            22 | 26 => {
                let scene = self.stored_view_scene()?;
                selected(&scene)?;
                verify(&recall("before")?, &scene, false)?;
                check(
                    !self.app.enabled(Action::MakeUnique, ctx),
                    "both instances are now private",
                )?;
                if n == 22 {
                    remember("fork", scene);
                } else {
                    check(
                        scene == recall("fork")?,
                        "redo restores the exact same sibling identities",
                    )?;
                    capture("redo");
                }
            }
            23 => key(raw, Key::Z, ctrl),
            25 => key(raw, Key::Y, ctrl),
            27 => key(raw, Key::M, Modifiers::NONE),
            28..=30 => self.pointer(raw, [4., 0., 0.], button(n - 28))?,
            31 => raw.events.push(Event::Text("125mm,0,0".into())),
            32 => key(raw, Key::Enter, Modifiers::NONE),
            33 => key(raw, Key::Space, Modifiers::NONE),
            34 => {
                verify(&recall("before")?, &self.stored_view_scene()?, true)?;
                capture("moved");
            }
            35 => self.app.run(ctx, Action::LeaveGroup),
            36 => {
                let scene = self.stored_view_scene()?;
                check(
                    self.app.edit_path.is_empty() && self.app.dirty,
                    "save the changed root",
                )?;
                verify(&recall("before")?, &scene, true)?;
                remember("saved", scene);
                key(raw, Key::S, ctrl);
            }
            37 => {}
            38 | 42 => {
                check(
                    !self.app.dirty && self.stored_view_scene()? == recall("saved")?,
                    "close only the saved project",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            39 | 43 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to the empty seed",
            )?,
            40 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            41 => {
                let scene = self.stored_view_scene()?;
                check(
                    self.app.selected.is_empty()
                        && self.app.edit_path.is_empty()
                        && scene == recall("saved")?,
                    "reopen the exact saved scene",
                )?;
                verify(&recall("before")?, &scene, true)?;
                capture("reopened");
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}
