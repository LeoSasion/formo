// SPDX-License-Identifier: GPL-3.0-or-later
//! Right-click a locked occurrence with a loose edge selected, cancel, then unlock.
use super::{
    Context, Event, Key, Modifiers, PointerButton, RawInput, Replay, Value, check, egui, json, key,
    preferences::click,
};
use crate::app::Action;

impl Replay {
    pub(super) fn unlock_context_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "unlock-context.fm";
        const ITEM: &str = "qa-context-unlock";
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        let remember = |label: &str, data: Value| {
            ctx.data_mut(|d| d.insert_temp(id.with(label), data));
        };
        let recall = |label: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(label)))
                .ok_or_else(|| format!("missing {label} at {n}"))
        };
        let capture = |label: &str| {
            let path = self
                .path
                .with_file_name(format!("unlock-context-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let edge = || -> Result<Value, String> {
            let parts = self.app.part_selection.as_ref().ok_or("missing edge")?;
            check(
                parts.matches(&self.app.selected)
                    && self.app.selected.len() == 1
                    && parts.counts() == [0, 1, 0],
                "preserve only the loose edge",
            )?;
            Ok(json!([parts.split_owners(), self.app.modeling.revision()]))
        };
        let verify = |label: &str| {
            let expected = recall(label)?;
            check(
                self.app.edit_path.is_empty()
                    && self.app.objects.iter().any(|o| {
                        expected["groups"][1]["uid"] == o.id && o.locked == (label == "locked")
                    })
                    && self.stored_view_scene()? == expected,
                &format!("expected {label} at {n}"),
            )
        };
        eprintln!(
            "{FILE} {n} selected={:?} locked={}",
            self.app.selected,
            self.app.objects.iter().filter(|o| o.locked).count()
        );
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, FILE)?,
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","as":"p","name":"Panel","size":[1,1]},
                    {"op":"make_component","target":{"ref":"p"}},
                    {"op":"instance","target":{"ref":"p"},"name":"Peer","origin":[2,0,0]},
                    {"op":"rectangle","size":[1,1],"origin":[4,0,0]}
                ]}),
            )?,
            4..=6 | 9..=11 => {
                self.pointer(raw, [2.5, 0.5, 0.], button(n - if n < 7 { 4 } else { 9 }))?
            }
            7 => {
                let scene = self.stored_view_scene()?;
                let rows = &scene["groups"];
                check(
                    self.app.selected.len() == 1
                        && rows[1]["uid"] == self.app.selected[0]
                        && rows[0]["proto"].is_number()
                        && rows[0]["proto"] == rows[1]["proto"]
                        && rows[1]["xform"][12] == 2.
                        && self.app.enabled(Action::Lock, ctx),
                    "select only the second occurrence",
                )?;
                remember("before", scene);
                self.app.run(ctx, Action::Lock);
            }
            8 => {
                remember("locked", self.stored_view_scene()?);
                verify("locked")?;
                check(
                    self.app.objects.iter().filter(|o| o.locked).count() == 1,
                    "lock only one instance",
                )?;
            }
            12 => {
                check(
                    self.app.selected.is_empty(),
                    "left click cannot select a locked instance",
                )?;
                verify("locked")?;
            }
            13..=15 => self.pointer(raw, [4., 0.5, 0.], button(n - 13))?,
            16 | 22 => {
                if n == 16 {
                    remember("edge", edge()?);
                } else {
                    check(
                        edge()? == recall("edge")?,
                        "cancel restores the exact edge without an edit",
                    )?;
                    verify("locked")?;
                }
                ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new(ITEM)));
            }
            17..=19 | 23..=25 => {
                self.pointer(
                    raw,
                    [2.5, 0.5, 0.],
                    button(n - if n < 20 { 17 } else { 23 }),
                )?;
                if let Some(Event::PointerButton { button, .. }) = raw.events.last_mut() {
                    *button = PointerButton::Secondary;
                }
            }
            20 | 26 | 44 => {}
            21 => {
                check(
                    egui::Popup::is_any_open(ctx)
                        && ctx.data(|d| d.get_temp::<egui::Pos2>(egui::Id::new(ITEM)).is_some()),
                    "right click offers Unlock on the locked occurrence",
                )?;
                key(raw, Key::Escape, plain);
            }
            27..=29 => {
                if n == 27 {
                    capture("menu");
                }
                click(ctx, raw, n - 27, ITEM)?;
            }
            30 => {
                verify("before")?;
                check(
                    self.app.selected.len() == 1
                        && recall("before")?["groups"][1]["uid"] == self.app.selected[0]
                        && self.app.part_selection.is_none(),
                    "select only the unlocked occurrence",
                )?;
                capture("unlocked");
            }
            31 => key(raw, Key::M, plain),
            32..=34 => self.pointer(raw, [2., 0., 0.], button(n - 32))?,
            35 => raw.events.push(Event::Text("125mm,0,0".into())),
            36 => key(raw, Key::Enter, plain),
            37 => key(raw, Key::Space, plain),
            38 => {
                let mut expected = recall("before")?;
                expected["groups"][1]["xform"][12] = json!(2.125);
                remember("moved", expected);
                verify("moved")?;
                capture("moved");
            }
            39 => key(raw, Key::Z, ctrl),
            40..=42 => {
                verify(if n == 41 { "locked" } else { "before" })?;
                key(raw, if n == 40 { Key::Z } else { Key::Y }, ctrl);
            }
            43 => {
                verify("moved")?;
                key(raw, Key::S, ctrl);
            }
            45 | 48 => {
                check(!self.app.dirty, "close only the saved model")?;
                verify("moved")?;
                self.app.run(ctx, Action::CloseProject);
            }
            46 | 49 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to seed",
            )?,
            47 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            _ => unreachable!(),
        }
        Ok(())
    }
}
