// SPDX-License-Identifier: GPL-3.0-or-later
//! A locked plane must not let a tilted panel coincide with its support.
use super::{
    Context, Event, Gesture, Key, Modifiers, RawInput, Replay, Tool, Value, check, egui, json, key,
};
use crate::app::Action;
use glam::Vec3;

pub(super) fn overlap_message(message: &str) -> bool {
    matches!(
        message,
        "矩形与原面重合。请更改宽度倾角，或解锁工作面后重画。"
            | "The rectangle overlaps the original face. Change the tilt or unlock the drawing plane and start again."
    )
}

impl Replay {
    pub(super) fn rotated_lock_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "rotated-lock.fm";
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
            let path = self.path.with_file_name(format!("rotated-lock-{name}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let history = || {
            json!([
                self.app.modeling.revision(),
                self.app.can_undo,
                self.app.can_redo,
                self.app.dirty
            ])
        };
        let base = || -> Result<Value, String> {
            let Gesture::Sketch {
                start,
                second: Some(end),
            } = &self.app.gesture
            else {
                return Err("lost the locked base".into());
            };
            check(
                self.app.tool == Tool::RotatedRectangle
                    && self.app.plane.locked()
                    && start.normal == [0., 1., 0.]
                    && Vec3::from(start.position).distance(Vec3::new(1., 2., 0.)) < 0.00005
                    && Vec3::from(*end).distance(Vec3::new(2., 2., 0.)) < 0.00005,
                "one metre along X on the plane locked to +Y",
            )?;
            Ok(json!([start.position, start.normal, end]))
        };
        let tilted = || -> Result<Value, String> {
            let original = recall("sheet")?;
            let scene = self.stored_view_scene()?;
            check(
                self.app.objects.len() == 2
                    && scene["groups"].as_array().is_some_and(|g| g.len() == 2)
                    && scene["groups"][0] == original["groups"][0]
                    && scene["protos"][0] == original["protos"][0],
                "add one independent panel without touching the support",
            )?;
            let panel = &scene["groups"][1];
            let uid = panel["uid"].as_str().ok_or("no panel ID")?;
            let source = self
                .app
                .viewport
                .copy_source(uid)
                .ok_or("missing tilted occurrence")?;
            let offset = std::f32::consts::FRAC_1_SQRT_2;
            let a = Vec3::new(1., 2., 0.);
            let delta = Vec3::new(0., offset, -offset);
            let corners = [a, a + Vec3::X, a + Vec3::X + delta, a + delta];
            let slot = panel["proto"].as_u64().ok_or("missing tilted definition")? as usize;
            let mesh = &scene["protos"][slot];
            check(
                mesh["edges"].as_array().is_some_and(|e| e.len() == 4)
                    && mesh["faces"].as_array().is_some_and(|f| f.len() == 1)
                    && corners.iter().all(|p| {
                        source
                            .face_corners(0)
                            .any(|q| glam::DVec3::from(q).as_vec3().distance(*p) < 0.00005)
                    }),
                "corrected 45 degree tilt keeps the same base and drops both far corners",
            )?;
            Ok(scene)
        };
        eprintln!(
            "{FILE} {n} input={:?} invalid={} objects={}",
            self.app.value_text,
            self.app.value_invalid,
            self.app.objects.len()
        );
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, FILE)?,
            1 => {
                let steps = json!([{"op":"rectangle","size":[6,6]}]);
                let request = json!({"version":1,"action":"apply","unit":"m","steps":steps});
                self.app.replay_recipe(ctx, request)?;
            }
            4 => {
                check(self.app.objects.len() == 1, "one square support")?;
                remember("sheet", self.stored_view_scene()?);
                remember("history", history());
                self.app.run(ctx, Action::Tool(Tool::RotatedRectangle));
            }
            5..=7 => self.pointer(
                raw,
                [1., 2., 0.],
                [None, Some(true), Some(false)][usize::from(n - 5)],
            )?,
            8 => key(raw, Key::ArrowLeft, plain),
            9 => raw.events.push(Event::Text("1m;0".into())),
            10 | 12 | 15 => key(raw, Key::Enter, plain),
            11 => {
                remember("base", base()?);
                raw.events.push(Event::Text("1m;90".into()));
            }
            13 => {
                let message = self
                    .app
                    .error
                    .as_deref()
                    .ok_or("expected a coincident panel rejection")?;
                check(
                    overlap_message(message)
                        && self.app.value_invalid
                        && self.app.value_text == "1m;90"
                        && base()? == recall("base")?
                        && history() == recall("history")?
                        && self.stored_view_scene()? == recall("sheet")?,
                    "reject exactly the overlap while retaining input, anchor, lock and history",
                )?;
                capture("refused");
            }
            14 => {
                check(
                    self.app.error.as_deref().is_some_and(overlap_message),
                    "show the explanation until the user types again",
                )?;
                raw.events.push(Event::Text("1m;45".into()));
            }
            16 => {
                check(
                    self.app.error.is_none() && !self.app.value_invalid && self.app.can_undo,
                    "accept the replacement tilt",
                )?;
                remember("panel", tilted()?);
                key(raw, Key::Space, plain);
            }
            17 => key(raw, Key::Z, ctrl),
            18 => {
                check(
                    self.app.can_redo && self.stored_view_scene()? == recall("sheet")?,
                    "one undo leaves only the original support",
                )?;
                key(raw, Key::Y, ctrl);
            }
            19 => {
                check(
                    tilted()? == recall("panel")?,
                    "redo only the corrected panel",
                )?;
                key(raw, Key::Num2, ctrl);
            }
            20 => self.app.run(ctx, Action::FitModel),
            21 => {
                remember("saved", tilted()?);
                capture("front");
            }
            22 => key(raw, Key::S, ctrl),
            23 => {}
            24 | 29 => {
                check(
                    !self.app.dirty && tilted()? == recall("saved")?,
                    "save and reopen both exact surfaces",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            25 | 30 => check(
                self.app.objects.is_empty() && self.app.document_path.as_ref() == Some(&self.path),
                "return to empty seed",
            )?,
            26 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            27 => check(
                tilted()? == recall("saved")?,
                "both corrected corners survive reopening",
            )?,
            28 => capture("reopened"),
            _ => unreachable!(),
        }
        Ok(())
    }
}
