// SPDX-License-Identifier: GPL-3.0-or-later
//! Draw a vertical rotated rectangle from two measurements and pull it after reopening.
use super::{
    Context, Event, Gesture, Key, Modifiers, RawInput, Replay, Tool, Value, check, egui, json, key,
};
use crate::app::Action;
use glam::Vec3;

impl Replay {
    pub(super) fn rotated_values_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "rotated-values.fm";
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        let remember =
            |label: &str, value: Value| ctx.data_mut(|d| d.insert_temp(id.with(label), value));
        let recall = |label: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(label)))
                .ok_or_else(|| format!("missing {label} at {n}"))
        };
        let capture = |label: &str| {
            let path = self
                .path
                .with_file_name(format!("rotated-values-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let base = Vec3::new(1.2990381, 0.75, 0.);
        let width = Vec3::Z * 0.5;
        let corners = [Vec3::ZERO, base, base + width, width];
        let fixed = || {
            check(
                json!(self.app.viewport.camera_pose()) == recall("camera")?,
                "drawing preserves the original camera",
            )
        };
        let verify = |solid: bool| -> Result<Value, String> {
            let scene = self.stored_view_scene()?;
            let session = self.app.session.clone().ok_or("missing session")?;
            let drawing = self
                .app
                .native
                .as_ref()
                .ok_or("missing host")?
                .run(crate::native::Job::Refresh(session))
                .map_err(|e| format!("{e:?}"))?;
            let mesh = drawing.mesh.ok_or("missing mesh")?;
            let has = |a: Vec3, b: Vec3| {
                mesh.edges.iter().any(|edge| {
                    let [p, q] = edge.points.map(Vec3::from);
                    let near = |x: Vec3, y: Vec3| x.distance(y) < 0.00005;
                    near(p, a) && near(q, b) || near(p, b) && near(q, a)
                })
            };
            let rim = |offset: Vec3| {
                (0..4).all(|i| has(corners[i] + offset, corners[(i + 1) % 4] + offset))
            };
            check(
                self.app.objects.len() == 1
                    && mesh.edges.len() == if solid { 12 } else { 4 }
                    && scene["protos"][0]["faces"]
                        .as_array()
                        .is_some_and(|faces| faces.len() == if solid { 6 } else { 1 })
                    && rim(Vec3::ZERO),
                "1500 mm base at 30 degrees, 500 mm upright sides and an intact rim",
            )?;
            if solid {
                let normal = base.cross(width).normalize();
                check(
                    [0.2, -0.2].into_iter().any(|depth| {
                        let delta = normal * depth;
                        rim(delta) && corners.iter().all(|&p| has(p, p + delta))
                    }),
                    "a parallel cap and four normal 200 mm sides",
                )?;
            }
            Ok(scene)
        };
        eprintln!(
            "{FILE} {n} objects={} tool={:?} input={:?}",
            self.app.objects.len(),
            self.app.tool,
            self.app.value_text
        );
        match n {
            0 => self.child_values_cycle(ctx, raw, 0, FILE)?,
            1 => key(raw, Key::Num1, ctrl),
            2 => self.app.run(ctx, Action::Parallel),
            3 => {
                check(self.app.objects.is_empty(), "start empty")?;
                remember("camera", json!(self.app.viewport.camera_pose()));
                remember("empty", self.stored_view_scene()?);
                self.app.run(ctx, Action::Tool(Tool::RotatedRectangle));
            }
            4..=6 => {
                check(
                    self.app.tool == Tool::RotatedRectangle,
                    "active rotated rectangle",
                )?;
                self.pointer(raw, [0.; 3], button(n - 4))?;
            }
            7 => self.pointer(raw, [1., 0., 0.], None)?,
            8 => {
                check(
                    matches!(self.app.gesture, Gesture::Sketch { second: None, .. }),
                    "waiting for the first side",
                )?;
                raw.events.push(Event::Text("1500mm;30".into()));
            }
            9 | 13 | 30 => key(raw, Key::Enter, plain),
            10 => {
                fixed()?;
                check(
                    matches!(&self.app.gesture,Gesture::Sketch{second:Some(point),..} if Vec3::from(*point).distance(base)<0.00005)
                        && self.stored_view_scene()? == recall("empty")?,
                    "typed base is still a preview",
                )?;
                self.pointer(raw, [0., 1., 0.], None)?;
            }
            11 => capture("base"),
            12 => raw.events.push(Event::Text("500mm;90".into())),
            14 => {
                fixed()?;
                remember("rectangle", verify(false)?);
                capture("top");
                key(raw, Key::Space, plain);
            }
            15 | 32 => key(raw, Key::Z, ctrl),
            16 => {
                fixed()?;
                check(
                    self.app.objects.is_empty() && self.app.can_redo,
                    "one undo removes the complete face",
                )?;
                key(raw, Key::Y, ctrl);
            }
            17 => {
                fixed()?;
                check(
                    verify(false)? == recall("rectangle")?,
                    "redo restores the complete rectangle",
                )?;
                key(raw, Key::S, ctrl);
            }
            18 | 35 => {}
            19 | 36 | 41 => {
                let solid = n != 19;
                check(
                    !self.app.dirty
                        && verify(solid)? == recall(if solid { "pulled" } else { "rectangle" })?,
                    "close only the verified saved scene",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            20 | 37 | 42 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to seed",
            )?,
            21 | 38 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            22 => {
                check(
                    !self.app.dirty && verify(false)? == recall("rectangle")?,
                    "reopen the upright rectangle",
                )?;
                key(raw, Key::Num2, ctrl);
            }
            23 => self.app.run(ctx, Action::FitModel),
            24 => {
                remember("front", verify(false)?);
                capture("front");
            }
            25 => key(raw, Key::P, plain),
            26..=28 => {
                check(self.app.tool == Tool::Extrude, "push/pull shortcut")?;
                self.pointer(raw, ((base + width) * 0.5).to_array(), button(n - 26))?;
            }
            29 => {
                check(
                    matches!(self.app.gesture, Gesture::Extrude { .. }),
                    "pick the upright face after reopening",
                )?;
                raw.events.push(Event::Text("+200mm".into()));
            }
            31 => {
                remember("pulled", verify(true)?);
                key(raw, Key::Space, plain);
            }
            33 => {
                check(
                    verify(false)? == recall("front")?,
                    "undo only the push/pull",
                )?;
                key(raw, Key::Y, ctrl);
            }
            34 => {
                check(verify(true)? == recall("pulled")?, "redo the 200 mm pull")?;
                key(raw, Key::S, ctrl);
            }
            39 => check(verify(true)? == recall("pulled")?, "reopen the solid")?,
            40 => capture("reopened"),
            _ => unreachable!(),
        }
        Ok(())
    }
}
