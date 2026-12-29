// SPDX-License-Identifier: GPL-3.0-or-later
//! Make a component from a painted face in an open group and copy that leaf.
use super::{Context, Event, Key, Modifiers, RawInput, Replay, Value, check, egui, json, key};
use crate::app::{
    Action,
    actions::{Dialog, NameTarget},
};

fn mesh<'a>(scene: &'a Value, member: &Value) -> Result<&'a Value, String> {
    let index = member["proto"].as_u64().ok_or("missing child definition")?;
    scene["protos"]
        .get(index as usize)
        .ok_or_else(|| "invalid child definition".into())
}

fn check_detached(before: &Value, after: &Value, picked: &Value) -> Result<(), String> {
    let parent = &before["groups"][0];
    let source = parent["children"]
        .as_array()
        .ok_or("missing original members")?;
    check(source.len() == 2, "a divided sheet and one other member")?;
    let sheet = source
        .iter()
        .position(|r| r["uid"] == picked[0])
        .ok_or("missing picked sheet")?;
    let other = 1 - sheet;
    let rows = after["groups"][0]["children"]
        .as_array()
        .ok_or("missing updated members")?;
    check(
        rows.len() == 3
            && rows[other] == source[other]
            && mesh(after, &rows[other])? == mesh(before, &source[other])?
            && rows[sheet]["uid"] == source[sheet]["uid"]
            && rows[sheet]["xform"] == source[sheet]["xform"]
            && rows[sheet]["component"] == false
            && rows[2]["component"] == true
            && rows[2]["name"] == "Panel A"
            && rows[2]["uid"] != rows[sheet]["uid"]
            && rows[2]["xform"] == source[sheet]["xform"]
            && !rows[2]["children"].is_array(),
        "add one leaf next to the original sheet without disturbing the other member",
    )?;
    let old = mesh(before, &source[sheet])?;
    let loose = mesh(after, &rows[sheet])?;
    let part = mesh(after, &rows[2])?;
    check(
        old["edges"].as_array().is_some_and(|e| e.len() == 7)
            && loose["edges"] == old["edges"]
            && loose["faces"] == json!([old["faces"][1]])
            && part["faces"] == json!([old["faces"][0]])
            && part["edges"]
                .as_array()
                .is_some_and(|e| e.len() == 4 && e.contains(&old["edges"][0])),
        "keep both face finishes, the painted divider, every original edge and the right face",
    )
}

impl Replay {
    pub(super) fn member_component_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "member-component.fm";
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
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
                .with_file_name(format!("member-component-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let history = || {
            json!([
                self.app.modeling.revision(),
                self.app.dirty,
                self.app.can_undo,
                self.app.can_redo
            ])
        };
        let picks = || {
            let p = self
                .app
                .part_selection
                .as_ref()
                .ok_or("missing member face")?;
            check(
                p.partial()
                    && p.matches(&self.app.selected)
                    && p.others.is_empty()
                    && p.counts() == [1, 0, 1]
                    && p.faces == [0]
                    && p.vertices[0].1.to_array() == [1., 0., 0.],
                "select the left face and its lower divider endpoint",
            )?;
            Ok::<_, String>(json!([p.id, p.faces, p.vertices[0].0]))
        };
        let in_parent = |count: usize| {
            let before = recall("before")?;
            let parent = &before["groups"][0];
            check(
                self.app.edit_path.len() == 1
                    && self.app.python_console.edit_ids.len() == 1
                    && parent["uid"] == self.app.python_console.edit_ids[0]
                    && self.app.edit_instances.is_none()
                    && self.app.objects.len() == count,
                "stay inside the original ordinary parent",
            )
        };
        let selected = |scene: &Value, copy: bool| {
            let root = &scene["groups"][0];
            let i: usize = if copy { 3 } else { 2 };
            let old = recall("before")?;
            in_parent(i + 1)?;
            check(
                scene["groups"].as_array().is_some_and(|r| r.len() == 1)
                    && root["uid"] == old["groups"][0]["uid"]
                    && root["xform"] == old["groups"][0]["xform"]
                    && root["children"]
                        .as_array()
                        .is_some_and(|r| r.len() == i + 1)
                    && self.app.dialog.is_none()
                    && !self.app.local_selection()
                    && self.app.editable_child_selection(1)
                    && root["children"][i]["uid"] == self.app.selected[0],
                "select only the intended closed component within its original group",
            )
        };
        eprintln!(
            "{FILE} {n} depth={} parts={:?} selected={:?}",
            self.app.edit_path.len(),
            self.app.part_selection.as_ref().map(|p| p.counts()),
            self.app.selected
        );
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, FILE)?,
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"define_material","name":"Blue","rgb":[26,87,200]},
                    {"op":"define_material","name":"Red","rgb":[200,50,20]},
                    {"op":"build_mesh","mesh":{
                        "points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0]],
                        "edges":[[1,4],[0,1],[1,2],[2,5],[5,4],[4,3],[3,0]],
                        "faces":[[[0,1,4,3]],[[1,2,5,4]]]
                    },"attributes":{
                        "edges":[{"edge":0,"material":"Red"}],
                        "faces":[{"face":0,"material":"Blue","back_material":"Red"}]
                    }},
                    {"op":"rectangle","origin":[3,0,0],"size":[1,1]}
                ]}),
            )?,
            4 => key(raw, Key::A, ctrl),
            5 => key(raw, Key::G, ctrl),
            6 | 54 => self.app.run(ctx, Action::EnterGroup),
            7..=9 | 29..=31 => self.pointer(
                raw,
                [0.5, 0.5, 0.],
                button(if n < 10 { n - 7 } else { n - 29 }),
            )?,
            10..=12 => {
                self.pointer(raw, [1., 0., 0.], button(n - 10))?;
                raw.modifiers = ctrl;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = ctrl;
                }
            }
            13 => {
                let before = self.stored_view_scene()?;
                let root = &before["groups"][0];
                check(
                    before["groups"].as_array().is_some_and(|g| g.len() == 1)
                        && root["component"] == false
                        && root["children"].as_array().is_some_and(|c| c.len() == 2)
                        && self.app.enabled(Action::MakeComponent, ctx),
                    "enable G for original rows on one of two direct members",
                )?;
                remember("before", before);
                in_parent(2)?;
                remember("picks", picks()?);
                remember("history", history());
                key(raw, Key::G, plain);
            }
            14..=16 | 19..=22 => {
                check(
                    matches!(
                        self.app.dialog,
                        Some(Dialog::Name {
                            target: NameTarget::LocalComponent { .. },
                            ..
                        })
                    ) && picks()? == recall("picks")?,
                    "review the same member selection while naming the component",
                )?;
                match n {
                    15 => capture("name"),
                    16 => key(raw, Key::Escape, plain),
                    20 => raw.events.push(Event::Text("Panel A".into())),
                    22 => key(raw, Key::Enter, plain),
                    _ => {}
                }
            }
            17 | 25 => {
                in_parent(2)?;
                check(
                    self.app.dialog.is_none()
                        && picks()? == recall("picks")?
                        && self.stored_view_scene()? == recall("before")?,
                    "cancel or undo restores the exact original face, corner and scene",
                )?;
                if n == 17 {
                    check(
                        history() == recall("history")?,
                        "cancel leaves history untouched",
                    )?;
                } else {
                    check(self.app.can_redo, "redo is available after one undo")?;
                    capture("undo");
                }
            }
            18 => key(raw, Key::G, plain),
            23 | 27 | 39 => {
                let scene = self.stored_view_scene()?;
                selected(&scene, false)?;
                if n == 23 {
                    check_detached(&recall("before")?, &scene, &recall("picks")?)?;
                    remember("made", scene);
                    capture("component");
                } else {
                    check(
                        scene == recall("made")?,
                        "exact component after redo or copy undo",
                    )?;
                }
            }
            24 | 38 => key(raw, Key::Z, ctrl),
            26 | 40 => key(raw, Key::Y, ctrl),
            28 => key(raw, Key::M, plain),
            32 => raw.modifiers = Modifiers::CTRL,
            33 => check(
                self.app.alternate_mode && self.stored_view_scene()? == recall("made")?,
                "Ctrl toggles a copy preview without changing the source",
            )?,
            34 => raw.events.push(Event::Text("0,2m,0".into())),
            35 => key(raw, Key::Enter, plain),
            36 | 41 => {
                let scene = self.stored_view_scene()?;
                selected(&scene, true)?;
                let made = recall("made")?;
                let rows = scene["groups"][0]["children"]
                    .as_array()
                    .ok_or("missing members")?;
                check(
                    rows.starts_with(
                        made["groups"][0]["children"]
                            .as_array()
                            .ok_or("missing source")?,
                    ) && rows[3]["component"] == true
                        && rows[3]["uid"] != rows[2]["uid"]
                        && rows[3]["proto"] == rows[2]["proto"]
                        && scene["protos"] == made["protos"]
                        && self.app.objects.iter().any(|row| {
                            row.id == self.app.selected[0]
                                && row.bounds == Some([[0., 2., 0.], [1., 3., 0.]])
                        }),
                    "only the new occurrence moves two metres and both share one definition",
                )?;
                if n == 36 {
                    remember("pair", scene);
                } else {
                    check(scene == recall("pair")?, "redo restores the same pair")?;
                }
            }
            37 => key(raw, Key::Space, plain),
            42 => self.app.run(ctx, Action::FitModel),
            43 => capture("shared"),
            44 | 59 => self.app.run(ctx, Action::LeaveGroup),
            45 => {
                // Fit and leaving the group may change the live camera. Keep
                // the model comparison strict and bind the saved view anew.
                let scene = self.stored_view_scene()?;
                let mut pair = recall("pair")?;
                for field in ["camera", "views"] {
                    if pair[field] != scene[field] {
                        pair[field] = scene[field].clone();
                    }
                }
                check(
                    self.app.edit_path.is_empty() && scene == pair,
                    "only the view changed",
                )?;
                remember("saved", scene);
                key(raw, Key::S, ctrl);
            }
            46 => {}
            47 | 60 => {
                check(
                    !self.app.dirty
                        && self.app.edit_path.is_empty()
                        && self.stored_view_scene()? == recall("saved")?,
                    "clean saved component pair",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            48 | 61 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to the untouched seed",
            )?,
            49 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            50 => check(
                !self.app.dirty
                    && self.app.edit_path.is_empty()
                    && self.app.selected.is_empty()
                    && self.stored_view_scene()? == recall("saved")?,
                "reopen both placements, materials, surrounding geometry and the saved view",
            )?,
            51..=53 => self.pointer(raw, [1.5, 0.5, 0.], button(n - 51))?,
            55..=57 => self.pointer(raw, [0.5, 2.5, 0.], button(n - 55))?,
            58 => {
                let scene = self.stored_view_scene()?;
                selected(&scene, true)?;
                let rows = &scene["groups"][0]["children"];
                let family = self
                    .app
                    .outliner_groups
                    .iter()
                    .filter(|row| row.component)
                    .collect::<Vec<_>>();
                check(
                    rows == &recall("saved")?["groups"][0]["children"]
                        && family.len() == 2
                        && family[0].definition.is_some()
                        && family[0].definition == family[1].definition,
                    "re-enter and pick only the second occurrence of the shared definition",
                )?;
                capture("reopened");
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}
