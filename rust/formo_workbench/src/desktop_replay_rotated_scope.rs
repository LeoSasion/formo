// SPDX-License-Identifier: GPL-3.0-or-later
//! Draw on a member of an open ordinary group and continue the edit after reopening.
use super::{
    Context, Event, Gesture, Key, Modifiers, RawInput, Replay, Tool, Value, check, egui, json, key,
};
use crate::app::Action;
use glam::Vec3;

fn member(scene: &Value) -> Result<(&Value, &Value, &Value), String> {
    let groups = scene["groups"].as_array().ok_or("missing groups")?;
    let [group] = groups.as_slice() else {
        return Err("unexpected root geometry".into());
    };
    let children = group["children"].as_array().ok_or("missing children")?;
    let [child] = children.as_slice() else {
        return Err("expected one panel member".into());
    };
    let slot = child["proto"].as_u64().ok_or("missing panel mesh")? as usize;
    check(
        group["component"] != true && child["component"] != true,
        "ordinary group and independent sheet",
    )?;
    Ok((group, child, &scene["protos"][slot]))
}

impl Replay {
    pub(super) fn rotated_scope_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "rotated-scope.fm";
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
                .with_file_name(format!("rotated-scope-{name}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let start = Vec3::new(2., 2., 0.);
        let along = Vec3::new(3f32.sqrt(), 1., 0.);
        let across = Vec3::new(-0.5, 3f32.sqrt() * 0.5, 0.);
        let corners = [start, start + along, start + along + across, start + across];
        let verify = |open: bool, raised: bool| -> Result<Value, String> {
            let before = recall("sheet")?;
            let (group, child, original) = member(&before)?;
            let scene = self.stored_view_scene()?;
            let (now, row, mesh) = member(&scene)?;
            let [object] = self.app.objects.as_slice() else {
                return Err("leaked panel".into());
            };
            let owner = if open { row } else { now };
            check(
                self.app.edit_instances.is_none()
                    && self.app.edit_path.len() == usize::from(open)
                    && owner["uid"] == object.id
                    && group["uid"] == now["uid"]
                    && child["uid"] == row["uid"]
                    && group["xform"] == now["xform"]
                    && child["xform"] == row["xform"],
                "retain one wrapper and the original direct occurrence at their original positions",
            )?;
            let faces = mesh["faces"].as_array().ok_or("no faces")?;
            let edges = mesh["edges"].as_array().ok_or("no edges")?;
            check(
                faces.len() == if raised { 6 } else { 2 }
                    && edges.len() == if raised { 16 } else { 8 },
                "partition or pull only the original member",
            )?;
            let outer = faces
                .iter()
                .position(|f| f["holes"].is_array())
                .ok_or("missing opening")?;
            let holes = faces[outer]["holes"].as_array().ok_or("no loops")?;
            check(
                holes.len() == 1
                    && holes[0].as_array().is_some_and(|h| h.len() == 4)
                    && faces[outer]["vertices"] == original["faces"][0]["vertices"],
                "preserve the sheet around the opening",
            )?;
            if open && !raised {
                let inner = 1 - outer;
                let source = self
                    .app
                    .viewport
                    .copy_source(&object.id)
                    .ok_or("missing active member")?;
                check(
                    source
                        .internal_face_edges(&[outer, inner])
                        .is_some_and(|e| e.len() == 4)
                        && corners.iter().all(|p| {
                            source
                                .face_corners(inner)
                                .any(|q| glam::DVec3::from(q).as_vec3().distance(*p) < 0.00005)
                        }),
                    "the inner panel shares its four oblique edges with the host",
                )?;
            }
            if raised {
                let session = self.app.session.clone().ok_or("missing session")?;
                let snapshot = self
                    .app
                    .native
                    .as_ref()
                    .ok_or("missing host")?
                    .run(crate::native::Job::Refresh(session))
                    .map_err(|e| format!("{e:?}"))?;
                let display = snapshot.mesh.ok_or("missing edited mesh")?;
                check(
                    corners.iter().all(|p| {
                        display.edges.iter().any(|edge| {
                            [0., 0.25].into_iter().all(|z| {
                                edge.points
                                    .iter()
                                    .any(|q| Vec3::from(*q).distance(*p + Vec3::Z * z) < 0.00005)
                            })
                        })
                    }),
                    "four vertical edges of the 250 mm member pull",
                )?;
            }
            Ok(scene)
        };
        let fixed = || {
            check(
                json!(self.app.viewport.camera_pose()) == recall("camera")?,
                "preserve the camera in the open group",
            )
        };
        eprintln!(
            "{FILE} {n} depth={} objects={} tool={:?}",
            self.app.edit_path.len(),
            self.app.objects.len(),
            self.app.tool
        );
        match n {
            0 => self.child_values_cycle(ctx, raw, 0, FILE)?,
            1 => key(raw, Key::Num1, ctrl),
            2 => self.app.run(ctx, Action::Parallel),
            3 => key(raw, Key::R, plain),
            4..=6 => self.pointer(raw, [0.; 3], button(n - 4))?,
            7 => self.pointer(raw, [0.8, 0.6, 0.], None)?,
            8 => raw.events.push(Event::Text("6000mm × 6000mm".into())),
            9 | 21 | 25 | 47 => key(raw, Key::Enter, plain),
            10 => key(raw, Key::Space, plain),
            11 => self.app.run(ctx, Action::FitModel),
            12 => key(raw, Key::A, ctrl),
            13 => {
                check(
                    self.app.selected.len() == 1 && self.app.enabled(Action::MakeGroup, ctx),
                    "group only the new sheet",
                )?;
                key(raw, Key::G, ctrl);
            }
            14 | 40 => {
                let scene = self.stored_view_scene()?;
                let (group, _, _) = member(&scene)?;
                check(
                    self.app.edit_path.is_empty()
                        && self.app.selected.len() == 1
                        && group["uid"] == self.app.selected[0]
                        && self.app.enabled(Action::EnterGroup, ctx),
                    "select the closed wrapper, not the hidden member",
                )?;
                key(raw, Key::Enter, ctrl);
            }
            15 => {
                let scene = self.stored_view_scene()?;
                let (group, child, _) = member(&scene)?;
                check(
                    self.app.edit_path.len() == 1
                        && self.app.edit_instances.is_none()
                        && self
                            .app
                            .python_console
                            .edit_ids
                            .first()
                            .is_some_and(|g| group["uid"] == *g)
                        && self.app.objects.len() == 1
                        && child["uid"] == self.app.objects[0].id
                        && self.app.enabled(Action::Tool(Tool::RotatedRectangle), ctx),
                    "ordinary member supports drawing",
                )?;
                remember("camera", json!(self.app.viewport.camera_pose()));
                remember("sheet", scene);
                self.app.run(ctx, Action::Tool(Tool::RotatedRectangle));
            }
            16..=18 => self.pointer(raw, start.to_array(), button(n - 16))?,
            19 => self.pointer(raw, [4., 2., 0.], None)?,
            20 => raw.events.push(Event::Text("2m;30".into())),
            22 => {
                check(
                    matches!(&self.app.gesture,Gesture::Sketch{second:Some(p),..} if Vec3::from(*p).distance(start+along)<0.00005),
                    "the member accepts the angled base",
                )?;
                self.pointer(raw, [3., 4., 0.], None)?;
            }
            23 => {
                fixed()?;
                check(
                    self.stored_view_scene()? == recall("sheet")?,
                    "the preview does not modify the group",
                )?;
                capture("preview");
            }
            24 => raw.events.push(Event::Text("1m;0".into())),
            26 => {
                fixed()?;
                remember("split", verify(true, false)?);
                capture("split");
                key(raw, Key::Space, plain);
            }
            27 | 49 => key(raw, Key::Z, ctrl),
            28 => {
                fixed()?;
                check(
                    self.app.edit_path.len() == 1 && self.stored_view_scene()? == recall("sheet")?,
                    "undo keeps the group open and intact",
                )?;
                key(raw, Key::Y, ctrl);
            }
            29 => {
                fixed()?;
                check(
                    verify(true, false)? == recall("split")?,
                    "redo restores only the inner panel",
                )?;
            }
            30 | 52 => self.app.run(ctx, Action::LeaveGroup),
            31 | 53 => {
                remember(
                    if n == 31 { "saved" } else { "solid" },
                    verify(false, n == 53)?,
                );
                key(raw, Key::S, ctrl);
            }
            32 | 54 => {}
            33 | 55 | 60 => {
                let raised = n != 33;
                check(
                    !self.app.dirty
                        && verify(false, raised)?
                            == recall(if raised { "solid" } else { "saved" })?,
                    "close only the saved group",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            34 | 56 | 61 => check(
                self.app.objects.is_empty() && self.app.document_path.as_ref() == Some(&self.path),
                "return to the empty seed",
            )?,
            35 | 57 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            36 => {
                check(
                    verify(false, false)? == recall("saved")?,
                    "reopen one closed group",
                )?;
                capture("closed");
            }
            37..=39 => self.pointer(raw, [1., 1., 0.], button(n - 37))?,
            41 => {
                remember("reopened", verify(true, false)?);
                capture("reentered");
                key(raw, Key::P, plain);
            }
            42..=44 => self.pointer(
                raw,
                (start + (along + across) * 0.5).to_array(),
                button(n - 42),
            )?,
            45 => check(
                matches!(self.app.gesture, Gesture::Extrude { .. }),
                "pick the scoped inner face",
            )?,
            46 => raw.events.push(Event::Text("+250mm".into())),
            48 => {
                remember("pulled", verify(true, true)?);
                key(raw, Key::Space, plain);
            }
            50 => {
                check(
                    verify(true, false)? == recall("reopened")?,
                    "undo only the pull",
                )?;
                key(raw, Key::Y, ctrl);
            }
            51 => {
                check(
                    verify(true, true)? == recall("pulled")?,
                    "redo in the same group",
                )?;
                capture("pulled");
            }
            58 => check(
                verify(false, true)? == recall("solid")?,
                "reopen the original wrapper with the edited member",
            )?,
            59 => capture("reopened"),
            _ => unreachable!(),
        }
        Ok(())
    }
}
