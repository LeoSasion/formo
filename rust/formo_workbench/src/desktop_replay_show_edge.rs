// SPDX-License-Identifier: GPL-3.0-or-later
//! Two hidden intervals share a vertex. Restore only the one under the pointer.
use super::{
    Context, Event, Key, Modifiers, PointerButton, RawInput, Replay, Value, check, egui, json, key,
    preferences::click,
};
use crate::app::Action;

fn restored(mut before: Value, after: &Value, edge: usize) -> Result<(), String> {
    let row = before["protos"][0]["edges"][edge]
        .as_object_mut()
        .ok_or("missing seam")?;
    for flag in ["hidden", "soft"] {
        check(
            row.remove(flag) == Some(json!(true)),
            "restore a hidden soft interval",
        )?;
    }
    const HISTORY: &str = "formo.topology.v1";
    let changes = &after["groups"][0]["ext"][HISTORY];
    let chain = changes.as_array().ok_or("missing style history")?;
    let step = chain.last().ok_or("missing style revision")?;
    check(
        chain.len() == edge + 1
            && step["before"].is_string()
            && step["after"].is_string()
            && step["before"] != step["after"]
            && step["input"] == json!([9, 12, 4])
            && step["output"] == step["input"]
            && step["relations"] == json!([]),
        "one style edit with unchanged topology",
    )?;
    if edge == 1 {
        check(
            chain[0] == before["groups"][0]["ext"][HISTORY][0]
                && chain[0]["after"] == step["before"],
            "continue the saved style history",
        )?;
    }
    before["groups"][0]["ext"][HISTORY] = changes.clone();
    check(
        before == *after,
        "retain finishes, layers, all other edges and all four faces",
    )
}

impl Replay {
    pub(super) fn show_edge_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "show-edge.fm";
        const ITEM: &str = "qa-context-show-edge";
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        let remember = |label: &str, data: Value| {
            ctx.data_mut(|d| d.insert_temp(id.with(label), data));
        };
        let recall = |label: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(label)))
                .ok_or_else(|| format!("missing {label} at {n}"))
        };
        let capture = |label: &str| {
            let path = self.path.with_file_name(format!("show-edge-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let selection = || -> Result<Value, String> {
            let p = self
                .app
                .part_selection
                .as_ref()
                .ok_or("missing selected edge")?;
            check(
                p.matches(&self.app.selected) && p.counts() == [0, 1, 0],
                "one explicit edge",
            )?;
            Ok(json!([
                p.edges[0],
                p.split_owners(),
                p.grip.anchor.position,
                self.app.modeling.revision(),
                self.app.can_undo,
                self.app.can_redo
            ]))
        };
        let preserved = |label: &str| {
            check(
                self.stored_view_scene()? == recall(label)? && selection()? == recall("pick")?,
                "opening or cancelling the menu keeps the original selection and revision",
            )
        };
        eprintln!(
            "{FILE} {n} selected={:?}",
            self.app.part_selection.as_ref().map(|p| &p.edges)
        );
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, FILE)?,
            1 => {
                let scene = json!({
                    "version":1,"action":"apply","unit":"m","steps":[
                        {"op":"define_layer","name":"Trim"},
                        {"op":"define_material","name":"Blue","rgb":[26,87,200]},
                        {"op":"define_material","name":"Red","rgb":[200,50,20]},
                        {"op":"build_mesh","mesh":{
                            "points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0],[0,2,0],[1,2,0],[2,2,0]],
                            "edges":[[1,4],[7,4],[4,5],[3,4]],"soft":[0,1,2],"hidden":[0,1],
                            "faces":[[[0,1,4,3]],[[1,2,5,4]],[[3,4,7,6]],[[4,5,8,7]]]
                        },"attributes":{
                            "edges":[{"edge":0,"material":"Red"},{"edge":1,"layer":"Trim"}],
                            "faces":[{"face":0,"material":"Blue","back_material":"Red"}]
                        }}
                    ]
                });
                self.app.replay_recipe(ctx, scene)?;
            }
            4 => self.app.edit(
                ctx,
                json!({"op":"modeling_aids","aids":{"show_hidden_geometry":true}}),
            ),
            5 => {
                let scene = self.stored_view_scene()?;
                let mesh = &scene["protos"][0];
                let edges = mesh["edges"].as_array().ok_or("missing panel edges")?;
                check(
                    self.app.viewport.modeling_aids().show_hidden_geometry
                        && edges.len() == 12
                        && edges.iter().filter(|e| e["hidden"] == true).count() == 2
                        && edges[2]["soft"] == true
                        && edges[0]["material"]["mat"] == "Red"
                        && edges[1]["layer"] == "Trim"
                        && mesh["faces"][0]["mat"] == "Blue"
                        && mesh["faces"][0]["back"]["mat"] == "Red",
                    "two hidden seams, a soft crossbar and two-sided finishes",
                )?;
                remember("before", scene);
            }
            6..=8 => self.pointer(raw, [0., 0.5, 0.], button(n - 6))?,
            9 => remember("pick", selection()?),
            10..=12 | 16..=18 | 38..=40 => {
                let (start, y) = if n < 16 {
                    (10, 0.5)
                } else if n < 38 {
                    (16, 0.5)
                } else {
                    (38, 1.5)
                };
                if n == start {
                    ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new(ITEM)));
                }
                self.pointer(raw, [1., y, 0.], button(n - start))?;
                if let Some(Event::PointerButton { button, .. }) = raw.events.last_mut() {
                    *button = PointerButton::Secondary;
                }
            }
            13 | 19 | 29 | 41 | 55 => {}
            14 => {
                preserved("before")?;
                check(
                    egui::Popup::is_any_open(ctx)
                        && ctx.data(|d| d.get_temp::<egui::Pos2>(egui::Id::new(ITEM)).is_some()),
                    "offer Make Visible",
                )?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            15 => {
                preserved("before")?;
                capture("cancel");
            }
            20..=22 | 42..=44 => {
                let first = n < 42;
                let step = n - if first { 20 } else { 42 };
                if step == 0 {
                    preserved(if first { "before" } else { "one" })?;
                    capture(if first { "lower-menu" } else { "upper-menu" });
                }
                click(ctx, raw, step, ITEM)?;
            }
            23 | 45 => {
                let scene = self.stored_view_scene()?;
                let first = n == 23;
                restored(
                    recall(if first { "before" } else { "one" })?,
                    &scene,
                    usize::from(!first),
                )?;
                remember(if first { "one" } else { "both" }, scene);
                capture(if first { "lower" } else { "both" });
            }
            24 | 46 => key(raw, Key::Z, ctrl),
            25 | 47 | 54 => {
                check(
                    self.app.can_redo
                        && self.stored_view_scene()?
                            == recall(if n == 25 { "before" } else { "one" })?,
                    "undo just one interval",
                )?;
                if n == 54 && self.app.dirty {
                    key(raw, Key::S, ctrl);
                }
            }
            26 | 48 => key(raw, Key::Y, ctrl),
            27 | 33 | 49 => {
                check(
                    self.stored_view_scene()? == recall(if n == 49 { "both" } else { "one" })?,
                    "recover exact interval history",
                )?;
                if n == 33 {
                    capture("reopened");
                }
            }
            28 => key(raw, Key::S, ctrl),
            30 | 56 => {
                check(
                    !self.app.dirty && self.stored_view_scene()? == recall("one")?,
                    "keep the saved panel with one hidden interval",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            31 | 57 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to seed",
            )?,
            32 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            34..=36 => self.pointer(raw, [1., 0.5, 0.], button(n - 34))?,
            37 => {
                let pick = selection()?;
                check(pick[0] == 0, "pick the restored lower edge after reopening")?;
                remember("pick", pick);
            }
            50..=52 => self.pointer(raw, [1., 1.5, 0.], button(n - 50))?,
            53 => {
                check(
                    selection()?[0] == 1,
                    "pick just the restored upper interval",
                )?;
                key(raw, Key::Z, ctrl);
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}
