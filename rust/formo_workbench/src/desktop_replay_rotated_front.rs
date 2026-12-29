// SPDX-License-Identifier: GPL-3.0-or-later
//! A clockwise three-click gesture must leave the first corner fixed and the front up.
use super::{
    Context, Event, Gesture, Key, Modifiers, RawInput, Replay, Tool, Value, check, egui, json, key,
};
use crate::app::Action;
use glam::DVec3;

impl Replay {
    pub(super) fn rotated_front_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "rotated-front.fm";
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
                .with_file_name(format!("rotated-front-{name}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let along = DVec3::X * 1.5;
        let across = DVec3::NEG_Y * 0.75;
        let middle = (along + across) * 0.5;
        let fixed = || {
            check(
                json!(self.app.viewport.camera_pose()) == recall("camera")?,
                "preserve the top camera while drawing",
            )
        };
        let front = || -> Result<Value, String> {
            let [panel] = self.app.objects.as_slice() else {
                return Err("expected a single rectangle".into());
            };
            let source = self
                .app
                .viewport
                .copy_source(&panel.id)
                .ok_or("missing visible rectangle")?;
            let (center, normal) = source.face_view(0).ok_or("missing rectangle face")?;
            let ring: Vec<_> = source.face_corners(0).map(DVec3::from).collect();
            let expected = [DVec3::ZERO, across, along + across, along];
            let scene = self.stored_view_scene()?;
            check(
                scene["protos"][0]["faces"]
                    .as_array()
                    .is_some_and(|faces| faces.len() == 1)
                    && DVec3::from(normal).dot(DVec3::Z) > 0.99999
                    && DVec3::from(center).distance(middle) < 0.00005
                    && ring.len() == 4
                    && ring
                        .iter()
                        .zip(expected)
                        .all(|(point, target)| point.distance(target) < 0.00005),
                &format!(
                    "upward front, fixed origin, then 750 mm width and 1500 mm base: {ring:?}, normal {normal:?}"
                ),
            )?;
            Ok(scene)
        };
        let pulled = || -> Result<Value, String> {
            let [solid] = self.app.objects.as_slice() else {
                return Err("expected a single solid".into());
            };
            let [lo, hi] = solid.bounds.ok_or("missing pulled bounds")?;
            let scene = self.stored_view_scene()?;
            let mesh = &scene["protos"][0];
            check(
                DVec3::from(lo.map(f64::from)).distance(across) < 0.00005
                    && DVec3::from(hi.map(f64::from)).distance(along + DVec3::Z * 0.2) < 0.00005
                    && mesh["faces"].as_array().is_some_and(|f| f.len() == 6)
                    && mesh["edges"].as_array().is_some_and(|e| e.len() == 12),
                "pull the reopened front 200 mm above the unchanged rectangle",
            )?;
            Ok(scene)
        };
        eprintln!(
            "{FILE} {n} tool={:?} objects={}",
            self.app.tool,
            self.app.objects.len()
        );
        match n {
            0 => self.child_values_cycle(ctx, raw, 0, FILE)?,
            1 => key(raw, Key::Num1, ctrl),
            2 => self.app.run(ctx, Action::Parallel),
            3 => {
                check(
                    self.app.objects.is_empty() && !self.app.viewport.camera_pose().perspective,
                    "blank parallel view",
                )?;
                remember("camera", json!(self.app.viewport.camera_pose()));
                self.app.run(ctx, Action::Tool(Tool::RotatedRectangle));
            }
            4..=9 => {
                check(
                    self.app.tool == Tool::RotatedRectangle,
                    "rotated rectangle tool",
                )?;
                let at = if n < 7 { DVec3::ZERO } else { along };
                self.pointer(raw, at.as_vec3().to_array(), button((n - 4) % 3))?;
            }
            10..=13 => {
                fixed()?;
                check(
                    self.app.objects.is_empty()
                        && matches!(&self.app.gesture,Gesture::Sketch{second:Some(end),..}
                    if DVec3::from(end.map(f64::from)).distance(along)<0.00005),
                    "the base remains an uncommitted preview",
                )?;
                if n == 11 {
                    capture("preview");
                } else {
                    self.pointer(
                        raw,
                        (along + across).as_vec3().to_array(),
                        button(if n == 10 { 0 } else { n - 11 }),
                    )?;
                }
            }
            14 => {
                fixed()?;
                remember("drawn", front()?);
                capture("front");
                key(raw, Key::Space, plain);
            }
            15 | 30 => key(raw, Key::Z, ctrl),
            16 => {
                fixed()?;
                check(
                    self.app.objects.is_empty() && self.app.can_redo,
                    "single undo restores blank model",
                )?;
                key(raw, Key::Y, ctrl);
            }
            17 => {
                fixed()?;
                check(
                    front()? == recall("drawn")?,
                    "redo keeps the first corner and winding",
                )?;
                key(raw, Key::S, ctrl);
            }
            18 | 33 => {}
            19 | 34 | 39 => {
                check(!self.app.dirty, "close only a saved project")?;
                if n == 19 {
                    check(front()? == recall("drawn")?, "save the upright front")?;
                } else {
                    check(
                        pulled()? == recall("pulled")?,
                        "preserve the verified push/pull",
                    )?;
                }
                self.app.run(ctx, Action::CloseProject);
            }
            20 | 35 | 40 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to empty seed",
            )?,
            21 | 36 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            22 => {
                check(
                    !self.app.dirty && front()? == recall("drawn")?,
                    "reopen with original corner order and normal",
                )?;
                capture("reopened");
                key(raw, Key::P, plain);
            }
            23..=25 => self.pointer(raw, middle.as_vec3().to_array(), button(n - 23))?,
            26 => {
                check(
                    matches!(self.app.gesture, Gesture::Extrude { .. }),
                    "pick the reopened face",
                )?;
                raw.events.push(Event::Text("+200mm".into()));
            }
            27 => key(raw, Key::Enter, plain),
            28 => {
                remember("pulled", pulled()?);
                key(raw, Key::Space, plain);
            }
            29 => capture("pulled"),
            31 => {
                check(
                    front()? == recall("drawn")?,
                    "undo the pull and recover the original winding",
                )?;
                key(raw, Key::Y, ctrl);
            }
            32 => {
                check(pulled()? == recall("pulled")?, "redo the same solid")?;
                key(raw, Key::S, ctrl);
            }
            37 => check(pulled()? == recall("pulled")?, "reopen the edited solid")?,
            38 => capture("solid"),
            _ => unreachable!(),
        }
        Ok(())
    }
}
