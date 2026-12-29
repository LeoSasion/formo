// SPDX-License-Identifier: GPL-3.0-or-later
//! An explicit corner blocks release until the same corner is subtracted.
use super::{Context, Event, Key, Modifiers, RawInput, Replay, Value, check, egui, json, key};
use crate::app::Action;

impl Replay {
    pub(super) fn mixed_corner_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<bool, String> {
        const FILE: &str = "mixed-corner.fm";
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        const WAIT: f64 = 0.8;
        let remember =
            |name: &str, data: Value| ctx.data_mut(|d| d.insert_temp(id.with(name), data));
        let recall = |name: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(name)))
                .ok_or_else(|| format!("missing {name} at {n}"))
        };
        let capture = |name: &str| {
            let path = self.path.with_file_name(format!("mixed-corner-{name}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };

        // A second press on the same pixel must be a new pick, even on a fast adapter.
        if n == 20 {
            let now = ctx.input(|i| i.time);
            let started =
                ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(id.with("delay"), || now));
            if now - started < WAIT {
                if now == started {
                    eprintln!("{FILE} {n} wait for an independent subtract click");
                }
                ctx.request_repaint();
                return Ok(false);
            }
            eprintln!("{FILE} {n} waited {:.3}s of UI time", now - started);
        }
        let state = || -> Result<Value, String> {
            Ok(json!([
                self.stored_view_scene()?,
                self.app.modeling.revision(),
                self.app.can_undo,
                self.app.can_redo,
                self.app.dirty
            ]))
        };
        let complete = || -> Result<Value, String> {
            let selected = &self.app.selected;
            let members = self
                .app
                .outliner_groups
                .iter()
                .filter(|row| {
                    row.parent
                        .as_ref()
                        .is_some_and(|owner| selected.contains(owner))
                })
                .map(|row| &row.id)
                .collect::<Vec<_>>();
            check(
                selected.len() == 3
                    && members.len() == 2
                    && self.app.edit_path.is_empty()
                    && self.app.part_selection.as_ref().is_none_or(|p| {
                        p.matches(selected)
                            && p.counts() == [0, 4, 1]
                            && p.parts().filter(|r| r.closed()).count() == 2
                    })
                    && self.app.enabled(Action::Explode, ctx),
                "two closed groups and the whole sheet without an explicit corner",
            )?;
            Ok(json!(members))
        };
        let corner = || -> Result<Value, String> {
            let pick = self
                .app
                .part_selection
                .as_ref()
                .ok_or("missing selected corner")?;
            let sheet = pick
                .parts()
                .find(|r| !r.closed())
                .ok_or("missing loose panel")?;
            check(
                self.app.selected.len() == 3
                    && pick.matches(&self.app.selected)
                    && pick.counts() == [1, 4, 1]
                    && pick.parts().filter(|r| r.closed()).count() == 2
                    && sheet.whole
                    && sheet.vertices.len() == 1
                    && sheet.vertices[0].1.to_array() == [0.; 3]
                    && !self.app.enabled(Action::Explode, ctx)
                    && state()? == recall("original")?,
                "explicit origin blocks both releases and leaves the entire selection and history intact",
            )?;
            Ok(json!([
                self.app.selected,
                sheet.id,
                sheet.vertices[0].0,
                sheet.edges,
                sheet.faces
            ]))
        };
        let released = || -> Result<Value, String> {
            let members = recall("children")?;
            check(
                self.app.objects.len() == 3
                    && self.app.selected.len() == 2
                    && members.as_array().is_some_and(|rows| {
                        rows.iter()
                            .all(|child| self.app.selected.iter().any(|id| *child == *id))
                    })
                    && self
                        .app
                        .outliner_groups
                        .iter()
                        .all(|row| row.parent.is_none())
                    && !self.app.enabled(Action::Explode, ctx),
                "release and select the two children only",
            )?;
            self.stored_view_scene()
        };
        let shot = match n {
            18 => Some("corner"),
            23 => Some("subtracted"),
            24 => Some("released"),
            _ => None,
        };
        if let Some(label) = shot
            && Self::before_shortcut(ctx, id.with(n), || capture(label))
        {
            return Ok(false);
        }
        eprintln!(
            "{FILE} {n} selected={:?} parts={:?}",
            self.app.selected,
            self.app.part_selection.as_ref().map(|p| p.counts())
        );
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, FILE)?,
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","size":[1,1]},
                    {"op":"rectangle","origin":[2,0,0],"size":[1,1]},
                    {"op":"rectangle","origin":[4,0,0],"size":[1,1]}
                ]}),
            )?,
            // Keep the left sheet loose. Window each other sheet independently.
            4..=13 => {
                let x = if n < 9 { 2. } else { 4. };
                match (n - 4) % 5 {
                    k @ (0 | 1) => {
                        self.pointer(raw, [x - 0.125, -0.125, 0.], (k == 1).then_some(true))?
                    }
                    k @ (2 | 3) => {
                        self.pointer(raw, [x + 1.125, 1.125, 0.], (k == 3).then_some(false))?
                    }
                    _ => {
                        check(
                            self.app.selected.len() == 1
                                && self.app.enabled(Action::MakeGroup, ctx),
                            "one full sheet",
                        )?;
                        key(raw, Key::G, ctrl);
                    }
                }
            }
            14 => key(raw, Key::A, ctrl),

            15..=17 | 20..=22 => {
                if n == 15 {
                    check(
                        self.app.part_selection.is_none(),
                        "select all complete owners",
                    )?;
                    remember("children", complete()?);
                    remember("original", state()?);
                }
                let modifiers = if n < 20 {
                    ctrl
                } else {
                    ctrl | Modifiers::SHIFT
                };
                let i = if n < 20 { n - 15 } else { n - 20 };
                self.pointer(
                    raw,
                    [0.; 3],
                    [None, Some(true), Some(false)][usize::from(i)],
                )?;
                raw.modifiers = modifiers;
                if let Some(Event::PointerButton { modifiers: m, .. }) = raw.events.last_mut() {
                    *m = modifiers;
                }
            }
            18 => {
                remember("pick", corner()?);
                key(raw, Key::G, ctrl | Modifiers::SHIFT);
            }
            19 => {
                check(
                    corner()? == recall("pick")?,
                    "disabled shortcut cannot drop the origin or the groups",
                )?;
                capture("blocked");
            }
            23 => {
                check(
                    complete()? == recall("children")? && state()? == recall("original")?,
                    "subtract only the explicit corner",
                )?;
                key(raw, Key::G, ctrl | Modifiers::SHIFT);
            }
            24 => {
                remember("flat", released()?);
                key(raw, Key::Z, ctrl);
            }
            25 => {
                check(
                    complete()? == recall("children")?
                        && self.stored_view_scene()? == recall("original")?[0]
                        && self.app.can_redo,
                    "undo restores the unblocked mixed pick",
                )?;
                key(raw, Key::Y, ctrl);
            }
            26 => {
                check(
                    released()? == recall("flat")?,
                    "redo keeps the companion unselected",
                )?;
                key(raw, Key::S, ctrl);
            }
            27 => {}
            28 | 32 => {
                check(
                    !self.app.dirty && self.stored_view_scene()? == recall("flat")?,
                    "close the exact saved release",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            29 | 33 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to seed",
            )?,
            30 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            31 => {
                check(
                    self.app.objects.len() == 3
                        && self
                            .app
                            .outliner_groups
                            .iter()
                            .all(|row| row.parent.is_none())
                        && self.stored_view_scene()? == recall("flat")?,
                    "reopen all three free sheets",
                )?;
                capture("reopened");
            }
            _ => unreachable!(),
        }
        Ok(true)
    }
}
