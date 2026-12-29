// SPDX-License-Identifier: GPL-3.0-or-later
//! Divide a mouse-drawn sheet with an oblique rectangle and pull its inner face.
use super::{
    Context, Event, Gesture, Key, Modifiers, RawInput, Replay, Tool, Value, check, egui, json, key,
};
use crate::app::Action;
use glam::Vec3;

impl Replay {
    pub(super) fn rotated_inset_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "rotated-inset.fm";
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
        let capture = |name: &str| {
            let path = self
                .path
                .with_file_name(format!("rotated-inset-{name}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let start = Vec3::new(2., 2., 0.);
        let along = Vec3::new(3f32.sqrt(), 1., 0.);
        let across = Vec3::new(-0.5, 3f32.sqrt() * 0.5, 0.);
        let corners = [start, start + along, start + along + across, start + across];
        let middle = start + (along + across) * 0.5;
        let verify = |raised: bool| -> Result<Value, String> {
            let before = recall("sheet")?;
            let scene = self.stored_view_scene()?;
            let [object] = self.app.objects.as_slice() else {
                return Err("expected one original sheet".into());
            };
            let uid = &before["groups"][0]["uid"];
            check(
                *uid == object.id
                    && scene["groups"]
                        .as_array()
                        .is_some_and(|g| g.len() == 1 && g[0]["uid"] == *uid),
                "retain the original object without a detached rectangle",
            )?;
            let mesh = &scene["protos"][0];
            let faces = mesh["faces"].as_array().ok_or("missing faces")?;
            let edges = mesh["edges"].as_array().ok_or("missing edges")?;
            check(
                faces.len() == if raised { 6 } else { 2 }
                    && edges.len() == if raised { 16 } else { 8 },
                "one holed host, one panel and only the expected side walls",
            )?;
            let outer = faces
                .iter()
                .position(|f| f["holes"].is_array())
                .ok_or("no divided outer face")?;
            let holes = faces[outer]["holes"].as_array().ok_or("no holes")?;
            let hole = holes
                .first()
                .and_then(Value::as_array)
                .ok_or("no inner rim")?;
            check(
                holes.len() == 1
                    && hole.len() == 4
                    && faces[outer]["vertices"] == before["protos"][0]["faces"][0]["vertices"],
                "one inner rim and unchanged outer sheet",
            )?;
            if !raised {
                let inner = 1 - outer;
                let rim = faces[inner]["vertices"]
                    .as_array()
                    .ok_or("missing inner panel")?;
                check(rim.len() == 4, "rectangle has four corners")?;
                let first = hole
                    .iter()
                    .position(|p| *p == rim[0])
                    .ok_or("rim and hole do not meet")?;
                let source = self
                    .app
                    .viewport
                    .copy_source(&object.id)
                    .ok_or("missing visible sheet")?;
                check(
                    (0..4).all(|i| rim[i] == hole[(first + 4 - i) % 4])
                        && source
                            .internal_face_edges(&[outer, inner])
                            .is_some_and(|e| e.len() == 4)
                        && corners.iter().all(|corner| {
                            source
                                .face_corners(inner)
                                .any(|p| glam::DVec3::from(p).as_vec3().distance(*corner) < 0.00005)
                        }),
                    "opposite loops share the four intended 30-degree panel edges",
                )?;
            } else {
                let session = self.app.session.clone().ok_or("missing session")?;
                let drawing = self
                    .app
                    .native
                    .as_ref()
                    .ok_or("missing host")?
                    .run(crate::native::Job::Refresh(session))
                    .map_err(|e| format!("{e:?}"))?;
                let display = drawing.mesh.ok_or("missing display mesh")?;
                check(
                    display.edges.len() == 16
                        && corners.iter().all(|corner| {
                            display.edges.iter().any(|e| {
                                [0., 0.25].into_iter().all(|z| {
                                    e.points.iter().any(|p| {
                                        Vec3::from(*p).distance(*corner + Vec3::Z * z) < 0.00005
                                    })
                                })
                            })
                        }),
                    "all four corners have 250 mm high sides",
                )?;
            }
            Ok(scene)
        };
        let fixed = || {
            check(
                json!(self.app.viewport.camera_pose()) == recall("camera")?,
                "inset keeps the fitted camera",
            )
        };
        eprintln!(
            "{FILE} {n} objects={} tool={:?}",
            self.app.objects.len(),
            self.app.tool
        );
        match n {
            0 => self.child_values_cycle(ctx, raw, 0, FILE)?,
            1 => key(raw, Key::Num1, ctrl),
            2 => self.app.run(ctx, Action::Parallel),
            3 => {
                check(self.app.objects.is_empty(), "blank project")?;
                remember("empty-camera", json!(self.app.viewport.camera_pose()));
                key(raw, Key::R, plain);
            }
            4..=6 => self.pointer(raw, [0.; 3], button(n - 4))?,
            7 => self.pointer(raw, [0.8, 0.6, 0.], None)?,
            8 => raw.events.push(Event::Text("6000mm × 6000mm".into())),
            9 | 18 | 22 | 38 => key(raw, Key::Enter, plain),
            10 => {
                check(
                    self.app.objects.len() == 1
                        && json!(self.app.viewport.camera_pose()) == recall("empty-camera")?,
                    "one sheet without a camera change",
                )?;
                key(raw, Key::Space, plain);
            }
            11 => self.app.run(ctx, Action::FitModel),
            12 => {
                remember("sheet", self.stored_view_scene()?);
                remember("camera", json!(self.app.viewport.camera_pose()));
                self.app.run(ctx, Action::Tool(Tool::RotatedRectangle));
            }
            13..=15 => self.pointer(raw, start.to_array(), button(n - 13))?,
            16 => self.pointer(raw, [4., 2., 0.], None)?,
            17 => raw.events.push(Event::Text("2m;30".into())),
            19 => {
                check(
                    matches!(&self.app.gesture,Gesture::Sketch{second:Some(p),..} if Vec3::from(*p).distance(start+along)<0.00005),
                    "first edge follows the typed angle",
                )?;
                self.pointer(raw, [3., 4., 0.], None)?;
            }
            20 => {
                fixed()?;
                check(
                    self.stored_view_scene()? == recall("sheet")?,
                    "preview does not divide the sheet",
                )?;
                capture("preview");
            }
            21 => raw.events.push(Event::Text("1m;0".into())),
            23 => {
                fixed()?;
                remember("split", verify(false)?);
                capture("split");
                key(raw, Key::Space, plain);
            }
            24 | 40 => key(raw, Key::Z, ctrl),
            25 => {
                fixed()?;
                check(
                    self.stored_view_scene()? == recall("sheet")?,
                    "one undo removes only the inner loop",
                )?;
                key(raw, Key::Y, ctrl);
            }
            26 => {
                fixed()?;
                check(
                    verify(false)? == recall("split")?,
                    "redo restores the shared rim",
                )?;
                key(raw, Key::S, ctrl);
            }
            27 | 43 => {}
            28 | 44 | 49 => {
                let raised = n != 28;
                check(
                    !self.app.dirty
                        && verify(raised)? == recall(if raised { "pulled" } else { "split" })?,
                    "close a verified save",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            29 | 45 | 50 => check(
                self.app.objects.is_empty() && self.app.document_path.as_ref() == Some(&self.path),
                "return to empty seed",
            )?,
            30 | 46 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            31 => {
                check(
                    verify(false)? == recall("split")?,
                    "reopen the two connected faces",
                )?;
                capture("reopened");
            }
            32 => key(raw, Key::P, plain),
            33..=35 => self.pointer(raw, middle.to_array(), button(n - 33))?,
            36 => {
                check(
                    matches!(self.app.gesture, Gesture::Extrude { .. }),
                    "pick the inner face",
                )?;
                capture("picked");
            }
            37 => raw.events.push(Event::Text("+250mm".into())),
            39 => {
                remember("pulled", verify(true)?);
                key(raw, Key::Space, plain);
            }
            41 => {
                check(
                    verify(false)? == recall("split")?,
                    "undo leaves the connected panel",
                )?;
                key(raw, Key::Y, ctrl);
            }
            42 => {
                check(
                    verify(true)? == recall("pulled")?,
                    "redo keeps the original object",
                )?;
                key(raw, Key::S, ctrl);
            }
            47 => check(
                verify(true)? == recall("pulled")?,
                "reopen with all four side walls",
            )?,
            48 => capture("pulled"),
            _ => unreachable!(),
        }
        Ok(())
    }
}
