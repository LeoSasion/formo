// SPDX-License-Identifier: GPL-3.0-or-later
//! Inside a group, detach a shared occurrence without widening a loose face pick.
use super::{
    Context, Event, Key, Modifiers, PointerButton, RawInput, Replay, Value, check, egui, json, key,
    preferences::click,
};
use crate::app::Action;

fn proto(row: &Value) -> Result<usize, String> {
    row["proto"]
        .as_u64()
        .map(|v| v as usize)
        .ok_or_else(|| "missing member mesh".into())
}

fn members(scene: &Value) -> Result<(usize, usize), String> {
    let rows = scene["groups"][1]["children"]
        .as_array()
        .ok_or("missing group")?;
    check(rows.len() == 4, "three Panel instances plus one sheet")?;
    let sheet = rows
        .iter()
        .position(|r| r["component"] == false)
        .ok_or("missing sheet")?;
    let panel = rows
        .iter()
        .position(|r| r["component"] == true && r["xform"][12] == 4.)
        .ok_or("missing middle instance")?;
    Ok((sheet, panel))
}

fn fork(before: &Value, scene: &Value) -> Result<(), String> {
    let (sheet, panel) = members(before)?;
    let mut groups = before["groups"].clone();
    let definition = proto(&groups[0])?;
    let rows = &scene["groups"][1]["children"];
    let detached = proto(&rows[panel])?;
    check(
        definition != detached
            && scene["protos"][detached] == before["protos"][definition]
            && scene["protos"][definition] == before["protos"][definition],
        "only the middle Panel gets a new, identical definition",
    )?;
    for i in 0..4 {
        let original = &mut groups[1]["children"][i];
        if i == sheet {
            check(
                scene["protos"][proto(&rows[i])?] == before["protos"][proto(original)?],
                "keep the entire loose mesh",
            )?;
        } else {
            check(
                proto(original)? == definition
                    && proto(&rows[i])? == if i == panel { detached } else { definition },
                "the outside panel and both unselected siblings stay linked",
            )?;
        }
        if i == panel {
            original["name"] = json!("Panel #2");
        }
        // Definition indices follow serialization order, not occurrence identity.
        original["proto"] = rows[i]["proto"].clone();
    }
    check(
        groups == scene["groups"],
        "preserve all placements and identities when detaching",
    )
}

fn moved(mut expected: Value, actual: &Value) -> Result<(), String> {
    let (sheet, panel) = members(&expected)?;
    let rows = &mut expected["groups"][1]["children"];
    let children = &actual["groups"][1]["children"];
    let mut delta = [0.; 3];
    for (axis, distance) in delta.iter_mut().enumerate() {
        let old = &mut rows[panel]["xform"][12 + axis];
        let new = &children[panel]["xform"][12 + axis];
        *distance = new.as_f64().ok_or("missing moved placement")?
            - old.as_f64().ok_or("missing original placement")?;
        *old = new.clone();
    }
    check(
        (delta[0] - 0.25).abs() < 1e-5 && delta[1].abs() < 1e-5 && delta[2].abs() < 1e-5,
        &format!("expected a 250 mm pointer move along X, got {delta:?}"),
    )?;
    let mesh_index = proto(&rows[sheet])?;
    let updated = &children[sheet];
    if rows[sheet]["ext"] != updated["ext"] {
        rows[sheet]["ext"] = updated["ext"].clone();
    }
    // Left face [8,9] moves, its neighbor [9,10] follows only at the seam.
    let shift = |point: &mut Value, moved: &Value| -> Result<(), String> {
        let x = point[0].as_f64().ok_or("missing vertex X")?;
        if x == 8. || x == 9. {
            for (axis, distance) in delta.iter().enumerate() {
                let expected = point[axis].as_f64().ok_or("missing vertex")? + distance;
                let stored = moved[axis].as_f64().ok_or("missing moved vertex")?;
                check(
                    (stored - expected).abs() < 2e-6,
                    "each selected vertex must follow the private instance",
                )?;
                point[axis] = moved[axis].clone();
            }
        }
        Ok(())
    };
    let mesh = &mut expected["protos"][mesh_index];
    let after = &actual["protos"][mesh_index];
    let edges = mesh["edges"].as_array_mut().ok_or("missing rims")?;
    check(edges.len() == 7, "one shared seam between the panels")?;
    for (i, edge) in edges.iter_mut().enumerate() {
        shift(&mut edge["a"], &after["edges"][i]["a"])?;
        shift(&mut edge["b"], &after["edges"][i]["b"])?;
    }
    let faces = mesh["faces"].as_array_mut().ok_or("missing panels")?;
    check(faces.len() == 2, "both faces remain")?;
    for (i, face) in faces.iter_mut().enumerate() {
        let vertices = face["vertices"].as_array_mut().ok_or("missing face loop")?;
        for (j, point) in vertices.iter_mut().enumerate() {
            shift(point, &after["faces"][i]["vertices"][j])?;
        }
    }
    check(
        expected["groups"] == actual["groups"] && expected["protos"] == actual["protos"],
        "move only the private occurrence and left face, preserving the far edge and siblings",
    )
}

impl Replay {
    pub(super) fn member_unique_mixed_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "member-unique-mixed.fm";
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
                .with_file_name(format!("member-unique-mixed-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let picked = |scene: &Value| {
            let (sheet, panel) = members(scene)?;
            let parent = &scene["groups"][1];
            let rows = &parent["children"];
            let parts = self.app.part_selection.as_ref().ok_or("lost local face")?;
            check(
                self.app.edit_path.len() == 1
                    && self.app.edit_instances.is_none()
                    && self.app.python_console.edit_ids.len() == 1
                    && parent["uid"] == self.app.python_console.edit_ids[0]
                    && self.app.selected.len() == 2
                    && parts.matches(&self.app.selected)
                    && parts.counts() == [0, 0, 1]
                    && parts.partial()
                    && parts
                        .parts()
                        .any(|p| p.closed() && rows[panel]["uid"] == p.id)
                    && parts
                        .parts()
                        .any(|p| !p.closed() && rows[sheet]["uid"] == p.id && p.faces == [0]),
                "retain only the middle component and the left face inside the original group",
            )?;
            Ok::<_, String>(json!([self.app.selected, self.app.python_console.edit_ids]))
        };
        eprintln!(
            "{FILE} {n} depth={} parts={:?}",
            self.app.edit_path.len(),
            self.app.part_selection.as_ref().map(|p| p.counts())
        );
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, FILE)?,
            // Same four occurrences as member-unique. Group the three siblings
            // with the sheet by window so that it remains directly editable.
            1 => self.app.replay_recipe(
                ctx,
                json!({
                    "version":1, "action":"apply", "unit":"m", "steps":[
                        {"op":"rectangle","as":"a","name":"Panel","size":[1,1]},
                        {"op":"make_component","target":{"ref":"a"}},
                        {"op":"instance","target":{"ref":"a"},"name":"Panel","origin":[2,0,0]},
                        {"op":"instance","target":{"ref":"a"},"name":"Panel","origin":[4,0,0]},
                        {"op":"instance","target":{"ref":"a"},"name":"Panel","origin":[6,0,0]},
                        {"op":"build_mesh","mesh":{
                            "points":[[8,0,0],[9,0,0],[10,0,0],[8,1,0],[9,1,0],[10,1,0]],
                            "edges":[[1,4],[0,1],[1,2],[2,5],[5,4],[4,3],[3,0]],
                            "faces":[[[0,1,4,3]],[[1,2,5,4]]]
                        }}
                    ]
                }),
            )?,
            4 | 5 => self.pointer(raw, [1.75, -0.125, 0.], button(n - 4))?,
            6 | 7 => self.pointer(raw, [10.125, 1.125, 0.], (n == 7).then_some(false))?,
            8 => {
                check(
                    self.app.selected.len() == 4 && self.app.enabled(Action::MakeGroup, ctx),
                    "select all three siblings and the sheet, not their outside peer",
                )?;
                key(raw, Key::G, ctrl);
            }
            9 => self.app.run(ctx, Action::EnterGroup),
            10..=12 => self.pointer(raw, [8.5, 0.5, 0.], button(n - 10))?,
            13..=15 | 17..=19 => {
                let add = n < 16;
                self.pointer(
                    raw,
                    [4.5, 0.5, 0.],
                    button(if add { n - 13 } else { n - 17 }),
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
            16 => {
                let before = self.stored_view_scene()?;
                remember("picks", picked(&before)?);
                remember("before", before);
                ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new(ITEM)));
            }
            20 | 26 => {
                let scene = self.stored_view_scene()?;
                check(
                    scene == recall("before")?
                        && picked(&scene)? == recall("picks")?
                        && self.app.enabled(Action::MakeUnique, ctx)
                        && (n == 20 || self.app.can_redo),
                    "preserve the exact mixed selection on right click and undo",
                )?;
                capture(if n == 20 { "menu" } else { "undo" });
            }
            21..=23 => click(ctx, raw, n - 21, ITEM)?,
            24 | 28 => {
                let scene = self.stored_view_scene()?;
                fork(&recall("before")?, &scene)?;
                check(
                    picked(&scene)? == recall("picks")?
                        && !self.app.enabled(Action::MakeUnique, ctx),
                    "only the selected occurrence is now private",
                )?;
                if n == 24 {
                    remember("fork", scene);
                } else {
                    check(scene == recall("fork")?, "redo the same private definition")?;
                    capture("redo");
                }
            }
            25 | 34 => key(raw, Key::Z, ctrl),
            27 | 36 => key(raw, Key::Y, ctrl),
            29 => key(raw, Key::M, Modifiers::NONE),
            30..=32 => {
                let crate::app::Gesture::MoveLinked { grip, .. } = &self.app.gesture else {
                    return Err("expected a mixed face move".into());
                };
                let [x, y, z] = grip.anchor.position;
                check(
                    (x - 8.5).abs() < 1e-5 && (y - 0.5).abs() < 1e-5 && z.abs() < 1e-5,
                    &format!("M lost the original face pick at {x}, {y}, {z}"),
                )?;
                if n == 31 {
                    check(self.stored_view_scene()? == recall("fork")?, "preview only")?;
                    capture("preview");
                }
                self.pointer(raw, [8.75, 0.5, 0.], button(n - 30))?;
            }
            33 | 37 => {
                let scene = self.stored_view_scene()?;
                moved(recall("fork")?, &scene)?;
                if n == 33 {
                    remember("moved", scene);
                    key(raw, Key::Space, Modifiers::NONE);
                } else {
                    check(
                        scene == recall("moved")?,
                        "one redo restores the mixed move",
                    )?;
                    capture("move");
                }
            }
            35 => check(
                self.stored_view_scene()? == recall("fork")?,
                "undo only the mixed move",
            )?,
            38 => self.app.run(ctx, Action::LeaveGroup),
            39 => {
                let scene = self.stored_view_scene()?;
                check(
                    self.app.edit_path.is_empty() && self.app.dirty,
                    "save at root",
                )?;
                moved(recall("fork")?, &scene)?;
                remember("saved", scene);
                key(raw, Key::S, ctrl);
            }
            40 => {}
            41 | 45 => {
                check(
                    !self.app.dirty && self.stored_view_scene()? == recall("saved")?,
                    "close only the verified saved model",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            42 | 46 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to seed",
            )?,
            43 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            44 => {
                let scene = self.stored_view_scene()?;
                check(
                    self.app.edit_path.is_empty()
                        && self.app.selected.is_empty()
                        && scene == recall("saved")?,
                    "reopen the exact saved document",
                )?;
                moved(recall("fork")?, &scene)?;
                capture("reopened");
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}
