// SPDX-License-Identifier: GPL-3.0-or-later
//! One project from a painted board to a family of slats with a private middle slat.
use super::{
    Context, Event, Key, Modifiers, PointerButton, RawInput, Replay, Value, check, egui, json, key,
    preferences::click,
};
use crate::app::{Action, actions::Dialog};

const FILE: &str = "furniture-task.fm";

fn mesh<'a>(scene: &'a Value, row: &Value) -> Result<&'a Value, String> {
    let index = row["proto"].as_u64().ok_or("missing mesh index")? as usize;
    scene["protos"]
        .get(index)
        .ok_or_else(|| "missing mesh".into())
}

fn rack(scene: &Value) -> Result<&Value, String> {
    scene["groups"]
        .as_array()
        .ok_or("missing furniture")?
        .iter()
        .find(|row| row["children"].is_array())
        .ok_or_else(|| "missing slat group".into())
}

fn same_model(mut expected: Value, actual: &Value) -> Result<(), String> {
    // Editing a component changes the active view, including its inference scope.
    for field in ["camera", "views"] {
        if expected[field] != actual[field] {
            expected[field] = actual[field].clone();
        }
    }
    check(
        expected == *actual,
        "restore the complete model across history and scope changes",
    )
}

// Let the original serialized mesh carry its paint, layer, edge directions and
// winding through each check. Only the specified ends of the slat may move.
fn resized(mut board: Value, left: f64, right: f64) -> Result<Value, String> {
    let adjust = |point: &mut Value| -> Result<(), String> {
        point[0] = match point[0].as_f64() {
            Some(0.) => json!(left),
            Some(1.) => json!(right),
            _ => return Err("unexpected original slat coordinate".into()),
        };
        Ok(())
    };
    for edge in board["edges"].as_array_mut().ok_or("missing edges")? {
        adjust(&mut edge["a"])?;
        adjust(&mut edge["b"])?;
    }
    for vertex in board["faces"][0]["vertices"]
        .as_array_mut()
        .ok_or("missing face")?
    {
        adjust(vertex)?;
    }
    Ok(board)
}

fn check_family(
    scene: &Value,
    array: &Value,
    left: f64,
    private_right: Option<f64>,
) -> Result<(), String> {
    let old = rack(array)?;
    let group = rack(scene)?;
    let rows = group["children"].as_array().ok_or("missing slats")?;
    let seed = mesh(array, &old["children"][0])?;
    let common = resized(seed.clone(), left, 1.)?;
    let private = resized(seed.clone(), 0.125, private_right.unwrap_or(1.))?;
    check(
        old["uid"] == group["uid"]
            && old["xform"] == group["xform"]
            && rows.len() == 3
            && rows[0]["proto"] == rows[2]["proto"]
            && (rows[1]["proto"] != rows[0]["proto"]) == private_right.is_some(),
        "only the middle slat may leave the family",
    )?;
    for (i, row) in rows.iter().enumerate() {
        let prior = &old["children"][i];
        let unique = i == 1 && private_right.is_some();
        check(
            row["uid"] == prior["uid"]
                && row["xform"] == prior["xform"]
                && row["component"] == true
                && mesh(scene, row)? == if unique { &private } else { &common },
            &format!("retain placement and both finishes on slat {i}"),
        )?;
    }
    for row in array["groups"]
        .as_array()
        .ok_or("missing original groups")?
    {
        if row["uid"] != old["uid"] {
            let other = scene["groups"]
                .as_array()
                .ok_or("missing groups")?
                .iter()
                .find(|other| other["uid"] == row["uid"])
                .ok_or("lost adjacent geometry")?;
            check(
                row == other && mesh(array, row)? == mesh(scene, other)?,
                "keep the neighbor and base intact",
            )?;
        }
    }
    check(
        scene["dimensions"] == array["dimensions"]
            && scene["layers"] == array["layers"]
            && scene["groups"]
                .as_array()
                .is_some_and(|rows| rows.len() == 3),
        "keep the measured base, both endpoint references and the layer table",
    )
}

impl Replay {
    pub(super) fn furniture_task_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<bool, String> {
        const UNIQUE: &str = "qa-context-unique";
        let id = egui::Id::new(FILE);
        let plain = Modifiers::NONE;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let remember = |k: &str, scene: Value| ctx.data_mut(|d| d.insert_temp(id.with(k), scene));
        let recall = |k: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(k)))
                .ok_or_else(|| format!("missing furniture snapshot {k} at {n}"))
        };
        let shot = match n {
            8 => Some("group"),
            15 => Some("component"),
            30 => Some("copies"),
            39 => Some("linked"),
            47 => Some("menu"),
            50 => Some("unique"),
            65 => Some("reopened"),
            81 => Some("continued"),
            83 => Some("undo"),
            92 => Some("final"),
            _ => None,
        };
        if let Some(label) = shot
            && Self::before_shortcut(ctx, id.with(n), || {
                let path = self
                    .path
                    .with_file_name(format!("furniture-task-{label}.png"));
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
            })
        {
            return Ok(false);
        }
        eprintln!(
            "{FILE} n={n} depth={} instances={:?} selected={:?} dirty={}",
            self.app.edit_path.len(),
            self.app.edit_instances,
            self.app.selected,
            self.app.dirty
        );
        if n != 0 && !matches!(n, 63 | 64 | 90 | 91 | 94) {
            check(
                self.app.document_path.as_ref() == Some(&self.path.with_file_name(FILE)),
                "edit only the furniture fixture",
            )?;
        }
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, FILE)?,
            // As in member-component, the two faces share their painted edge.
            // Keep a separately dimensioned base outside the editing scope.
            1 => self.app.replay_recipe(ctx, json!({"version":1,"action":"apply","unit":"m","steps":[
                {"op":"define_layer","name":"Joinery"},
                {"op":"define_material","name":"Blue","rgb":[26,87,200]},
                {"op":"define_material","name":"Red","rgb":[200,50,20]},
                {"op":"box","as":"base","name":"Base","origin":[3,0,0],"size":[1,1,0.25]},
                {"op":"add_dimension","target":{"ref":"base"},"binding":{"kind":"span","axis":"x"},"offset":[0,-0.25,0]},
                {"op":"build_mesh","mesh":{
                    "points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0]],
                    "edges":[[1,4],[0,1],[1,2],[2,5],[5,4],[4,3],[3,0]],
                    "faces":[[[0,1,4,3]],[[1,2,5,4]]]
                },"attributes":{
                    "edges":[{"edge":0,"material":"Red"}],
                    "faces":[{"face":0,"material":"Blue","back_material":"Red","layer":"Joinery"}]
                }}
            ]}))?,
            4..=6 | 16..=18 | 27..=29 | 31..=33 | 40..=45 | 51..=53 | 66..=68 | 70..=72 | 74..=76 => {
                let (start, x, y) = match n {
                    4..=6 => (4, 0.5, 0.5),
                    16..=18 => (16, 0.5, 0.5),
                    27..=29 => (27, 0.5, 4.5),
                    31..=33 => (31, 0., 4.5),
                    40..=42 => (40, 0.5, 2.5),
                    43..=45 => (43, 0.5, 2.5),
                    51..=53 => (51, 1., 2.5),
                    66..=68 => (66, 0.5, 4.5),
                    70..=72 => (70, 0.5, 4.5),
                    _ => (74, 0.125, 4.5),
                };
                self.pointer(raw, [x,y,0.], [None,Some(true),Some(false)][usize::from(n-start)])?;
                if start == 43 && let Some(Event::PointerButton{ button, .. }) = raw.events.last_mut() {
                    *button = PointerButton::Secondary;
                }
            }
            7 => {
                let scene = self.stored_view_scene()?;
                let base = &scene["groups"][0];
                let dim = &scene["dimensions"][0];
                check(
                    self.app.part_selection.as_ref().is_some_and(|p| p.counts() == [0,0,1]
                        && p.faces == [0] && scene["groups"][1]["uid"] == p.id)
                    && ["a","b"].iter().all(|&k| dim["anchors"][k]["path"] == json!([base["uid"]])
                        && dim["anchors"][k]["proto"] == base["proto"]),
                    "only the left face is picked and the base dimension has two bound ends",
                )?;
                remember("source", scene);
                key(raw, Key::G, ctrl);
            }
            8 => {
                let old = recall("source")?;
                let scene = self.stored_view_scene()?;
                let group = rack(&scene)?;
                let original = mesh(&old, &old["groups"][1])?;
                let neighbor = mesh(&scene, &scene["groups"][1])?;
                let board = mesh(&scene, &group["children"][0])?;
                check(
                    self.app.selected.len()==1 && group["uid"] == self.app.selected[0]
                    && group["component"] == false && group["children"].as_array().is_some_and(|r| r.len()==1)
                    && scene["dimensions"] == old["dimensions"]
                    && old["groups"][1]["uid"] == scene["groups"][1]["uid"]
                    && original["edges"] == neighbor["edges"]
                    && neighbor["faces"] == json!([original["faces"][1]])
                    && board["faces"] == json!([original["faces"][0]])
                    && board["faces"][0]["layer"] == "Joinery"
                    && board["faces"][0]["mat"] == "Blue"
                    && board["faces"][0]["back"]["mat"] == "Red",
                    "isolate only the finished left face, retaining all seven original edges and the right face",
                )?;
                remember("group",scene);
                key(raw, Key::Enter, ctrl);
            }
            9 => {
                check(self.app.edit_path.len()==1 && self.app.objects.len()==1, "enter the single-board group")?;
                key(raw, Key::A, ctrl);
            }
            10 => {
                check(self.app.enabled(Action::MakeComponent, ctx), "make a component from the complete slat")?;
                key(raw, Key::G, plain);
            }
            11..=14 => {
                check(matches!(self.app.dialog, Some(Dialog::Name { .. })), "name the slat")?;
                if n == 12 { raw.events.push(Event::Text("Slat".into())); }
                if n == 14 { key(raw, Key::Enter, plain); }
            }
            15 => {
                let scene = self.stored_view_scene()?;
                let old = recall("group")?;
                let row = &rack(&scene)?["children"][0];
                let before = &rack(&old)?["children"][0];
                check(
                    row["component"] == true && row["name"] == "Slat"
                    && row["uid"] == before["uid"] && mesh(&scene,row)? == mesh(&old,before)?
                    && self.app.selected.len()==1 && row["uid"] == self.app.selected[0],
                    "convert the entire member in place",
                )?;
                key(raw, Key::M, plain);
            }
            19 => raw.modifiers = Modifiers::CTRL,
            20 => check(self.app.alternate_mode, "Ctrl activates the copy preview")?,
            21 => raw.events.push(Event::Text("0,2m,0".into())),
            22 | 24 | 36 | 56 | 79 => key(raw, Key::Enter, plain),
            23 => {
                check(self.app.array_seed.is_some(), "retain the first copy for the array")?;
                raw.events.push(Event::Text("2x".into()));
            }
            25 | 37 | 57 | 80 => key(raw, Key::Space, plain),
            26 => {
                let scene = self.stored_view_scene()?;
                let rows = rack(&scene)?["children"].as_array().ok_or("missing copied slats")?;
                check(rows.len()==3 && rows.iter().enumerate().all(|(i,row)| {
                    let y = 2. * i as f32;
                    self.app.objects.iter().any(|o| row["uid"] == o.id && o.bounds == Some([[0.,y,0.],[1.,y+1.,0.]]))
                }), "three slats at two-metre intervals")?;
                check_family(&scene,&scene,0.,None)?;
                remember("array",scene);
                self.app.run(ctx, Action::FitModel);
            }
            30 | 50 | 73 => {
                let scene = self.stored_view_scene()?;
                let rows = &rack(&scene)?["children"];
                check(self.app.selected.len()==1 && rows[if n == 50 {1usize} else {2}]["uid"] == self.app.selected[0], "enter the intended slat")?;
                if n==50 {
                    check_family(&scene,&recall("array")?,0.125,Some(1.))?;
                    check(!self.app.enabled(Action::MakeUnique, ctx), "only the middle instance is private")?;
                }
                key(raw, Key::Enter, ctrl);
            }
            34 | 54 | 77 => {
                let (i, instances) = match n {34 => (2usize,3),54 => (1,1), _ => (2,2)};
                let array = recall("array")?;
                let row = &rack(&array)?["children"][i];
                check(
                    self.app.edit_instances == Some(instances) && self.app.edit_path.len()==2
                    && self.app.part_selection.as_ref().is_some_and(|p| p.counts()==[0,1,0]
                        && row["uid"] == p.id && p.matches(&self.app.selected)),
                    "pick one local edge in the correct occurrence and family",
                )?;
                key(raw, Key::M, plain);
            }
            35 | 55 | 78 => raw.events.push(Event::Text("125mm,0,0".into())),
            38 | 58 | 59 | 85 | 86 => self.app.run(ctx, Action::LeaveGroup),
            39 => {
                check_family(&self.stored_view_scene()?,&recall("array")?,0.125,None)?;
                ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new(UNIQUE)));
            }
            46 => check(self.app.enabled(Action::MakeUnique, ctx) && egui::Popup::is_any_open(ctx), "offer Make Unique on the middle slat")?,
            47..=49 => click(ctx,raw,n-47,UNIQUE)?,
            60 | 87 => {
                let scene = self.stored_view_scene()?;
                check(self.app.dirty && self.app.edit_path.is_empty(), "save the furniture at root")?;
                check_family(&scene,&recall("array")?,if n==60 {0.125} else {0.25},Some(1.125))?;
                remember("saved",scene);
                key(raw, Key::S, ctrl);
            }
            61 | 88 => {}
            62 | 89 | 93 => {
                check(!self.app.dirty && self.stored_view_scene()? == recall("saved")?, "close the exact saved furniture")?;
                self.app.run(ctx, Action::CloseProject);
            }
            63 | 90 | 94 => check(self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(), "return to the untouched seed")?,
            64 | 91 => self.child_values_cycle(ctx,raw,46,FILE)?,
            65 | 92 => check(!self.app.dirty && self.stored_view_scene()? == recall("saved")?, "reopen the exact furniture, view, finishes and reference bindings")?,
            69 => key(raw,Key::Enter,ctrl),
            81 => {
                let edited = self.stored_view_scene()?;
                check_family(&edited,&recall("array")?,0.25,Some(1.125))?;
                check(self.app.dirty && self.app.can_undo,"continued edit is undoable")?;
                remember("edited",edited);
            }
            82 => key(raw, Key::Z, ctrl),
            83 => {
                same_model(recall("saved")?, &self.stored_view_scene()?)?;
                check(!self.app.dirty && self.app.can_redo, "one undo returns to the reopened version")?;
                key(raw, Key::Y, ctrl);
            }
            84 => same_model(recall("edited")?, &self.stored_view_scene()?)?,
            _ => unreachable!(),
        }
        Ok(true)
    }
}
