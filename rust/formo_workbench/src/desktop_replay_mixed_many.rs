// SPDX-License-Identifier: GPL-3.0-or-later
//! Select all three panels, explode just the two wrappers and move only their children.
use super::{Context, Event, Key, Modifiers, RawInput, Replay, Value, check, egui, json, key};
use crate::app::{Action, Gesture};

impl Replay {
    pub(super) fn mixed_many_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<bool, String> {
        const FILE: &str = "mixed-many.fm";
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let remember =
            |name: &str, data: Value| ctx.data_mut(|d| d.insert_temp(id.with(name), data));
        let recall = |name: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(name)))
                .ok_or_else(|| format!("missing {name} at {n}"))
        };
        let capture = |name: &str| {
            let path = self.path.with_file_name(format!("mixed-many-{name}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let panels = |shift: f32| -> Result<(), String> {
            let session = self.app.session.clone().ok_or("missing session")?;
            let mesh = self
                .app
                .native
                .as_ref()
                .ok_or("missing host")?
                .run(crate::native::Job::Refresh(session))
                .map_err(|e| format!("{e:?}"))?
                .mesh
                .ok_or("missing display mesh")?;
            check(mesh.edges.len() == 12, "three disjoint panels")?;
            for x in [0., 2. + shift, 4. + shift] {
                let rim = [
                    [x, 0., 0.],
                    [x + 1., 0., 0.],
                    [x + 1., 1., 0.],
                    [x, 1., 0.],
                    [x, 0., 0.],
                ];
                for pair in rim.windows(2) {
                    check(
                        mesh.edges
                            .iter()
                            .any(|e| e.points.contains(&pair[0]) && e.points.contains(&pair[1])),
                        &format!("expected segment {pair:?} at {n}"),
                    )?;
                }
            }
            Ok(())
        };
        let mixed = || -> Result<Value, String> {
            panels(0.)?;
            let rows = &self.app.outliner_groups;
            let picked = &self.app.selected;
            let mut roots = Vec::new();
            let mut children = Vec::new();
            for row in rows.iter().filter(|r| r.parent.is_none()) {
                check(
                    !row.component && picked.contains(&row.id),
                    "all ordinary top-level objects selected",
                )?;
                roots.push(&row.id);
                let members = rows
                    .iter()
                    .filter(|r| r.parent.as_ref() == Some(&row.id))
                    .collect::<Vec<_>>();
                if let [child] = members.as_slice() {
                    children.push(&child.id);
                } else {
                    check(members.is_empty(), "one child per wrapper")?;
                }
            }
            check(
                roots.len() == 3
                    && children.len() == 2
                    && picked.len() == 3
                    && self.app.edit_path.is_empty()
                    // Select All starts with owner IDs. Undo restores the
                    // exact edges and face captured at dispatch.
                    && match &self.app.part_selection {
                        None => n == 15,
                        Some(p) => {
                            n == 18
                                && p.matches(picked)
                                && p.counts() == [0, 4, 1]
                                && p.parts().all(|row| row.whole)
                                && p.parts().filter(|row| row.closed()).count() == 2
                        }
                    }
                    && self.app.enabled(Action::Explode, ctx),
                "two groups and one complete loose companion",
            )?;
            Ok(json!({"roots":roots,"children":children,"picked":picked,"scene":self.stored_view_scene()?}))
        };
        let released = || -> Result<Value, String> {
            panels(0.)?;
            let grouped = recall("grouped")?;
            let children = grouped["children"].as_array().ok_or("missing members")?;
            check(
                self.app.objects.len() == 3
                    && self.app.selected.len() == 2
                    && children
                        .iter()
                        .all(|child| self.app.selected.iter().any(|id| *child == *id))
                    && self.app.outliner_groups.iter().all(|r| r.parent.is_none())
                    && !self.app.enabled(Action::Explode, ctx),
                "only the two released children remain selected",
            )?;
            self.stored_view_scene()
        };
        let shot = match n {
            15 => Some("mixed"),
            18 => Some("undo"),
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
            15 => {
                remember("grouped", mixed()?);
                key(raw, Key::G, ctrl | Modifiers::SHIFT);
            }
            16 => {
                remember("flat", released()?);
                capture("released");
            }
            17 => key(raw, Key::Z, ctrl),
            18 => {
                check(
                    self.app.can_redo && mixed()? == recall("grouped")?,
                    "restore both wrappers and the selected companion in one undo",
                )?;
                key(raw, Key::Y, ctrl);
            }
            19 => {
                check(
                    released()? == recall("flat")?,
                    "redo selects both released members only",
                )?;
                key(raw, Key::M, plain);
            }
            20..=22 => {
                if n == 20 {
                    remember(
                        "needs-base",
                        json!(matches!(self.app.gesture, Gesture::Idle)),
                    );
                }
                if recall("needs-base")? == true {
                    self.pointer(
                        raw,
                        [2.5, 0.5, 0.],
                        [None, Some(true), Some(false)][usize::from(n - 20)],
                    )?;
                }
            }
            23 => raw.events.push(Event::Text("125mm,0,0".into())),
            24 => key(raw, Key::Enter, plain),
            25 => key(raw, Key::Space, plain),
            26 => {
                panels(0.125)?;
                remember("moved", self.stored_view_scene()?);
                capture("move");
                key(raw, Key::S, ctrl);
            }
            27 => {}
            28 | 32 => {
                panels(0.125)?;
                check(
                    !self.app.dirty && self.stored_view_scene()? == recall("moved")?,
                    "retain both moved children and fixed companion",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            29 | 33 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to seed",
            )?,
            30 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            31 => {
                panels(0.125)?;
                check(
                    self.app.objects.len() == 3
                        && self.app.outliner_groups.iter().all(|r| r.parent.is_none())
                        && self.stored_view_scene()? == recall("moved")?,
                    "reopen the released geometry",
                )?;
                capture("reopened");
            }
            _ => unreachable!(),
        }
        Ok(true)
    }
}
