// SPDX-License-Identifier: GPL-3.0-or-later
//! Aim at a sloped trapezoid, including a pick from its back side.
use super::{
    Context, Event, Key, Modifiers, PointerButton, RawInput, Replay, Value, check, egui, json, key,
    preferences::click,
};
use crate::{
    app::Action,
    viewport::{CubeFace, HomeCamera},
};
use glam::Vec3;

fn check_alignment(before: HomeCamera, after: HomeCamera) -> Result<(), String> {
    // Outer vertex mean differs from the picked point and bounding-box center.
    let target = Vec3::from(after.target);
    let direction = (Vec3::from(after.eye()) - target).normalize();
    check(
        target.distance(Vec3::new(2.5, 2., 2.)) < 1e-5
            && direction.dot(Vec3::new(0., -1., 1.).normalize()) > 0.99999
            && (after.distance - before.distance).abs() < 1e-5
            && (after.fov_deg - before.fov_deg).abs() < 1e-4
            && after.perspective == before.perspective
            && !after.lens.two_point,
        &format!(
            "expected the original oriented normal and unchanged lens: {before:?} -> {after:?}"
        ),
    )
}

impl Replay {
    pub(super) fn align_face_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "align-face.fm";
        const ITEM: &str = "qa-context-align-face";
        let id = egui::Id::new(FILE);
        let pose = self.app.viewport.camera_pose();
        let camera = |name: &str| {
            ctx.data(|d| d.get_temp::<HomeCamera>(id.with(name)))
                .ok_or("missing camera")
        };
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        let capture = |label: &str| {
            let path = self.path.with_file_name(format!("align-face-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let picked = || -> Result<Value, String> {
            let parts = self
                .app
                .part_selection
                .as_ref()
                .ok_or("missing picked face")?;
            check(
                parts.matches(&self.app.selected)
                    && parts.counts() == [0, 0, 1]
                    && self.app.edit_path.is_empty()
                    && self.app.selected.len() == 1,
                "one loose face in the original edit context",
            )?;
            Ok(json!([parts.split_owners(), parts.grip.anchor.position]))
        };
        let state = || -> Result<Value, String> {
            let mut scene = self.stored_view_scene()?;
            // Only view data may change while aligning.
            let model = scene.as_object_mut().ok_or("missing scene")?;
            model.remove("camera");
            model.remove("views");
            Ok(json!([
                scene,
                picked()?,
                self.app.modeling.revision(),
                self.app.can_undo,
                self.app.can_redo
            ]))
        };
        eprintln!(
            "{FILE} {n} target={:?} distance={} perspective={} two_point={}",
            pose.target, pose.distance, pose.perspective, pose.lens.two_point
        );
        match n {
            0 => self.child_values_cycle(ctx, raw, 0, FILE)?,
            1 => {
                let mesh = json!({
                    "points": [[0,0,0],[6,0,0],[4,4,4],[0,4,4]],
                    "faces": [[[0,1,2,3]]]
                });
                let scene = json!({
                    "version":1, "action":"apply", "unit":"m",
                    "steps":[{"op":"build_mesh","mesh":mesh}]
                });
                self.app.replay_recipe(ctx, scene)?;
            }
            2..=46 => {
                let mode = usize::from((n - 2) / 15);
                let step = (n - 2) % 15;
                match step {
                    0 => {
                        self.app.run(ctx, Action::SelectNone);
                        self.app.run(
                            ctx,
                            Action::Standard(if mode == 0 {
                                CubeFace::Back
                            } else {
                                CubeFace::Front
                            }),
                        );
                        self.app.run(
                            ctx,
                            [Action::Parallel, Action::Perspective, Action::TwoPoint][mode],
                        );
                        self.app.run(ctx, Action::FitModel);
                    }
                    1..=3 | 5..=7 => {
                        let right = step >= 5;
                        self.pointer(
                            raw,
                            [3., 1.5, 1.5],
                            button(step - if right { 5 } else { 1 }),
                        )?;
                        if right {
                            if let Some(Event::PointerButton { button, .. }) = raw.events.last_mut()
                            {
                                *button = PointerButton::Secondary;
                            }
                        }
                    }
                    4 => {
                        check(
                            pose.perspective == (mode != 0) && pose.lens.two_point == (mode == 2),
                            "start in requested projection",
                        )?;
                        let prior = state()?;
                        ctx.data_mut(|d| {
                            d.insert_temp(id.with("before"), pose);
                            d.insert_temp(id.with("state"), prior);
                            d.remove::<egui::Pos2>(egui::Id::new(ITEM));
                        });
                    }
                    8 => {}
                    9 | 13 => {
                        let prior = ctx
                            .data(|d| d.get_temp::<Value>(id.with("state")))
                            .ok_or("missing original pick")?;
                        check(
                            state()? == prior,
                            "keep selection, anchor, geometry and history through the menu",
                        )?;
                        if step == 9 {
                            check(pose == camera("before")?, "right click must not reframe")?;
                            if mode == 0 {
                                capture("menu");
                            }
                        } else {
                            check_alignment(camera("before")?, pose)?;
                            capture(["parallel", "perspective", "two-point"][mode]);
                        }
                    }
                    10..=12 => click(ctx, raw, step - 10, ITEM)?,
                    14 => check_alignment(camera("before")?, pose)?,
                    _ => unreachable!(),
                }
            }
            47 => {
                let scene = self.stored_view_scene()?;
                ctx.data_mut(|d| {
                    d.insert_temp(id.with("saved"), pose);
                    d.insert_temp(id.with("scene"), scene);
                });
                key(raw, Key::S, Modifiers::CTRL | Modifiers::COMMAND);
            }
            48 => {}
            49 | 52 | 56 => {
                let saved = ctx
                    .data(|d| d.get_temp::<Value>(id.with("scene")))
                    .ok_or("missing saved model")?;
                let scene = self.stored_view_scene()?;
                check(
                    !self.app.dirty
                        && pose.same_framing(&camera("saved")?)
                        && scene["groups"] == saved["groups"]
                        && scene["protos"] == saved["protos"],
                    "save and reopen the aligned view and original trapezoid",
                )?;
                check_alignment(camera("before")?, pose)?;
                if n == 49 {
                    self.app.run(ctx, Action::CloseProject);
                } else if n == 52 {
                    check(
                        self.app.selected.is_empty(),
                        "reopen without a stale selection",
                    )?;
                } else {
                    picked()?;
                    capture("reopened");
                }
            }
            50 | 58 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to seed",
            )?,
            51 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            53..=55 => self.pointer(raw, [2., 2., 2.], button(n - 53))?,
            57 => self.app.run(ctx, Action::CloseProject),
            _ => unreachable!(),
        }
        Ok(())
    }
}
