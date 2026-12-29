// SPDX-License-Identifier: GPL-3.0-or-later
//! Explode a group beside a loose edge, then move the restored picks after undo.
use super::{
    Context, Event, Key, Modifiers, PointerButton, RawInput, Replay, Value, check, egui, json, key,
    preferences::click,
};
use crate::app::Action;

impl Replay {
    pub(super) fn explode_mixed_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "explode-mixed.fm";
        const ITEM: &str = "qa-context-explode";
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
                .with_file_name(format!("explode-mixed-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let edges = || -> Result<Vec<[[f32; 3]; 2]>, String> {
            let session = self.app.session.clone().ok_or("missing session")?;
            let drawing = self
                .app
                .native
                .as_ref()
                .ok_or("missing host")?
                .run(crate::native::Job::Refresh(session))
                .map_err(|e| format!("{e:?}"))?;
            let mesh = drawing.mesh.ok_or("missing display mesh")?;
            check(mesh.edges.len() == 8, "two complete four-sided panels")?;
            Ok(mesh.edges.iter().map(|e| e.points).collect())
        };
        let mixed = || -> Result<Value, String> {
            let parts = self
                .app
                .part_selection
                .as_ref()
                .ok_or("missing companion edge")?;
            let (whole, loose) = parts.split_owners();
            check(
                self.app.edit_path.is_empty()
                    && parts.matches(&self.app.selected)
                    && parts.counts() == [0, 1, 0]
                    && whole.len() == 1
                    && loose.len() == 1
                    && self.app.enabled(Action::Explode, ctx),
                "select exactly the edge and the group",
            )?;
            let child = self
                .app
                .outliner_groups
                .iter()
                .find(|r| r.parent.as_ref() == whole.first())
                .ok_or("missing group member")?;
            eprintln!("mixed edge anchor at {n}: {:?}", parts.grip.anchor.position);
            Ok(
                json!({"group":whole[0],"child":child.id,"loose":loose,"center":parts.center.to_array(), "anchor":parts.grip.anchor.position}),
            )
        };
        eprintln!(
            "{FILE} {n} selected={} parts={:?}",
            self.app.selected.len(),
            self.app.part_selection.as_ref().map(|s| s.counts())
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
            4 | 5 => self.pointer(raw, [1.875, -0.125, 0.], (n == 5).then_some(true))?,
            6 | 7 => self.pointer(raw, [3.125, 1.125, 0.], (n == 7).then_some(false))?,
            8 => {
                check(
                    self.app.selected.len() == 1 && self.app.enabled(Action::MakeGroup, ctx),
                    "window the right panel",
                )?;
                key(raw, Key::G, ctrl);
            }
            9..=14 | 16..=18 => {
                let add = (12..=14).contains(&n);
                let i = if n >= 16 { n - 16 } else { (n - 9) % 3 };
                self.pointer(
                    raw,
                    [if add { 2.5 } else { 0. }, 0.5, 0.],
                    [None, Some(true), Some(false)][usize::from(i)],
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
                    } else if n >= 16 {
                        *button = PointerButton::Secondary;
                    }
                }
            }
            15 => {
                remember("mixed", mixed()?);
                remember("grouped", self.stored_view_scene()?);
                let mut expected = edges()?;
                remember("rims", json!(expected));
                for point in expected.iter_mut().flatten() {
                    if point[0] != 1. {
                        point[0] += 0.125;
                    }
                }
                remember("translated", json!(expected));
                ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new(ITEM)));
            }
            19 => {
                check(
                    mixed()? == recall("mixed")?,
                    "right click retains the edge and group",
                )?;
                capture("menu");
            }
            20..=22 => click(ctx, raw, n - 20, ITEM)?,
            23 | 27 => {
                let pick = recall("mixed")?;
                let flat = self.stored_view_scene()?;
                check(
                    self.app.edit_path.is_empty()
                        && self.app.selected.len() == 1
                        && pick["child"] == self.app.selected[0]
                        && !self.app.local_selection()
                        && self
                            .app
                            .outliner_groups
                            .iter()
                            .any(|r| pick["child"] == r.id && r.parent.is_none())
                        && !self
                            .app
                            .outliner_groups
                            .iter()
                            .any(|r| pick["group"] == r.id)
                        && flat != recall("grouped")?,
                    "only the released child is selected at root",
                )?;
                if n == 23 {
                    remember("flat", flat);
                    capture("released");
                } else {
                    check(flat == recall("flat")?, "redo the same release")?;
                }
            }
            24 | 28 => key(raw, Key::Z, ctrl),
            25 | 29 => {
                check(
                    mixed()? == recall("mixed")?
                        && self.stored_view_scene()? == recall("grouped")?
                        && json!(edges()?) == recall("rims")?
                        && self.app.can_redo,
                    "one undo restores the exact loose edge and original group",
                )?;
                if n == 25 {
                    capture("undo");
                } else {
                    key(raw, Key::M, plain);
                }
            }
            26 => key(raw, Key::Y, ctrl),
            // Move from the restored edge midpoint with a viewport click.
            30..=32 => {
                let crate::app::Gesture::MoveLinked { grip, .. } = &self.app.gesture else {
                    return Err("expected the restored mixed move".into());
                };
                check(grip.anchor.position == [0., 0.5, 0.], "M must use the restored midpoint")?;
                self.pointer(raw, [0.125, 0.5, 0.], [None, Some(true), Some(false)][usize::from(n - 30)])?;
            }
            33 | 39 => {
                let actual = edges()?;
                let expected: Vec<[[f32; 3]; 2]> = serde_json::from_value(recall("translated")?)
                    .map_err(|e| e.to_string())?;
                eprintln!("moved edges at {n}: {actual:?}, target {expected:?}");
                check(actual.len() == expected.len(), "same eight edges")?;
                // A projected mouse hit has screen-to-world rounding. Require
                // the fixed edge and the saved/reopened geometry to be exact.
                for (point, target) in actual.iter().flatten().zip(expected.iter().flatten()) {
                    let valid = if target[0] == 1. {
                        point == target
                    } else {
                        point.iter().zip(target).all(|(a, b)| (a - b).abs() < 1e-5)
                    };
                    check(valid, &format!("move point {point:?}, expected {target:?}"))?;
                }
                let scene = self.stored_view_scene()?;
                if n == 33 {
                    remember("moved", scene);
                    capture("moved");
                } else {
                    check(
                        !self.app.dirty && scene == recall("moved")?,
                        "reopen the exact mixed move",
                    )?;
                    self.app.run(ctx, Action::CloseProject);
                }
            }
            34 => key(raw, Key::S, ctrl),
            35 => {}
            36 => {
                check(
                    !self.app.dirty && self.stored_view_scene()? == recall("moved")?,
                    "save the verified move",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            37 | 40 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to seed",
            )?,
            38 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            _ => unreachable!(),
        }
        Ok(())
    }
}
