// SPDX-License-Identifier: GPL-3.0-or-later
//! Fork a sibling, then the first embedded instance. Reopen and edit only the sibling.
use super::{
    Context, Event, Key, Modifiers, PointerButton, RawInput, Replay, Value, check, egui, json, key,
    preferences::click,
};
use crate::app::Action;

fn same_model(mut expected: Value, actual: &Value) -> Result<(), String> {
    // Entering and leaving the edit scope can update the captured view.
    for field in ["camera", "views"] {
        if expected[field] != actual[field] {
            expected[field] = actual[field].clone();
        }
    }
    check(
        expected == *actual,
        "model unchanged across the scope change",
    )
}

fn definition<'a>(scene: &'a Value, row: &Value) -> Result<&'a Value, String> {
    let index = row["proto"].as_u64().ok_or("missing definition index")?;
    scene["protos"]
        .get(index as usize)
        .ok_or_else(|| "missing definition".into())
}

fn check_fork(before: &Value, scene: &Value, handoff: bool) -> Result<(), String> {
    let mut expected = before["groups"].clone();
    let owner = &scene["groups"][0];
    let mesh = definition(before, &expected[0])?;
    let rows = scene["groups"][1]["children"]
        .as_array()
        .ok_or("missing members")?;
    check(
        rows.len() == 3
            && rows[2]["proto"] == owner["proto"]
            && rows[1]["proto"] != owner["proto"]
            && rows[1]["proto"] != rows[0]["proto"]
            && (rows[0]["proto"] != owner["proto"]) == handoff
            && definition(scene, owner)? == mesh,
        "the third occurrence still uses the top-level panel after the embedded owner changes",
    )?;
    expected[1]["children"][1]["name"] = json!("Panel #2");
    if handoff {
        expected[1]["children"][0]["name"] = json!("Panel #3");
    }
    for (i, row) in rows.iter().enumerate() {
        check(
            definition(scene, row)? == mesh,
            "fork without moving or changing the panel",
        )?;
        // The serializer numbers definitions on first encounter.
        expected[1]["children"][i]["proto"] = row["proto"].clone();
    }
    check(
        scene["groups"] == expected,
        "preserve UIDs, transforms, parent, order and all unrelated properties",
    )
}

impl Replay {
    pub(super) fn member_unique_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "member-unique.fm";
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
                .with_file_name(format!("member-unique-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let selected = |scene: &Value, i: usize| {
            let parent = &scene["groups"][1];
            check(
                self.app.edit_path.len() == 1
                    && self.app.python_console.edit_ids.len() == 1
                    && parent["uid"] == self.app.python_console.edit_ids[0]
                    && self.app.edit_instances.is_none()
                    && self.app.objects.len() == 3
                    && self.app.dialog.is_none()
                    && !self.app.local_selection()
                    && self.app.editable_child_selection(1)
                    && parent["children"][i]["uid"] == self.app.selected[0],
                "keep the same closed leaf selected inside its original ordinary group",
            )
        };
        eprintln!(
            "{FILE} {n} depth={} selected={:?}",
            self.app.edit_path.len(),
            self.app.selected
        );
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, FILE)?,
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","as":"a","name":"Panel","size":[1,1]},
                    {"op":"make_component","target":{"ref":"a"}},
                    {"op":"place_assembly","name":"Room","children":[
                        {"op":"instance","target":{"ref":"a"},"name":"Panel","origin":[2,0,0]},
                        {"op":"instance","target":{"ref":"a"},"name":"Panel","origin":[4,0,0]},
                        {"op":"instance","target":{"ref":"a"},"name":"Panel","origin":[6,0,0]}
                    ]}
                ]}),
            )?,
            4..=6 | 47..=49 => self.pointer(
                raw,
                [6.5, 0.5, 0.],
                button(if n < 7 { n - 4 } else { n - 47 }),
            )?,
            7 | 50 | 54 => self.app.run(ctx, Action::EnterGroup),
            8..=39 => {
                let handoff = n >= 24;
                let (i, x, prior, after) = if handoff {
                    (0, 2.5, "copy", "both")
                } else {
                    (1, 4.5, "before", "copy")
                };
                let step = (n - 8) % 16;
                match step {
                    0..=2 => self.pointer(raw, [x, 0.5, 0.], button(step))?,
                    3 => {
                        let scene = self.stored_view_scene()?;
                        selected(&scene, i)?;
                        if handoff {
                            check(
                                scene == recall(prior)?,
                                "selecting the anchor leaves both definitions intact",
                            )?;
                        } else {
                            let top = &scene["groups"][0];
                            let parent = &scene["groups"][1];
                            check(
                                top["component"] == true
                                    && top["proto"].is_number()
                                    && parent["component"] == false
                                    && parent["children"].as_array().is_some_and(|rows| {
                                        rows.len() == 3
                                            && rows.iter().all(|r| {
                                                r["component"] == true
                                                    && r["name"] == "Panel"
                                                    && r["proto"] == top["proto"]
                                            })
                                    }),
                                "start with four linked panels including one outside the room",
                            )?;
                            remember(prior, scene);
                        }
                        ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new(ITEM)));
                    }
                    4..=6 => {
                        self.pointer(raw, [x, 0.5, 0.], button(step - 4))?;
                        if let Some(Event::PointerButton { button, .. }) = raw.events.last_mut() {
                            *button = PointerButton::Secondary;
                        }
                    }
                    7 => {
                        let scene = self.stored_view_scene()?;
                        selected(&scene, i)?;
                        check(
                            self.app.enabled(Action::MakeUnique, ctx) && scene == recall(prior)?,
                            "right-click enables Make Unique without changing the model",
                        )?;
                        if !handoff {
                            capture("menu");
                        }
                    }
                    8..=10 => click(ctx, raw, step - 8, ITEM)?,
                    11 | 15 => {
                        let scene = self.stored_view_scene()?;
                        selected(&scene, i)?;
                        check_fork(&recall("before")?, &scene, handoff)?;
                        check(
                            !self.app.enabled(Action::MakeUnique, ctx),
                            "the detached occurrence is now private",
                        )?;
                        if step == 11 {
                            remember(after, scene);
                        } else {
                            check(scene == recall(after)?, "redo restores the exact fork")?;
                            capture(if handoff { "handoff" } else { "copy" });
                        }
                    }
                    12 => key(raw, Key::Z, ctrl),
                    13 => {
                        let scene = self.stored_view_scene()?;
                        selected(&scene, i)?;
                        check(
                            self.app.can_redo
                                && self.app.enabled(Action::MakeUnique, ctx)
                                && scene == recall(prior)?,
                            "one undo restores the family, original name and selection",
                        )?;
                        if !handoff {
                            capture("undo");
                        }
                    }
                    14 => key(raw, Key::Y, ctrl),
                    _ => unreachable!(),
                }
            }
            40 | 66 | 67 => self.app.run(ctx, Action::LeaveGroup),
            41 | 68 => {
                let scene = self.stored_view_scene()?;
                check(
                    self.app.edit_path.is_empty() && self.app.dirty,
                    "save the modified project at root",
                )?;
                same_model(recall(if n == 41 { "both" } else { "edited" })?, &scene)?;
                remember("saved", scene);
                key(raw, Key::S, ctrl);
            }
            42 | 69 => {}
            43 | 70 | 74 => {
                check(
                    !self.app.dirty
                        && self.app.edit_path.is_empty()
                        && self.stored_view_scene()? == recall("saved")?,
                    "close only the clean, verified model",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            44 | 71 | 75 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to the untouched seed",
            )?,
            45 | 72 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            46 | 73 => {
                check(
                    !self.app.dirty
                        && self.app.edit_path.is_empty()
                        && self.app.selected.is_empty()
                        && self.stored_view_scene()? == recall("saved")?,
                    "reopen the exact saved model and camera",
                )?;
                if n == 73 {
                    capture("reopened");
                }
            }
            51..=53 => self.pointer(raw, [4.5, 0.5, 0.], button(n - 51))?,
            55..=57 => self.pointer(raw, [5., 0.5, 0.], button(n - 55))?,
            58 => {
                let saved = recall("saved")?;
                let p = self
                    .app
                    .part_selection
                    .as_ref()
                    .ok_or("missing private edge")?;
                check(
                    self.app.edit_path.len() == 2
                        && self.app.edit_instances == Some(1)
                        && p.counts() == [0, 1, 0]
                        && p.matches(&self.app.selected)
                        && saved["groups"][1]["children"][1]["uid"] == p.id,
                    "pick the right edge of the private second occurrence after reopening",
                )?;
                key(raw, Key::M, Modifiers::NONE);
            }
            59 => raw.events.push(Event::Text("125mm,0,0".into())),
            60 => key(raw, Key::Enter, Modifiers::NONE),
            61 => {
                let mut expected = recall("saved")?;
                let scene = self.stored_view_scene()?;
                let row = &scene["groups"][1]["children"][1];
                let index = row["proto"].as_u64().ok_or("missing private mesh")? as usize;
                check(
                    row["proto"] == expected["groups"][1]["children"][1]["proto"]
                        && self.app.edit_instances == Some(1)
                        && self.app.objects.iter().any(|o| {
                            row["uid"] == o.id && o.bounds == Some([[4., 0., 0.], [5.125, 1., 0.]])
                        })
                        && definition(&scene, row)? != definition(&expected, row)?,
                    "only the private panel widens by 125 mm",
                )?;
                expected["protos"][index] = scene["protos"][index].clone();
                if expected["groups"][1]["children"][1]["ext"] != row["ext"] {
                    expected["groups"][1]["children"][1]["ext"] = row["ext"].clone();
                }
                same_model(expected, &scene)?;
                remember("edited", scene);
                capture("edge");
                key(raw, Key::Space, Modifiers::NONE);
            }
            62 => key(raw, Key::Z, ctrl),
            63 => same_model(recall("saved")?, &self.stored_view_scene()?)?,
            64 => key(raw, Key::Y, ctrl),
            65 => same_model(recall("edited")?, &self.stored_view_scene()?)?,
            _ => unreachable!(),
        }
        Ok(())
    }
}
