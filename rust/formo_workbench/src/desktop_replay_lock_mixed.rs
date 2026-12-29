// SPDX-License-Identifier: GPL-3.0-or-later
//! Lock two closed targets in one edit. The loose edge remains the move grip.
use super::{
    Context, Event, Gesture, Key, Modifiers, PointerButton, RawInput, Replay, Value, check, egui,
    json, key, preferences::click,
};
use crate::app::Action;

impl Replay {
    pub(super) fn lock_mixed_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "lock-mixed.fm";
        const ITEM: &str = "qa-context-lock";
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let remember = |label: &str, data: Value| {
            ctx.data_mut(|d| d.insert_temp(id.with(label), data));
        };
        let recall = |label: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(label)))
                .ok_or_else(|| format!("missing {label} at {n}"))
        };
        let capture = |label: &str| {
            let path = self.path.with_file_name(format!("lock-mixed-{label}.png"));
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
            check(mesh.edges.len() == 16, "four intact panels")?;
            Ok(mesh.edges.iter().map(|e| e.points).collect())
        };
        let selection = |locked: bool| -> Result<Value, String> {
            let scene = recall(if locked { "locked" } else { "before" })?;
            let rows = &scene["groups"];
            let parts = self
                .app
                .part_selection
                .as_ref()
                .ok_or("missing loose edge")?;
            let (whole, loose) = parts.split_owners();
            check(
                self.app.edit_path.is_empty()
                    && self.stored_view_scene()? == scene
                    && self.app.objects.iter().filter(|o| o.locked).count()
                        == if locked { 2 } else { 0 }
                    && parts.matches(&self.app.selected)
                    && parts.counts() == [0, 1, 0]
                    && loose.len() == 1
                    && loose.keys().any(|s| rows[3]["uid"] == s.as_str())
                    && if locked {
                        whole.is_empty()
                    } else {
                        whole.len() == 2
                            && [0usize, 1]
                                .iter()
                                .all(|&i| whole.iter().any(|s| rows[i]["uid"] == s.as_str()))
                            && self.app.enabled(Action::Lock, ctx)
                    },
                "only the picked group and component are locked, the edge stays selected",
            )?;
            Ok(json!([loose, parts.grip.anchor.position]))
        };
        eprintln!(
            "{FILE} {n} selected={} locked={}",
            self.app.selected.len(),
            self.app.objects.iter().filter(|o| o.locked).count()
        );
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, FILE)?,
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","as":"p","name":"Panel","size":[1,1]},
                    {"op":"make_component","target":{"ref":"p"}},
                    {"op":"place_assembly","name":"Room","children":[
                        {"op":"instance","target":{"ref":"p"},"origin":[2,0,0]}
                    ]},
                    {"op":"instance","target":{"ref":"p"},"origin":[4,0,0]},
                    {"op":"rectangle","size":[1,1],"origin":[6,0,0]}
                ]}),
            )?,
            4..=12 | 14..=16 => {
                let (start, x, add) = match n {
                    4..=6 => (4, 0.5, false),
                    7..=9 => (7, 6., true),
                    10..=12 => (10, 2.5, true),
                    _ => (14, 0.5, false),
                };
                self.pointer(
                    raw,
                    [x, 0.5, 0.],
                    [None, Some(true), Some(false)][usize::from(n - start)],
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
                    } else if start == 14 {
                        *button = PointerButton::Secondary;
                    }
                }
            }
            13 => {
                let mut scene = self.stored_view_scene()?;
                let rows = &scene["groups"];
                check(
                    rows[0]["component"] == true
                        && rows[1]["component"] == false
                        && rows[1]["children"][0]["proto"] == rows[0]["proto"]
                        && rows[2]["proto"] == rows[0]["proto"]
                        && rows[0]["proto"].is_number(),
                    "one component, a group containing its instance, and a separate shared peer",
                )?;
                remember("before", scene.clone());
                scene["groups"][0]["locked"] = json!(true);
                scene["groups"][1]["locked"] = json!(true);
                remember("locked", scene);
                remember("pick", selection(false)?);
                ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new(ITEM)));
            }
            17 => {
                check(
                    selection(false)? == recall("pick")?,
                    "right click retains the three picks",
                )?;
                capture("menu");
            }
            18..=20 => click(ctx, raw, n - 18, ITEM)?,
            21 | 23 | 25 => {
                check(
                    selection(n != 23)? == recall("pick")?,
                    "history preserves edge identity and grip",
                )?;
                if n == 25 {
                    let rims = edges()?;
                    ctx.data_mut(|d| d.insert_temp(id, rims));
                    key(raw, Key::M, Modifiers::NONE);
                } else {
                    capture(if n == 21 { "locked" } else { "undo" });
                }
            }
            22 => key(raw, Key::Z, ctrl),
            24 => key(raw, Key::Y, ctrl),
            26..=28 => {
                let Gesture::MoveLinked { grip, .. } = &self.app.gesture else {
                    return Err("missing retained grip".into());
                };
                let [x, y, z] = grip.anchor.position;
                check(
                    json!(grip.anchor.position) == recall("pick")?[1]
                        && (x - 6.).abs() < 1e-5
                        && (y - 0.5).abs() < 1e-5
                        && z.abs() < 1e-5,
                    "M starts at the original loose edge midpoint",
                )?;
                self.pointer(
                    raw,
                    [6.25, 0.5, 0.],
                    [None, Some(true), Some(false)][usize::from(n - 26)],
                )?;
            }
            29 => {
                let prior = ctx
                    .data(|d| d.get_temp::<Vec<[[f32; 3]; 2]>>(id))
                    .ok_or("missing original rims")?;
                let after = edges()?;
                let mut changed = 0;
                for (a, b) in prior.iter().flatten().zip(after.iter().flatten()) {
                    if a[0] == 6. {
                        check(
                            (b[0] - 6.25).abs() < 1e-5
                                && (b[1] - a[1]).abs() < 1e-5
                                && b[2] == a[2],
                            "translate just the chosen edge",
                        )?;
                        changed += 1;
                    } else {
                        check(
                            a == b,
                            "keep the opposite edge and all three component occurrences fixed",
                        )?;
                    }
                }
                check(
                    changed == 4,
                    "two edge endpoints shared with the adjacent rims",
                )?;
                let scene = self.stored_view_scene()?;
                let locked = recall("locked")?;
                check(
                    (0usize..3).all(|i| scene["groups"][i] == locked["groups"][i]),
                    "preserve locked and shared placements",
                )?;
                remember("moved", scene);
                remember("rims", json!(after));
                capture("moved");
            }
            30 => key(raw, Key::S, ctrl),
            31 => {}
            32 | 35 => {
                check(
                    !self.app.dirty
                        && self.stored_view_scene()? == recall("moved")?
                        && json!(edges()?) == recall("rims")?,
                    "preserve exact geometry and both locks through save and reopen",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            33 | 36 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to seed",
            )?,
            34 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            _ => unreachable!(),
        }
        Ok(())
    }
}
