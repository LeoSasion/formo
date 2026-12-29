// SPDX-License-Identifier: GPL-3.0-or-later
//! Ctrl-pick two faces without selecting their rim. Change only their interior seam.
use super::{
    Context, Event, Key, Modifiers, PointerButton, RawInput, Replay, Value, check, egui, json, key,
    preferences::click,
};
use crate::app::Action;

impl Replay {
    pub(super) fn soften_faces_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "soften-faces.fm";
        const SOFTEN: &str = "qa-context-soften";
        const HARDEN: &str = "qa-context-harden";
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        let capture = |label: &str| {
            let path = self
                .path
                .with_file_name(format!("soften-faces-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let pair = |x: f32, i: u16, raw: &mut RawInput| -> Result<(), String> {
            let add = i >= 3;
            self.pointer(
                raw,
                [x + if add { 1.5 } else { 0.5 }, 0.5, 0.],
                button(i % 3),
            )?;
            if add {
                raw.modifiers = ctrl;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = ctrl;
                }
            }
            Ok(())
        };
        let selected = |soft: bool| -> Result<(), String> {
            let parts = self
                .app
                .part_selection
                .as_ref()
                .ok_or("missing selected faces")?;
            check(
                parts.matches(&self.app.selected)
                    && self.app.selected.len() == 1
                    && parts.counts() == [0, 0, 2]
                    && self.app.selected[0] == self.app.objects[0].id
                    && self.app.enabled(Action::SoftenEdges, ctx) != soft
                    && self.app.enabled(Action::HardenEdges, ctx) == soft,
                "only two face picks and only the permitted style action",
            )
        };
        let verify = |soft: bool| -> Result<(), String> {
            let scene = self.stored_view_scene()?;
            let saved = id.with("softened");
            if !matches!(n, 25 | 49) {
                let expected = ctx
                    .data(|d| d.get_temp::<Value>(if soft { saved } else { id }))
                    .ok_or("missing panel snapshot")?;
                return check(scene == expected, "restore the exact panel and its history");
            }
            let mut expected = ctx
                .data(|d| d.get_temp::<Value>(id))
                .ok_or("missing original model")?;
            if soft {
                expected["protos"][0]["edges"][0]["soft"] = json!(true);
            }
            check(
                scene["protos"] == expected["protos"],
                "preserve all rims, hidden wire, finishes and protected seam",
            )?;
            // Each style edit records one new revision without remapping any row.
            let history = "formo.topology.v1";
            let chain = scene["groups"][0]["ext"][history]
                .as_array()
                .ok_or("missing edge style history")?;
            let step = chain.last().ok_or("missing edge style revision")?;
            check(
                chain.len() == if soft { 1 } else { 2 }
                    && step["before"].is_string()
                    && step["after"].is_string()
                    && step["before"] != step["after"]
                    && step["input"] == json!([8, 8, 2])
                    && step["output"] == step["input"]
                    && step["relations"] == json!([]),
                "one style revision retaining all vertex, edge and face indices",
            )?;
            if !soft {
                let prior = ctx
                    .data(|d| d.get_temp::<Value>(saved))
                    .ok_or("missing prior style")?;
                check(
                    chain[0] == prior["groups"][0]["ext"][history][0]
                        && chain[0]["after"] == step["before"],
                    "harden continues the saved edge history",
                )?;
            }
            expected["groups"][0]["ext"][history] = scene["groups"][0]["ext"][history].clone();
            check(
                scene == expected,
                "only the seam style and its revision change",
            )?;
            if soft {
                ctx.data_mut(|d| d.insert_temp(saved, scene));
            }
            Ok(())
        };
        eprintln!(
            "{FILE} {n} selected={} parts={:?}",
            self.app.selected.len(),
            self.app.part_selection.as_ref().map(|p| p.counts())
        );
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, FILE)?,
            1 => {
                let scene = json!({
                    "version":1,"action":"apply","unit":"m","steps":[
                        {"op":"define_layer","name":"Seam"},
                        {"op":"define_material","name":"Blue","rgb":[26,87,200]},
                        {"op":"define_material","name":"Red","rgb":[200,50,20]},
                        {"op":"build_mesh","mesh":{
                            "points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0],[2.5,0,0],[2.5,1,0]],
                            "edges":[[1,4],[6,7]],"hidden":[1],"faces":[[[0,1,4,3]],[[1,2,5,4]]]
                        },"attributes":{
                            "edges":[{"edge":0,"material":"Red"}],
                            "faces":[{"face":0,"material":"Blue","back_material":"Red"}]
                        }},
                        {"op":"build_mesh","mesh":{
                            "points":[[3,0,0],[4,0,0],[5,0,0],[3,1,0],[4,1,0],[5,1,0]],
                            "edges":[[1,4]],"faces":[[[0,1,4,3]],[[1,2,5,4]]]
                        },"attributes":{"edges":[{"edge":0,"layer":"Seam"}]}},
                        {"op":"set_layer_state","name":"Seam","locked":true}
                    ]
                });
                self.app.replay_recipe(ctx, scene)?;
            }
            4..=9 => {
                if n == 4 {
                    let scene = self.stored_view_scene()?;
                    let mesh = &scene["protos"][0];
                    let edges = &mesh["edges"];
                    check(
                        self.app.objects.len() == 2
                            && edges.as_array().is_some_and(|e| e.len() == 8)
                            && edges[0]["a"][0] == 1.
                            && edges[0]["b"][0] == 1.
                            && edges[0]["material"]["mat"] == "Red"
                            && edges[1]["hidden"] == true
                            && mesh["faces"][0]["mat"] == "Blue"
                            && mesh["faces"][0]["back"]["mat"] == "Red"
                            && scene["protos"][1]["edges"][0]["layer"] == "Seam"
                            && self.app.layers.iter().any(|l| l.name == "Seam" && l.locked),
                        "two painted faces plus a separate pair with a locked seam",
                    )?;
                    ctx.data_mut(|d| d.insert_temp(id, scene));
                }
                pair(3., n - 4, raw)?;
            }
            10 => {
                // A locked edge layer excludes this mesh from editable_sources.
                // The two clicks must still resolve to the protected owner.
                check(
                    self.app.selected.len() == 1
                        && self.app.selected[0] == self.app.objects[1].id
                        && self.app.part_selection.is_none()
                        && !self.app.enabled(Action::SoftenEdges, ctx)
                        && !self.app.enabled(Action::HardenEdges, ctx),
                    "locked edge layer keeps its owner selected and both styles disabled",
                )?;
                verify(false)?;
                capture("protected");
            }
            11..=25 | 35..=49 => {
                let soft = n >= 35;
                let item = if soft { HARDEN } else { SOFTEN };
                let step = n - if soft { 35 } else { 11 };
                match step {
                    0..=5 => pair(0., step, raw)?,
                    6 => {
                        selected(soft)?;
                        verify(soft)?;
                        ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new(item)));
                    }
                    7..=9 => {
                        self.pointer(raw, [0.5, 0.5, 0.], button(step - 7))?;
                        if let Some(Event::PointerButton { button, .. }) = raw.events.last_mut() {
                            *button = PointerButton::Secondary;
                        }
                    }
                    10 => {
                        selected(soft)?;
                        capture(if soft { "harden-menu" } else { "soften-menu" });
                    }
                    11..=13 => click(ctx, raw, step - 11, item)?,
                    14 => {
                        verify(!soft)?;
                        capture(if soft { "hard" } else { "soft" });
                    }
                    _ => unreachable!(),
                }
            }
            26 | 50 => key(raw, Key::Z, ctrl),
            27 => {
                verify(false)?;
                check(self.app.can_redo, "undo the seam change in one step")?;
            }
            28 => key(raw, Key::Y, ctrl),
            29 | 51 => {
                verify(true)?;
                if self.app.dirty {
                    key(raw, Key::S, ctrl);
                }
            }
            30 | 52 => {}
            31 | 53 => {
                check(!self.app.dirty, "close only the saved soft panel")?;
                verify(true)?;
                self.app.run(ctx, Action::CloseProject);
            }
            32 | 54 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to seed",
            )?,
            33 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            34 => {
                verify(true)?;
                capture("reopened");
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}
