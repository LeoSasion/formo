// SPDX-License-Identifier: GPL-3.0-or-later
//! Use a world bearing to split the local rim of a rotated occurrence.
use super::{
    Context, Event, Gesture, Key, Modifiers, RawInput, Replay, Tool, Value, check, egui, json, key,
};
use crate::app::Action;
use glam::Vec3;

impl Replay {
    pub(super) fn rotated_placed_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "rotated-placed.fm";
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
                .with_file_name(format!("rotated-placed-{name}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let fixed = || {
            check(
                json!(self.app.viewport.camera_pose()) == recall("camera")?,
                "partition preserves the fitted camera",
            )
        };

        let (sin, cos) = 30_f64.to_radians().sin_cos();
        let world =
            |x: f64, y: f64| Vec3::new((x * cos - y * sin) as f32, (x * sin + y * cos) as f32, 0.);
        let [a, b, c, d] = [world(3., 0.), world(4.5, 0.), world(4.5, 1.), world(3., 1.)];
        let center = world(3.75, 0.5).to_array();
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
                    && before["groups"][0]["uid"] == obj.id
                    && before["groups"][0]["xform"] == scene["groups"][0]["xform"],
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
                d,
                c,
                b,
                world(6., 0.),
                world(6., 6.),
                world(0., 6.),
            ];
            let near = |p: Vec3, q: Vec3| p.distance(q) < 0.00005;
            let contains = |points: &[Vec3], p: Vec3| points.iter().any(|&q| near(p, q));
            let segment = |i, u, v| {
                src.edge(i).is_some_and(|edge| {
                    let pair = edge.map(|p| glam::DVec3::from(p).as_vec3());
                    contains(&pair, u) && contains(&pair, v)
                })
            };
            check(
                shared.len() == 3
                    && [(b, c), (c, d), (d, a)]
                        .iter()
                        .all(|&(u, v)| shared.iter().any(|&i| segment(i, u, v)))
                    && (0..edges.len()).filter(|&i| segment(i, a, b)).count() == 1
                    && [a, b, c, d].iter().all(|p| contains(&rim, *p))
                    && outside.len() == 8
                    && host.iter().all(|p| contains(&outside, *p)),
                "three shared seams and exactly one exposed base in the rotated occurrence",
            )?;
            Ok((scene, inner))
        };
        eprintln!(
            "{FILE} {n} objects={} tool={:?}",
            self.app.objects.len(),
            self.app.tool
        );
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, FILE)?,
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","as":"panel","size":[6,6]},
                    {"op":"rotate","target":{"ref":"panel"},"axis":"z","degrees":30,"pivot":[0,0,0]}
                ]}),
            )?,
            10 | 14 => key(raw, Key::Enter, plain),
            4 => {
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
            5..=7 => self.pointer(raw, a.to_array(), button(n - 5))?,
            8 => {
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
            9 => raw.events.push(Event::Text("1.5m;30".into())),
            11 => {
                check(
                    matches!(&self.app.gesture,Gesture::Sketch{second:Some(p),..} if Vec3::from(*p).distance(b)<0.00005),
                    "base runs along the rotated boundary at 30 degrees",
                )?;
                self.pointer(raw, c.to_array(), None)?;
            }
            12 => {
                fixed()?;
                check(
                    self.stored_view_scene()? == recall("sheet")?,
                    "preview only",
                )?;
                capture("preview");
            }
            13 => raw.events.push(Event::Text("1m;0".into())),
            15 => {
                fixed()?;
                remember("split", verify()?.0);
                capture("split");
                key(raw, Key::Space, plain);
            }
            16 => key(raw, Key::Z, ctrl),
            17 => {
                fixed()?;
                check(
                    self.stored_view_scene()? == recall("sheet")?,
                    "one undo restores the uninterrupted edge",
                )?;
                key(raw, Key::Y, ctrl);
            }
            18 => {
                fixed()?;
                check(
                    verify()?.0 == recall("split")?,
                    "redo restores the exact partition",
                )?;
                key(raw, Key::S, ctrl);
            }
            19 => {}
            20 | 30 => {
                check(
                    !self.app.dirty && verify()?.0 == recall("split")?,
                    "close the verified partition",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            21 | 31 => check(
                self.app.objects.is_empty() && self.app.document_path.as_ref() == Some(&self.path),
                "return to seed",
            )?,
            22 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            23 => {
                check(
                    !self.app.dirty && verify()?.0 == recall("split")?,
                    "reopen with the same sheet and shared edges",
                )?;
                capture("reopened");
            }

            24..=26 => self.pointer(raw, center, button(n - 24))?,
            27 => {
                let (scene, face) = verify()?;
                check(
                    self.app.part_selection.as_ref().is_some_and(|p| {
                        p.matches(&self.app.selected)
                            && p.partial()
                            && p.others.is_empty()
                            && p.id == self.app.objects[0].id
                            && p.faces == [face]
                            && p.counts() == [0, 0, 1]
                    }) && scene == recall("split")?,
                    "pick only the new smaller face in the reopened file",
                )?;
            }
            28 => capture("picked"),
            29 => key(raw, Key::Escape, plain),
            _ => unreachable!(),
        }
        Ok(())
    }
}
