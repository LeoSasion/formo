// SPDX-License-Identifier: GPL-3.0-or-later
//! A zero bearing in an reopened group follows its own red axis.
use super::{
    Context, Event, Gesture, Key, Modifiers, RawInput, Replay, Tool, Value, check, egui, json, key,
};
use crate::app::Action;
use glam::Vec3;

// Adding a child can renumber the file-local prototype of the outside sheet.
fn sheet(scene: &Value, row: &Value) -> Result<Value, String> {
    let index = row["proto"].as_u64().ok_or("missing sheet prototype")? as usize;
    let mut resolved = row.clone();
    resolved["proto"] = scene["protos"][index].clone();
    Ok(resolved)
}

impl Replay {
    pub(super) fn rotated_axes_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "rotated-axes.fm";
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        let remember =
            |name: &str, value: Value| ctx.data_mut(|d| d.insert_temp(id.with(name), value));
        let recall = |name: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(name)))
                .ok_or_else(|| format!("missing {name} at {n}"))
        };
        let capture = |label: &str| {
            let path = self
                .path
                .with_file_name(format!("rotated-axes-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let start = Vec3::new(4., 0., 0.);
        let other = start + Vec3::Y * 0.75;
        let width = Vec3::NEG_X * 0.5;
        let verify = || -> Result<Value, String> {
            let before = recall("open")?;
            let scene = self.stored_view_scene()?;
            let group = &scene["groups"][0];
            let old = &before["groups"][0];
            check(
                scene["groups"].as_array().is_some_and(|r| r.len() == 2)
                    && group["uid"] == old["uid"]
                    && group["axes"] == old["axes"]
                    && group["xform"] == old["xform"]
                    && group["children"].as_array().is_some_and(|r| r.len() == 2)
                    && sheet(&scene, &group["children"][0])?
                        == sheet(&before, &old["children"][0])?
                    && sheet(&scene, &scene["groups"][1])? == sheet(&before, &before["groups"][1])?,
                "retain original group, child, axes and outside neighbor",
            )?;
            let new = sheet(&scene, &group["children"][1])?;
            check(
                new["proto"]["faces"]
                    .as_array()
                    .is_some_and(|f| f.len() == 1)
                    && new["proto"]["edges"]
                        .as_array()
                        .is_some_and(|e| e.len() == 4),
                "one new rectangular member",
            )?;
            let session = self.app.session.clone().ok_or("missing session")?;
            let mesh = self
                .app
                .native
                .as_ref()
                .ok_or("missing host")?
                .run(crate::native::Job::Refresh(session))
                .map_err(|e| format!("{e:?}"))?
                .mesh
                .ok_or("missing mesh")?;
            let rim = [start, other, other + width, start + width, start];
            check(
                rim.windows(2).all(|pair| {
                    mesh.edges.iter().any(|edge| {
                        pair.iter().all(|p| {
                            edge.points
                                .iter()
                                .any(|&q| p.distance(Vec3::from(q)) < 0.00005)
                        })
                    })
                }),
                "750 mm base along group red (+Y), 500 mm width along group green (-X)",
            )?;
            Ok(scene)
        };
        let in_group = || {
            check(
                self.app.edit_path.len() == 1
                    && self.app.edit_instances.is_none()
                    && json!(self.app.viewport.camera_pose()) == recall("camera")?,
                "keep the ordinary group open and preserve the top view",
            )
        };
        eprintln!(
            "{FILE} {n} depth={} tool={:?} value={:?}",
            self.app.edit_path.len(),
            self.app.tool,
            self.app.value_text
        );
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, FILE)?,
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","size":[2,1]},
                    {"op":"rectangle","origin":[5,0,0],"size":[1,1]}
                ]}),
            )?,
            4 | 5 => self.pointer(raw, [-0.125, -0.125, 0.], (n == 5).then_some(true))?,
            6 | 7 => self.pointer(raw, [2.125, 1.125, 0.], (n == 7).then_some(false))?,
            8 => {
                check(
                    self.app.selected.len() == 1 && self.app.enabled(Action::MakeGroup, ctx),
                    "group just the left sheet",
                )?;
                key(raw, Key::G, ctrl);
            }
            9 => {
                let axes = Action::Tool(Tool::ChangeAxes);
                check(self.app.enabled(axes, ctx), "change ordinary group axes")?;
                remember("initial", self.stored_view_scene()?);
                self.app.run(ctx, axes);
            }
            10..=12 => self.pointer(raw, [2., 0., 0.], button(n - 10))?,
            13..=15 => self.pointer(raw, [2., 1., 0.], button(n - 13))?,
            16..=18 => self.pointer(raw, [0.; 3], button(n - 16))?,
            19 => {
                let mut scene = self.stored_view_scene()?;
                remember("turned", scene.clone());
                let axes = scene["groups"][0]
                    .as_object_mut()
                    .and_then(|r| r.remove("axes"))
                    .ok_or("missing axes")?;
                check(
                    self.app.tool == Tool::Select
                        && axes
                            == json!([
                                0., 1., 0., 0., -1., 0., 0., 0., 0., 0., 1., 0., 2., 0., 0., 1.
                            ])
                        && scene == recall("initial")?,
                    "change only the axes, never the sheet",
                )?;
                key(raw, Key::S, ctrl);
            }
            20 | 49 => {}
            21 | 50 | 54 => {
                check(
                    !self.app.dirty
                        && self.stored_view_scene()?
                            == recall(if n == 21 { "turned" } else { "saved" })?,
                    "close verified group",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            22 | 51 | 55 => check(
                self.app.objects.is_empty() && self.app.document_path.as_ref() == Some(&self.path),
                "back to seed",
            )?,
            23 | 52 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            24..=26 => {
                if n == 24 {
                    check(
                        self.stored_view_scene()? == recall("turned")?,
                        "reopen the changed axes",
                    )?;
                }
                self.pointer(raw, [0.5, 0.5, 0.], button(n - 24))?;
            }
            27 => key(raw, Key::Enter, ctrl),
            28 => {
                remember("open", self.stored_view_scene()?);
                remember("camera", json!(self.app.viewport.camera_pose()));
                in_group()?;
                self.app.run(ctx, Action::Tool(Tool::RotatedRectangle));
            }
            29..=31 => self.pointer(raw, start.to_array(), button(n - 29))?,
            32 => self.pointer(raw, [4.5, 0.5, 0.], None)?,
            33 => raw.events.push(Event::Text("750mm;0".into())),
            34 => capture("bearing"),
            35 | 40 => key(raw, Key::Enter, plain),
            36 => {
                check(
                    matches!(&self.app.gesture,Gesture::Sketch{second:Some(p),..} if Vec3::from(*p).distance(other)<0.00005),
                    "zero degrees points to +Y before committing",
                )?;
                self.pointer(raw, [3.5, 0.5, 0.], None)?;
            }
            37 => raw.events.push(Event::Text("500mm;0".into())),
            38 => {
                in_group()?;
                check(
                    self.stored_view_scene()? == recall("open")?,
                    "preview is transient",
                )?;
            }
            39 => capture("preview"),
            41 => {
                in_group()?;
                remember("drawn", verify()?);
                key(raw, Key::Space, plain);
            }
            42 => capture("drawn"),
            43 => key(raw, Key::Z, ctrl),
            44 => {
                in_group()?;
                check(
                    self.app.can_redo && self.stored_view_scene()? == recall("open")?,
                    "undo just the added member",
                )?;
                key(raw, Key::Y, ctrl);
            }
            45 => {
                in_group()?;
                check(verify()? == recall("drawn")?, "redo in the same group")?;
            }
            46 => self.app.run(ctx, Action::LeaveGroup),
            47 => {
                check(self.app.edit_path.is_empty(), "closed group")?;
                remember("saved", verify()?);
            }
            48 => key(raw, Key::S, ctrl),
            53 => {
                check(
                    verify()? == recall("saved")?,
                    "reopen the new sheet and the unchanged originals",
                )?;
                capture("reopened");
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}
