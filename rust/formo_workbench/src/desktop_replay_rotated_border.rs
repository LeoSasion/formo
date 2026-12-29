// SPDX-License-Identifier: GPL-3.0-or-later
//! Start at a proven edge midpoint and reuse the boundary of the drawn sheet.
use super::{
    Context, Event, Gesture, Key, Modifiers, RawInput, Replay, Tool, Value, check, egui, json, key,
};
use crate::app::Action;
use glam::Vec3;

impl Replay {
    pub(super) fn rotated_border_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "rotated-border.fm";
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
                .with_file_name(format!("rotated-border-{name}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let fixed = || {
            check(
                json!(self.app.viewport.camera_pose()) == recall("camera")?,
                "partition preserves the fitted camera",
            )
        };
        let a = Vec3::new(3., 0., 0.);
        let b = Vec3::new(4.5, 0., 0.);
        let panel = [a, b, b + Vec3::Y, a + Vec3::Y];
        let center = [3.75, 0.5, 0.];
        let verify = || -> Result<(Value, usize), String> {
            let before = recall("sheet")?;
            let scene = self.stored_view_scene()?;
            let [obj] = self.app.objects.as_slice() else {
                return Err("expected only the original sheet".into());
            };
            check(
                scene["groups"]
                    .as_array()
                    .is_some_and(|g| g.len() == 1 && g[0]["uid"] == obj.id)
                    && before["groups"][0]["uid"] == obj.id,
                "keep the original sheet occurrence",
            )?;
            let mesh = &scene["protos"][0];
            let faces = mesh["faces"].as_array().ok_or("missing faces")?;
            let edges = mesh["edges"].as_array().ok_or("missing edges")?;
            check(
                faces.len() == 2
                    && edges.len() == 9
                    && faces.iter().all(|face| !face["holes"].is_array()),
                "one open notch and one adjacent panel, not a hole or a second overlay",
            )?;
            let src = self
                .app
                .viewport
                .copy_source(&obj.id)
                .ok_or("missing divided sheet")?;
            let inner = (0..2)
                .find(|&i| src.face_corners(i).count() == 4)
                .ok_or("missing rectangular face")?;
            let outer = 1 - inner;
            let shared = src
                .internal_face_edges(&[inner, outer])
                .ok_or("missing incidence")?;
            let corners = |i| {
                src.face_corners(i)
                    .map(|p| glam::DVec3::from(p).as_vec3())
                    .collect::<Vec<_>>()
            };
            let rim = corners(inner);
            let outside = corners(outer);
            let host = [
                Vec3::ZERO,
                a,
                a + Vec3::Y,
                b + Vec3::Y,
                b,
                Vec3::X * 6.,
                Vec3::new(6., 6., 0.),
                Vec3::Y * 6.,
            ];
            let contains =
                |points: &[Vec3], p: Vec3| points.iter().any(|q| q.distance(p) < 0.00005);
            check(
                shared.len() == 3
                    && panel.iter().all(|p| contains(&rim, *p))
                    && outside.len() == 8
                    && host.iter().all(|p| contains(&outside, *p)),
                "only three shared edges; the old straight edge is split at the two base corners",
            )?;
            Ok((scene, inner))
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
            3 => key(raw, Key::R, plain),
            4..=6 => self.pointer(raw, [0.; 3], button(n - 4))?,
            7 => self.pointer(raw, [0.8, 0.6, 0.], None)?,
            8 => raw.events.push(Event::Text("6000mm × 6000mm".into())),
            9 | 18 | 22 | 38 => key(raw, Key::Enter, plain),
            10 => key(raw, Key::Space, plain),
            11 => self.app.run(ctx, Action::FitModel),
            12 => {
                let scene = self.stored_view_scene()?;
                check(
                    self.app.objects.len() == 1
                        && scene["protos"][0]["faces"]
                            .as_array()
                            .is_some_and(|v| v.len() == 1),
                    "one original face",
                )?;
                remember("sheet", scene);
                remember("camera", json!(self.app.viewport.camera_pose()));
                self.app.run(ctx, Action::Tool(Tool::RotatedRectangle));
            }
            13..=15 => self.pointer(raw, a.to_array(), button(n - 13))?,
            16 => {
                let sheet = recall("sheet")?;
                let pick = self
                    .app
                    .plane
                    .rotated_start
                    .as_deref()
                    .ok_or("missing edge pick")?;
                check(
                    pick.replay_border()
                        == Some((sheet["groups"][0]["uid"].as_str().ok_or("missing uid")?, 0))
                        && matches!(&self.app.gesture,Gesture::Sketch{start,second:None} if Vec3::from(start.position).distance(a)<0.00005),
                    "first point is a real border midpoint on the initial face",
                )?;
                capture("border");
                self.pointer(raw, b.to_array(), None)?;
            }
            17 => raw.events.push(Event::Text("1.5m;0".into())),
            19 => {
                check(
                    matches!(&self.app.gesture,Gesture::Sketch{second:Some(p),..} if Vec3::from(*p).distance(b)<0.00005),
                    "base runs along the boundary in +X",
                )?;
                self.pointer(raw, (b + Vec3::Y).to_array(), None)?;
            }
            20 => {
                fixed()?;
                check(
                    self.stored_view_scene()? == recall("sheet")?,
                    "preview only",
                )?;
                capture("preview");
            }
            21 => raw.events.push(Event::Text("1m;0".into())),
            23 => {
                fixed()?;
                remember("split", verify()?.0);
                capture("split");
                key(raw, Key::Space, plain);
            }
            24 | 41 => key(raw, Key::Z, ctrl),
            25 => {
                fixed()?;
                check(
                    self.stored_view_scene()? == recall("sheet")?,
                    "one undo restores the uninterrupted edge",
                )?;
                key(raw, Key::Y, ctrl);
            }
            26 => {
                fixed()?;
                check(
                    verify()?.0 == recall("split")?,
                    "redo restores the exact partition",
                )?;
                key(raw, Key::S, ctrl);
            }
            27 | 43 => {}
            28 | 44 => {
                check(
                    !self.app.dirty && verify()?.0 == recall("split")?,
                    "close the verified partition",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            29 | 45 => check(
                self.app.objects.is_empty() && self.app.document_path.as_ref() == Some(&self.path),
                "return to seed",
            )?,
            30 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            31 => {
                check(
                    !self.app.dirty && verify()?.0 == recall("split")?,
                    "reopen with the same sheet and shared edges",
                )?;
                capture("reopened");
            }
            32 => key(raw, Key::P, plain),
            33..=35 => self.pointer(raw, center, button(n - 33))?,
            36 => {
                let (scene, face) = verify()?;
                check(
                    matches!(&self.app.gesture,Gesture::Extrude{id,region:Some(i),..} if scene["groups"][0]["uid"]==*id && usize::from(*i)==face),
                    "pick precisely the smaller face for push/pull",
                )?;
                capture("picked");
            }
            37 => raw.events.push(Event::Text("+250mm".into())),
            39 => {
                let scene = self.stored_view_scene()?;
                let original = recall("sheet")?;
                let session = self.app.session.clone().ok_or("missing session")?;
                let drawing = self
                    .app
                    .native
                    .as_ref()
                    .ok_or("missing host")?
                    .run(crate::native::Job::Refresh(session))
                    .map_err(|e| format!("{e:?}"))?;
                let mesh = drawing.mesh.ok_or("missing raised panel")?;
                check(
                    self.app.objects.len() == 1
                        && scene["groups"][0]["uid"] == original["groups"][0]["uid"]
                        && mesh.edges.len() == 17
                        && panel.iter().all(|p| {
                            mesh.edges.iter().any(|e| {
                                [0., 0.25].into_iter().all(|z| {
                                    e.points.iter().any(|q| {
                                        Vec3::from(*q).distance(*p + Vec3::Z * z) < 0.00005
                                    })
                                })
                            })
                        }),
                    "raise just the panel by 250 mm, keeping the support in the same mesh",
                )?;
                key(raw, Key::Space, plain);
            }
            40 => capture("pulled"),
            42 => {
                check(
                    verify()?.0 == recall("split")?,
                    "undo the pull independently after reopen",
                )?;
                if self.app.dirty {
                    key(raw, Key::S, ctrl);
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}
