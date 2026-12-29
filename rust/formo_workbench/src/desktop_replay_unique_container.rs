// SPDX-License-Identifier: GPL-3.0-or-later
//! A loaded component with children must block a partial Make Unique operation.
use super::{
    Context, Document, Event, Key, Modifiers, PointerButton, RawInput, Replay, Value, check, egui,
    json, key, preferences::click,
};
use crate::app::Action;
use std::{fs::File, io::Write, path::Path};

fn fixture(path: &Path) -> Result<(), String> {
    let mut doc = Document::default();
    let mut apply = |steps: Value| -> Result<Value, String> {
        let request = json!({"version":1,"action":"apply","unit":"m","base":doc.status().revision,"steps":steps});
        let reply = doc.execute_json(
            formo_core::model::Access::OWNER,
            request.to_string().as_bytes(),
        );
        check(reply.ok, "prepare the component container fixture")?;
        serde_json::from_slice(&doc.export_fm()).map_err(|e| e.to_string())
    };
    let flat = apply(json!([
        {"op":"rectangle","as":"p","name":"Leaf","size":[1,1]},
        {"op":"make_component","target":{"ref":"p"}},
        {"op":"instance","target":{"ref":"p"},"origin":[2,0,0],"name":"Peer"},
        {"op":"rectangle","origin":[4,0,0],"size":[1,1]}
    ]))?;
    let child = &flat["scene"]["groups"][2]["uid"];
    let mut file = apply(json!([{"op":"group_objects","name":"Frame","ids":[child]}]))?;
    // The reader supports this legacy record even though authoring it is unavailable.
    let root = &mut file["scene"]["groups"][2];
    check(
        root["children"][0]["uid"] == *child,
        "wrap just the third rectangle",
    )?;
    root["component"] = json!(true);
    let bytes = serde_json::to_vec(&file).map_err(|e| e.to_string())?;
    File::create_new(path)
        .and_then(|mut f| f.write_all(&bytes))
        .map_err(|e| e.to_string())
}

fn check_fork(before: &Value, after: &Value) -> Result<(), String> {
    let mut original = before["groups"].clone();
    let rows = &after["groups"];
    check(
        original[0]["proto"] == original[1]["proto"] && rows[0]["proto"] != rows[1]["proto"],
        "only the selected leaf leaves the shared definition",
    )?;
    // Serialized prototype indices are assigned by encounter order.
    for (old, new) in [
        (&original[0], &rows[0]),
        (&original[1], &rows[1]),
        (&original[2]["children"][0], &rows[2]["children"][0]),
    ] {
        let src = old["proto"].as_u64().ok_or("missing original mesh")? as usize;
        let dst = new["proto"].as_u64().ok_or("missing detached mesh")? as usize;
        check(
            before["protos"][src] == after["protos"][dst],
            "preserve all three rectangles",
        )?;
    }
    for i in 0usize..3 {
        if original[i].get("proto").is_some() {
            original[i]["proto"] = rows[i]["proto"].clone();
        }
    }
    original[2]["children"][0]["proto"] = rows[2]["children"][0]["proto"].clone();
    original[1]["name"] = rows[1]["name"].clone();
    check(
        original == *rows,
        "retain all identities and placements, including the untouched container",
    )
}

impl Replay {
    pub(super) fn unique_container_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "unique-container.fm";
        const ITEM: &str = "qa-context-unique";
        let disabled = egui::Id::new("qa-unique-disabled");
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let capture = |label: &str| {
            let path = self
                .path
                .with_file_name(format!("unique-container-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let remember = |label: &str, v: Value| {
            ctx.data_mut(|d| d.insert_temp(id.with(label), v));
        };
        let recall = |label: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(label)))
                .ok_or_else(|| format!("missing {label} at {n}"))
        };
        let state = || -> Result<Value, String> {
            Ok(json!([
                self.app.selected,
                self.app.modeling.revision(),
                self.app.can_undo,
                self.app.can_redo,
                self.app.dirty,
                self.stored_view_scene()?
            ]))
        };
        let blocked = || {
            check(
                state()? == recall("blocked")?
                    && !self.app.enabled(Action::MakeUnique, ctx)
                    && !self.app.busy,
                "keep both picks and reject the whole action without recording history",
            )
        };
        eprintln!(
            "{FILE} {n} selected={} unique={}",
            self.app.selected.len(),
            self.app.enabled(Action::MakeUnique, ctx)
        );
        match n {
            0 => {
                fixture(&self.path.with_file_name(FILE))?;
                self.child_values_cycle(ctx, raw, 46, FILE)?;
            }
            1 | 2 => self.child_values_cycle(ctx, raw, n + 1, FILE)?,
            3 => {
                let scene = self.stored_view_scene()?;
                let parent = &scene["groups"][2];
                check(
                    self.app.objects.len() == 3
                        && parent["component"] == true
                        && parent["children"].as_array().is_some_and(|v| v.len() == 1)
                        && self
                            .app
                            .outliner_groups
                            .iter()
                            .any(|r| r.component && parent["uid"] == r.id)
                        && self.app.outliner_groups.iter().any(|r| {
                            r.parent
                                .as_ref()
                                .is_some_and(|s| parent["uid"] == s.as_str())
                        }),
                    "open the non-leaf component and its child",
                )?;
                remember("before", scene);
            }
            4..=6 | 8..=10 | 12..=14 | 30..=32 | 33..=35 | 37..=39 => {
                if n == 8 {
                    check(
                        state()? == recall("blocked-explode")? && !self.app.busy,
                        "Ctrl+Shift+G preserves the component container and selection",
                    )?;
                }
                let (start, x) = match n {
                    4..=6 => (4, 4.5),
                    8..=10 => (8, 2.5),
                    12..=14 => (12, 2.5),
                    30..=32 => (30, 1.5),
                    33..=35 => (33, 2.5),
                    _ => (37, 2.5),
                };
                self.pointer(
                    raw,
                    [x, 0.5, 0.],
                    [None, Some(true), Some(false)][usize::from(n - start)],
                )?;
                if start == 8 {
                    raw.modifiers = ctrl;
                }
                if let Some(Event::PointerButton {
                    button, modifiers, ..
                }) = raw.events.last_mut()
                {
                    if start == 8 {
                        *modifiers = ctrl;
                    } else if start == 12 || start == 37 {
                        *button = PointerButton::Secondary;
                    }
                }
            }
            7 => {
                check(
                    self.app.selected.len() == 1
                        && recall("before")?["groups"][2]["uid"] == self.app.selected[0]
                        && !self.app.enabled(Action::MakeUnique, ctx)
                        && !self.app.enabled(Action::Explode, ctx),
                    "the component container cannot be detached or exploded",
                )?;
                remember("blocked-explode", state()?);
                key(raw, Key::G, ctrl | Modifiers::SHIFT);
            }
            11 => {
                let original = recall("before")?;
                check(
                    self.app.selected.len() == 2
                        && self.app.component_targets().len() == 2
                        && [1usize, 2].iter().all(|&i| {
                            self.app
                                .selected
                                .iter()
                                .any(|s| original["groups"][i]["uid"] == s.as_str())
                        })
                        && self.stored_view_scene()? == original
                        && !self.app.enabled(Action::MakeUnique, ctx),
                    "Ctrl retains both component occurrences",
                )?;
                remember("blocked", state()?);
                ctx.data_mut(|d| d.remove::<(egui::Pos2, String)>(disabled));
            }
            15 | 17..=23 | 28 | 40 | 48 => {}
            16 | 24..=26 => {
                blocked()?;
                let (pos, hint) = ctx
                    .data(|d| d.get_temp::<(egui::Pos2, String)>(disabled))
                    .ok_or("missing disabled item")?;
                check(
                    egui::Popup::is_any_open(ctx)
                        && (hint.contains("with children") || hint.contains("子件")),
                    "explain that components containing children must be deselected",
                )?;
                if n == 24 {
                    capture("hint");
                }
                raw.events.push(Event::PointerMoved(pos));
                if n >= 25 {
                    raw.events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: n == 25,
                        modifiers: Modifiers::NONE,
                    });
                }
            }
            27 => {
                blocked()?;
                if egui::Popup::is_any_open(ctx) {
                    key(raw, Key::Escape, Modifiers::NONE);
                }
            }
            29 => {
                blocked()?;
                capture("preserved");
            }
            36 => {
                check(
                    self.app.selected.len() == 1
                        && recall("before")?["groups"][1]["uid"] == self.app.selected[0]
                        && self.app.enabled(Action::MakeUnique, ctx),
                    "the eligible leaf works alone",
                )?;
                ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new(ITEM)));
            }
            41..=43 => click(ctx, raw, n - 41, ITEM)?,
            44 => {
                check_fork(&recall("before")?, &self.stored_view_scene()?)?;
                capture("detached");
            }
            45 => key(raw, Key::Z, ctrl),
            46 => {
                check(
                    self.app.can_redo && self.stored_view_scene()? == recall("before")?,
                    "one undo restores the shared pair",
                )?;
                capture("undo");
            }
            47 => {
                if self.app.dirty {
                    key(raw, Key::S, ctrl);
                }
            }
            49 => {
                check(
                    !self.app.dirty && self.stored_view_scene()? == recall("before")?,
                    "close only the restored fixture",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            50 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to seed",
            )?,
            _ => unreachable!(),
        }
        Ok(())
    }
}
