// SPDX-License-Identifier: GPL-3.0-or-later
//! Alt pins the first dial's plane, then sets a temporary zero on the width dial.
use super::{
    Context, Event, Gesture, Key, Modifiers, RawInput, Replay, Tool, Value, check, egui, json, key,
};
use crate::{app::Action, viewport::ModelAxis};
use glam::Vec3;

impl Replay {
    pub(super) fn rotated_alt_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "rotated-alt.fm";
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let remember =
            |name: &str, value: Value| ctx.data_mut(|d| d.insert_temp(id.with(name), value));
        let recall = |name: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(name)))
                .ok_or_else(|| format!("missing {name} at {n}"))
        };
        let capture = |name: &str| {
            let path = self.path.with_file_name(format!("rotated-alt-{name}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let fixed = || {
            check(
                json!(self.app.viewport.camera_pose()) == recall("camera")?,
                "keep the same camera while dialing",
            )
        };
        let transient = || {
            fixed()?;
            check(
                self.app.objects.is_empty()
                    && self.stored_view_scene()? == recall("empty")?
                    && json!([
                        self.app.modeling.revision(),
                        self.app.can_undo,
                        self.app.can_redo,
                        self.app.dirty
                    ]) == recall("history")?,
                "no geometry or history until both measurements are confirmed",
            )
        };
        let released = || {
            check(
                !self.app.plane.rotated_pinned
                    && self.app.plane.rotated_baseline.is_none()
                    && self.app.viewport.axis_lock.is_none(),
                "release temporary plane, direction and baseline",
            )
        };
        let baseline = || -> Result<f64, String> {
            let angle = self
                .app
                .plane
                .rotated_baseline
                .ok_or("missing width baseline")?;
            check(
                (angle - 45.).abs() < 1.,
                "cursor near the 45 degree width direction",
            )?;
            Ok(angle)
        };
        let verify = || -> Result<Value, String> {
            released()?;
            let scene = self.stored_view_scene()?;
            let [obj] = self.app.objects.as_slice() else {
                return Err("expected one rectangular panel".into());
            };
            let mesh = &scene["protos"][0];
            let src = self
                .app
                .viewport
                .copy_source(&obj.id)
                .ok_or("missing panel")?;
            // Compare against the measured cursor angle, not an idealised 45 degrees.
            let degrees = recall("zero")?.as_f64().ok_or("lost measured angle")? + 30.;
            let (sin, cos) = degrees.to_radians().sin_cos();
            let width = Vec3::new(0., cos as f32, sin as f32) * 0.5;
            let corners = [Vec3::ZERO, Vec3::X, Vec3::X + width, width];
            check(
                mesh["faces"].as_array().is_some_and(|f| f.len() == 1)
                    && mesh["edges"].as_array().is_some_and(|e| e.len() == 4)
                    && corners.iter().all(|&p| {
                        src.face_corners(0)
                            .any(|q| glam::DVec3::from(q).as_vec3().distance(p) < 0.00005)
                    }),
                "500 mm width at the temporary baseline plus 30 degrees",
            )?;
            Ok(scene)
        };
        eprintln!(
            "{FILE} {n} pin={} axis={:?} baseline={:?} input={:?}",
            self.app.plane.rotated_pinned,
            self.app.viewport.axis_lock,
            self.app.plane.rotated_baseline,
            self.app.value_text
        );
        match n {
            0 => self.child_values_cycle(ctx, raw, 0, FILE)?,
            1 => self.app.run(ctx, Action::Isometric),
            2 => self.app.run(ctx, Action::Parallel),
            3 => {
                remember("camera", json!(self.app.viewport.camera_pose()));
                remember("empty", self.stored_view_scene()?);
                remember(
                    "history",
                    json!([
                        self.app.modeling.revision(),
                        self.app.can_undo,
                        self.app.can_redo,
                        self.app.dirty
                    ]),
                );
                self.app.run(ctx, Action::Tool(Tool::RotatedRectangle));
            }
            4..=6 => self.pointer(
                raw,
                [0.; 3],
                [None, Some(true), Some(false)][usize::from(n - 4)],
            )?,
            7 => {
                check(
                    matches!(&self.app.gesture,Gesture::Sketch{start,second:None}
                    if start.normal==[0.,0.,1.] && Vec3::from(start.position).length()<0.00005)
                        && !self.app.plane.rotated_pinned,
                    "first corner on the horizontal plane",
                )?;
                self.pointer(raw, [1., 0.35, 0.], None)?;
            }
            8 | 17 | 20 | 23 => raw.modifiers = Modifiers::ALT,
            9 | 18 | 21 | 24 => raw.modifiers = plain,
            10 => {
                check(
                    self.app.plane.rotated_pinned && self.app.plane.rotated_baseline.is_none(),
                    "pin only the working plane",
                )?;
                key(raw, Key::ArrowRight, plain);
            }
            11 => self.pointer(raw, [1., 0.4, 0.], None)?,
            12 => {
                transient()?;
                check(
                    self.app.plane.rotated_pinned
                        && self.app.viewport.axis_lock == Some(ModelAxis::X)
                        && matches!(&self.app.gesture,Gesture::Sketch{start,second:None} if start.normal==[0.,0.,1.]),
                    "right arrow locks X within the pinned plane",
                )?;
                capture("pinned");
            }
            13 => raw.events.push(Event::Text("1m".into())),
            14 | 29 => key(raw, Key::Enter, plain),
            15 => {
                released()?;
                check(
                    matches!(&self.app.gesture,Gesture::Sketch{second:Some(end),..}
                    if Vec3::from(*end).distance(Vec3::X)<0.00005),
                    "scalar length follows the pinned X direction despite off-axis hover",
                )?;
                self.pointer(raw, [1., 0.55, 0.55], None)?;
            }
            16 => transient()?,
            19 => {
                remember("first", json!(baseline()?));
                transient()?;
            }
            22 => {
                released()?;
                transient()?;
                capture("cleared");
            }
            25 => {
                let angle = baseline()?;
                check(
                    (angle - recall("first")?.as_f64().ok_or("missing first zero")?).abs() < 0.1,
                    "same pointer restores the same width zero",
                )?;
                remember("zero", json!(angle));
                self.pointer(raw, [1., 0.8, 0.15], None)?;
            }
            26 => {
                transient()?;
                check(
                    json!(baseline()?) == recall("zero")?,
                    "baseline remains fixed after the cursor moves",
                )?;
                capture("baseline");
            }
            27 => raw.events.push(Event::Text("500mm;30".into())),
            28 => {
                transient()?;
                capture("relative");
            }
            30 => {
                fixed()?;
                remember("panel", verify()?);
                key(raw, Key::Space, plain);
            }
            31 => capture("panel"),
            32 => key(raw, Key::Z, ctrl),
            33 => {
                fixed()?;
                released()?;
                check(
                    self.app.can_redo && self.stored_view_scene()? == recall("empty")?,
                    "undo removes only the panel",
                )?;
                key(raw, Key::Y, ctrl);
            }
            34 => {
                fixed()?;
                check(verify()? == recall("panel")?, "redo the relative tilt")?;
                key(raw, Key::S, ctrl);
            }
            35 => {}
            36 | 41 => {
                check(
                    !self.app.dirty && verify()? == recall("panel")?,
                    "close the verified saved panel",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            37 | 42 => check(
                self.app.objects.is_empty() && self.app.document_path.as_ref() == Some(&self.path),
                "return to the empty seed",
            )?,
            38 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            39 => check(
                verify()? == recall("panel")?,
                "reopen the same panel without temporary locks",
            )?,
            40 => capture("reopened"),
            _ => unreachable!(),
        }
        Ok(())
    }
}
