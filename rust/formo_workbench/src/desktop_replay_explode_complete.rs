// SPDX-License-Identifier: GPL-3.0-or-later
//! A complete loose rectangle remains a geometric pick beside a closed group.
use super::{Context, Event, Key, Modifiers, RawInput, Replay, Value, check, egui, json, key};
use crate::app::Action;

impl Replay {
    pub(super) fn explode_complete_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "explode-complete.fm";
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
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
                .with_file_name(format!("explode-complete-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let mixed = || -> Result<Value, String> {
            let left = recall("left")?;
            let selected = &self.app.selected;
            let child = self
                .app
                .outliner_groups
                .iter()
                .find(|r| r.parent.as_ref().is_some_and(|id| selected.contains(id)))
                .ok_or("missing selected wrapper")?;
            let group = child.parent.as_ref().ok_or("missing group")?;
            // A complete mesh and a closed occurrence can be compacted to IDs.
            check(
                selected.len() == 2
                    && selected.iter().any(|id| left == *id)
                    && left != *group
                    && self.app.edit_path.is_empty()
                    && self.app.enabled(Action::Explode, ctx),
                "original left panel and closed right group",
            )?;
            if let Some(p) = &self.app.part_selection {
                check(
                    p.matches(selected)
                        && p.counts() == [0, 4, 1]
                        && p.parts().any(|r| r.closed() && r.id == *group)
                        && p.parts().any(|r| {
                            !r.closed()
                                && r.whole
                                && left == r.id
                                && r.edges.len() == 4
                                && r.faces.len() == 1
                        }),
                    "a retained geometric pick must cover the full panel",
                )?;
            }
            Ok(json!({"left":left,"group":group,"child":child.id}))
        };
        // Compare each segment independently of mesh order and edge orientation.
        let panels = |left: f32, right: f32| -> Result<(), String> {
            let session = self.app.session.clone().ok_or("missing session")?;
            let drawing = self
                .app
                .native
                .as_ref()
                .ok_or("missing host")?
                .run(crate::native::Job::Refresh(session))
                .map_err(|e| format!("{e:?}"))?;
            let mesh = drawing.mesh.ok_or("missing display mesh")?;
            check(mesh.edges.len() == 8, "eight edges")?;
            for x in [left, right] {
                let v = [[x, 0., 0.], [x + 1., 0., 0.], [x + 1., 1., 0.], [x, 1., 0.]];
                for i in 0..4 {
                    let (a, b) = (v[i], v[(i + 1) % 4]);
                    check(
                        mesh.edges
                            .iter()
                            .any(|e| e.points == [a, b] || e.points == [b, a]),
                        &format!("missing panel segment {a:?} to {b:?} at {n}"),
                    )?;
                }
            }
            Ok(())
        };
        eprintln!(
            "{FILE} {n} selected={:?} parts={:?}",
            self.app.selected,
            self.app
                .part_selection
                .as_ref()
                .map(|p| (p.whole, p.counts()))
        );
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, FILE)?,
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","size":[1,1]},
                    {"op":"rectangle","size":[1,1],"origin":[2,0,0]}
                ]}),
            )?,
            // Left-to-right windows avoid relying on the desktop double-click clock.
            4..=7 | 9..=12 | 42..=45 => {
                let (x, k) = if n < 8 {
                    (2., n - 4)
                } else if n < 13 {
                    (0., n - 9)
                } else {
                    (0., n - 42)
                };
                if k < 2 {
                    self.pointer(raw, [x - 0.125, -0.125, 0.], (k == 1).then_some(true))?;
                } else {
                    self.pointer(raw, [x + 1.125, 1.125, 0.], (k == 3).then_some(false))?;
                }
            }
            8 => {
                check(
                    self.app.selected.len() == 1 && self.app.enabled(Action::MakeGroup, ctx),
                    "right panel only",
                )?;
                key(raw, Key::G, ctrl);
            }
            13..=15 | 46..=48 => {
                let i = if n < 16 { n - 13 } else { n - 46 };
                if i == 0 && n == 13 {
                    remember(
                        "left",
                        json!(self.app.selected.first().ok_or("left panel")?),
                    );
                }
                if i == 0 {
                    check(
                        self.app.selected.len() == 1
                            && self
                                .app
                                .part_selection
                                .as_ref()
                                .is_none_or(|p| p.whole && !p.closed() && p.counts() == [0, 4, 1])
                            && self.app.outliner_groups.iter().any(|row| {
                                row.parent.is_none()
                                    && row.id == self.app.selected[0]
                                    && !self
                                        .app
                                        .outliner_groups
                                        .iter()
                                        .any(|child| child.parent.as_ref() == Some(&row.id))
                            }),
                        "complete left panel",
                    )?;
                }
                self.pointer(
                    raw,
                    [2.5, 0.5, 0.],
                    [None, Some(true), Some(false)][usize::from(i)],
                )?;
                raw.modifiers = ctrl;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = ctrl;
                }
            }
            16 | 49 => {
                panels(0., 2.)?;
                let pick = mixed()?;
                if n == 16 {
                    remember("pick", pick);
                    remember("grouped", self.stored_view_scene()?);
                    capture("mixed");
                } else {
                    check(pick == recall("pick")?, "reselect original mixed pair")?;
                }
                key(raw, Key::G, ctrl | Modifiers::SHIFT);
            }
            17 | 21 | 50 => {
                let pick = recall("pick")?;
                panels(0., 2.)?;
                check(
                    self.app.selected.len() == 1
                        && pick["child"] == self.app.selected[0]
                        && !self.app.local_selection()
                        && self.app.edit_path.is_empty()
                        && self
                            .app
                            .outliner_groups
                            .iter()
                            .all(|r| r.parent.is_none() && pick["group"] != r.id)
                        && self
                            .app
                            .outliner_groups
                            .iter()
                            .any(|r| pick["left"] == r.id)
                        && !self.app.enabled(Action::Explode, ctx),
                    "release and select only the right child",
                )?;
                let scene = self.stored_view_scene()?;
                if n == 17 {
                    remember("flat", scene);
                    capture("released");
                } else if n == 21 {
                    check(scene == recall("flat")?, "redo the original release")?;
                } else {
                    remember("saved", scene);
                    key(raw, Key::S, ctrl);
                }
            }
            18 | 29 | 31 | 40 => key(raw, Key::Z, ctrl),
            19 | 32 => {
                check(
                    self.app.can_redo
                        && mixed()? == recall("pick")?
                        && self.stored_view_scene()? == recall("grouped")?,
                    "restore complete left and closed right picks",
                )?;
                capture(if n == 19 { "undo" } else { "restored" });
            }
            20 => key(raw, Key::Y, ctrl),
            22 | 33 => key(raw, Key::M, plain),

            23..=25 | 34..=36 => {
                let (start, x) = if n < 26 { (23, 2.5) } else { (34, 0.5) };
                if n == start {
                    remember(
                        "base",
                        json!(matches!(self.app.gesture, crate::app::Gesture::Idle)),
                    );
                }
                if recall("base")? == true {
                    self.pointer(
                        raw,
                        [x, 0.5, 0.],
                        [None, Some(true), Some(false)][usize::from(n - start)],
                    )?;
                }
            }
            26 | 37 => raw.events.push(Event::Text("125mm,0,0".into())),
            27 | 38 => key(raw, Key::Enter, plain),
            28 | 39 => {
                panels(if n == 28 { 0. } else { 0.125 }, 2.125)?;
                capture(if n == 28 { "move-right" } else { "move-both" });
                key(raw, Key::Space, plain);
            }
            30 | 41 => {
                panels(0., 2.)?;
                check(
                    self.stored_view_scene()? == recall(if n == 30 { "flat" } else { "grouped" })?,
                    "undo only the verified move",
                )?;
            }
            51 => {}
            52 | 55 => {
                panels(0., 2.)?;
                check(
                    !self.app.dirty && self.stored_view_scene()? == recall("saved")?,
                    "save and reopen the exact released panels",
                )?;
                if n == 55 {
                    capture("reopened");
                }
            }
            53 | 56 => self.app.run(ctx, Action::CloseProject),
            54 | 57 => {
                check(
                    self.app.document_path.as_ref() == Some(&self.path)
                        && self.app.objects.is_empty(),
                    "return to seed",
                )?;
                if n == 54 {
                    self.child_values_cycle(ctx, raw, 46, FILE)?;
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}
