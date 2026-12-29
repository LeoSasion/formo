// SPDX-License-Identifier: GPL-3.0-or-later
//! Replay the preference controls and verify both sides of a real save.
use super::{
    Context, Document, Event, Key, Modifiers, PointerButton, RawInput, Replay, Write, check, egui,
    json, key,
};
use crate::app::Action;
use std::fs;

pub(super) fn click(ctx: &Context, raw: &mut RawInput, step: u16, id: &str) -> Result<(), String> {
    let pos = ctx
        .data(|d| d.get_temp::<egui::Pos2>(egui::Id::new(id)))
        .ok_or(id)?;
    raw.events.push(Event::PointerMoved(pos));
    if step % 3 != 0 {
        raw.events.push(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: step % 3 == 1,
            modifiers: Modifiers::NONE,
        });
    }
    Ok(())
}

fn scroll_to_hatch(ctx: &Context, raw: &mut RawInput, pattern: &str) -> Result<(), String> {
    scroll_to_option(ctx, raw, "hatch", pattern)
}

fn scroll_to_option(ctx: &Context, raw: &mut RawInput, menu: &str, pattern: &str) -> Result<(), String> {
    // Scroll the actual row into view, even if a previous
    // project left the list at a different offset.
    let center = ctx
        .data(|d| d.get_temp::<egui::Pos2>(egui::Id::new(format!("qa-{menu}-menu"))))
        .ok_or("missing popup")?;
    let row = ctx
        .data(|d| d.get_temp::<egui::Pos2>(egui::Id::new(format!("qa-{menu}-row-{pattern}"))))
        .ok_or("missing option")?;
    let steps = ((center.y - row.y) / 7.).round() as i32;
    eprintln!("scroll {pattern} from {row:?} toward {center:?} in {steps} steps");
    for _ in 0..steps.unsigned_abs().min(384) {
        raw.events.push(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., 7. * steps.signum() as f32),
            modifiers: Modifiers::NONE,
        });
    }
    Ok(())
}

fn number(
    ctx: &Context,
    raw: &mut RawInput,
    step: u16,
    id: &str,
    value: &str,
) -> Result<(), String> {
    match step {
        0..=2 => click(ctx, raw, step, id)?,
        3 => key(raw, Key::A, Modifiers::CTRL | Modifiers::COMMAND),
        4 => raw.events.push(Event::Text(value.into())),
        5 => key(raw, Key::Enter, Modifiers::NONE),
        _ => unreachable!(),
    }
    Ok(())
}

fn section_host(path: &std::path::Path, normal: [i32; 3]) -> Result<(), String> {
    let mut doc = Document::default();
    for step in [
        json!({"op":"box","size":[2,2,2]}),
        json!({"op":"edit_section","edit":{"kind":"place","plane":{"origin":[1,1,1],"normal":normal}}}),
        json!({"op":"edit_section","edit":{"kind":"rename","id":1,"name":"Cross section","symbol":"A"}}),
        json!({"op":"edit_section","edit":{"kind":"fill","id":1,"pattern":"cross"}}),
    ] {
        let request = json!({"version":1,"action":"apply","base":doc.status().revision,"unit":"m","steps":[step]});
        let reply = doc.execute_from(
            formo_core::model::Access::OWNER,
            serde_json::from_value(request).map_err(|e| e.to_string())?,
            &formo_core::model::RequestControl::default(),
            &formo_api::EventSource {
                entry: formo_api::EventEntry::Workbench,
                ..Default::default()
            },
        );
        if !reply.ok {
            return Err(format!("prepare section and host {reply:?}"));
        }
    }
    fs::File::create_new(path)
        .and_then(|mut f| f.write_all(&doc.export_fm()))
        .map_err(|e| e.to_string())?;
    Ok(())
}

impl Replay {
    fn arc_corner_start(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        match n {
            1 => key(raw, Key::Num1, ctrl),
            2 => self.app.run(ctx, Action::Parallel),
            3 => key(raw, Key::R, Modifiers::NONE),
            4..=6 => self.pointer(raw, [0., 0., 0.], button(n - 4))?,
            7 => raw.events.push(Event::Text("2m;2m".into())),
            8 | 13 => key(raw, Key::Enter, Modifiers::NONE),
            9 => key(raw, Key::Space, Modifiers::NONE),
            10 => self.app.run(ctx, Action::FitModel),
            11 => key(raw, Key::A, Modifiers::NONE),
            12 => raw.events.push(Event::Text("12s".into())),
            14..=16 => self.pointer(raw, [1.5, 0., 0.], button(n - 14))?,
            17..=19 => self.pointer(raw, [2., 0.515, 0.], button(n - 17))?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn arc_series_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let path = self.path.with_file_name("arc-series.fm");
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        let selected = self
            .app
            .part_selection
            .as_ref()
            .map(|p| (p.edges.len(), p.faces.len()));
        eprintln!(
            "arc-series {n} objects={} selection={selected:?}",
            self.app.objects.len()
        );
        match n {
            0 | 45 | 62 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "arc-series.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1..=19 => self.arc_corner_start(ctx, raw, n)?,
            20..=21 => self.pointer(raw, [2., 0.515, 0.], button(n - 19))?,
            22..=26 | 27..=31 | 32..=36 => {
                let i = (n - 22) / 5;
                let p = [[2., 2., 0.], [0., 2., 0.], [0., 0., 0.]][usize::from(i)];
                let phase = (n - 22) % 5;
                self.pointer(raw, p, button(if phase < 3 { phase } else { phase - 2 }))?;
            }
            37 => raw.events.push(Event::Text("8s".into())),
            38 | 55 => key(raw, Key::Enter, Modifiers::NONE),
            39 | 56 => key(raw, Key::Space, Modifiers::NONE),
            40 | 57 => key(raw, Key::Z, ctrl),
            41 | 58 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let proto = &file["scene"]["protos"][0];
                let edges = proto["edges"].as_array().ok_or("missing rounded edges")?;
                let faces = proto["faces"].as_array().ok_or("missing rounded face")?;
                check(
                    self.app.objects.len() == 1
                        && faces.len() == 1
                        && edges.len() == if n == 41 { 40 } else { 48 },
                    "corner edit undo",
                )?;
                if n == 58 {
                    let saved: serde_json::Value =
                        serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?)
                            .map_err(|e| e.to_string())?;
                    check(
                        proto == &saved["scene"]["protos"][0],
                        "undo move restores all four arc IDs and points",
                    )?;
                }
            }
            42 | 59 => key(raw, Key::Y, ctrl),
            43 | 60 => key(raw, Key::S, ctrl),
            44 | 61 | 73 => {
                check(!self.app.dirty, "saved four arcs")?;
                self.app.run(ctx, Action::CloseProject);
            }
            46 | 63 => key(raw, Key::Num1, ctrl),
            47 | 64 => self.app.run(ctx, Action::FitModel),
            48..=50 => self.pointer(raw, [0.18433, 0.11536, 0.], button(n - 48))?,
            51 | 72 => check(selected == Some((8, 0)), "pick only the fourth arc")?,
            52 => key(raw, Key::M, Modifiers::NONE),
            53 => self.pointer(raw, [0.30933, 0.24036, 0.], None)?,
            54 => raw.events.push(Event::Text("125mm,125mm,0".into())),
            65..=67 => self.pointer(raw, [0.17103, 1.87592, 0.], button(n - 65))?,
            68 => check(selected == Some((12, 0)), "pick only the third arc")?,
            69..=71 => self.pointer(raw, [0.30933, 0.24036, 0.], button(n - 69))?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn arc_enlarge_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let path = self.path.with_file_name("arc-enlarge.fm");
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        let selected = self
            .app
            .part_selection
            .as_ref()
            .map(|p| (p.edges.len(), p.faces.len()));
        eprintln!(
            "arc-enlarge {n} objects={} selection={selected:?}",
            self.app.objects.len()
        );
        match n {
            0 | 25 | 59 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "arc-enlarge.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1..=19 => self.arc_corner_start(ctx, raw, n)?,
            20..=21 => self.pointer(raw, [2., 0.515, 0.], button(n - 19))?,
            22 | 40 | 52 => key(raw, Key::Space, Modifiers::NONE),
            23 | 57 => key(raw, Key::S, ctrl),
            24 | 58 | 70 => {
                check(!self.app.dirty, "saved both corner arcs")?;
                self.app.run(ctx, Action::CloseProject);
            }
            26 | 60 => key(raw, Key::Num1, ctrl),
            27 | 61 => self.app.run(ctx, Action::FitModel),
            28 | 41 => key(raw, Key::A, Modifiers::NONE),
            29..=31 => self.pointer(raw, [1., 0., 0.], button(n - 29))?,
            32..=34 => self.pointer(raw, [2., 1.015, 0.], button(n - 32))?,
            35..=36 => self.pointer(raw, [2., 1.015, 0.], button(n - 34))?,
            37 | 39 | 53 | 55 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let original: serde_json::Value =
                    serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                let p = &file["scene"]["protos"][0];
                let edges = p["edges"].as_array().ok_or("missing rounded edges")?;
                let old = original["scene"]["protos"][0]["edges"]
                    .as_array()
                    .ok_or("missing first arc")?;
                let faces = p["faces"].as_array().ok_or("missing corner face")?;
                let expected = match n {
                    37 => (30, 2),
                    53 => (26, 2),
                    _ => (16, 1),
                };
                check(
                    self.app.objects.len() == 1 && (edges.len(), faces.len()) == expected,
                    "larger arc partitions once",
                )?;
                check(edges[4..16] == old[4..16], "original arc and ID preserved")?;
                if expected.1 == 1 {
                    check(
                        p == &original["scene"]["protos"][0],
                        "undo restores first fillet",
                    )?;
                }
                let r = if n == 37 { 1. } else { 1.5 };
                for edge in edges.iter().skip(18) {
                    for k in ["a", "b"] {
                        let x = edge[k][0].as_f64().ok_or("missing tangent x")?;
                        let y = edge[k][1].as_f64().ok_or("missing tangent y")?;
                        check(
                            ((x - 2. + r).hypot(y - r) - r).abs() < 1e-5,
                            "setback from original intersection",
                        )?;
                    }
                }
            }
            38 | 54 => key(raw, Key::Z, ctrl),
            42..=44 => self.pointer(raw, [2., 1., 0.], button(n - 42))?,
            45..=47 => self.pointer(raw, [1.015, 0., 0.], button(n - 45))?,
            48 => {
                let hint = self.app.tool_hint(false);
                check(
                    hint.contains("original arc") || hint.contains("原弧"),
                    "explain that the original arc stays",
                )?;
                raw.events.push(Event::Text("1500mm".into()));
            }
            49 | 51 => key(raw, Key::Enter, Modifiers::NONE),
            50 => raw.events.push(Event::Text("8s".into())),
            56 => key(raw, Key::Y, ctrl),
            62..=64 => self.pointer(raw, [1.82897, 0.12408, 0.], button(n - 62))?,
            65 => check(selected == Some((12, 0)), "pick original arc")?,
            66..=68 => self.pointer(raw, [1.447, 0.346, 0.], button(n - 66))?,
            69 => check(selected == Some((8, 0)), "pick larger arc separately")?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn arc_fillet_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        name: &str,
    ) -> Result<(), String> {
        let path = self.path.with_file_name(format!("{name}.fm"));
        let scoped = name == "arc-scope-fillet";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        let selected = self
            .app
            .part_selection
            .as_ref()
            .map(|p| (p.edges.len(), p.faces.len()));
        eprintln!(
            "{name} {n} objects={} selection={selected:?}",
            self.app.objects.len()
        );
        let n = if scoped {
            match n {
                0..=10 => n,
                18 => {
                    check(selected == Some((4, 1)), "group the whole rectangle")?;
                    key(raw, Key::G, ctrl);
                    return Ok(());
                }
                11..=24 => return self.arc_scope_steps(ctx, raw, n + 15, selected),
                25..=98 => n - 14,
                99..=104 => return self.arc_scope_steps(ctx, raw, n - 65, selected),
                _ => n - 20,
            }
        } else {
            n
        };
        let definition = |file: &serde_json::Value| -> Result<usize, String> {
            let mut row = &file["scene"]["groups"][0];
            if scoped {
                row = &row["children"][0];
            }
            row["proto"]
                .as_u64()
                .map(|v| v as usize)
                .ok_or_else(|| "missing fillet definition".into())
        };
        if scoped && n == 69 {
            check(
                !self.app.dirty
                    && self.app.edit_path.len() == 1
                    && self.app.tool == crate::app::Tool::TwoPointArc
                    && self.app.last_drawing.is_some(),
                "save without leaving the open group or losing the previous fillet",
            )?;
        }
        if scoped && n == 83 {
            check(self.app.edit_path.is_empty(), "reopen at root")?;
        }
        // Run the same pointer sequence twice. The Alt branch keeps the
        // corner, retypes the segment count, repeats and undoes both edits.
        let keep = (25..=50).contains(&n);
        let n = match n {
            51..=53 => n - 40,
            54.. => n - 29,
            _ => n,
        };
        match n {
            0 | 53 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: format!("{name}.fm"),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1..=19 => self.arc_corner_start(ctx, raw, n)?,
            54 => key(raw, Key::Num1, ctrl),
            37 => key(raw, Key::Enter, Modifiers::NONE),
            46 => key(raw, Key::Space, Modifiers::NONE),
            55 => self.app.run(ctx, Action::FitModel),
            20 => raw.events.push(Event::Text("800mm".into())),
            21 => key(raw, Key::Enter, Modifiers::NONE),
            22 | 24 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let edges = file["scene"]["protos"][definition(&file)?]["edges"]
                    .as_array()
                    .ok_or("missing radius edges")?;
                check(
                    edges.len() == if n == 22 { 16 } else { 4 },
                    "typed radius undo",
                )?;
                for edge in &edges[4..] {
                    for key in ["a", "b"] {
                        let x = edge[key][0].as_f64().ok_or("missing tangent x")?;
                        let y = edge[key][1].as_f64().ok_or("missing tangent y")?;
                        check(
                            ((x - 1.2).hypot(y - 0.8) - 0.8).abs() < 1e-6,
                            "800 mm radius on both edges",
                        )?;
                    }
                }
            }
            23 => key(raw, Key::Z, ctrl),
            25 => key(raw, Key::Space, Modifiers::NONE),
            26 => key(raw, Key::A, Modifiers::NONE),
            27..=29 => self.pointer(raw, [1.5, 0., 0.], button(n - 27))?,
            30..=32 => self.pointer(raw, [2., 0.515, 0.], button(n - 30))?,
            33..=34 => {
                self.pointer(raw, [2., 0.515, 0.], button(n - 32))?;
                if keep {
                    raw.modifiers = Modifiers::ALT;
                    if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                        *modifiers = Modifiers::ALT;
                    }
                }
            }
            36 => raw.events.push(Event::Text("8s".into())),
            47 => key(raw, Key::Z, ctrl),
            35 | 38 | 45 | 48 | 50 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let p = &file["scene"]["protos"][definition(&file)?];
                let edges = p["edges"].as_array().ok_or("missing fillet edges")?;
                let faces = p["faces"].as_array().ok_or("missing fillet face")?;
                let expected = match (keep, n) {
                    (true, 50) => (4, 1),
                    (true, 35) => (18, 2),
                    (true, 38 | 48) => (14, 2),
                    (true, _) => (22, 2),
                    (false, 35) => (16, 1),
                    (false, 38 | 48) => (12, 1),
                    (false, _) => (20, 1),
                };
                check(
                    self.app.objects.len() == 1 && (edges.len(), faces.len()) == expected,
                    &format!(
                        "one fillet per undo, expected {expected:?}, got {} edges and {} faces",
                        edges.len(),
                        faces.len()
                    ),
                )?;
                let tip = serde_json::json!([2., 0., 0.]);
                check(
                    edges.iter().any(|e| e["a"] == tip || e["b"] == tip) == keep,
                    "only Alt keeps both stubs",
                )?;
                for edge in edges {
                    for key in ["a", "b"] {
                        if expected.0 >= 20 {
                            check(
                                edge[key] != serde_json::json!([0., 2., 0.]),
                                "second corner trimmed",
                            )?;
                        }
                    }
                }
            }
            49 if keep => key(raw, Key::Z, ctrl),
            49 => key(raw, Key::Y, ctrl),
            39 if keep => {}
            39 | 51 => key(raw, Key::S, ctrl),
            40..=42 => self.pointer(raw, [0., 2., 0.], button(n - 40))?,
            43..=44 => self.pointer(raw, [0., 2., 0.], button(n - 42))?,
            52 => {
                check(!self.app.dirty, "saved fillets")?;
                self.app.run(ctx, Action::CloseProject);
            }
            56..=58 => self.pointer(raw, [1.81567, 0.11536, 0.], button(n - 56))?,
            59 => {
                check(selected == Some((8, 0)), "pick the first fillet")?;
                check(!self.app.dirty, "saved fillets")?;
                self.app.run(ctx, Action::CloseProject);
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    fn circle_part_steps(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        selected: Option<(usize, usize)>,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        match n {
            13..=15 => self.pointer(raw, [0.12940952, -0.9829629, 0.], button(n - 13))?,
            16 => {
                check(selected == Some((24, 0)), "only the circular perimeter")?;
                key(raw, Key::M, Modifiers::NONE);
            }
            17 => raw.modifiers = Modifiers::CTRL,
            18 => raw.modifiers = Modifiers::NONE,
            19 | 21 => raw
                .events
                .push(Event::Text(if n == 19 { "3m,0,0" } else { "3x" }.into())),
            20 | 22 => key(raw, Key::Enter, Modifiers::NONE),
            23 => key(raw, Key::Space, Modifiers::NONE),
            24 | 29 | 31 | 38 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let rows = file["scene"]["groups"].as_array().ok_or("array objects")?;
                let protos = &file["scene"]["protos"];
                let grouped = matches!(n, 29 | 38);
                check(
                    rows.len() == 4 + usize::from(grouped),
                    "group only the disk",
                )?;
                let mut ids = std::collections::HashSet::new();
                for (i, row) in rows.iter().take(4).enumerate() {
                    let p = &protos[row["proto"].as_u64().ok_or("circle prototype")? as usize];
                    let edges = p["edges"].as_array().ok_or("circle edges")?;
                    check(
                        p["faces"].as_array().ok_or("circle faces")?.len()
                            == usize::from(i == 0 && !grouped)
                            && edges.len() == 24
                            && ids.insert(edges[0]["curve"].as_u64().ok_or("rim identifier")?),
                        "copy only the wire and leave the original face",
                    )?;
                }
                if grouped {
                    check(
                        rows[4]["children"][0]["ext"]["formo.radial.v1"]["sides"] == 24,
                        "grouped face remains circular",
                    )?;
                }
            }
            25..=27 => self.pointer(raw, [0.33, 0.27, 0.], button(n - 25))?,
            28 => {
                check(
                    selected == Some((0, 1)),
                    "single click on the original disk",
                )?;
                key(raw, Key::G, ctrl);
            }
            30 => key(raw, Key::Z, ctrl),
            32 => key(raw, Key::Y, ctrl),
            33 => key(raw, Key::S, ctrl),
            34 | 39 => return self.arc_contact_steps(ctx, raw, 55, selected),
            _ => return Err("unexpected circle selection step".into()),
        }
        Ok(())
    }

    fn circle_rejoin_steps(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        selected: Option<(usize, usize)>,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        match n {
            30 | 42 => {
                check(
                    self.app.enabled(Action::Explode, ctx),
                    "the new subgroup is selected",
                )?;
                self.app.run(ctx, Action::Explode);
            }
            31 | 35 | 43 | 47 | 53 => return self.circle_part_steps(ctx, raw, 24, selected),
            32 | 44 => key(raw, Key::Z, ctrl),
            33 => return self.circle_part_steps(ctx, raw, 29, selected),
            34 | 46 => key(raw, Key::Y, ctrl),
            36 => key(raw, Key::Space, Modifiers::NONE),
            37..=39 => return self.circle_part_steps(ctx, raw, n - 24, selected),
            40 => {
                check(
                    selected == Some((24, 0)),
                    "pick only the restored perimeter",
                )?;
                key(raw, Key::G, ctrl)
            }
            41 | 45 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let rows = file["scene"]["groups"].as_array().ok_or("circle objects")?;
                check(
                    rows.len() == 5
                        && rows[0]["ext"]["formo.mesh.v1"] == 8
                        && rows[4]["children"][0]["ext"]["formo.mesh.v1"] == 6,
                    "group only the restored perimeter",
                )?;
                if n == 41 {
                    fs::File::create_new(self.path.with_file_name("circle-rim-group.fm"))
                        .and_then(|mut f| f.write_all(&bytes))
                        .map_err(|e| e.to_string())?;
                }
            }
            48 => key(raw, Key::S, ctrl),
            49 | 54 => return self.arc_contact_steps(ctx, raw, 55, selected),
            _ => return Err("unexpected circle rejoin step".into()),
        }
        Ok(())
    }

    fn circle_pull_steps(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        selected: Option<(usize, usize)>,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |n: u16| [None, Some(true), Some(false)][usize::from(n)];
        match n {
            13..=16 => return self.circle_part_steps(ctx, raw, n + 12, selected),
            17 => return self.circle_rejoin_steps(ctx, raw, 30, selected),
            18 | 38 | 53 => key(raw, Key::S, ctrl),
            19 | 39 | 54 | 62 => return self.arc_contact_steps(ctx, raw, 55, selected),
            23 => self.app.run(ctx, Action::Isometric),
            24 => self.app.run(ctx, Action::FitModel),
            25 | 43 => key(raw, Key::P, Modifiers::NONE),
            26..=28 => self.pointer(raw, [0.2, 0.1, 0.], button(n - 26))?,
            29..=31 => self.pointer(raw, [0.2, 0.1, 0.3], button(n - 29))?,
            32 | 36 | 51 | 61 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let s = &file["scene"];
                let p = &s["protos"][0];
                let edges = p["edges"].as_array().ok_or("circle chords")?;
                let faces = p["faces"].as_array().ok_or("circle caps")?;
                check(
                    self.app.objects.len() == 1
                        && (edges.len(), faces.len()) == if n == 36 { (24, 1) } else { (72, 26) },
                    "round pull is one undo step",
                )?;
                if n != 36 {
                    let z = match n {
                        32 => 0.3,
                        51 => 0.4,
                        _ => 0.5,
                    };
                    let tolerance = if n == 32 { 0.01 } else { 1e-6 };
                    check(
                        edges[0]["curve"] != edges[24]["curve"]
                            && edges[24..48].iter().all(|e| {
                                e["curve"] == edges[24]["curve"]
                                    && e["a"][2]
                                        .as_f64()
                                        .is_some_and(|v| (v - z).abs() < tolerance)
                            })
                            && edges[48..].iter().all(|e| e["soft"] == true),
                        "height, cap identity and smooth seams",
                    )?;
                }
                match n {
                    32 => raw.events.push(Event::Text("+400mm".into())),
                    36 => {
                        fs::File::create_new(self.path.with_file_name("circle-pull-flat.fm"))
                            .and_then(|mut f| f.write_all(&bytes))
                            .map_err(|e| e.to_string())?;
                    }
                    61 => check(
                        selected == Some((24, 0)),
                        "pick only the upper circle after two pulls",
                    )?,
                    _ => {}
                }
            }
            33 | 48 => key(raw, Key::Enter, Modifiers::NONE),
            34 | 49 => key(raw, Key::Space, Modifiers::NONE),
            35 | 50 => key(raw, Key::Z, ctrl),
            37 | 52 => key(raw, Key::Y, ctrl),
            44..=46 => self.pointer(raw, [0.2, 0.1, 0.4], button(n - 44))?,
            47 => raw.events.push(Event::Text("+100mm".into())),
            58..=60 => self.pointer(raw, [0.12940952, -0.9829629, 0.5], button(n - 58))?,
            _ => return Err("unexpected round pull step".into()),
        }
        Ok(())
    }

    fn wire_circle_steps(
        &mut self,
        name: &str,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        selected: Option<(usize, usize)>,
    ) -> Result<(), String> {
        use crate::app::actions::Dialog;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        match n {
            13..=15 => self.pointer(
                raw,
                [0.33, 0.27, 0.],
                [None, Some(true), Some(false)][usize::from(n - 13)],
            )?,
            16 | 18 => {
                check(
                    self.app.dialog.is_none() && selected == Some((0, 1)),
                    "review just one circular face",
                )?;
                key(raw, Key::Delete, Modifiers::NONE)
            }
            17 => {
                check(
                    matches!(self.app.dialog, Some(Dialog::Remove(_))),
                    "ask before removing a disk",
                )?;
                key(raw, Key::Escape, Modifiers::NONE)
            }
            19..=21 => {
                check(
                    matches!(self.app.dialog, Some(Dialog::Remove(_))),
                    "review the active selection again",
                )?;
                click(ctx, raw, n - 19, "qa-review-deletion")?
            }
            22 | 24 | 26 | 31 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let proto = &file["scene"]["protos"][0];
                let edges = proto["edges"].as_array().ok_or("circle edges")?;
                let faces = proto["faces"].as_array().ok_or("circle faces")?;
                check(
                    edges.len() == 24
                        && edges[0]["curve"].is_number()
                        && edges.iter().all(|e| e["curve"] == edges[0]["curve"])
                        && faces.len() == usize::from(n == 24),
                    "retain the entire circle across delete and history",
                )?;
                if n == 26 {
                    key(raw, Key::S, ctrl);
                }
                if n == 31 {
                    fs::File::create_new(self.path.with_file_name(if name == "angled-sphere" {
                        "angled-wire.fm"
                    } else {
                        "circle-wire.fm"
                    }))
                    .and_then(|mut f| f.write_all(&bytes))
                    .map_err(|e| e.to_string())?;
                }
            }
            23 => key(raw, Key::Z, ctrl),
            25 => key(raw, Key::Y, ctrl),
            27 => return self.arc_contact_steps(ctx, raw, 55, selected),
            _ => return Err("unexpected wire circle step".into()),
        }
        Ok(())
    }

    fn revolve_steps(
        &mut self,
        name: &str,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        selected: Option<(usize, usize)>,
    ) -> Result<(), String> {
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let round = name != "revolve";
        let x = if name == "torus" { 2.5 } else { 0. };
        let angled = name == "angled-sphere";
        let wire = name == "wire-sphere" || angled;
        let crossing = name == "crossed-circles" || wire;
        let equator = name == "equator" || crossing;
        let owners = if equator { 1 } else { 2 };
        let ring = if angled {
            let (s, c) = (247.5f32 + 33.).to_radians().sin_cos();
            let r = 7.5f32.to_radians().cos();
            [c * r, s * r, 0.]
        } else if equator {
            [0.12940952, -0.9829629, 0.]
        } else if round {
            [0.5176381, -3.9318516, 0.]
        } else {
            [0.5, -1.8660254, 0.]
        };
        let section = if equator {
            [0.15, 0., 0.65]
        } else if round {
            [x, 0., 1.5]
        } else {
            [1., 0., 1.25]
        };
        let count = if angled {
            26
        } else if round {
            24
        } else {
            12
        };
        let result = match name {
            "sphere" | "wire-sphere" | "angled-sphere" => (552, 288),
            "equator" => (552, 289),
            "crossed-circles" => (553, 290),
            "torus" => (1152, 576),
            _ => (60, 36),
        };
        match n {
            3 => key(raw, Key::C, Modifiers::NONE),
            4 | 10 | 20 => raw.events.push(Event::Text(
                match n {
                    4 if round => "24s",
                    10 if crossing => "1m",
                    10 if round => "4m",
                    20 if round => "1m",
                    4 => "12s",
                    10 => "2m",
                    _ => "1.5m;1m",
                }
                .into(),
            )),
            5 | 11 | 21 => key(raw, Key::Enter, Modifiers::NONE),
            6..=8 => self.pointer(raw, [0., 0., 0.], button(n - 6))?,
            9 if angled => {
                let (s, c) = 33f32.to_radians().sin_cos();
                self.pointer(raw, [3. * c, 3. * s, 0.], None)?
            }
            9 => self.pointer(raw, [1., 0., 0.], None)?,
            12 | 22 | 37 => key(raw, Key::Space, Modifiers::NONE),
            13 if crossing => self.app.run(ctx, Action::Isometric),
            14 if crossing => key(raw, Key::C, Modifiers::NONE),
            15 if crossing => key(raw, Key::ArrowLeft, Modifiers::NONE),
            16..=18 if crossing => self.pointer(raw, [0.; 3], button(n - 16))?,
            19 if crossing => self.pointer(raw, [0.6, 0., 0.], None)?,
            13 => key(raw, Key::Num2, ctrl),
            14 | 24 => self.app.run(ctx, Action::FitModel),
            15 => key(raw, if round { Key::C } else { Key::R }, Modifiers::NONE),
            16..=18 => self.pointer(
                raw,
                if round { section } else { [0., 0., 0.75] },
                button(n - 16),
            )?,
            19 => self.pointer(raw, if round { [x + 0.75, 0., 1.5] } else { section }, None)?,
            23 => self.app.run(ctx, Action::Isometric),
            25..=27 => self.pointer(raw, ring, button(n - 25))?,
            28 => {
                check(
                    selected == Some((count, 0)),
                    "single click selects the circle path",
                )?;
                key(raw, Key::W, Modifiers::NONE)
            }
            29..=31 => {
                if n == 30 {
                    check(
                        self.app.follow_me.as_ref().map(|s| s.preview_counts())
                            == Some((count, result.1 - usize::from(name == "equator"), true)),
                        "preview the full revolution",
                    )?;
                }
                self.pointer(raw, section, button(n - 29))?
            }
            32 | 34 | 36 | 43 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let p = &file["scene"]["protos"][if n == 34 && !crossing { 1 } else { owners - 1 }];
                let e = p["edges"].as_array().ok_or("revolved edges")?;
                let f = p["faces"].as_array().ok_or("revolved faces")?;
                check(
                    (e.len(), f.len())
                        == if n == 34 && angled {
                            (53, 2)
                        } else if n == 34 && wire {
                            (48, 1)
                        } else if n == 34 && crossing {
                            (49, 4)
                        } else if n == 34 {
                            (if round { 24 } else { 4 }, 1)
                        } else {
                            result
                        },
                    "one undo for the revolved profile",
                )?;
                if crossing && n == 34 {
                    // Keep the interactive split for independent incidence checks.
                    let path = self.path.with_file_name(format!("{name}-start.fm"));
                    fs::File::create_new(path)
                        .and_then(|mut f| f.write_all(&bytes))
                        .map_err(|e| e.to_string())?;
                }
            }
            33 => key(raw, Key::Z, ctrl),
            35 => key(raw, Key::Y, ctrl),
            38 => key(raw, Key::S, ctrl),
            48..=56 if round => {
                // Inject a rapid triple click even when a debug frame stalls.
                // Keep the native selection thresholds and all press/release frames.
                if let Some(time) = &mut raw.time {
                    let previous = ctx.input(|i| i.time);
                    *time = time.min(previous + 1. / 30.);
                }
                self.pointer(raw, [x + 0.427, 0.173, 2.], button((n - 48) % 3))?
            }
            57 => {
                check(
                    self.app.part_selection.as_ref().is_some_and(|p| p.whole),
                    "triple-click the connected curved shell",
                )?;
                key(raw, Key::M, Modifiers::NONE)
            }
            58 => raw.modifiers = Modifiers::CTRL,
            59 => raw.modifiers = Modifiers::NONE,
            60 => raw.events.push(Event::Text("10m,0,0".into())),
            61 => key(raw, Key::Enter, Modifiers::NONE),
            62 => key(raw, Key::Space, Modifiers::NONE),
            63 => {
                check(self.app.objects.len() == owners + 1, "one new shell")?;
                key(raw, Key::Z, ctrl)
            }
            64 => {
                check(self.app.objects.len() == owners, "undo just the shell copy")?;
                key(raw, Key::Y, ctrl)
            }
            65 => key(raw, Key::S, ctrl),
            66 | 70 => {
                check(
                    self.app.objects.len() == owners + 1,
                    "retain the duplicate shell",
                )?;
                return self.arc_contact_steps(ctx, raw, 55, selected);
            }
            39 | 48 => return self.arc_contact_steps(ctx, raw, 55, selected),
            44..=46 if wire => self.pointer(raw, [0.24, 0.32, 1.], button(n - 44))?,
            47 if wire => check(selected == Some((0, 1)), "pick a face on the smooth shell")?,
            44..=46 => self.pointer(raw, ring, button(n - 44))?,
            47 => check(
                selected == Some((count, 0)),
                "circle remains intact after reopening",
            )?,
            _ => return Err("unexpected revolve step".into()),
        }
        Ok(())
    }

    pub(super) fn box_switch_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let path = self.path.with_file_name("box-switch.fm");
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("box-switch {n} dirty={}", self.app.dirty);
        match n {
            0 | 29 | 41 => {
                if n == 0 {
                    section_host(&path, [0, 0, 1])?;
                }
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "box-switch.fm".into(),
                        bytes: fs::read(&path).map_err(|e| e.to_string())?,
                        path: Some(path),
                    },
                );
            }
            1 | 30 | 42 => key(raw, Key::Num1, ctrl),
            2 | 31 | 43 => self.app.run(ctx, Action::Parallel),
            3 | 32 | 44 => self.app.run(ctx, Action::FitModel),
            4..=6 | 23..=25 | 45..=47 => click(
                ctx,
                raw,
                if n < 23 {
                    n - 4
                } else if n < 45 {
                    n - 23
                } else {
                    n - 45
                },
                "qa-box-switch",
            )?,
            7 | 34 => {}
            8..=13 => self.pointer(
                raw,
                [if n < 11 { 2.1 } else { 1.5 }, 1., 1.],
                [None, Some(true), Some(false)][usize::from((n - 8) % 3)],
            )?,
            14 | 18 | 20 | 22 | 26 | 33 | 38 | 48 | 50 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let sections = file["scene"]["sections"].as_array().ok_or("sections")?;
                let active = !matches!(n, 18 | 22 | 38 | 50);
                check(
                    sections.len() == 2
                        && sections[0]["active"] == true
                        && sections[0]["pattern"] == "cross",
                    "keep plane, no new box",
                )?;
                check(
                    sections[1]["id"] == 2
                        && sections[1]["frame"] == true
                        && sections[1]["active"] == active
                        && self.app.active_section_box().is_some() == active,
                    "same box, frame stored independently",
                )?;
                check(
                    (sections[1]["shape"]["hi"][0].as_f64().ok_or("right")? - 1.5).abs() < 1e-5,
                    "keep box limit",
                )?;
                if !active {
                    check(
                        self.app.annotation_viewport_tool().is_none()
                            && self.app.selected.is_empty(),
                        "stop editing without selecting underlying geometry",
                    )?;
                }
                if matches!(n, 14 | 18 | 33 | 48)
                    && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
                {
                    let file = std::path::PathBuf::from(dir).join(format!("box-switch-{n}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        file,
                    )));
                }
            }
            15..=17 | 35..=37 => click(
                ctx,
                raw,
                if n < 35 { n - 15 } else { n - 35 },
                "qa-box-notice",
            )?,
            19 | 49 => key(raw, Key::Z, ctrl),
            21 => key(raw, Key::Y, ctrl),
            27 | 39 => key(raw, Key::S, ctrl),
            28 | 40 | 51 => {
                check(!self.app.dirty, "saved box switch")?;
                self.app.run(ctx, Action::CloseProject);
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn section_defaults_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let path = self.path.with_file_name("section-defaults.fm");
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("section-defaults {n} dirty={}", self.app.dirty);
        match n {
            0 | 32 => {
                if n == 0 {
                    section_host(&path, [1, 0, 0])?;
                }
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "section-defaults.fm".into(),
                        bytes: fs::read(&path).map_err(|e| e.to_string())?,
                        path: Some(path),
                    },
                );
            }
            1 | 33 => self
                .app
                .run(ctx, Action::Standard(crate::viewport::CubeFace::Right)),
            2 | 34 => self.app.run(ctx, Action::Parallel),
            3 | 35 => self
                .app
                .run(ctx, Action::ShowPanel(crate::app::Panel::Annotations)),
            4 | 36 => self.app.run(ctx, Action::FitModel),
            5 | 9 | 18 | 26 => {}
            6..=8 => click(
                ctx,
                raw,
                n - 6,
                if self.app.chinese {
                    "qa-swatch-默认剖切填充颜色"
                } else {
                    "qa-swatch-Default section fill color"
                },
            )?,
            10..=12 => click(ctx, raw, n - 10, "qa-color-hex")?,
            13 => key(raw, Key::A, ctrl),
            14 => raw.events.push(Event::Text("#B41E50".into())),
            15..=17 => click(ctx, raw, n - 15, "qa-color-apply")?,
            19 | 23 | 25 | 28 | 37 | 41 | 43 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let data: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let section = &data["scene"]["sections"][0];
                let aids = &data["scene"]["named_scenes"]["aids"];
                let color: [f32; 3] = serde_json::from_value(aids["section_fill_color"].clone())
                    .map_err(|e| format!("section color {e}"))?;
                let visible = matches!(n, 19 | 25 | 41);
                check(
                    color.map(|v| (v * 255.).round() as u8) == [180, 30, 80],
                    "save default section color",
                )?;
                check(
                    aids["show_section_fill"].as_bool().unwrap_or(true) == visible
                        && self.app.viewport.modeling_aids().show_section_fill == visible,
                    "serialized and live section fill switch",
                )?;
                check(
                    section["active"] == true
                        && section["pattern"] == "cross"
                        && section.get("color").is_none(),
                    "no section override or clipping changes",
                )?;
                if matches!(n, 19 | 23 | 41)
                    && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
                {
                    let file =
                        std::path::PathBuf::from(dir).join(format!("section-default-{n}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        file,
                    )));
                }
            }
            20..=22 | 38..=40 => click(
                ctx,
                raw,
                if n < 38 { n - 20 } else { n - 38 },
                "qa-section-fill",
            )?,
            24 | 42 => key(raw, Key::Z, ctrl),
            27 => key(raw, Key::Y, ctrl),
            29 => key(raw, Key::S, ctrl),
            30 => {}
            31 | 44 => {
                check(!self.app.dirty, "clean section defaults")?;
                self.app.run(ctx, Action::CloseProject);
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn section_style_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let path = self.path.with_file_name("section-style.fm");
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let capture = |name: &str| {
            if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                    std::path::PathBuf::from(dir).join(name),
                )));
            }
        };
        eprintln!("section-style {n} dirty={}", self.app.dirty);
        match n {
            0 | 27 => {
                if n == 0 {
                    section_host(&path, [1, 0, 0])?;
                }
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "section-style.fm".into(),
                        bytes: fs::read(&path).map_err(|e| e.to_string())?,
                        path: Some(path),
                    },
                );
            }
            1 | 28 => key(raw, Key::Num1, ctrl),
            2 | 29 => self.app.run(ctx, Action::Parallel),
            3 | 30 => self.app.run(ctx, Action::FitModel),
            4..=6 | 31..=33 => {
                let i = if n < 31 { n - 4 } else { n - 31 };
                self.pointer(
                    raw,
                    [1., 1., 1.],
                    [None, Some(true), Some(false)][usize::from(i)],
                )?;
                if let Some(Event::PointerButton { button, .. }) = raw.events.last_mut() {
                    *button = PointerButton::Secondary;
                }
            }
            7 | 13 | 34 | 38 => {}
            8..=10 | 35..=37 => click(
                ctx,
                raw,
                if n < 35 { n - 8 } else { n - 35 },
                "qa-cut-style",
            )?,
            11 => {
                check(
                    self.app.annotation_modal() && !self.app.dirty,
                    "draft style",
                )?;
                raw.events.push(Event::Text("8cm".into()));
            }
            12 => key(raw, Key::Tab, Modifiers::NONE),
            14 => raw.events.push(Event::Text("#1358CB".into())),
            15 => capture("section-color.png"),
            16 => key(raw, Key::Enter, Modifiers::NONE),
            17 | 19 | 21 | 45 | 47 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let scene: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let section = &scene["scene"]["sections"][0];
                let defaults = matches!(n, 19 | 45);
                check(
                    section["pattern"] == "cross" && section["name"] == "Cross section",
                    "appearance keeps plane",
                )?;
                check(
                    if defaults {
                        section.get("spacing").is_none() && section.get("color").is_none()
                    } else {
                        section["spacing"] == 0.08 && section["color"] == json!([19, 88, 203])
                    },
                    "coherent ink and spacing",
                )?;
            }
            18 | 46 => key(raw, Key::Z, ctrl),
            20 => key(raw, Key::Y, ctrl),
            22 => self
                .app
                .run(ctx, Action::Standard(crate::viewport::CubeFace::Right)),
            23 => self.app.run(ctx, Action::FitModel),
            24 => capture("section-cross.png"),
            25 => key(raw, Key::S, ctrl),
            26 | 48 => {
                check(!self.app.dirty, "clean saved or restored style")?;
                self.app.run(ctx, Action::CloseProject);
            }
            39..=41 => click(ctx, raw, n - 39, "qa-cut-default")?,
            42..=44 => click(ctx, raw, n - 42, "qa-cut-apply")?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn section_menu_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name("section-menu.fm");
        let capture = |name: &str| {
            if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                let file = std::path::PathBuf::from(dir).join(name);
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(file)));
            }
        };
        eprintln!("section-menu {n} dirty={}", self.app.dirty);
        match n {
            0 | 42 => {
                if n == 0 {
                    section_host(&path, [1, 0, 0])?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "section-menu.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 | 43 => key(raw, Key::Num1, ctrl),
            2 | 44 => self.app.run(ctx, Action::Parallel),
            3 | 45 => self.app.run(ctx, Action::FitModel),
            4..=6 | 11..=13 | 24..=26 => {
                let i = if n < 11 {
                    n - 4
                } else if n < 24 {
                    n - 11
                } else {
                    n - 24
                };
                self.pointer(
                    raw,
                    [1., 1., 1.],
                    [None, Some(true), Some(false)][usize::from(i)],
                )?;
                if n > 6
                    && let Some(Event::PointerButton { button, .. }) = raw.events.last_mut()
                {
                    *button = PointerButton::Secondary;
                }
            }
            7 | 52 => {
                check(
                    !self.app.dirty
                        && self.app.annotations.selected_plane == Some(1)
                        && self.app.selected.is_empty(),
                    "section frame only",
                )?;
                if n == 7 {
                    capture("section-selected.png");
                }
            }
            8 => key(raw, Key::Delete, Modifiers::NONE),
            9 => check(
                self.app.annotation_modal() && !self.app.dirty,
                "delete waits for explicit review",
            )?,
            10 => key(raw, Key::Escape, Modifiers::NONE),
            14 | 27 | 47 | 58 => {}
            15 => capture("section-menu.png"),
            16..=18 => click(ctx, raw, n - 16, "qa-section-reverse")?,
            19 | 21 | 23 | 39 | 63 | 65 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let s = &file["scene"]["sections"][0];
                check(
                    s["shape"]["plane"]["normal"][0] == if matches!(n, 21 | 63) { 1. } else { -1. },
                    "reverse by frame or outliner",
                )?;
                check(
                    s["name"]
                        == if n < 39 {
                            "Cross section"
                        } else {
                            "West, foyer"
                        }
                        && s["shape"]["symbol"] == if n < 39 { "A" } else { "B3" },
                    "preserve name and symbol",
                )?;
                check(
                    s["id"] == 1 && s["active"] == true && s["pattern"] == "cross",
                    "keep section data",
                )?;
            }
            20 | 64 => key(raw, Key::Z, ctrl),
            22 => key(raw, Key::Y, ctrl),
            28..=30 => click(ctx, raw, n - 28, "qa-section-rename")?,
            31 => check(self.app.annotation_modal(), "open name and symbol")?,
            32 | 36 => key(raw, Key::A, ctrl),
            33 => raw.events.push(Event::Text("West, foyer".into())),
            34 => key(raw, Key::Tab, Modifiers::NONE),
            35 => {}
            37 => raw.events.push(Event::Text("B3".into())),
            38 => key(raw, Key::Enter, Modifiers::NONE),
            40 => key(raw, Key::S, ctrl),
            41 | 100 => {
                check(!self.app.dirty, "saved plane")?;
                self.app.run(ctx, Action::CloseProject);
            }
            46 => self
                .app
                .run(ctx, Action::ShowPanel(crate::app::Panel::Structure)),
            53 => {
                check(
                    self.app.panel == crate::app::Panel::Structure,
                    "row keeps outliner",
                )?;
                capture("section-row.png");
            }
            66..=68 => click(ctx, raw, n - 66, "qa-section-outliner")?,
            69 => key(raw, Key::Space, Modifiers::NONE),
            70 | 72 | 80 | 81 | 88 | 90 | 97 | 99 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let s = &file["scene"]["sections"][0];
                check(
                    s["frame"] == (n >= 80) && s["active"] == (!matches!(n, 72 | 88 | 97)),
                    "row frame and cut key, double-click and undo",
                )?;
                if n == 80 {
                    key(raw, Key::F2, Modifiers::NONE);
                }
                if n == 81 {
                    check(!self.app.annotation_modal(), "F2 outside row is Fit Model")?;
                }
            }
            71 => key(raw, Key::Enter, Modifiers::NONE),
            73 => key(raw, Key::F2, Modifiers::NONE),
            74 => check(self.app.annotation_modal(), "row F2 edits name and symbol")?,
            75 => key(raw, Key::Escape, Modifiers::NONE),
            76 | 77 => {}
            78 | 79 | 89 | 98 => key(raw, Key::Z, ctrl),
            91..=96 => {
                self.pointer(
                    raw,
                    [1., 1., 1.],
                    [None, Some(true), Some(false)][usize::from((n - 91) % 3)],
                )?;
            }
            82..=87 => click(ctx, raw, (n - 82) % 3, "qa-section-outliner")?,
            48 => capture("section-outliner.png"),
            49..=51 => click(ctx, raw, n - 49, "qa-section-outliner")?,
            54 => {}
            55..=57 => {
                click(ctx, raw, n - 55, "qa-section-outliner")?;
                if let Some(Event::PointerButton { button, .. }) = raw.events.last_mut() {
                    *button = PointerButton::Secondary;
                }
            }
            59 => capture("section-outline-menu.png"),
            60..=62 => click(ctx, raw, n - 60, "qa-section-reverse")?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn box_motion_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name("box-motion.fm");
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        eprintln!("box-motion {n} dirty={}", self.app.dirty);
        match n {
            0 | 41 | 60 => {
                if n == 0 {
                    section_host(&path, [0, 0, 1])?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "box-motion.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 | 42 => key(raw, Key::Num1, ctrl),
            2 | 43 => self.app.run(ctx, Action::Parallel),
            3 | 44 => self.app.run(ctx, Action::FitModel),
            4 => self.app.run(ctx, Action::SectionBox),
            5 | 39 | 58 => key(raw, Key::S, ctrl),
            6..=8 | 16..=18 => self.pointer(
                raw,
                [2.1, 1., 1.],
                button(if n < 16 { n - 6 } else { n - 16 }),
            )?,
            9 | 19 => self.pointer(raw, [1.5, 1., 1.], None)?,
            10 | 20 | 52 => {
                check(
                    !self.app.dirty && self.app.annotations.box_overlay().is_some(),
                    "preview without changing saved section",
                )?;
                let expected = self.app.units.length(if n == 52 { 0.5 } else { 0.6 });
                check(
                    self.app.value_label().is_some_and(|(_, v)| v == expected),
                    "grip readout follows pointer",
                )?;
                if n != 20
                    && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
                {
                    let file = std::path::PathBuf::from(dir).join(if n == 10 {
                        "box-hover.png"
                    } else {
                        "box-drag.png"
                    });
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        file,
                    )));
                }
            }
            11 => key(raw, Key::Escape, Modifiers::NONE),
            12 | 23 | 25 | 27 | 38 | 45 | 54 | 56 | 61 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let sections = &file["scene"]["sections"];
                check(
                    sections[0]["active"] == true
                        && sections[0]["pattern"] == "cross"
                        && sections[1]["active"] == true,
                    "keep both sections active",
                )?;
                let bounds = &sections[1]["shape"];
                let x = match n {
                    12 | 25 => 2.1,
                    23 | 27 => 1.5,
                    _ => 1.75,
                };
                let left = if matches!(n, 54 | 61) { 0.4 } else { -0.1 };
                check(
                    (bounds["hi"][0].as_f64().ok_or("right")? - x).abs() < 1e-5,
                    "right face",
                )?;
                check(
                    (bounds["lo"][0].as_f64().ok_or("left")? - left).abs() < 1e-5,
                    "left face",
                )?;
                check(
                    self.app.annotations.box_overlay().is_none(),
                    "clear preview",
                )?;
            }
            13..=15 => self.pointer(raw, [2.1, 1., 1.], button(n - 13))?,
            21..=22 => self.pointer(raw, [1.5, 1., 1.], button(n - 20))?,
            24 | 55 => key(raw, Key::Z, ctrl),
            26 | 57 => key(raw, Key::Y, ctrl),
            28 => key(raw, Key::Escape, Modifiers::NONE),
            29..=31 | 32..=34 => self.pointer(raw, [1.5, 1., 1.], button((n - 29) % 3))?,
            35 => self.pointer(raw, [1.8, 1., 1.], None)?,
            36 => raw.events.push(Event::Text("250mm".into())),
            37 => key(raw, Key::Enter, Modifiers::NONE),
            40 | 59 | 62 => {
                check(!self.app.dirty, "saved box")?;
                self.app.run(ctx, Action::CloseProject);
            }
            46..=48 => self.pointer(raw, [-0.1, 1., 1.], button(n - 46))?,
            49..=51 | 53 => {
                // Press the outer arrow tip. The box remains 22 pixels to
                // its right, even after saving and reopening the model.
                let start = raw.events.len();
                let x = if n <= 50 { -0.1 } else { 0.4 };
                self.pointer(raw, [x, 1., 1.], match n {
                    50 => Some(true),
                    53 => Some(false),
                    _ => None,
                })?;
                for event in &mut raw.events[start..] {
                    if let Event::PointerMoved(pos) | Event::PointerButton { pos, .. } = event {
                        pos.x -= 22.;
                    }
                }
                if n == 53 {
                    // The release must still land at 0.4 before the cursor leaves.
                    raw.events.push(Event::PointerGone);
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn section_motion_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name("section-motion.fm");
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        eprintln!("section-motion {n} dirty={}", self.app.dirty);
        match n {
            0 | 29 | 52 => {
                if n == 0 {
                    section_host(&path, [1,0,0])?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "section-motion.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 | 30 => key(raw, Key::Num1, ctrl),
            2 | 31 => self.app.run(ctx, Action::Parallel),
            3 | 32 => self.app.run(ctx, Action::FitModel),
            4 | 13 => key(raw, Key::M, Modifiers::NONE),
            5..=7 | 14..=16 => self.pointer(
                raw,
                [1., 1., 1.],
                button(if n < 14 { n - 5 } else { n - 14 }),
            )?,
            8 | 17 => key(raw, Key::ArrowRight, Modifiers::NONE),
            9 | 18 => self.pointer(raw, [1.25, 1., 1.], None)?,
            10 | 19 | 42 => {
                check(
                    !self.app.dirty && self.app.gesture.section_overlay().is_some(),
                    "live section, no writes",
                )?;
                if n != 19
                    && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
                {
                    let file = std::path::PathBuf::from(dir).join(if n == 10 {
                        "section-move.png"
                    } else {
                        "section-turn.png"
                    });
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        file,
                    )));
                }
            }
            11 => key(raw, Key::Escape, Modifiers::NONE),
            20..=21 => self.pointer(raw, [1.25, 1., 1.], button(n - 19))?,
            12 | 22 | 24 | 26 | 33 | 45 | 47 | 49 | 53 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let row = &file["scene"]["sections"][0];
                check(
                    row["name"] == "Cross section" && row["id"] == 1,
                    "preserve section identity",
                )?;
                let plane = &row["shape"]["plane"];
                let x = if matches!(n, 12 | 24) { 1. } else { 1.25 };
                let axis = if matches!(n, 45 | 49 | 53) { 1 } else { 0 };
                check(
                    (plane["origin"][0].as_f64().ok_or("origin")? - x).abs() < 0.002,
                    "section location",
                )?;
                check(
                    (plane["normal"][axis].as_f64().ok_or("normal")? - 1.).abs() < 1e-6,
                    "section orientation",
                )?;
                check(
                    self.app.selected.is_empty(),
                    "never select geometry behind section",
                )?;
                if n == 33 {
                    key(raw, Key::Q, Modifiers::NONE);
                }
            }
            23 | 46 => key(raw, Key::Z, ctrl),
            25 | 48 => key(raw, Key::Y, ctrl),
            27 | 50 => key(raw, Key::S, ctrl),
            28 | 51 | 54 => {
                check(!self.app.dirty, "saved section")?;
                self.app.run(ctx, Action::CloseProject);
            }
            34 => key(raw, Key::ArrowUp, Modifiers::NONE),
            35..=37 => self.pointer(raw, [1.25, 1., 1.], button(n - 35))?,
            38..=40 => self.pointer(raw, [1.8, 1., 1.], button(n - 38))?,
            41 => self.pointer(raw, [1.7, 1.45, 1.], None)?,
            43 => raw.events.push(Event::Text("90".into())),
            44 => key(raw, Key::Enter, Modifiers::NONE),
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn move_base_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        // Preselect inside the face, then drag from a corner along an edge.
        match n {
            9 | 10 => self.pointer(raw, [0., 0., 0.], (n == 10).then_some(true)),
            11 => self.pointer(raw, [0., 1., 0.], None),
            12 => check(
                matches!(&self.app.gesture, crate::app::Gesture::MoveLinked { grip, .. }
                    if grip.anchor.position == [0., 0., 0.])
                    && self
                        .app
                        .value_point
                        .is_some_and(|p| p.position == [0., 1., 0.])
                    && !self.app.dirty,
                "drag from the corner without committing a preview",
            ),
            13 => self.pointer(raw, [0., 1., 0.], Some(false)),
            _ => self.welded_selection_cycle(ctx, raw, "move-base", if n < 9 { n } else { n - 2 }),
        }
    }

    pub(super) fn welded_paste_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let name = "weld-paste";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!(
            "{name} {n} selected={:?}",
            self.app.part_selection.as_ref().map(|p| p.counts())
        );
        match n {
            0..=3 | 12..=14 => {
                self.mixed_preview_cycle(ctx, raw, if n < 4 { n } else { n - 8 }, "weld-paste.fm")?
            }
            4..=10 | 16..=20 | 47..=51 => {
                let i = n - if n < 11 {
                    4
                } else if n < 21 {
                    16
                } else {
                    47
                };
                self.pointer(raw, [0.5, 4.5, 0.], (i != 0).then_some(i % 2 == 1))?;
            }
            11 => key(raw, Key::G, ctrl),
            15 => key(raw, Key::C, ctrl),
            21 => {
                check(
                    self.app.edit_path.len() == 1,
                    "paste from outside into the group",
                )?;
                key(raw, Key::V, ctrl);
            }
            22..=24 => self.pointer(
                raw,
                [0., 1., 0.],
                [None, Some(true), Some(false)][usize::from(n - 22)],
            )?,
            25 | 28 | 31 => {
                let counts = if n == 25 { [0, 4, 1] } else { [0, 9, 3] };
                check(
                    self.app.objects.len() == 1 + usize::from(n == 25)
                        && self
                            .app
                            .part_selection
                            .as_ref()
                            .is_some_and(|p| p.counts() == counts),
                    "select only the inserted member and its pasted array",
                )?;
            }
            26..=45 => self.welded_selection_cycle(ctx, raw, name, n - 13)?,
            46 => check(
                self.app.edit_path.is_empty() && self.app.objects.len() == 2,
                "keep the source face outside the group",
            )?,
            52..=53 => self.welded_selection_cycle(ctx, raw, name, n - 18)?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn fold_box_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "fold-box.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let corner = [2.,0.,1.];
        let lifted = [2.,0.,1.4];
        let height = |z| {
            check(self.app.objects.len() == 1 && self.app.objects[0].bounds.is_some_and(|[a,b]| {
                a == [0.;3] && b == [2.,2.,z]
            }), "retain the other corners and the requested height")
        };
        match n {
            0 | 2 | 3 => self.mixed_preview_cycle(ctx, raw, n, file)?,
            1 => self.app.run(ctx, Action::Isometric),
            4 => self.pointer(raw, corner, None)?,
            5 | 9 => self.pointer(raw, corner, Some(true))?,
            6 => self.pointer(raw, corner, Some(false))?,
            7 => key(raw, Key::M, plain),
            8 => key(raw, Key::ArrowUp, plain),
            10 => self.pointer(raw, lifted, None)?,
            11 => {
                check(!self.app.dirty && self.app.value_point.is_some_and(|v| {
                    (v.position[2]-1.4).abs()<1e-4
                }), "do not snap a lifted vertex back to the original top")?;
                self.pointer(raw, lifted, Some(false))?;
            }
            12 => raw.events.push(Event::Text("375mm".into())),
            13 => key(raw, Key::Enter, plain),
            14 | 18 | 24 => height(1.375)?,
            15 => key(raw, Key::Z, ctrl),
            16 => height(1.)?,
            17 => key(raw, Key::Y, ctrl),
            19 => key(raw, Key::S, ctrl),
            20 | 29 => {
                check(!self.app.dirty, "save the folded box")?;
                self.app.run(ctx, Action::CloseProject);
            }
            21 => self.mixed_preview_cycle(ctx,raw,38,file)?,
            22 => self.app.run(ctx,Action::Isometric),
            23 => self.app.run(ctx,Action::FitModel),
            25 => key(raw,Key::Space,plain),
            26 | 27 => self.pointer(raw, [1.,1.,1.1875],Some(n==26))?,
            28 => {
                check(self.app.part_selection.as_ref().is_some_and(|p|p.counts()==[0,1,0]),
                    "pick the new crease as a single edge after reopening")?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let path = std::path::PathBuf::from(dir).join("fold-box.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn sequence_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<bool, String> {
        let file = "sequence.fm";
        let plain = Modifiers::NONE;
        let root = self.path.parent().ok_or("missing sequence test directory")?.to_owned();
        let full = root.join("Plan");
        let partial = root.join("Stopped");
        let binding = egui::Id::new("qa-sequence-state");
        let state = json!([self.app.current_view, self.app.viewport.camera_pose(),
            self.app.modeling.revision(),self.app.can_undo,self.app.can_redo,self.app.dirty]);
        if matches!(n,9|16|21) {
            eprintln!("export {n} current={:?}",self.app.current_view);
            if n==9 {
                check(self.app.current_view.as_ref()==Some(&self.app.views[1].id), "start on second scene")?;
            }
            ctx.data_mut(|d|d.insert_temp(binding,state.clone()));
        }
        if matches!(n,13|20|25) {
            let before=ctx.data_mut(|d|d.remove_temp::<serde_json::Value>(binding));
            check(before.as_ref()==Some(&state),"keep camera, active scene, revision and history")?;
        }
        match n {
            0..=3 => self.mixed_preview_cycle(ctx, raw, n, file)?,
            4 | 6 => {
                let name = if n == 4 { "Plan" } else { "Street" };
                self.app.edit(ctx,json!({"op":"scene_add","name":name,"camera":self.app.viewport.camera_pose()}));
            }
            5 => self.app.run(ctx, Action::Isometric),
            7 => self.app.edit(ctx,json!({"op":"animation_settings","enabled":true,"transition":0.5,"pause":0.})),
            8 => key(raw, Key::S, Modifiers::CTRL | Modifiers::COMMAND),
            9 | 16 | 21 => {
                check(!self.app.dirty && self.app.enabled(Action::ExportVideo,ctx),"start from saved second scene")?;
                self.app.run(ctx, Action::ExportVideo);
            }
            10 | 17 | 22 => {
                if !self.app.delivery.replay_sequence(match n { 10=>"Stopped",17=>"Plan",_=>"SceneMovie" })? {
                    return Ok(false);
                }
                ctx.data_mut(|d|d.insert_temp(egui::Id::new("qa-sequence-parent"),root));
                if n==17 && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let path = std::path::PathBuf::from(dir).join("sequence.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
                }
            }
            11 | 18 | 23 => key(raw,Key::Enter,plain),
            12 => {
                check(self.app.delivery.busy,"cancellable export")?;
                if !partial.join("Stopped_0001.png").exists() { return Ok(false); }
                key(raw,Key::Escape,plain);
            }
            13 => {
                check(!self.app.delivery.modal() && !self.app.delivery.busy, "stop the sequence")?;
                check(!partial.join("Stopped_0013.png").exists(),"do not finish cancelled export")?;
                self.app.run(ctx, Action::CloseProject);
            }
            14 => self.mixed_preview_cycle(ctx,raw,38,file)?,
            15 => check(self.app.views.len()==2 && self.app.animation.transition==0.5,"reopen both scenes and timing")?,
            19 => {
                if self.app.delivery.busy { return Ok(false); }
                check(!self.app.delivery.modal() && self.app.delivery.notice.is_some(), "complete the sequence")?;
                let mut frames = Vec::new();
                for i in 1..=13 {
                    let path = full.join(format!("Plan_{i:04}.png"));
                    let pixels = image::open(path).map_err(|e| e.to_string())?.into_rgba8();
                    check(pixels.dimensions()==(320,180) && pixels.pixels().any(|p| p[3]==0)
                        && pixels.pixels().any(|p|p[3]>0), "transparent PNG and visible geometry")?;
                    if i==1 {
                        check(pixels.rows().next().unwrap().all(|p|p[3]==0),
                            "transparent ground contains no construction grid")?;
                    }
                    frames.push(pixels);
                }
                check(frames[0]!=frames[6] && frames[6]!=frames[12] && frames[0]!=frames[12], "distinct cameras between endpoints")?;
                check(!full.join("Plan_0014.png").exists(),"finite duration")?;
            }
            20 => check(!self.app.dirty, "saved project remains clean")?,
            24 => {
                if self.app.delivery.busy { return Ok(false); }
                let bytes=std::fs::read(root.join("SceneMovie.mkv")).map_err(|e|e.to_string())?;
                check(!self.app.dirty && bytes.starts_with(&[0x1A,0x45,0xDF,0xA3]) && self.app.delivery.notice.is_some(),"export MKV without model changes")?;
            }
            25 => self.app.run(ctx, Action::CloseProject),
            26 => check(!self.app.delivery.busy,"no pending frame")?,
            _ => unreachable!(),
        }
        Ok(true)
    }

    pub(super) fn fold_turn_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        flat: bool,
    ) -> Result<(), String> {
        let file = if flat { "turn-flat.fm" } else { "fold-turn.fm" };
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        match n {
            0..=3 => self.mixed_preview_cycle(ctx, raw, n, file)?,
            4..=6 | 12..=14 => self.pointer(raw, [1.,1.,0.], button(if n < 7 { n-4 } else { n-12 }))?,
            7 => {
                check(self.app.part_selection.as_ref().is_some_and(|p|p.counts()==[1,0,0]), "one shared corner")?;
                key(raw, Key::Q, plain);
            }
            8 => key(raw, if flat { Key::ArrowUp } else { Key::ArrowRight }, plain),
            9..=11 => self.pointer(raw, [1.,0.,0.], button(n-9))?,
            15 => raw.events.push(Event::Text("15°".into())),
            16 | 18 => key(raw, Key::Enter, plain),
            17 | 19 | 21 | 23 | 30 => {
                let session = self.app.session.clone().ok_or("missing session")?;
                let scene = self.app.native.as_ref().unwrap().run(crate::native::Job::Refresh(session)).map_err(|e| format!("{e:?}"))?;
                let mesh = scene.mesh.ok_or("missing mesh")?;
                let angle: f32 = match n {17=>15.,21=>0.,_=>30.};
                let (s,y) = angle.to_radians().sin_cos();
                let (x,z) = if flat { (1.-s, 0.) } else { (1., s) };
                let fan = mesh.edges.iter().filter(|e|e.points.iter().any(|p|
                    (p[0]-x).abs()<1e-6 && (p[1]-y).abs()<1e-6 && (p[2]-z).abs()<1e-6)).count();
                check((mesh.edges.len(),fan)==if flat || n==21 {(8,3)} else {(10,5)}, "turn the common corner, preserve both panels and wire")?;
                if n==17 { raw.events.push(Event::Text("30°".into())); }
                if n==30 && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let path = std::path::PathBuf::from(dir).join(file).with_extension("png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
                }
            }
            20 => key(raw, Key::Z, ctrl),
            22 => key(raw, Key::Y, ctrl),
            24 => key(raw, Key::S, ctrl),
            25 | 31 => {
                check(!self.app.dirty, "save the rotated corner")?;
                self.app.run(ctx, Action::CloseProject);
            }
            26 => self.mixed_preview_cycle(ctx, raw, 38, file)?,
            27 => self.app.run(ctx,Action::Isometric),
            28 => self.app.run(ctx,Action::FitModel),
            29 => key(raw,Key::Space,plain),
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn fold_move_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "fold-move.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let height = |z| {
            check(
                self.app.objects.len() == 1 && self.app.objects[0].bounds.is_some_and(|[a,b]| {
                    (a[0] + 1.6).abs() < 1e-5 && a[1] == 0. && a[2] == 0. && b == [2.,1.,z]
                }),
                "only lift the common vertex of the adjacent panels",
            )
        };
        match n {
            0..=3 => self.mixed_preview_cycle(ctx, raw, n, file)?,
            4 | 27 => key(raw, Key::M, plain),
            5..=7 => self.pointer(raw, [1.,1.,0.], button(n-5))?,
            8 => {
                let crate::app::Gesture::MoveLinked { grip, .. } = &self.app.gesture else {
                    return Err("missing linked vertex".into());
                };
                check(grip.kind == "vertex" && grip.folds.len() == 2, "two adjacent faces")?;
                raw.events.push(Event::Text("0,0,250mm".into()));
            }
            9 | 12 | 29 => key(raw, Key::Enter, plain),
            10 => height(0.25)?,
            11 => raw.events.push(Event::Text("500mm".into())),
            13 | 17 | 23 | 32 => height(0.5)?,
            14 | 31 => key(raw, Key::Z, ctrl),
            15 => height(0.)?,
            16 | 33 => key(raw, Key::Y, ctrl),
            18 | 35 => key(raw, Key::S, ctrl),
            19 | 37 => {
                check(!self.app.dirty, "save the folded mesh")?;
                self.app.run(ctx, Action::CloseProject);
            }
            20..=22 => self.mixed_preview_cycle(ctx, raw, n + 18, file)?,
            24..=26 => self.pointer(raw, [1.,1.,0.5], button(n-24))?,
            28 => raw.events.push(Event::Text("0,0,125mm".into())),
            30 | 34 => height(0.625)?,
            36 => {
                height(0.625)?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let path = std::path::PathBuf::from(dir).join("fold-move.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn focus_return_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        suite: &str,
    ) -> Result<(), String> {
        use crate::app::Gesture;
        match n {
            0..=6 => self.mixed_preview_cycle(ctx, raw, n, &format!("{suite}.fm"))?,
            7 => key(raw, Key::M, Modifiers::NONE),
            8 | 12 => self.pointer(raw, [0., 0., 0.], Some(true))?,
            9 | 13 => self.pointer(raw, [0., 1., 0.], None)?,
            10 => {
                check(matches!(self.app.gesture, Gesture::MoveLinked { .. }), "drag the face")?;
                let revision = self.app.modeling.revision().ok_or("missing revision")?.to_owned();
                ctx.data_mut(|d| d.insert_temp(egui::Id::new("before-focus-loss"), revision));
                if suite == "pointer-return" {
                    raw.events.push(Event::PointerGone);
                } else {
                    raw.events.extend([Event::WindowFocused(false), Event::WindowFocused(true)]);
                }
                self.pointer(raw, [0., 1., 0.], Some(false))?;
            }
            11 => {
                let revision = ctx.data(|d| d.get_temp::<String>(egui::Id::new("before-focus-loss")));
                check(
                    self.app.modeling.revision() == revision.as_deref()
                        && !self.app.dirty && matches!(self.app.gesture, Gesture::Idle),
                    "interrupted capture must cancel the drag before release",
                )?;
                key(raw, Key::M, Modifiers::NONE);
            }
            14 => {
                check(
                    !self.app.dirty && matches!(self.app.gesture, Gesture::MoveLinked { .. })
                        && self.app.value_point.is_some_and(|p| p.position == [0., 1., 0.]),
                    "resume a fresh drag on the original face without an extra revision",
                )?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            15 => {
                check(!self.app.dirty && matches!(self.app.gesture, Gesture::Idle), "cancel drag")?;
                self.pointer(raw, [0., 1., 0.], Some(false))?;
                self.app.run(ctx, Action::CloseProject);
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn zoom_lens_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "zoom-lens.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let keep = egui::Id::new("typed-lens");
        let previous = || {
            ctx.data(|d| d.get_temp::<crate::viewport::HomeCamera>(keep))
                .ok_or("missing camera")
        };
        let pose = self.app.viewport.camera_pose();
        match n {
            0..=3 => self.mixed_preview_cycle(ctx, raw, n, file)?,
            4 => {
                self.app.run(ctx, Action::Isometric);
                self.app.run(ctx, Action::TwoPoint);
                key(raw, Key::Z, plain);
            }
            5..=8 => {
                let (k, c) = [
                    (Key::Num3, "3"),
                    (Key::Num5, "5"),
                    (Key::M, "m"),
                    (Key::M, "m"),
                ][usize::from(n - 5)];
                key(raw, k, plain);
                raw.events.push(Event::Text(c.into()));
            }
            9 => {
                check(
                    self.app.tool == crate::app::Tool::Zoom && self.app.value_text == "35mm",
                    "keep the two M keys in the lens field",
                )?;
                key(raw, Key::Enter, plain);
            }
            10 => {
                check(
                    self.app.zoom_lens_readout().starts_with("35.0 mm"),
                    "use camera sensor for typed lens",
                )?;
                raw.events.push(Event::Text("60deg".into()));
            }
            11 => key(raw, Key::Enter, plain),
            12 => {
                check(
                    (pose.fov_deg - 60.).abs() < 1e-4 && pose.lens.two_point,
                    "set the field of view without leaving two-point perspective",
                )?;
                ctx.data_mut(|d| d.insert_temp(keep, pose));
            }
            13..=16 => {
                let mut pos = self
                    .app
                    .viewport
                    .replay_cube_center()
                    .ok_or("missing cube")?
                    - egui::vec2(300., -320.);
                if n >= 15 {
                    pos.y -= 95.;
                }
                raw.modifiers = Modifiers::SHIFT;
                raw.events.push(Event::PointerMoved(pos));
                if n == 14 || n == 16 {
                    raw.events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: n == 14,
                        modifiers: Modifiers::SHIFT,
                    });
                }
            }
            17 => {
                let initial = previous()?;
                check(
                    pose.fov_deg < initial.fov_deg
                        && pose.target == initial.target
                        && pose.eye() == initial.eye()
                        && pose.lens == initial.lens,
                    "Shift drag adjusts only the lens",
                )?;
                ctx.data_mut(|d| d.insert_temp(keep, pose));
            }
            18 => {
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let path = std::path::PathBuf::from(dir).join("zoom-lens.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        path,
                    )));
                }
            }
            19 => key(raw, Key::S, ctrl),
            20 | 23 => {}
            21 | 25 => {
                check(!self.app.dirty, "saved camera")?;
                self.app.run(ctx, Action::CloseProject);
            }
            22 => self.mixed_preview_cycle(ctx, raw, 38, file)?,
            24 => check(
                pose.same_framing(&previous()?) && pose.lens.two_point,
                "recover the same lens after reopening",
            )?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn family_turn_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "family-turn.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        match n {
            0..=3 => self.mixed_preview_cycle(ctx, raw, n, file)?,
            4..=6 => self.pointer(raw, [4., 0.5, 0.], button(n - 4))?,
            7 => self.app.run(ctx, Action::EnterGroup),
            8 => {
                check(
                    self.app.edit_instances.is_some() && self.app.selected.is_empty(),
                    "enter second component with no preselection",
                )?;
                key(raw, Key::Q, plain);
            }
            9 => key(raw, Key::ArrowUp, plain),
            10..=12 => self.pointer(raw, [4., 0.5, 0.], button(n - 10))?,
            13..=15 => {
                check(
                    self.app.tool == crate::app::Tool::Rotate
                        && self
                            .app
                            .part_selection
                            .as_ref()
                            .is_some_and(|p| p.counts() == [0, 0, 1]),
                    "direct Q grabs one face inside the second instance",
                )?;
                self.pointer(raw, [5., 0.5, 0.], button(n - 13))?;
            }
            16 => raw.events.push(Event::Text("90".into())),
            17 => key(raw, Key::Enter, plain),
            18 => self.app.run(ctx, Action::LeaveGroup),
            19 | 21 | 23 | 29 => {
                let objects = &self.app.objects;
                let turned = n != 21;
                check(
                    self.app.edit_path.is_empty()
                        && objects.len() == 2
                        && objects.iter().zip([0., 3.]).all(|(object, x)| {
                            let bounds = if turned {
                                [[x + 0.5, -0.5, 0.], [x + 1.5, 1.5, 0.]]
                            } else {
                                [[x, 0., 0.], [x + 2., 1., 0.]]
                            };
                            object.bounds == Some(bounds)
                        }),
                    "shared face rotation updates both occurrences",
                )?;
            }
            20 => key(raw, Key::Z, ctrl),
            22 => key(raw, Key::Y, ctrl),
            24 => key(raw, Key::S, ctrl),
            25 | 30 => {
                check(!self.app.dirty, "saved shared face rotation")?;
                self.app.run(ctx, Action::CloseProject);
            }
            26..=28 => self.mixed_preview_cycle(ctx, raw, n + 12, file)?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn direct_turn_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "direct-turn.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let check_wire = |turned: bool| {
            let min_x = if turned { -2.1 } else { -1.6 };
            check(
                self.app.objects.len() == 1
                    && self.app.objects[0].bounds.is_some_and(|[a, b]| {
                        (a[0] - min_x).abs() < 1e-5 && a[1] == 0. && b == [2., 1., 0.]
                    }),
                "the wire rotates while both faces in its mesh stay put",
            )
        };
        match n {
            0..=3 => self.mixed_preview_cycle(ctx, raw, n, file)?,
            4 => key(raw, Key::Q, plain),
            5 => key(raw, Key::ArrowUp, plain),
            6..=8 => self.pointer(raw, [-1.6, 0.5, 0.], button(n - 6))?,
            9..=11 => {
                check(
                    self.app
                        .part_selection
                        .as_ref()
                        .is_some_and(|p| p.counts() == [0, 1, 0]),
                    "direct Q grabs only the pressed edge",
                )?;
                self.pointer(raw, [-1.6, 1., 0.], button(n - 9))?;
            }
            12 => raw.events.push(Event::Text("90".into())),
            13 => key(raw, Key::Enter, plain),
            14 | 18 | 24 => check_wire(true)?,
            15 => key(raw, Key::Z, ctrl),
            16 => check_wire(false)?,
            17 => key(raw, Key::Y, ctrl),
            19 => key(raw, Key::S, ctrl),
            20 | 28 => {
                check(!self.app.dirty, "saved local rotation")?;
                if n == 28 {
                    check(
                        self.app
                            .part_selection
                            .as_ref()
                            .is_some_and(|p| p.counts() == [0, 1, 0]),
                        "reopened wire can be picked",
                    )?;
                }
                self.app.run(ctx, Action::CloseProject);
            }
            21..=23 => self.mixed_preview_cycle(ctx, raw, n + 17, file)?,
            25 => key(raw, Key::Space, plain),
            26 => {
                self.pointer(raw, [-1.3, 0.5, 0.], Some(true))?;
            }
            27 => self.pointer(raw, [-1.3, 0.5, 0.], Some(false))?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn move_turn_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        use crate::app::Gesture;
        let file = "move-turn.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let horizontal = Some([[3., 0., 0.], [5., 1., 0.]]);
        let vertical = Some([[3.5, -0.5, 0.], [4.5, 1.5, 0.]]);
        let check_orientation = |rotated| {
            check(
                self.app.objects.len() == 2
                    && self.app.objects[0].bounds == Some([[0., 0., 0.], [2., 1., 0.]])
                    && self.app.objects[1].bounds == if rotated { vertical } else { horizontal },
                "rotate only the second component around its own center",
            )
        };
        match n {
            0..=3 => self.mixed_preview_cycle(ctx, raw, n, file)?,
            4 => key(raw, Key::M, plain),
            5..=7 | 11..=13 => {
                self.pointer(
                    raw,
                    [4.6, 0.5, 0.],
                    [None, Some(true), Some(false)]
                        [usize::from(if n < 10 { n - 5 } else { n - 11 })],
                )?;
            }
            8 | 14 => {
                check(
                    matches!(self.app.gesture, Gesture::Rotate { arm: Some(_), .. }),
                    "take a group rotation handle from M",
                )?;
                self.pointer(raw, [4., 1.1, 0.], None)?;
            }
            9 => {
                check(!self.app.dirty, "preview must not change the model")?;
                key(raw, Key::Escape, plain);
            }
            10 => {
                check(
                    !self.app.dirty && self.app.tool == crate::app::Tool::Move,
                    "cancel the turn and restore Move",
                )?;
                check_orientation(false)?;
            }
            15 => {
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let path = std::path::PathBuf::from(dir).join("move-turn.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        path,
                    )));
                }
            }
            16 | 17 => self.pointer(raw, [4., 1.1, 0.], Some(n == 16))?,
            18 | 23 | 27 | 33 => check_orientation(true)?,
            19 => raw.events.push(Event::Text("45".into())),
            20 | 22 => key(raw, Key::Enter, plain),
            21 => {
                check(self.app.objects[1].bounds != vertical, "revise the angle")?;
                raw.events.push(Event::Text("90".into()));
            }
            24 => key(raw, Key::Z, ctrl),
            25 => check_orientation(false)?,
            26 => key(raw, Key::Y, ctrl),
            28 => key(raw, Key::S, ctrl),
            29 | 34 => {
                check(!self.app.dirty, "saved turn")?;
                self.app.run(ctx, Action::CloseProject);
            }
            30..=32 => self.mixed_preview_cycle(ctx, raw, n + 8, file)?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn move_coordinates_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let plain = Modifiers::NONE;
        match n {
            20 | 25 => {
                check(
                    self.app.objects.len() == 1
                        && self.app.objects[0].bounds == Some([[3., 0., 0.], [5., 1., 0.]]),
                    "unchanged horizontal copies",
                )?;
                raw.events.push(Event::Text("[3.5m;1.5m;0]".into()));
            }
            21 | 26 => key(raw, Key::Enter, plain),
            22 | 27 => {
                check(
                    matches!(
                        self.app.dialog,
                        Some(crate::app::actions::Dialog::ReplaceArray(_))
                    ),
                    "confirm the new coordinate before changing any copy",
                )?;
                if n == 22 {
                    key(raw, Key::Escape, plain);
                }
            }
            23 | 24 => check(
                self.app.dialog.is_none(),
                "cancel the coordinate correction",
            )?,
            28..=30 => click(ctx, raw, n - 28, "qa-replace-copies")?,
            31 => check(
                self.app.objects.len() == 1
                    && self.app.objects[0].bounds == Some([[3., 0., 0.], [4., 2., 0.]]),
                "correct to the original world target",
            )?,
            _ => self.welded_scope_cycle(
                ctx,
                raw,
                "move-coordinates",
                if n < 20 { n } else { n - 12 },
            )?,
        }
        Ok(())
    }

    pub(super) fn welded_scope_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        name: &str,
        n: u16,
    ) -> Result<(), String> {
        let file = &format!("{name}.fm");
        let coordinates = name == "move-coordinates";
        let family = name == "weld-family" || coordinates;
        let x = if family { 3. } else { 0. };
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        match n {
            0..=3 => self.mixed_preview_cycle(ctx, raw, n, file)?,
            4 | 5 if family => {}
            4 => key(raw, Key::A, ctrl),
            5 => key(raw, Key::G, ctrl),
            6..=10 | 42..=46 => {
                let i = if n < 11 { n - 6 } else { n - 42 };
                self.pointer(raw, [x + 0.25, 0.25, 0.], (i != 0).then_some(i % 2 == 1))?;
            }
            11 => check(
                self.app.edit_path.len() == 1
                    && self.app.objects.len() == if family { 1 } else { 2 }
                    && self.app.edit_instances == family.then_some(2),
                "enter the outer group or second component",
            )?,
            12..=14 => self.pointer(
                raw,
                if coordinates { [x + 0.5, 0.5, 0.] } else { [x + 0.75, 0.75, 0.] },
                [None, Some(true), Some(false)][usize::from(n - 12)],
            )?,
            17 if coordinates => raw.events.push(Event::Text("<".into())),
            18 if coordinates => raw.events.push(Event::Text("1m;0;0>".into())),
            29 if family => key(raw, Key::Z, ctrl),
            30 | 32 | 47 if family => {
                let height = if n == 30 { 2. } else { 4. };
                check(
                    self.app.edit_instances == Some(2)
                        && self.app.objects.len() == 1
                        && self.app.objects[0].bounds == Some([[3., 0., 0.], [4., height, 0.]]),
                    "edit only the active occurrence of the shared definition",
                )?;
            }
            31 if family => key(raw, Key::Y, ctrl),
            33 | 34 if family => {}
            15..=40 => self.welded_selection_cycle(ctx, raw, name, n - 8)?,
            41 => check(
                self.app.edit_path.is_empty() && self.app.objects.len() == 1 + usize::from(family),
                "reopen with the outer group closed",
            )?,
            47 => self.welded_selection_cycle(ctx, raw, "weld-scope", 34)?,
            48 => check(self.app.edit_path.len() == 1, "reopen the outer group")?,
            49 => self.welded_selection_cycle(ctx, raw, name, 35)?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn welded_history_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let name = "weld-history";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let pick = || -> Result<_, String> {
            let p = self.app.part_selection.as_ref().ok_or("missing welded selection")?;
            check(p.partial() && p.matches(&self.app.selected) && p.others.is_empty(),
                "expected one local owner after history")?;
            Ok(json!([p.id, p.edges, p.faces]))
        };
        let remember = |index: u16| -> Result<(), String> {
            let state = json!([pick()?, self.stored_view_scene()?]);
            ctx.data_mut(|d| d.insert_temp(egui::Id::new((name, index)), state));
            Ok(())
        };
        let verify = |index: u16| -> Result<(), String> {
            let old = ctx.data(|d| d.get_temp::<serde_json::Value>(egui::Id::new((name, index))))
                .ok_or("missing array history snapshot")?;
            check(old == json!([pick()?, self.stored_view_scene()?]),
                "history must restore exact welded rows and scene together")
        };
        match n {
            16 => key(raw, Key::Z, ctrl),
            17 => {
                verify(12)?;
                key(raw, Key::Z, ctrl);
            }
            18 => {
                verify(7)?;
                key(raw, Key::Y, ctrl);
            }
            19 => {
                verify(12)?;
                key(raw, Key::Y, ctrl);
            }
            _ => {
                if matches!(n, 7 | 12 | 15) {
                    remember(n)?;
                }
                if n == 20 {
                    verify(15)?;
                }
                self.welded_selection_cycle(ctx, raw, name, if n < 16 { n } else { n - 4 })?;
            }
        }
        Ok(())
    }

    pub(super) fn welded_selection_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        name: &str,
        n: u16,
    ) -> Result<(), String> {
        let file = &format!("{name}.fm");
        let bridge = !matches!(name, "weld-selection" | "weld-history" | "weld-family" | "move-base" | "move-coordinates");
        let reverse = name == "weld-reverse";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        eprintln!("{file} {n}");
        match n {
            1 if bridge => self.app.replay_recipe(
                ctx,
                json!({
                    "version":1, "action":"apply", "unit":"m", "steps":[
                        {"op":"rectangle","size":[1,1],"origin":[0,4,0]}
                    ]
                }),
            )?,
            2 if bridge => key(raw, Key::Num1, ctrl),
            3 if bridge => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4..=6 if reverse => self.pointer(
                raw,
                [0.5, 4.5, 0.],
                [None, Some(true), Some(false)][usize::from(n - 4)],
            )?,
            0..=6 => self.mixed_preview_cycle(ctx, raw, n, file)?,
            7 => key(raw, Key::M, plain),
            8 => raw.modifiers = ctrl,
            10 => raw.events.push(Event::Text(
                if reverse { "0,-1m,0" } else { "0,1m,0" }.into(),
            )),
            11 | 14 => key(raw, Key::Enter, plain),
            12 | 15 | 18 => {
                let count = if n == 12 { 1 } else { 3 };
                let scoped = matches!(name, "weld-scope" | "weld-family" | "move-coordinates");
                let base = if scoped || reverse && n == 12 { 1 } else { 2 };
                check(
                    self.app.objects.len() == 1 + usize::from(bridge && n == 12)
                        && self.app.part_selection.as_ref().is_some_and(|p| {
                            p.partial()
                                && p.counts()
                                    == [0, 3 * count - usize::from(bridge && n != 12), count]
                                && p.faces
                                    .iter()
                                    .all(|&i| i >= base && (!scoped || i <= count))
                                && p.edges.iter().all(|&i| i >= 4 * base)
                        }),
                    "select only welded copies of the first panel",
                )?;
            }
            13 => raw.events.push(Event::Text("3x".into())),
            16 => key(raw, Key::Space, plain),
            17 => self.app.run(ctx, Action::FitModel),
            19 => {
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let path = std::path::PathBuf::from(dir)
                        .join(file)
                        .with_extension("png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        path,
                    )));
                }
            }
            21 => key(raw, Key::G, ctrl),
            22 | 26 | 34 => {
                check(
                    self.app.objects.len() == 2
                        && self.app.objects.iter().any(|o| {
                            o.bounds
                                .is_some_and(|[a, b]| a == [0., 1., 0.] && b == [1., 4., 0.])
                        }),
                    "group only three new faces and leave the divided base",
                )?;
            }
            23 => key(raw, Key::Z, ctrl),
            24 => check(self.app.objects.len() == 1, "undo the group in one step")?,
            25 => key(raw, Key::Y, ctrl),
            27 => key(raw, Key::S, ctrl),
            28 | 35 => {
                check(!self.app.dirty, "save the grouped array")?;
                self.app.run(ctx, Action::CloseProject);
            }
            30..=32 => self.mixed_preview_cycle(ctx, raw, n - 30 + 38, file)?,
            _ => {}
        }
        Ok(())
    }

    fn stored_guide_rows(&self) -> Result<Vec<serde_json::Value>, String> {
        let bytes = self.app.native.as_ref().unwrap().save(
            self.app.session.as_deref().unwrap(),
            self.app.modeling.revision().unwrap(),
            None,
        )?;
        let mut saved: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        match saved["scene"]["guides"].take() {
            serde_json::Value::Array(rows) => Ok(rows),
            _ => Err("missing saved guides".into()),
        }
    }

    pub(super) fn mixed_review_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        file: &str,
    ) -> Result<(), String> {
        use crate::app::actions::Dialog;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let depth = self.app.edit_path.len();
        let rows = self.app.outliner_groups.len();
        eprintln!("{file} {n} depth={depth} rows={rows}");
        match n {
            0..=13 => self.nested_review_cycle(ctx, raw, n, file)?,
            14..=19 => {
                let add = n >= 17;
                self.pointer(
                    raw,
                    [if add { 2.5 } else { 0.5 }, 0.5, 0.],
                    [None, Some(true), Some(false)][usize::from((n - 14) % 3)],
                )?;
                if add {
                    raw.modifiers = ctrl;
                    if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                        *modifiers = ctrl;
                    }
                }
            }
            20 | 24 => {
                let p = self.app.part_selection.as_ref().ok_or("mixed selection")?;
                check(
                    depth == 1
                        && rows == 4
                        && p.parts().filter(|r| r.closed()).count() == 1
                        && p.counts() == [0, if n == 20 { 0 } else { 4 }, 1],
                    "one subgroup and one panel, with edges only after Select All",
                )?;
                if n == 20 {
                    key(raw, Key::Delete, Modifiers::NONE);
                } else {
                    key(raw, Key::X, ctrl);
                }
            }
            21 => {
                check(
                    matches!(self.app.dialog, Some(Dialog::Remove(_))),
                    "partial review",
                )?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            23 => key(raw, Key::A, ctrl),
            26 => {
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let file = std::path::PathBuf::from(dir).join("mixed-review.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        file,
                    )));
                }
            }
            27..=29 => {
                check(
                    depth == 1 && rows == 4 && matches!(self.app.dialog, Some(Dialog::Remove(_))),
                    "review before cutting all group contents",
                )?;
                click(ctx, raw, n - 27, "qa-review-mixed-group")?;
            }
            30 | 32 => {
                check(
                    depth == 0 && rows == 0,
                    "remove only after explicit group review",
                )?;
                if n == 30 {
                    key(raw, Key::Z, ctrl);
                } else {
                    key(raw, Key::V, ctrl | Modifiers::ALT);
                }
            }
            31 => {
                check(rows == 4 && depth == 0, "undo restores complete group")?;
                key(raw, Key::Y, ctrl);
            }
            33 | 42 => {
                check(
                    depth == 0
                        && rows == 3
                        && self.app.objects.len() == 2
                        && self
                            .app
                            .outliner_groups
                            .iter()
                            .map(|g| g.depth)
                            .eq([0, 0, 1]),
                    "paste the loose panel before the selected subgroup and its child",
                )?;
                if n == 33 {
                    key(raw, Key::S, ctrl);
                }
            }
            37 | 44 => {
                check(!self.app.dirty, "saved loose panel and subgroup")?;
                self.app.run(ctx, Action::CloseProject);
            }
            40 => self.child_values_cycle(ctx, raw, 46, file)?,
            _ => {}
        }
        Ok(())
    }

    pub(super) fn nested_review_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        file: &str,
    ) -> Result<(), String> {
        use crate::app::actions::Dialog;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let depth = self.app.edit_path.len();
        let rows = self.app.outliner_groups.len();
        eprintln!("{file} {n} depth={depth} rows={rows}");
        match n {
            0 | 42 => self.child_values_cycle(ctx, raw, if n == 0 { 0 } else { 46 }, file)?,
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","size":[1,1]},
                    {"op":"rectangle","origin":[2,0,0],"size":[1,1]}
                ]}),
            )?,
            2 => key(raw, Key::Num1, ctrl),
            3 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4 | 15 => key(raw, Key::A, ctrl),
            5 | 13 => {
                if n == 13 {
                    check(
                        self.app.part_selection.as_ref().is_some_and(|p| p.counts() == [0, 4, 1]),
                        "double-click must select the panel and all four edges before grouping",
                    )?;
                }
                key(raw, Key::G, ctrl);
            }
            6 | 14 => self.app.run(ctx, Action::EnterGroup),
            7..=12 => self.pointer(
                raw,
                [2.5, 0.5, 0.],
                [None, Some(true), Some(false)][usize::from((n - 7) % 3)],
            )?,
            16 | 19 => {
                check(
                    depth == 2
                        && rows == 4
                        && self
                            .app
                            .part_selection
                            .as_ref()
                            .is_some_and(|p| p.counts() == [0, 4, 1]),
                    "review only the complete inner panel",
                )?;
                if n == 16 {
                    key(raw, Key::Delete, Modifiers::NONE);
                } else {
                    key(raw, Key::X, ctrl);
                }
            }
            17 => {
                check(
                    matches!(self.app.dialog, Some(Dialog::Remove(_))),
                    "cancel group review",
                )?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            20..=22 => {
                check(
                    depth == 2 && rows == 4 && matches!(self.app.dialog, Some(Dialog::Remove(_))),
                    "nested confirmation before cut",
                )?;
                click(ctx, raw, n - 20, "qa-review-nested-group")?;
            }
            23 | 25 => {
                check(depth == 1 && rows == 2, "leave sibling in open parent")?;
                if n == 23 {
                    key(raw, Key::Z, ctrl);
                } else {
                    key(raw, Key::V, ctrl | Modifiers::ALT);
                }
            }
            24 => {
                check(depth == 1 && rows == 4, "undo restores both levels")?;
                key(raw, Key::Y, ctrl);
            }
            26 | 32 | 44 => {
                let groups = &self.app.outliner_groups;
                check(
                    depth == usize::from(n == 26)
                        && rows == 3
                        && groups[1..].iter().all(|g| g.depth == 1 && !g.component),
                    "paste geometry in parent without restoring wrapper",
                )?;
                if n == 26 {
                    key(raw, Key::A, ctrl);
                } else if n == 32 {
                    key(raw, Key::S, ctrl);
                }
            }
            27 => key(raw, Key::G, ctrl),
            28 => self.app.run(ctx, Action::EnterGroup),
            29 => key(raw, Key::A, ctrl),
            30 => {
                check(depth == 2 && rows == 4, "only child contains both panels")?;
                key(raw, Key::Delete, Modifiers::NONE);
            }
            31 => {
                check(
                    depth == 2
                        && rows == 4
                        && self.app.dialog.is_none()
                        && self.app.error.take().is_some(),
                    "refuse to empty the parent before review",
                )?;
                key(raw, Key::Z, ctrl);
            }
            38 | 46 => {
                check(!self.app.dirty, "saved both panels")?;
                self.app.run(ctx, Action::CloseProject);
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn guide_group_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        file: &str,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        eprintln!(
            "guide-group {n} guides={} objects={}",
            self.app.selected_guides.len(),
            self.app.objects.len()
        );
        match n {
            0..=10 => self.mixed_preview_cycle(ctx, raw, n, file)?,
            11 => raw.modifiers = Modifiers::CTRL,
            13 => raw.events.push(Event::Text("0,1m,0".into())),
            14 | 16 | 27 => key(raw, Key::Enter, plain),
            15 => raw.events.push(Event::Text("3x".into())),
            17 => key(raw, Key::Space, plain),
            18 => {
                check(
                    self.app.selected_guides.len() == 3
                        && self
                            .app
                            .part_selection
                            .as_ref()
                            .is_some_and(|p| p.counts() == [0, 9, 3]),
                    "only three adjoining copies and the new guide points",
                )?;
                key(raw, Key::G, ctrl);
            }
            19 => {
                check(
                    self.app.objects.len() == 2
                        && self.app.selected_guides.is_empty()
                        && self.app.selected.len() == 1
                        && self.app.command_notice.is_some(),
                    "make one independent group without the guides",
                )?;
                self.app.run(ctx, Action::FitModel);
            }
            21 => key(raw, Key::M, plain),
            22..=24 => self.pointer(
                raw,
                [0.5, 1.5, 0.],
                [None, Some(true), Some(false)][usize::from(n - 22)],
            )?,
            26 => raw.events.push(Event::Text("0,0,1m".into())),
            28 | 32 | 40 => {
                let guides = self.stored_guide_rows()?;
                check(
                    guides.len() == 5
                        && guides[2..]
                            .iter()
                            .enumerate()
                            .all(|(i, g)| g["point"] == json!([0.25, 1.25 + i as f64, 0.])),
                    "all copied guides stayed at ground level",
                )?;
                check(
                    self.app.objects.len() == 2
                        && self.app.objects.iter().any(|o| {
                            o.bounds
                                .is_some_and(|[a, b]| a == [0., 1., 1.] && b == [1., 4., 1.])
                        }),
                    "only the three copied panels moved up",
                )?;
            }
            29 => key(raw, Key::Z, ctrl),
            30 => check(
                self.app
                    .objects
                    .iter()
                    .all(|o| o.bounds.is_some_and(|[_, b]| b[2] == 0.)),
                "one undo lowers only the group",
            )?,
            31 => key(raw, Key::Y, ctrl),
            33 => key(raw, Key::S, ctrl),
            35 | 41 => {
                check(!self.app.dirty, "saved group and guide array")?;
                self.app.run(ctx, Action::CloseProject);
            }
            37..=39 => self.mixed_preview_cycle(ctx, raw, n - 37 + 38, file)?,
            _ => {}
        }
        Ok(())
    }

    fn check_guide_copies(
        &self,
        scene: &serde_json::Value,
        count: usize,
        weld: bool,
    ) -> Result<(), String> {
        let guides = scene["guides"].as_array().ok_or("missing guide rows")?;
        let owners = scene["groups"].as_array().ok_or("missing panels")?;
        let selected = &self.app.selected_guides;
        check(
            guides.len() == 2 + count
                && selected.keys().copied().eq(2..2 + count)
                && owners.len() == if weld { 1 } else { count + 1 }
                && self.app.selected.len() == if weld { 1 } else { count },
            "select only copied panels and guide rows",
        )?;
        for i in 0..count {
            let y = if weld {
                (i + 1) as f64
            } else {
                [6., 2., 4.][i]
            };
            let point = [0.25, 0.25 + y, 0.];
            check(
                guides[i + 2]["point"] == json!(point)
                    && guides[i + 2]["origin"] == json!([0.125, 0.25 + y, 0.])
                    && selected[&(i + 2)].1.position == point,
                "copied guide and its live grip follow the intended panel",
            )?;
            if weld {
                // Welding may reorder faces. Each expected panel must occur
                // exactly once among the selected new faces, at its guide.
                let faces = scene["protos"][0]["faces"].as_array().ok_or("no faces")?;
                let corners = [[0., y, 0.], [1., y, 0.], [1., y + 1., 0.], [0., y + 1., 0.]];
                let matches = faces.iter().skip(2).filter(|face| {
                    face["vertices"].as_array().is_some_and(|ring| {
                        ring.len() == 4 && corners.iter().all(|v| ring.contains(&json!(v)))
                    })
                }).count();
                if matches != 1 {
                    return Err(format!("expected one welded panel at y={y}, found {matches} in {faces:?}"));
                }
            } else {
                let row = &owners[i + 1];
                let mesh =
                    &scene["protos"][row["proto"].as_u64().ok_or("copy lacks prototype")? as usize];
                check(
                    self.app.selected.iter().any(|id| row["uid"] == *id)
                        && row["xform"][12] == 0.
                        && row["xform"][13] == y
                        && row["xform"][14] == 0.
                        && mesh["edges"].as_array().is_some_and(|e| e.len() == 4)
                        && mesh["faces"] == json!([scene["protos"][0]["faces"][0]]),
                    "only the copied face with its own four edges at the guide offset",
                )?;
            }
        }
        if weld {
            let mesh = &scene["protos"][0];
            check(
                mesh["edges"]
                    .as_array()
                    .is_some_and(|e| e.len() == 8 + 3 * count)
                    && mesh["faces"]
                        .as_array()
                        .is_some_and(|f| f.len() == 2 + count)
                    && self.app.part_selection.as_ref().is_some_and(|p| {
                        p.partial()
                            && p.matches(&self.app.selected)
                            && owners[0]["uid"] == p.id
                            && p.counts() == [0, 3 * count, count]
                            && (8..8 + 3 * count).all(|i| p.edges.contains(&i))
                            && (2..2 + count).all(|i| p.faces.contains(&i))
                    }),
                "only the new welded rows, excluding all original rims and faces",
            )?;
        }
        Ok(())
    }

    pub(super) fn whole_removal_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        suite: &str,
    ) -> Result<(), String> {
        use crate::app::actions::Dialog;
        let file = format!("{suite}.fm");
        let cut = suite == "instance-cut-history";
        let target = if cut { 2_usize } else { 1 };
        let plain = Modifiers::NONE;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let id = egui::Id::new(suite);
        let recall = |step: u16| {
            ctx.data(|d| d.get_temp::<serde_json::Value>(id.with(step)))
                .ok_or("missing whole removal snapshot")
        };
        let capture = |label: &str| {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                self.path.with_file_name(format!("{suite}-{label}.png")),
            )))
        };
        let original = || -> Result<(), String> {
            let before = recall(7)?;
            check(
                self.stored_view_scene()? == before
                    && self.app.edit_path.is_empty()
                    && self.app.selected.len() == 1
                    && self.app.selected_guides.is_empty()
                    && !self.app.local_selection()
                    && before["groups"][target]["uid"] == self.app.selected[0]
                    && self.app.outliner_groups.iter().any(|g| {
                        g.depth == 0 && g.id == self.app.selected[0] && g.component == cut
                    }),
                "restore only the exact original group or instance, without entering a child",
            )
        };
        eprintln!(
            "{suite} {n} objects={} selected={:?} local={}",
            self.app.objects.len(),
            self.app.selected,
            self.app.local_selection()
        );
        match n {
            // Both fixtures put the intended root under (4.5,0.5). A group
            // contains two shared members, while the cut targets a root peer.
            0..=3 if cut => self.group_feedback_cycle(ctx, raw, n, &file)?,
            0..=3 => self.child_values_cycle(ctx, raw, n, &file)?,
            4..=6 | 34..=36 => self.pointer(
                raw,
                [4.5, 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(if n < 7 { n - 4 } else { n - 34 })],
            )?,
            7 | 12 | 37 => {
                if n == 7 {
                    let before = self.stored_view_scene()?;
                    let roots = before["groups"]
                        .as_array()
                        .ok_or("missing original roots")?;
                    check(
                        roots.len() == target + 1
                            && if cut {
                                roots[2]["component"] == true
                                    && roots[2]["proto"] == roots[1]["proto"]
                            } else {
                                roots[1]["children"].as_array().is_some_and(|c| {
                                    c.len() == 2
                                        && c.iter().all(|r| {
                                            r["component"] == true
                                                && r["proto"] == roots[0]["proto"]
                                        })
                                })
                            },
                        "shared definition before the removal review",
                    )?;
                    ctx.data_mut(|d| d.insert_temp(id.with(n), before));
                }
                original()?;
                check(
                    self.app.dialog.is_none(),
                    "the previous review must be closed",
                )?;
                ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new("qa-review-deletion")));
                if cut {
                    key(raw, Key::X, ctrl);
                } else {
                    key(raw, Key::Delete, plain);
                }
            }
            8..=10 | 13..=17 | 38..=42 => {
                original()?;
                check(
                    matches!(self.app.dialog, Some(Dialog::Remove(_))),
                    "review one whole root before each removal",
                )?;
                match n {
                    10 => key(raw, Key::Escape, plain),
                    14 => capture("review"),
                    15..=17 | 40..=42 => click(
                        ctx,
                        raw,
                        n - if n < 18 { 15 } else { 40 },
                        "qa-review-deletion",
                    )?,
                    _ => {}
                }
            }
            11 => {
                original()?;
                check(
                    self.app.dialog.is_none() && self.app.current_clip().is_none(),
                    "cancel without publishing a cut",
                )?;
            }
            18 | 43 | 47 => {
                let scene = self.stored_view_scene()?;
                let before = recall(7)?;
                check(
                    self.app.dialog.is_none()
                        && self.app.edit_path.is_empty()
                        && self.app.selected.is_empty()
                        && self.app.part_selection.is_none()
                        && self.app.selected_guides.is_empty()
                        && self.app.can_paste_in_place() == cut
                        && scene["groups"].as_array().is_some_and(|g| {
                            g.len() == target
                                && g.iter()
                                    .enumerate()
                                    .all(|(i, item)| *item == before["groups"][i])
                        })
                        && (0..target).all(|i| scene["protos"][i] == before["protos"][i]),
                    "remove only the reviewed root and clear selection, retaining the shared source",
                )?;
                if n == 18 {
                    ctx.data_mut(|d| d.insert_temp(id.with(n), scene));
                } else {
                    check(
                        scene == recall(18)?,
                        "repeat and redo the same whole removal",
                    )?;
                }
            }
            19 | 28 | 31 | 44 => key(raw, Key::Z, ctrl),
            20 | 45 => {
                original()?;
                if n == 20 {
                    capture("undo");
                }
            }
            21 => key(raw, Key::M, plain),
            22..=24 => self.pointer(
                raw,
                [4., 0., 0.],
                [None, Some(true), Some(false)][usize::from(n - 22)],
            )?,
            25 => raw.events.push(Event::Text("0,250mm,0".into())),
            26 => key(raw, Key::Enter, plain),
            27 | 30 => {
                let mut expected = recall(7)?;
                expected["groups"][target]["xform"][13] = json!(0.25);
                check(
                    self.stored_view_scene()? == expected,
                    "M moves only the restored root by 250 mm, keeping every peer, member and prototype unchanged",
                )?;
                if n == 27 {
                    capture("move");
                }
            }
            29 | 32 => {
                check(
                    self.stored_view_scene()? == recall(7)?,
                    "undo the whole move separately",
                )?;
                if n == 29 {
                    key(raw, Key::Y, ctrl);
                } else {
                    key(raw, Key::Space, plain);
                }
            }
            46 => key(raw, Key::Y, ctrl),
            48 if cut => key(raw, Key::V, ctrl | Modifiers::ALT),
            49 if cut => {
                let scene = self.stored_view_scene()?;
                let before = recall(7)?;
                let restored = &scene["groups"][2];
                check(
                    scene["groups"].as_array().is_some_and(|g| g.len() == 3)
                        && scene["groups"][0] == before["groups"][0]
                        && scene["groups"][1] == before["groups"][1]
                        && scene["protos"] == before["protos"]
                        && restored["component"] == true
                        && restored["proto"] == scene["groups"][1]["proto"]
                        && restored["xform"] == before["groups"][2]["xform"],
                    "paste the instance at its old position without detaching or moving its source",
                )?;
                ctx.data_mut(|d| d.insert_temp(id.with(n), scene));
            }
            50 if cut => key(raw, Key::Z, ctrl),
            51 if cut => {
                check(
                    self.stored_view_scene()? == recall(18)?,
                    "undo only the in-place paste",
                )?;
                key(raw, Key::Y, ctrl);
            }
            52 | 58 => {
                check(
                    self.stored_view_scene()? == recall(if cut { 49 } else { 18 })?,
                    "preserve the exact surviving scene across save and reopen",
                )?;
                if n == 52 {
                    capture("result");
                } else {
                    check(
                        self.app.selected.is_empty()
                            && self.app.part_selection.is_none()
                            && self.app.current_clip().is_none(),
                        "no stale selection or clipboard after reopening",
                    )?;
                }
            }
            53 => key(raw, Key::S, ctrl),
            55 | 59 => {
                check(!self.app.dirty, "save isolated removal project")?;
                self.app.run(ctx, Action::CloseProject);
            }
            57 => self.child_values_cycle(ctx, raw, 46, &file)?,
            33 | 48..=51 | 54 | 56 => {}
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn guide_clipboard_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        suite: &str,
    ) -> Result<(), String> {
        use crate::app::actions::Dialog;
        let cut = suite == "guide-clipboard-cut";
        // The live copy goes straight to placement. A cut first needs two
        // reviews (cancel, confirm) and an undo/redo of the removal.
        let n = if !cut && n >= 20 { n + 11 } else { n };
        let file = format!("{suite}.fm");
        let plain = Modifiers::NONE;
        let ctrl = Modifiers::COMMAND | Modifiers::CTRL;
        let id = egui::Id::new(suite);
        let recall = |step: u16| {
            ctx.data(|d| d.get_temp::<serde_json::Value>(id.with(step)))
                .ok_or("missing clipboard snapshot")
        };
        let capture = |label: &str| {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                self.path.with_file_name(format!("{suite}-{label}.png")),
            )))
        };
        let original = || -> Result<(), String> {
            let before = recall(14)?;
            check(
                self.stored_view_scene()? == before
                    && self.app.selected_guides.len() == 1
                    && self
                        .app
                        .selected_guides
                        .get(&0)
                        .is_some_and(|(_, g)| g.position == [0.25, 0.25, 0.])
                    && self.app.part_selection.as_ref().is_some_and(|p| {
                        p.partial()
                            && p.matches(&self.app.selected)
                            && p.others.is_empty()
                            && before["groups"][0]["uid"] == p.id
                            && p.counts() == [0, 0, 1]
                            && p.faces == [0]
                    }),
                "keep the selected face, its guide and the original scene",
            )
        };
        let clip = |wire: bool| {
            check(
                self.app.current_clip().is_some_and(|c| {
                    c.frozen.is_some()
                        && if wire {
                            c.mesh.len() == 1 && c.reference[0] < -1.
                        } else {
                            c.mesh.len() == 4 && c.reference == [0.; 3]
                        }
                }),
                "keep the old wire clip until the face actually replaces it",
            )
        };
        eprintln!(
            "{suite} {n} rows={:?} guides={:?} clip={:?}",
            self.app.part_selection.as_ref().map(|p| p.counts()),
            self.app.selected_guides.keys(),
            self.app.current_clip().map(|c| c.mesh.len())
        );
        match n {
            0..=3 => self.mixed_preview_cycle(ctx, raw, n, &file)?,
            4..=6 => self.pointer(
                raw,
                [-1.6, 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(n - 4)],
            )?,
            // Raw key events go only to the native workbench. Seed its
            // private geometry clip with the disconnected wire.
            7 => key(raw, Key::C, ctrl),
            8..=13 => self.mixed_preview_cycle(ctx, raw, n - 4, &file)?,
            14 => {
                let scene = self.stored_view_scene()?;
                ctx.data_mut(|d| d.insert_temp(id.with(n), scene));
                original()?;
                clip(true)?;
                key(raw, if cut { Key::X } else { Key::C }, ctrl);
            }
            15 | 16 | 17 | 20..=24 if cut => {
                original()?;
                clip(true)?;
                check(
                    matches!(self.app.dialog, Some(Dialog::Remove(_))),
                    "review cutting geometry only",
                )?;
                match n {
                    17 => key(raw, Key::Escape, plain),
                    21 => capture("review"),
                    22..=24 => click(ctx, raw, n - 22, "qa-review-deletion")?,
                    _ => {}
                }
            }
            18..=19 if cut => {
                original()?;
                clip(true)?;
                check(self.app.dialog.is_none(), "cancel the first cut")?;
                if n == 19 {
                    ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new("qa-review-deletion")));
                    key(raw, Key::X, ctrl);
                }
            }
            15 | 16 => {
                original()?;
                clip(false)?;
                if n == 15 {
                    capture("copy");
                } else {
                    key(raw, Key::V, ctrl);
                }
            }
            17..=19 => {
                check(
                    self.app.paste_pending && self.stored_view_scene()? == recall(14)?,
                    "do not change the document during paste preview",
                )?;
                self.pointer(
                    raw,
                    [0., 1., 0.],
                    [None, Some(true), Some(false)][usize::from(n - 17)],
                )?;
            }
            25 | 29 => {
                clip(false)?;
                let scene = self.stored_view_scene()?;
                let before = recall(14)?;
                let old = &before["protos"][0];
                let left = &scene["protos"][0];
                check(
                    self.app.dialog.is_none()
                        && self.app.selected.is_empty()
                        && self.app.part_selection.is_none()
                        && self.app.selected_guides.is_empty()
                        && self.app.can_paste_in_place()
                        && scene["guides"] == before["guides"]
                        && scene["groups"].as_array().is_some_and(|g| g.len() == 1)
                        && scene["groups"][0]["uid"] == before["groups"][0]["uid"]
                        && left["edges"] == old["edges"]
                        && left["faces"] == json!([old["faces"][1]]),
                    "cut only the left face, leave every edge and guide in place and clear selection",
                )?;
                if n == 25 {
                    ctx.data_mut(|d| d.insert_temp(id.with(n), scene));
                } else {
                    check(scene == recall(25)?, "redo the same reviewed cut")?;
                }
            }
            26 | 32 => key(raw, Key::Z, ctrl),
            27 => {
                original()?;
                clip(false)?;
                capture("undo");
            }
            28 | 34 => key(raw, Key::Y, ctrl),
            30 => key(raw, Key::V, ctrl | Modifiers::ALT),
            31 => {
                let scene = self.stored_view_scene()?;
                let before = recall(14)?;
                let old = &before["protos"][0];
                let sheet = &scene["protos"][0];
                let faces = sheet["faces"].as_array().ok_or("missing pasted faces")?;
                let edges = sheet["edges"].as_array().ok_or("missing pasted edges")?;
                check(
                    !self.app.paste_pending
                        && scene["groups"].as_array().is_some_and(|g| g.len() == 1)
                        && scene["guides"] == before["guides"]
                        && self.app.selected_guides.is_empty()
                        && edges.len() == if cut { 8 } else { 11 }
                        && (0..8).all(|i| edges.contains(&old["edges"][i]))
                        && faces.len() == if cut { 2 } else { 3 }
                        && faces.contains(&old["faces"][0])
                        && faces.contains(&old["faces"][1]),
                    "paste a single face without carrying guides, losing the wire or duplicating a seam",
                )?;
                if !cut {
                    let mut translated = old["faces"][0].clone();
                    for point in translated["vertices"]
                        .as_array_mut()
                        .ok_or("missing source rim")?
                    {
                        point[1] = json!(point[1].as_f64().ok_or("missing y")? + 1.);
                    }
                    check(
                        faces.contains(&translated),
                        "paste above the original panel, sharing its top edge",
                    )?;
                }
                ctx.data_mut(|d| d.insert_temp(id.with(n), scene));
            }
            33 => check(
                self.stored_view_scene()? == recall(if cut { 25 } else { 14 })?,
                "undo the paste alone",
            )?,
            35 => check(
                self.stored_view_scene()? == recall(31)?,
                "redo the exact paste",
            )?,
            36 => self.app.run(ctx, Action::FitModel),
            37 => {
                let scene = self.stored_view_scene()?;
                ctx.data_mut(|d| d.insert_temp(id.with(n), scene));
                capture("paste");
            }
            38 => key(raw, Key::S, ctrl),
            40 | 44 => {
                check(!self.app.dirty, "save isolated mixed clipboard example")?;
                self.app.run(ctx, Action::CloseProject);
            }
            42 => self.child_values_cycle(ctx, raw, 46, &file)?,
            43 => check(
                self.stored_view_scene()? == recall(37)?
                    && self.app.current_clip().is_none()
                    && self.app.selected.is_empty()
                    && self.app.part_selection.is_none()
                    && self.app.selected_guides.is_empty(),
                "reopen unchanged pasted geometry, with no transient clip or selection",
            )?,
            39 | 41 => {}
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn guide_container_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        suite: &str,
    ) -> Result<(), String> {
        use crate::app::actions::{Dialog, NameTarget};
        let component = suite == "guide-component-history";
        let file = format!("{suite}.fm");
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let id = egui::Id::new(suite);
        let recall = |label: &str| {
            ctx.data(|d| d.get_temp::<serde_json::Value>(id.with(label)))
                .ok_or("missing mixed container snapshot")
        };
        let capture = |label: &str| {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                self.path.with_file_name(format!("{suite}-{label}.png")),
            )))
        };
        let original = || -> Result<(), String> {
            let before = recall("before")?;
            check(
                self.stored_view_scene()? == before,
                "restore geometry and all project guides together",
            )?;
            if component {
                check(
                    self.app.part_selection.as_ref().is_some_and(|p| {
                        p.partial()
                            && p.matches(&self.app.selected)
                            && p.others.is_empty()
                            && before["groups"][0]["uid"] == p.id
                            && p.counts() == [0, 0, 1]
                            && p.faces == [0]
                    }) && self.app.selected_guides.len() == 1
                        && self
                            .app
                            .selected_guides
                            .get(&0)
                            .is_some_and(|(_, g)| g.position == [0.25, 0.25, 0.]),
                    "restore only the first face and the original guide point",
                )
            } else {
                self.check_guide_copies(&before, 3, true)
            }
        };
        eprintln!(
            "{suite} {n} owners={} rows={:?} guides={:?}",
            self.app.selected.len(),
            self.app.part_selection.as_ref().map(|p| p.counts()),
            self.app.selected_guides.keys()
        );
        if !component && n < 18 {
            return self.guide_group_cycle(ctx, raw, n, &file);
        }
        match n {
            18 if !component => self.app.run(ctx, Action::FitModel),
            0..=9 => self.mixed_preview_cycle(ctx, raw, n, &file)?,
            10 | 19 if n == 10 || !component => {
                let before = self.stored_view_scene()?;
                ctx.data_mut(|d| d.insert_temp(id.with("before"), before));
                original()?;
                key(raw, Key::G, if component { plain } else { ctrl });
            }
            11..=13 | 16..=19 => {
                original()?;
                check(
                    matches!(
                        self.app.dialog,
                        Some(Dialog::Name {
                            target: NameTarget::LocalComponent { .. },
                            ..
                        })
                    ),
                    "review the local component without changing the mixed selection",
                )?;
                match n {
                    13 => key(raw, Key::Escape, plain),
                    17 => raw.events.push(Event::Text("Panel A".into())),
                    19 => key(raw, Key::Enter, plain),
                    _ => {}
                }
            }
            14 | 15 => {
                check(self.app.dialog.is_none(), "cancel the first component name")?;
                original()?;
                if n == 15 {
                    key(raw, Key::G, plain);
                }
            }
            20 | 24 => {
                let scene = self.stored_view_scene()?;
                let before = recall("before")?;
                let shell = &scene["groups"][1];
                check(
                    self.app.dialog.is_none()
                        && self.app.selected.len() == 1
                        && !self.app.local_selection()
                        && self.app.selected_guides.is_empty()
                        && shell["uid"] == self.app.selected[0]
                        && shell["component"] == component
                        && (!component || shell["name"] == "Panel A")
                        && self.app.outliner_groups.iter().any(|g| {
                            g.depth == 0 && g.id == self.app.selected[0] && g.component == component
                        }),
                    "select only the new root, without any guide rows",
                )?;
                if n == 20 {
                    let old = &before["protos"][0];
                    let loose = &scene["protos"][0];
                    let child = if component {
                        shell
                    } else {
                        check(
                            shell["children"].as_array().is_some_and(|c| c.len() == 1),
                            "one group member",
                        )?;
                        &shell["children"][0]
                    };
                    let inside = &scene["protos"][child["proto"]
                        .as_u64()
                        .ok_or("missing container geometry")?
                        as usize];
                    let faces = old["faces"].as_array().ok_or("missing original faces")?;
                    check(
                        faces.len() == if component { 2 } else { 5 },
                        "expected the full divided sheet",
                    )?;
                    let lifted = if component { &faces[..1] } else { &faces[2..] };
                    let untouched = if component { &faces[1..] } else { &faces[..2] };
                    check(
                        scene["groups"].as_array().is_some_and(|g| g.len() == 2)
                            && scene["groups"][0]["uid"] == before["groups"][0]["uid"]
                            && scene["guides"] == before["guides"]
                            && loose["edges"].as_array().is_some_and(|e| {
                                e.len() == 8 && (0..8).all(|i| e.contains(&old["edges"][i]))
                            })
                            && loose["faces"] == json!(untouched)
                            && inside["edges"]
                                .as_array()
                                .is_some_and(|e| e.len() == if component { 4 } else { 10 })
                            && inside["faces"].as_array().is_some_and(|f| {
                                f.len() == lifted.len()
                                    && lifted.iter().all(|face| f.contains(face))
                            }),
                        "keep all project guides, original edges, wire and neighboring face outside the container",
                    )?;
                    ctx.data_mut(|d| d.insert_temp(id.with("after"), scene));
                } else {
                    check(
                        scene == recall("after")?,
                        "redo the exact group or component",
                    )?;
                    capture("redo");
                }
            }
            21 => key(raw, Key::Z, ctrl),
            22 => {
                original()?;
                capture("undo");
            }
            23 => key(raw, Key::Y, ctrl),
            25 => key(raw, Key::S, ctrl),
            27 | 31 => {
                check(!self.app.dirty, "saved mixed container")?;
                self.app.run(ctx, Action::CloseProject);
            }
            29 => self.child_values_cycle(ctx, raw, 46, &file)?,
            30 => check(
                self.stored_view_scene()? == recall("after")?
                    && self.app.selected.is_empty()
                    && self.app.part_selection.is_none()
                    && self.app.selected_guides.is_empty(),
                "reopen the same shell and separate guides without a stale selection",
            )?,
            26 | 28 => {}
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn guide_history_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        suite: &str,
    ) -> Result<(), String> {
        use crate::app::actions::Dialog;
        let file = format!("{suite}.fm");
        let weld = suite == "guide-history-weld";
        let delete = suite == "guide-history-delete";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let id = egui::Id::new(suite);
        let recall = |step: u16| {
            ctx.data(|d| d.get_temp::<serde_json::Value>(id.with(step)))
                .ok_or("missing guide history snapshot")
        };
        let capture = |suffix: &str| {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                self.path.with_file_name(format!("{suite}-{suffix}.png")),
            )))
        };
        let original = || -> Result<(), String> {
            let before = recall(10)?;
            check(
                self.stored_view_scene()? == before
                    && self.app.selected_guides.len() == 1
                    && self
                        .app
                        .selected_guides
                        .get(&0)
                        .is_some_and(|(_, g)| g.position == [0.25, 0.25, 0.])
                    && self.app.part_selection.as_ref().is_some_and(|p| {
                        p.partial()
                            && p.matches(&self.app.selected)
                            && p.others.is_empty()
                            && before["groups"][0]["uid"] == p.id
                            && p.counts() == [0, 0, 1]
                            && p.faces == [0]
                    }),
                "restore only the original left face and first guide, without its neighbor or the wire",
            )
        };
        eprintln!(
            "{suite} {n} rows={:?} guides={:?}",
            self.app.part_selection.as_ref().map(|p| p.counts()),
            self.app.selected_guides.keys()
        );
        match n {
            0..=9 => self.mixed_preview_cycle(ctx, raw, n, &file)?,
            10 => {
                let scene = self.stored_view_scene()?;
                ctx.data_mut(|d| {
                    d.insert_temp(id.with(10_u16), scene);
                    d.remove::<egui::Pos2>(egui::Id::new("qa-review-deletion"));
                });
                original()?;
                key(raw, if delete { Key::Delete } else { Key::M }, plain);
            }
            11..=15 if delete => {
                original()?;
                check(
                    matches!(self.app.dialog, Some(Dialog::Remove(_))),
                    "review both rows before committing",
                )?;
                if n >= 13 {
                    click(ctx, raw, n - 13, "qa-review-deletion")?;
                }
            }
            11 => raw.modifiers = Modifiers::CTRL,
            13 => raw
                .events
                .push(Event::Text(if weld { "0,1m,0" } else { "0,6m,0" }.into())),
            14 => key(raw, Key::Enter, plain),
            16 if !delete => raw
                .events
                .push(Event::Text(if weld { "3x" } else { "3/" }.into())),
            17 if !delete => key(raw, Key::Enter, plain),
            15 | 18 | 20 | 23 | 24 => {
                if delete && n == 20 {
                    return original();
                }
                let scene = self.stored_view_scene()?;
                let before = recall(10)?;
                let source = &before["protos"][0];
                let sheet = &scene["protos"][0];
                let first = !delete && matches!(n, 15 | 20 | 23);
                if delete {
                    check(
                        self.app.dialog.is_none()
                            && self.app.selected.is_empty()
                            && self.app.part_selection.is_none()
                            && self.app.selected_guides.is_empty()
                            && scene["groups"].as_array().is_some_and(|g| g.len() == 1)
                            && scene["groups"][0]["uid"] == before["groups"][0]["uid"]
                            && sheet["edges"] == source["edges"]
                            && sheet["faces"] == json!([source["faces"][1]])
                            && scene["guides"] == json!([before["guides"][1]]),
                        "delete only the reviewed face and guide, leaving the other guide unselected at index zero",
                    )?;
                } else {
                    self.check_guide_copies(&scene, if first { 1 } else { 3 }, weld)?;
                    check(
                        (0..2).all(|i| {
                            scene["guides"][i] == before["guides"][i]
                                && sheet["faces"][i] == source["faces"][i]
                        }) && (0..8).all(|i| sheet["edges"][i] == source["edges"][i]),
                        "original adjacent faces, seam, wire and both guides stay fixed",
                    )?;
                }
                if n == 15 || n == 18 {
                    ctx.data_mut(|d| d.insert_temp(id.with(n), scene));
                } else {
                    check(
                        scene == recall(if first { 15 } else { 18 })?,
                        "restore the exact FM scene at this history step",
                    )?;
                    if n == 20 {
                        key(raw, Key::Z, ctrl);
                    }
                    if n == 23 && !delete {
                        key(raw, Key::Y, ctrl);
                    }
                }
            }
            19 => key(raw, Key::Z, ctrl),
            21 => {
                original()?;
                capture("undo");
            }
            22 => key(raw, Key::Y, ctrl),
            25 => self.app.run(ctx, Action::FitModel),
            26 => {
                let final_scene = self.stored_view_scene()?;
                ctx.data_mut(|d| d.insert_temp(id.with(26_u16), final_scene));
                capture("redo");
            }
            27 => key(raw, Key::S, ctrl),
            29 | 33 => {
                check(
                    !self.app.dirty,
                    "save isolated guide history before closing",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            31 => self.child_values_cycle(ctx, raw, 46, &file)?,
            32 => check(
                self.stored_view_scene()? == recall(26)?
                    && self.app.selected.is_empty()
                    && self.app.part_selection.is_none()
                    && self.app.selected_guides.is_empty(),
                "reopen all geometry and guide rows without transient selections",
            )?,
            12 | 16 | 17 | 28 | 30 => {}
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn guide_array_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "guide-array.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("guide-array {n}");
        match n {
            0..=10 => self.mixed_preview_cycle(ctx, raw, n, file)?,
            11 => raw.modifiers = Modifiers::CTRL,
            13 => raw.events.push(Event::Text("0,6m,0".into())),
            14 | 17 => key(raw, Key::Enter, Modifiers::NONE),
            15 | 18 | 23 | 25 => {
                let count = if matches!(n, 15 | 23) { 1 } else { 3 };
                check(self.app.objects.len() == 1 + count, "restore the divided copies")?;
                self.check_guide_copies(&self.stored_view_scene()?, count, false)?;
            }
            16 => raw.events.push(Event::Text("3/".into())),
            19 => self.app.run(ctx, Action::FitModel),
            21 => {
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let path = std::path::PathBuf::from(dir).join("guide-array.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        path,
                    )));
                }
            }
            22 => key(raw, Key::Z, ctrl),
            24 => key(raw, Key::Y, ctrl),
            26 => key(raw, Key::S, ctrl),
            27 | 34 => {
                check(!self.app.dirty, "saved guide array")?;
                self.app.run(ctx, Action::CloseProject);
            }
            29..=31 => self.mixed_preview_cycle(ctx, raw, n - 29 + 38, file)?,
            33 => {
                check(
                    self.app.objects.len() == 4 && self.app.selected_guides.is_empty(),
                    "reopen without a stale guide selection",
                )?;
                let guides = self.stored_guide_rows()?;
                check(
                    guides.len() == 5
                        && guides[0]["point"] == json!([0.25, 0.25, 0.])
                        && guides[1]["point"] == json!([1.5, 0.25, 0.])
                        && guides[2..].iter().map(|g| g["point"][1].as_f64()).eq([
                            Some(6.25),
                            Some(2.25),
                            Some(4.25),
                        ]),
                    "guide array follows one original point",
                )?;
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn mixed_preview_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        filename: &str,
    ) -> Result<(), String> {
        use crate::app::Gesture;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name(filename);
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        eprintln!(
            "{filename} {n} guides={} dirty={}",
            self.app.selected_guides.len(),
            self.app.dirty
        );
        match n {
            0 | 38 => {
                if n == 0 {
                    let mut doc = Document::default();
                    let mut request = json!({"version":1,"action":"apply","base":doc.status().revision,"unit":"m","steps":[
                        {"op":"build_mesh","mesh":{
                            "points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0],[-1.6,0,0],[-1.6,1,0]],
                            "edges":[[1,4],[6,7]],"faces":[[[0,1,4,3]],[[1,2,5,4]]]}},
                        {"op":"add_guide","point":[0.25,0.25,0],"origin":[0.125,0.25,0]},
                        {"op":"add_guide","point":[1.5,0.25,0]}
                    ]});
                    if matches!(filename, "weld-family.fm" | "move-coordinates.fm" | "move-turn.fm" | "family-turn.fm") {
                        let width = if matches!(filename, "move-turn.fm" | "family-turn.fm") { 2 } else { 1 };
                        request["steps"] = json!([
                            {"op":"rectangle","size":[width,1],"as":"panel"},
                            {"op":"make_component","target":{"ref":"panel"}},
                            {"op":"instance","target":{"ref":"panel"},"origin":[3,0,0]}
                        ]);
                    } else if filename == "fold-box.fm" {
                        request["steps"] = json!([
                            {"op":"rectangle","as":"slab","size":[2,2]},
                            {"op":"extrude","target":{"ref":"slab"},"height":1}
                        ]);
                    } else if matches!(filename, "weld-scope.fm" | "weld-paste.fm") {
                        request["steps"] = json!([
                            {"op":"rectangle","size":[1,1]},
                            {"op":"rectangle","origin":[0,4,0],"size":[1,1]}
                        ]);
                    }
                    let reply = doc.execute_json(
                        formo_core::model::Access::OWNER,
                        request.to_string().as_bytes(),
                    );
                    check(reply.ok, "prepare divided sheet and guides")?;
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&doc.export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: filename.into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 | 39 => key(raw, Key::Num1, ctrl),
            2 => self.app.run(ctx, Action::Parallel),
            3 | 40 => self.app.run(ctx, Action::FitModel),
            4..=6 | 19..=21 => self.pointer(
                raw,
                [0.5, 0.5, 0.],
                button(if n < 19 { n - 4 } else { n - 19 }),
            )?,
            7..=9 | 22..=24 => {
                self.pointer(
                    raw,
                    [0.25, 0.25, 0.],
                    button(if n < 22 { n - 7 } else { n - 22 }),
                )?;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = ctrl;
                }
                raw.modifiers = ctrl;
            }
            10 | 25 => {
                check(
                    self.app.selected_guides.len() == 1
                        && self
                            .app
                            .part_selection
                            .as_ref()
                            .is_some_and(|p| p.counts() == [0, 0, 1]),
                    "select only one face and guide",
                )?;
                key(raw, Key::M, Modifiers::NONE);
            }
            11..=14 | 28..=31 => {
                let Gesture::MoveLinked { grip, .. } = &self.app.gesture else {
                    return Err("expected a face grip".into());
                };
                let mut target = grip.anchor.position.map(|v| v as f32);
                let copy = n >= 28;
                target[0] += if copy { -1. } else { 0.25 };
                self.pointer(
                    raw,
                    target,
                    match n {
                        13 | 30 => Some(true),
                        14 | 31 => Some(false),
                        _ => None,
                    },
                )?;
                if n == 12 || n == 29 {
                    check(
                        !self.app.dirty && self.app.alternate_mode == copy,
                        "hovering a mixed selection must not commit",
                    )?;
                    let expected = self.app.units.length(if copy { 1. } else { 0.25 });
                    check(
                        self.app.value_text.is_empty()
                            && self.app.value_label().is_some_and(|(_, text)| text == expected),
                        "live displacement follows the preview",
                    )?;
                    if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                        let file = std::path::PathBuf::from(dir).join(if copy {
                            "mixed-copy.png"
                        } else {
                            "mixed-move.png"
                        });
                        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                            egui::UserData::new(file),
                        ));
                    }
                }
            }
            15 | 17 | 32 | 34 | 41 => {
                if n == 32 {
                    check(
                        self.app.selected_guides.keys().copied().eq([2])
                            && self.app.part_selection.as_ref().is_some_and(|p| {
                                p.partial() && p.counts() == [0, 3, 1]
                            }),
                        "keep only the copied guide and new welded rows selected",
                    )?;
                }
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let scene = &file["scene"];
                let guides = scene["guides"].as_array().ok_or("stored guides")?;
                let faces = scene["protos"][0]["faces"]
                    .as_array()
                    .ok_or("stored sheet")?;
                let copy = matches!(n, 32 | 41);
                let shift = if n == 15 { 0.25 } else { 0. };
                check(
                    faces.len() == if copy { 3 } else { 2 } && guides.len() == faces.len(),
                    "same history for face and guide",
                )?;
                check(
                    (guides[0]["point"][0].as_f64().ok_or("point")? - 0.25 - shift).abs() < 1e-5
                        && guides[1]["point"][0] == 1.5,
                    "move just the selected guide",
                )?;
                let min = |i: usize| {
                    faces[i]["vertices"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|v| v[0].as_f64().unwrap())
                        .fold(f64::INFINITY, f64::min)
                };
                check(
                    (min(0) - shift).abs() < 1e-5 && (min(1) - 1. - shift).abs() < 1e-5,
                    "linked neighbor seam",
                )?;
                if copy {
                    check(
                        (min(2) + 1.).abs() < 1e-5
                            && (guides[2]["point"][0].as_f64().ok_or("copy")? + 0.75).abs() < 1e-5,
                        "preview and copy agree",
                    )?;
                }
            }
            16 | 33 => key(raw, Key::Z, ctrl),
            18 => key(raw, Key::Space, Modifiers::NONE),
            26 => raw.modifiers = Modifiers::CTRL,
            27 => raw.modifiers = Modifiers::NONE,
            35 => key(raw, Key::Y, ctrl),
            36 => key(raw, Key::S, ctrl),
            37 | 42 => {
                check(!self.app.dirty, "saved mixed copies")?;
                self.app.run(ctx, Action::CloseProject);
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    fn attached_bend_steps(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        selected: Option<(usize, usize)>,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        match n {
            28 => key(raw, Key::L, Modifiers::NONE),
            29..=31 => self.pointer(raw, [2.3, 0.5, 1.], button(n - 29))?,
            32 => raw.events.push(Event::Text("3m,0,0".into())),
            33 => key(raw, Key::Enter, Modifiers::NONE),
            34 => key(raw, Key::Space, Modifiers::NONE),
            35 | 61 => self.app.run(ctx, Action::FitModel),
            36 | 43 => key(raw, Key::W, Modifiers::NONE),
            37..=39 | 44..=46 => self.pointer(
                raw,
                [1.4, 0.5, 0.],
                button(if n < 44 { n - 37 } else { n - 44 }),
            )?,
            40 | 47 => self.pointer(raw, [2.3, 0.5, 0.5], None)?,
            41 | 48 => {
                check(
                    self.app.follow_me.as_ref().map(|f| f.preview_counts()) == Some((2, 5, false)),
                    "preview first span",
                )?;
                self.pointer(raw, [3.8, 0.5, 1.], None)?;
            }
            42 | 49 => {
                check(
                    self.app.follow_me.as_ref().map(|f| f.preview_counts()) == Some((3, 8, false)),
                    "preview both spans",
                )?;
                if n == 42 {
                    key(raw, Key::Escape, Modifiers::NONE)
                } else {
                    self.pointer(raw, [3.8, 0.5, 1.], Some(true))?
                }
            }
            50 => self.pointer(raw, [3.8, 0.5, 1.], Some(false))?,
            51 | 53 | 55 | 65 => {
                check(self.app.follow_me.is_none(), "end bent follow")?;
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let protos = file["scene"]["protos"]
                    .as_array()
                    .ok_or("panel definitions")?;
                check(
                    protos.len() == 2
                        && protos[1]["edges"].as_array().is_some_and(|e| e.len() == 2),
                    "keep both guide segments",
                )?;
                let faces = protos[0]["faces"].as_array().ok_or("panel faces")?;
                check(
                    faces.len() == if n == 53 { 2 } else { 9 },
                    "one step per bend",
                )?;
                if n == 53 {
                    fs::File::create_new(self.path.with_file_name("follow-bend-start.fm"))
                        .and_then(|mut f| f.write_all(&bytes))
                        .map_err(|e| e.to_string())?;
                }
                if n == 65 {
                    check(selected == Some((0, 1)), "pick cap after reopening")?;
                }
            }
            52 => key(raw, Key::Z, ctrl),
            54 => key(raw, Key::Y, ctrl),
            56 => key(raw, Key::S, ctrl),
            57 | 66 => {
                check(!self.app.dirty, "saved elbow")?;
                self.app.run(ctx, Action::CloseProject);
            }
            60 => self.app.run(ctx, Action::Isometric),
            62..=64 => self.pointer(raw, [5.3, 0.5, 2.], button(n - 62))?,
            _ => unreachable!(),
        }
        Ok(())
    }

    fn attached_follow_steps(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        selected: Option<(usize, usize)>,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        match n {
            11 | 19 => key(raw, Key::L, Modifiers::NONE),
            12..=14 => self.pointer(raw, [0.; 3], button(n - 12))?,
            15..=17 => self.pointer(raw, [2., 2., 0.], button(n - 15))?,
            18 | 25 | 35 | 57 => key(raw, Key::Space, Modifiers::NONE),
            20..=22 => self.pointer(raw, [2.3, 0.5, 0.], button(n - 20))?,
            23 => raw.events.push(Event::Text("0,0,1m".into())),
            24 | 56 => key(raw, Key::Enter, Modifiers::NONE),
            26 | 49 => self.app.run(ctx, Action::Isometric),
            27 | 50 => self.app.run(ctx, Action::FitModel),
            28..=30 | 36..=38 => self.pointer(
                raw,
                [2.3, 0.5, 0.5],
                button(if n < 35 { n - 28 } else { n - 36 }),
            )?,
            31 | 39 => {
                check(selected == Some((1, 0)), "pick the path edge")?;
                key(raw, Key::W, Modifiers::NONE)
            }
            32 | 40 => self.pointer(raw, [1.4, 0.5, 0.], None)?,
            33 | 41 => {
                check(
                    self.app.follow_me.as_ref().map(|f| f.preview_counts()) == Some((2, 5, false)),
                    "only preview the swept panel",
                )?;
                if n == 33 {
                    key(raw, Key::Escape, Modifiers::NONE)
                } else {
                    self.pointer(raw, [1.4, 0.5, 0.], Some(true))?
                }
            }
            34 | 44 | 58 | 60 => {
                check(
                    self.app.follow_me.is_none(),
                    "finish or cancel panel follow",
                )?;
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let protos = file["scene"]["protos"]
                    .as_array()
                    .ok_or("panel definitions")?;
                check(
                    protos.len() == 2
                        && protos[1]["edges"].as_array().is_some_and(|e| e.len() == 1),
                    "keep guide",
                )?;
                let faces = protos[0]["faces"].as_array().ok_or("panel faces")?;
                if n <= 44 {
                    check(faces.len() == 2, "cancel or undo leaves original sheet")?;
                    if n == 34 {
                        fs::File::create_new(self.path.with_file_name("follow-panel-start.fm"))
                            .and_then(|mut f| f.write_all(&bytes))
                            .map_err(|e| e.to_string())?;
                    }
                } else {
                    check(
                        faces.len() == 6
                            && faces[2]["vertices"].as_array().is_some_and(|vs| {
                                vs.iter().all(|v| {
                                    (v[2].as_f64().unwrap_or_default()
                                        - if n == 58 { 1.2 } else { 1. })
                                    .abs()
                                        < 1e-6
                                })
                            }),
                        "continue the same cap",
                    )?;
                }
            }
            42 => self.pointer(raw, [1.4, 0.5, 0.], Some(false))?,
            43 | 59 => key(raw, Key::Z, ctrl),
            45 | 61 => key(raw, Key::Y, ctrl),
            46 | 62 => key(raw, Key::S, ctrl),
            47 | 63 => {
                check(!self.app.dirty, "save panel")?;
                self.app.run(ctx, Action::CloseProject);
            }
            51 => key(raw, Key::P, Modifiers::NONE),
            52..=54 => self.pointer(raw, [1.4, 0.5, 1.], button(n - 52))?,
            55 => raw.events.push(Event::Text("+200mm".into())),
            _ => unreachable!(),
        }
        Ok(())
    }

    fn follow_arc_steps(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        selected: Option<(usize, usize)>,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        match n {
            41..=43 => self.pointer(raw, [0.3, 0.3, 0.], button(n - 41))?,
            44 => {
                check(selected == Some((0, 1)), "pick just one divided panel")?;
                key(raw, Key::M, Modifiers::NONE);
            }
            45 => raw.modifiers = Modifiers::CTRL,
            46 => raw.modifiers = Modifiers::NONE,
            47 | 55 | 64 => raw.events.push(Event::Text(
                match n {
                    47 => "3m,0,0",
                    55 => "0,0,4m",
                    _ => "3.5m,0,0",
                }
                .into(),
            )),
            48 | 56 | 65 => key(raw, Key::Enter, Modifiers::NONE),
            49 | 57 | 66 | 86 => key(raw, Key::Space, Modifiers::NONE),
            50 | 59 | 67 => self.app.run(ctx, Action::FitModel),
            51 | 60 => key(raw, Key::L, Modifiers::NONE),
            52..=54 => self.pointer(raw, [2.5, 1.7, 0.], button(n - 52))?,
            58 => self.app.run(ctx, Action::Isometric),
            61..=63 => self.pointer(raw, [2.5, 1.7, 4.], button(n - 61))?,
            68 | 75 => {
                check(self.app.follow_me.is_none(), "cancel manual follow")?;
                key(raw, Key::W, Modifiers::NONE);
            }
            69..=71 | 76..=78 => self.pointer(
                raw,
                [3.4, 0.5, 0.],
                button(if n < 75 { n - 69 } else { n - 76 }),
            )?,
            72 | 79 => self.pointer(raw, [2.5, 1.7, 2.], None)?,
            73 | 80..=82 => self.pointer(
                raw,
                [4.25, 1.7, 4.],
                if n == 73 { None } else { button(n - 80) },
            )?,
            74 => {
                check(
                    self.app.follow_me.as_ref().map(|f| f.preview_counts()) == Some((3, 16, false)),
                    "preview bent arc profile",
                )?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            83..=85 | 92 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let p = &file["scene"]["protos"][1];
                let edges = p["edges"].as_array().ok_or("follow edges")?;
                let faces = p["faces"].as_array().ok_or("follow faces")?;
                let mut curves = std::collections::BTreeMap::new();
                for e in edges {
                    if let Some(id) = e["curve"].as_u64() {
                        *curves.entry(id).or_insert(0) += 1;
                    }
                }
                check(
                    self.app.follow_me.is_none()
                        && self.app.objects.len() == 3
                        && (faces.len(), edges.len(), curves.len())
                            == if n == 84 { (1, 7, 1) } else { (16, 35, 3) }
                        && curves.values().all(|&k| k == 4),
                    "one curved follow undo and persistent sections",
                )?;
                match n {
                    83 => key(raw, Key::Z, ctrl),
                    84 => key(raw, Key::Y, ctrl),
                    _ => {}
                }
            }
            87 => key(raw, Key::S, ctrl),
            97..=99 => self.pointer(raw, [3.366, 1.15, 3.134], button(n - 97))?,
            100 => {
                check(selected == Some((4, 0)), "pick just the miter section")?;
                key(raw, Key::M, Modifiers::NONE);
            }
            101 => raw.modifiers = Modifiers::CTRL,
            102 => raw.modifiers = Modifiers::NONE,
            103 => raw.events.push(Event::Text("4m,0,0".into())),
            104 => key(raw, Key::Enter, Modifiers::NONE),
            105 => key(raw, Key::Space, Modifiers::NONE),
            106 => key(raw, Key::Z, ctrl),
            107 => {
                check(self.app.objects.len() == 3, "undo just the section copy")?;
                key(raw, Key::Y, ctrl);
            }
            108 => self.app.run(ctx, Action::FitModel),
            109..=111 => self.pointer(raw, [7.366, 1.15, 3.134], button(n - 109))?,
            112 => {
                check(
                    self.app.objects.len() == 4 && selected == Some((4, 0)),
                    "select the copied miter section",
                )?;
                key(raw, Key::S, ctrl);
            }
            113 | 117 => {
                check(
                    self.app.objects.len() == 4,
                    "retain independent curve after reopen",
                )?;
                return self.arc_contact_steps(ctx, raw, 55, selected);
            }
            96 => check(selected == Some((9, 0)), "source curve remains selectable")?,
            88 => return self.arc_contact_steps(ctx, raw, 55, selected),
            93..=95 => self.pointer(raw, [0.366, 1.15, 0.], button(n - 93))?,
            _ => return Err("unexpected follow arc step".into()),
        }
        Ok(())
    }

    fn crossed_arc_steps(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        selected: Option<(usize, usize)>,
        copy: bool,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        let snapshot = || -> Result<serde_json::Value, String> {
            let bytes = self.app.native.as_ref().unwrap().save(
                self.app.session.as_deref().unwrap(),
                self.app.modeling.revision().unwrap(),
                None,
            )?;
            serde_json::from_slice(&bytes).map_err(|e| e.to_string())
        };
        if copy {
            match n {
                41..=43 => self.pointer(raw, [0.366, 1.15, 0.], button(n - 41))?,
                44 | 62 | 83 => {
                    check(
                        selected
                            == Some(match n {
                                44 => (9, 0),
                                62 => (0, 1),
                                _ => (4, 0),
                            }),
                        "select the source or copied boundary",
                    )?;
                    key(raw, Key::M, Modifiers::NONE);
                }
                45 | 63 => raw.modifiers = Modifiers::CTRL,
                46 | 64 => raw.modifiers = Modifiers::NONE,
                47 | 49 | 65 | 67 | 84 => raw.events.push(Event::Text(
                    match n {
                        47 => "3m,0,0",
                        49 => "3x",
                        65 => "9m,0,0",
                        67 => "3/",
                        _ => "0,125mm,0",
                    }
                    .into(),
                )),
                48 | 50 | 66 | 68 | 85 => key(raw, Key::Enter, Modifiers::NONE),
                51 | 58 | 69 | 86 => key(raw, Key::Space, Modifiers::NONE),
                52 | 56 | 57 | 70 => key(raw, Key::Z, ctrl),
                54 | 72 => key(raw, Key::Y, ctrl),
                53 | 55 | 71 | 73 => {
                    let file = snapshot()?;
                    let protos = file["scene"]["protos"]
                        .as_array()
                        .ok_or("crossed array definitions")?;
                    check(
                        protos.len() == if n == 53 || n == 71 { 2 } else { 4 },
                        "one array undo keeps the first copy",
                    )?;
                    let mut ids = std::collections::HashSet::new();
                    for (i, p) in protos.iter().enumerate() {
                        let e = p["edges"].as_array().ok_or("crossed array edges")?;
                        let f = p["faces"].as_array().ok_or("crossed array faces")?;
                        let marked = e
                            .iter()
                            .filter_map(|s| s["curve"].as_u64())
                            .collect::<Vec<_>>();
                        check(
                            (e.len(), f.len(), marked.len())
                                == if i == 0 {
                                    (19, 4, 9)
                                } else if n < 60 {
                                    (9, 0, 9)
                                } else {
                                    (7, 1, 4)
                                }
                                && ids.insert(marked[0])
                                && marked.iter().all(|&id| id == marked[0]),
                            "each copy has an independent curve",
                        )?;
                    }
                }
                59..=61 => self.pointer(raw, [0.3, 0.3, 0.], button(n - 59))?,
                74 | 87 => key(raw, Key::S, ctrl),
                75 | 88 => return self.arc_contact_steps(ctx, raw, 55, selected),
                79..=81 => self.pointer(raw, [3.366, 1.15, 0.], button(n - 79))?,
                82 => check(
                    selected == Some((4, 0)),
                    "pick the copied panel arc after reload",
                )?,
                _ => return Err("unexpected crossed array step".into()),
            }
        } else {
            match n {
                41..=43 | 76..=78 => self.pointer(
                    raw,
                    [0.366, 1.15, 0.],
                    button(n - if n < 60 { 41 } else { 76 }),
                )?,
                44 | 46 | 55 => {
                    check(
                        selected == Some(if n == 55 { (0, 1) } else { (9, 0) }),
                        "review just the selected arc or panel",
                    )?;
                    key(raw, Key::Delete, Modifiers::NONE);
                }
                45 => return self.arc_edit_steps(ctx, raw, 30, selected),
                47 | 56 => return self.arc_edit_steps(ctx, raw, 32, selected),
                48 | 50 | 57 | 66 | 68 => {
                    let file = snapshot()?;
                    let s = &file["scene"];
                    let p = &s["protos"][0];
                    let e = p["edges"].as_array().ok_or("panel boundary")?;
                    let f = p["faces"].as_array().ok_or("surviving faces")?;
                    let marks = |edges: &[serde_json::Value]| {
                        edges
                            .iter()
                            .filter_map(|e| e["curve"].as_u64())
                            .collect::<Vec<_>>()
                    };
                    let original = marks(e);
                    check(
                        (e.len(), f.len(), original.len())
                            == match n {
                                48 => (10, 2, 0),
                                57 => (19, 3, 9),
                                66 => (17, 3, 9),
                                _ => (19, 4, 9),
                            },
                        "correct stationary edges and faces",
                    )?;
                    if n == 66 {
                        let proto = s["groups"][1]["children"][0]["proto"]
                            .as_u64()
                            .ok_or("panel member")? as usize;
                        let child = marks(
                            s["protos"][proto]["edges"]
                                .as_array()
                                .ok_or("member edges")?,
                        );
                        check(
                            child.len() == 4
                                && child.iter().all(|&id| id == child[0] && id != original[0])
                                && self.app.enabled(Action::Explode, ctx),
                            "only the group boundary has a new ID",
                        )?;
                    } else {
                        check(self.app.objects.len() == 1, "one original object")?;
                    }
                }
                49 | 58 | 69 => key(raw, Key::Z, ctrl),
                51 | 59 => key(raw, Key::Space, Modifiers::NONE),
                52..=54 => self.pointer(raw, [1.5, 1.6, 0.], button(n - 52))?,
                60..=64 => self.pointer(
                    raw,
                    [0.3, 0.3, 0.],
                    button(if n == 60 { 0 } else { 1 + (n - 61) % 2 }),
                )?,
                65 => {
                    check(
                        selected == Some((7, 1)),
                        "double-click picks the panel perimeter",
                    )?;
                    key(raw, Key::G, ctrl);
                }
                67 => self.app.run(ctx, Action::Explode),
                70 => key(raw, Key::Y, ctrl),
                71 => key(raw, Key::S, ctrl),
                72 => return self.arc_contact_steps(ctx, raw, 55, selected),
                79 => {
                    check(selected == Some((9, 0)), "reunited curve after reload")?;
                    self.app.run(ctx, Action::CloseProject);
                }
                _ => return Err("unexpected crossed edit step".into()),
            }
        }
        Ok(())
    }

    fn arc_across_steps(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        selected: Option<(usize, usize)>,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        match n {
            11 => key(raw, Key::L, Modifiers::NONE),
            12..=14 => self.pointer(raw, [0.75, 0., 0.], button(n - 12))?,
            15..=17 => self.pointer(raw, [0.75, 2., 0.], button(n - 15))?,
            18 | 33 | 48 => key(raw, Key::Space, Modifiers::NONE),
            19 => key(raw, Key::A, Modifiers::NONE),
            20 | 31 | 46 => raw.events.push(Event::Text(
                match n {
                    20 => "12s",
                    31 => "8s",
                    _ => "0mm;125mm;0mm",
                }
                .into(),
            )),
            21 | 32 | 47 => key(raw, Key::Enter, Modifiers::NONE),
            22..=24 => self.pointer(raw, [0., 1., 0.], button(n - 22))?,
            25..=27 => self.pointer(raw, [2., 1., 0.], button(n - 25))?,
            28..=30 => self.pointer(raw, [1., 1.25, 0.], button(n - 28))?,
            34 => key(raw, Key::Z, ctrl),
            35 | 36 | 49 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let p = &file["scene"]["protos"][0];
                let edges = p["edges"].as_array().ok_or("across edges")?;
                let faces = p["faces"].as_array().ok_or("across faces")?;
                let arc = edges
                    .iter()
                    .filter(|e| e["curve"].is_u64())
                    .collect::<Vec<_>>();
                check(
                    self.app.objects.len() == 1
                        && (faces.len(), edges.len(), arc.len())
                            == if n == 35 { (2, 7, 0) } else { (4, 19, 9) },
                    "split across two panels in one undo",
                )?;
                if n == 35 {
                    key(raw, Key::Y, ctrl);
                } else {
                    let joint = &arc
                        .iter()
                        .find(|e| e["a"][0].as_f64().is_some_and(|x| (x - 0.75).abs() < 1e-6))
                        .ok_or("arc divider joint")?["a"];
                    check(
                        arc.windows(2)
                            .all(|w| w[0]["b"] == w[1]["a"] && w[0]["curve"] == w[1]["curve"])
                            && arc[0]["a"][1].as_f64().is_some_and(|y| {
                                (y - if n == 49 { 1.125 } else { 1.0 }).abs() < 1e-6
                            })
                            && faces.iter().all(|f| {
                                f["vertices"].as_array().is_some_and(|r| r.contains(joint))
                            }),
                        "four faces share the moving vertex",
                    )?;
                    key(raw, Key::S, ctrl);
                }
            }
            37 | 50 => return self.arc_contact_steps(ctx, raw, 55, selected),
            41..=43 => self.pointer(raw, [0.366, 1.15, 0.], button(n - 41))?,
            44 => check(
                selected == Some((9, 0)),
                "pick across the seam after reopening",
            )?,
            45 => key(raw, Key::M, Modifiers::NONE),
            54..=60 => self.pointer(
                raw,
                [0.25, 0.25, 0.],
                button(if n == 54 { 0 } else { 1 + (n - 55) % 2 }),
            )?,
            61 => {
                check(
                    selected == Some((19, 4)),
                    "connected faces after moving the arc",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            _ => return Err("unexpected arc across step".into()),
        }
        Ok(())
    }

    fn arc_terrace_steps(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        selected: Option<(usize, usize)>,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        match n {
            26..=32 => return self.arc_pull_steps(ctx, raw, n, selected),
            33 | 45 | 55 | 67 => key(raw, Key::P, Modifiers::NONE),
            34..=36 => self.pointer(raw, [1., 1., 0.], button(n - 34))?,
            46..=48 => self.pointer(raw, [1., 1., 0.25], button(n - 46))?,
            56..=58 => self.pointer(raw, [1., 1., 0.55], button(n - 56))?,
            68..=70 => self.pointer(raw, [1.92, 0.08, 0.4], button(n - 68))?,
            37 | 49 | 59 | 71 => raw.events.push(Event::Text(
                match n {
                    37 => "+250mm",
                    49 => "+300mm",
                    59 => "-150mm",
                    _ => "+125mm",
                }
                .into(),
            )),
            38 | 50 | 60 | 72 => key(raw, Key::Enter, Modifiers::NONE),
            39 | 51 | 61 | 73 => key(raw, Key::Space, Modifiers::NONE),
            52 => key(raw, Key::Z, ctrl),
            40 | 53 | 54 | 62 | 74 | 82 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let root = &file["scene"]["groups"][0];
                let member = if self.app.edit_path.is_empty() {
                    root
                } else {
                    &root["children"][0]
                };
                let index = member["proto"].as_u64().ok_or("arc panel member")? as usize;
                let p = &file["scene"]["protos"][index];
                let edges = p["edges"].as_array().ok_or("arc step edges")?;
                let mut heights = std::collections::BTreeMap::new();
                for edge in edges {
                    if let Some(id) = edge["curve"].as_u64() {
                        let h = edge["a"][2].as_f64().ok_or("arc ledge height")?;
                        let mm = (h * 1000.).round() as i32;
                        let (slot, count) = heights.entry(mm).or_insert((id, 0));
                        check(
                            id == *slot
                                && edge["a"][2] == edge["b"][2]
                                && (h * 1000. - f64::from(mm)).abs() < 0.001,
                            "one level per curve",
                        )?;
                        *count += 1;
                    }
                }
                let extra = match n {
                    40 | 53 => 250,
                    54 => 550,
                    62 => 400,
                    _ => 525,
                };
                let segments = if self.app.edit_path.is_empty() { 24 } else { 8 };
                check(
                    heights.contains_key(&0)
                        && heights.contains_key(&400)
                        && heights.contains_key(&extra)
                        && heights.len() == if n == 62 { 2 } else { 3 }
                        && heights.values().all(|r| r.1 == segments),
                    "both shared arc elevations",
                )?;
                match n {
                    53 => key(raw, Key::Y, ctrl),
                    54 => {}
                    82 => {
                        check(
                            selected == Some((segments, 0)),
                            "pick the upper arc after separating",
                        )?;
                        self.app.run(ctx, Action::CloseProject);
                    }
                    _ => key(raw, Key::S, ctrl),
                }
            }
            41 | 63 | 75 => return self.arc_contact_steps(ctx, raw, 55, selected),
            79..=81 => self.pointer(raw, [1.81567, 0.11536, 0.525], button(n - 79))?,
            _ => unreachable!(),
        }
        Ok(())
    }

    fn arc_holes_steps(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        selected: Option<(usize, usize)>,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        match n {
            3..=10 => return self.arc_corner_start(ctx, raw, n),
            11 => key(raw, Key::R, Modifiers::NONE),
            12..=14 => self.pointer(raw, [0.5, 0.5, 0.], button(n - 12))?,
            15 => raw.events.push(Event::Text("1m;1m".into())),
            16 | 42 | 57 => key(raw, Key::Enter, Modifiers::NONE),
            17 | 43 | 58 => key(raw, Key::Space, Modifiers::NONE),
            18..=20 => self.pointer(raw, [1., 1., 0.], button(n - 18))?,
            21 => {
                check(selected == Some((0, 1)), "select only the inset")?;
                key(raw, Key::Delete, Modifiers::NONE);
            }
            22 => return self.arc_edit_steps(ctx, raw, 32, selected),
            23..=36 => return self.arc_boundary_steps(ctx, raw, n - 12, selected),
            37 | 52 => key(raw, Key::P, Modifiers::NONE),
            38..=40 => self.pointer(raw, [0.25, 1., 0.], button(n - 38))?,
            41 => raw.events.push(Event::Text("+400mm".into())),
            44 => key(raw, Key::Z, ctrl),
            45 | 47 | 59 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let p = &file["scene"]["protos"][0];
                let edges = p["edges"].as_array().ok_or("missing pierced profile")?;
                let faces = p["faces"].as_array().ok_or("missing cap")?;
                let marked = edges.iter().filter(|e| e["curve"].is_u64()).count();
                check(
                    self.app.objects.len() == 1
                        && (edges.len(), faces.len(), marked)
                            == if n == 45 { (16, 1, 8) } else { (48, 18, 16) },
                    "one pull including the inside walls",
                )?;
                if n != 45 {
                    let z = if n == 47 { f64::from(0.4f32) } else { 0.5 };
                    check(
                        edges
                            .iter()
                            .filter(|e| e["a"][2] == z && e["b"][2] == z)
                            .count()
                            == 16,
                        "move both loops together",
                    )?;
                }
                if n == 45 {
                    key(raw, Key::Y, ctrl);
                } else {
                    key(raw, Key::S, ctrl);
                }
            }
            46 => {}
            48 | 60 => return self.arc_contact_steps(ctx, raw, 55, selected),
            53..=55 => self.pointer(raw, [0.25, 1., 0.4], button(n - 53))?,
            56 => raw.events.push(Event::Text("+100mm".into())),
            64..=66 => self.pointer(raw, [1., 1., 0.5], button(n - 64))?,
            67 => check(
                selected.is_none() && self.app.selected.is_empty(),
                "opening remains empty",
            )?,
            68..=70 => self.pointer(raw, [0.25, 1., 0.5], button(n - 68))?,
            71 => {
                check(
                    selected == Some((0, 1)),
                    "select pierced cap after reopening",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    fn arc_boundary_steps(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        selected: Option<(usize, usize)>,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        match n {
            3..=19 => return self.arc_corner_start(ctx, raw, n),
            20..=21 => self.pointer(raw, [2., 0.515, 0.], button(n - 19))?,
            22 => raw.events.push(Event::Text("8s".into())),
            23 | 36 => key(raw, Key::Enter, Modifiers::NONE),
            24 | 37 => key(raw, Key::Space, Modifiers::NONE),
            25 => check(self.app.objects.len() == 1, "one rounded sheet")?,
            26 | 44 => key(raw, Key::S, ctrl),
            27 | 45 => return self.arc_contact_steps(ctx, raw, 55, selected),
            31 => key(raw, Key::L, Modifiers::NONE),
            32..=34 => self.pointer(raw, [1.81567, 0.11536, 0.], button(n - 32))?,
            35 => raw.events.push(Event::Text("0mm;-250mm;0mm".into())),
            38 | 40 | 42 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let p = &file["scene"]["protos"][0];
                let edges = p["edges"].as_array().ok_or("missing outline")?;
                check(
                    self.app.objects.len() == 1
                        && p["faces"].as_array().unwrap().len() == 1
                        && edges.len() == if n == 40 { 12 } else { 14 },
                    "preserve the rounded sheet",
                )?;
                if n != 40 {
                    check(
                        edges[7]["b"] == edges[8]["a"] && edges[7]["b"] == edges[13]["a"],
                        "one junction on outline",
                    )?;
                }
            }
            39 => key(raw, Key::Z, ctrl),
            41 => key(raw, Key::Y, ctrl),
            43 => {}
            49..=51 => self.pointer(raw, [1.88464, 0.18433, 0.], button(n - 49))?,
            52 => {
                check(
                    selected == Some((9, 0)),
                    "pick the arc without the attached line",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    fn arc_junction_steps(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        selected: Option<(usize, usize)>,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        match n {
            3..=14 => return self.arc_contact_steps(ctx, raw, n, selected),
            15 => self.app.run(ctx, Action::FitModel),
            16 => key(raw, Key::L, Modifiers::NONE),
            17..=19 => self.pointer(raw, [0.4352953, 0.49148145, 0.], button(n - 17))?,
            20 => raw.events.push(Event::Text("0mm;-250mm;0mm".into())),
            21 | 40 => key(raw, Key::Enter, Modifiers::NONE),
            22 | 41 => key(raw, Key::Space, Modifiers::NONE),
            23 | 25 | 27 | 42 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let p = &file["scene"]["protos"][0]["edges"];
                check(
                    self.app.objects.len() == 1
                        && p.as_array().unwrap().len() == if n == 25 { 12 } else { 14 },
                    "one branch at the chord midpoint",
                )?;
                if n != 25 {
                    check(
                        p[5]["b"] == p[6]["a"] && p[5]["b"] == p[13]["a"],
                        "shared midpoint",
                    )?;
                    let y = p[13]["a"][1].as_f64().ok_or("branch start")?;
                    let fixed = p[13]["b"][1].as_f64().ok_or("branch end")?;
                    let expected = if n == 42 { 0.61648145 } else { 0.49148145 };
                    check(
                        (y - expected).abs() < 1e-6 && (fixed - 0.24148145).abs() < 1e-6,
                        "only the attached end follows M",
                    )?;
                }
            }
            24 => key(raw, Key::Z, ctrl),
            26 => key(raw, Key::Y, ctrl),
            28 | 43 => key(raw, Key::S, ctrl),
            29 | 44 => return self.arc_contact_steps(ctx, raw, 55, selected),
            33..=35 => return self.arc_contact_steps(ctx, raw, n + 26, selected),
            36 => {
                check(selected == Some((13, 0)), "one continuous arc after split")?;
                key(raw, Key::M, Modifiers::NONE);
            }
            37 | 38 => self.pointer(raw, [0.5, 0.55, 0.], None)?,
            39 => raw.events.push(Event::Text("0,125mm,0".into())),
            48..=54 => {
                let i = n - 48;
                self.pointer(
                    raw,
                    [0.5647048, 0.61648145, 0.],
                    button(if i == 0 { 0 } else { 1 + (i - 1) % 2 }),
                )?;
            }
            55 => {
                check(
                    selected == Some((14, 0)),
                    "triple-click includes the branch",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    fn arc_legacy_steps(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        selected: Option<(usize, usize)>,
    ) -> Result<(), String> {
        use crate::app::actions::Dialog;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        match n {
            3..=26 => return self.arc_contact_steps(ctx, raw, n, selected),
            27 => self.app.run(ctx, Action::FitModel),
            28..=31 => return self.arc_contact_steps(ctx, raw, n + 12, selected),
            32..=34 => self.pointer(raw, [1.5, 0., 0.], button(n - 32))?,
            35 | 54 => key(raw, Key::Space, Modifiers::NONE),
            36 | 64 => key(raw, Key::S, ctrl),
            37 | 65 => return self.arc_contact_steps(ctx, raw, 55, selected),
            41..=43 | 55..=57 => {
                let i = if n < 55 { n - 41 } else { n - 55 };
                return self.arc_contact_steps(ctx, raw, 59 + i, selected);
            }
            44 | 46 | 58 => {
                check(selected == Some((12, 0)), "one original curve")?;
                if n == 58 {
                    key(raw, Key::G, ctrl);
                } else {
                    key(raw, Key::Delete, Modifiers::NONE);
                }
            }
            45 => return self.arc_edit_steps(ctx, raw, 30, selected),
            47 => {
                let Some(Dialog::Remove(mut review)) = self.app.dialog.take() else {
                    return Err("review the first curve again".into());
                };
                self.app.submit_removal(ctx, &mut review);
            }
            49 | 53 | 60 => key(raw, Key::Z, ctrl),
            51 | 62 => key(raw, Key::Y, ctrl),
            48 | 50 | 52 | 59 | 61 | 63 | 69 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let p = &file["scene"]["protos"];
                let original = n == 50 || n == 61;
                let grouped = matches!(n, 59 | 63 | 69);
                check(
                    file["igz_format"] == if original { 1 } else { 23 },
                    "numbering version",
                )?;
                check(
                    p[1]["edges"][0]["curve"] == (1_u64 << 30) + 2,
                    "stationary curve",
                )?;
                check(
                    p[0]["edges"].as_array().unwrap().len() == if original { 13 } else { 1 },
                    "original wire",
                )?;
                if grouped || original {
                    let index = if grouped { 3 } else { 0 };
                    check(p[index]["edges"][0]["curve"] == 1_u64 << 30, "first curve")?;
                }
                if n == 69 {
                    self.app.run(ctx, Action::CloseProject);
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    fn arc_contact_steps(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        selected: Option<(usize, usize)>,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        match n {
            3..=38 => {
                let [x, y] = [[0., 0.], [2., 0.], [0., -1.]][usize::from((n - 3) / 12)];
                match (n - 3) % 12 {
                    0 => key(raw, Key::A, Modifiers::NONE),
                    1 => raw.events.push(Event::Text("12s".into())),
                    2 | 8 | 10 => key(raw, Key::Enter, Modifiers::NONE),
                    i @ 3..=5 => self.pointer(raw, [x, y, 0.], button(i - 3))?,
                    6 => self.pointer(raw, [x + 1., y, 0.], None)?,
                    7 => raw.events.push(Event::Text("1m".into())),
                    9 => raw.events.push(Event::Text("+500mm".into())),
                    11 => key(raw, Key::Space, Modifiers::NONE),
                    _ => unreachable!(),
                }
            }
            39 => {
                check(self.app.objects.len() == 3, "three independent curves")?;
                self.app.run(ctx, Action::FitModel);
            }
            40 => key(raw, Key::L, Modifiers::NONE),
            41..=43 => self.pointer(raw, [1., 0., 0.], button(n - 41))?,
            44..=46 => self.pointer(raw, [2., 0., 0.], button(n - 44))?,
            47 | 67 => key(raw, Key::Space, Modifiers::NONE),
            48 | 51 | 53 | 69 | 71 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let p = &file["scene"]["protos"];
                let expected = if n == 51 { 3 } else { 2 };
                check(
                    self.app.objects.len() == expected
                        && file["igz_format"] == if n == 51 { 1 } else { 23 },
                    "one undo restores all original curve numbers",
                )?;
                let end = |i: usize| p[i]["edges"][0]["curve"].as_u64();
                let other = if n == 51 {
                    end(1)
                } else {
                    p[0]["edges"][13]["curve"].as_u64()
                };
                check(
                    end(0) == Some(1 << 30)
                        && other == Some((1 << 30) + 2)
                        && end(expected - 1) == Some((1 << 30) + 4),
                    "all original FM curve IDs",
                )?;
                if n == 48 {
                    check(
                        p[0]["edges"].as_array().is_some_and(|r| r.len() == 25),
                        "one shared bridge",
                    )?;
                }
            }
            49 => {}
            50 | 68 => key(raw, Key::Z, ctrl),
            52 | 70 => key(raw, Key::Y, ctrl),
            54 | 72 => key(raw, Key::S, ctrl),
            55 | 73 | 85 => {
                check(!self.app.dirty, "saved contacts")?;
                if n == 85 {
                    check(
                        selected == Some((25, 0)),
                        "triple-click follows both welded arcs but not the third",
                    )?;
                }
                self.app.run(ctx, Action::CloseProject);
            }
            59..=61 => self.pointer(raw, [0.5647048, 0.49148145, 0.], button(n - 59))?,
            62 => {
                check(selected == Some((12, 0)), "select only the first arc")?;
                key(raw, Key::M, Modifiers::NONE);
            }
            63..=64 => self.pointer(raw, [0.5, 0.75, 0.], None)?,
            65 => raw.events.push(Event::Text("0,250mm,0".into())),
            66 => key(raw, Key::Enter, Modifiers::NONE),
            77..=83 => self.pointer(
                raw,
                [0.5647048, 0.74148145, 0.],
                if n == 77 { None } else { Some(n % 2 == 0) },
            )?,
            84 => {}
            _ => unreachable!(),
        }
        Ok(())
    }

    fn arc_bridge_steps(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        selected: Option<(usize, usize)>,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        match n {
            3 | 10 => key(raw, Key::L, Modifiers::NONE),
            4..=6 => self.pointer(raw, [0., 0., 0.], button(n - 4))?,
            7 => raw.events.push(Event::Text("1m;0mm;0mm".into())),
            8 | 15 | 29 | 37 | 39 | 65 => key(raw, Key::Enter, Modifiers::NONE),
            9 | 16 | 40 | 66 => key(raw, Key::Space, Modifiers::NONE),
            11..=13 => self.pointer(raw, [3., 0., 0.], button(n - 11))?,
            14 => raw.events.push(Event::Text("-1m;0mm;0mm".into())),
            17 => {
                check(self.app.objects.len() == 2, "draw two independent wires")?;
                self.app.run(ctx, Action::FitModel);
            }
            18 => key(raw, Key::A, ctrl),
            19 => key(raw, Key::G, ctrl),
            20..=24 | 50..=54 | 76..=80 => {
                let i = n - if n < 30 {
                    20
                } else if n < 60 {
                    50
                } else {
                    76
                };
                let y = if n >= 76 { 0.125 } else { 0. };
                self.pointer(
                    raw,
                    [0.5, y, 0.],
                    if i == 0 { None } else { Some(i % 2 == 1) },
                )?;
            }
            25 | 42 | 44 | 55 | 81 => check(
                self.app.edit_path.len() == 1
                    && self.app.objects.len() == if n == 25 || n == 42 { 2 } else { 1 },
                "arc contact inside one parent with one-step history",
            )?,
            26 => self.pointer(raw, [1., 0., 0.], None)?,
            27 => key(raw, Key::A, Modifiers::NONE),
            28 => raw.events.push(Event::Text("8s".into())),
            30..=32 => self.pointer(raw, [1., 0., 0.], button(n - 30))?,
            33..=35 => self.pointer(raw, [2., 0., 0.], button(n - 33))?,
            36 => raw.events.push(Event::Text("+500mm".into())),
            38 => raw.events.push(Event::Text("12s".into())),
            41 | 67 => key(raw, Key::Z, ctrl),
            43 | 68 => key(raw, Key::Y, ctrl),
            45 | 69 => key(raw, Key::S, ctrl),
            46 | 70 | 85 => {
                check(!self.app.dirty, "save the connected wire")?;
                self.app.run(ctx, Action::CloseProject);
            }
            56..=58 => self.pointer(raw, [1.5647048, 0.49148145, 0.], button(n - 56))?,
            59 => {
                check(
                    selected == Some((12, 0)),
                    "pick all revised segments, no neighboring wires",
                )?;
                key(raw, Key::M, Modifiers::NONE);
            }
            60..=62 => self.pointer(raw, [1.5, 0.5, 0.], None)?,
            63 => self.pointer(raw, [1.5, 0.75, 0.], None)?,
            64 => raw.events.push(Event::Text("0,250mm,0".into())),
            74 | 75 => {}
            82..=84 => self.pointer(raw, [1.5647048, 0.74148145, 0.], button(n - 82))?,
            _ => unreachable!(),
        }
        if n == 85 {
            check(selected == Some((12, 0)), "pick moved arc after reopening")?;
        }
        Ok(())
    }

    fn arc_scope_steps(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        selected: Option<(usize, usize)>,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        match n {
            26..=28 => self.pointer(raw, [1., 1., 0.], button(n - 26))?,
            29..=32 => self.pointer(raw, [1., 1., 0.], Some(n % 2 == 1))?,
            33 => {
                check(
                    selected == Some((14, 2)),
                    "triple click selects both arc regions",
                )?;
                key(raw, Key::G, ctrl);
            }
            34..=38 | 83..=87 => {
                let i = if n < 40 { n - 34 } else { n - 83 };
                self.pointer(
                    raw,
                    [0.75, 1., 0.],
                    if i == 0 { None } else { Some(i % 2 == 1) },
                )?;
            }
            39 | 88 => check(
                self.app.edit_path.len() == 1 && self.app.objects.len() == 1,
                "double click enters independent group",
            )?,
            // Use the same review, cancellation, undo/redo and double click
            // as in arc-edit, now against a member occurrence.
            40..=59 => return self.arc_edit_steps(ctx, raw, n - 14, selected),
            60 | 99 => check(
                self.app.edit_path.len() == 1
                    && self.app.objects.len() == 2
                    && self.app.enabled(Action::Explode, ctx),
                "nested group inside unchanged parent",
            )?,
            61 | 75 | 100 => key(raw, Key::Z, ctrl),
            62 => key(raw, Key::Space, Modifiers::NONE),
            63..=74 => return self.arc_copy_steps(ctx, raw, n - 37, selected),
            76 | 101 => key(raw, Key::Y, ctrl),
            77 => check(
                self.app.edit_path.len() == 1 && self.app.objects.len() == 1,
                "array belongs to one member",
            )?,
            78 | 102 => key(raw, Key::S, ctrl),
            79 | 103 | 126 | 134 => {
                check(!self.app.dirty, "saved group edits")?;
                if n == 126 {
                    check(
                        self.app.edit_path.len() == 1 && selected == Some((8, 0)),
                        "save preserves the open group and selected arc",
                    )?;
                }
                self.app.run(ctx, Action::CloseProject);
            }
            89..=92 => return self.arc_copy_steps(ctx, raw, n - 42, selected),
            93..=98 => return self.arc_edit_steps(ctx, raw, n - 53, selected),
            107..=111 => self.pointer(
                raw,
                [0.75, 1., 0.],
                if n == 107 { None } else { Some(n % 2 == 0) },
            )?,
            112..=114 => self.pointer(raw, [1.92, 0.08, 0.], button(n - 112))?,
            115 => check(
                self.app.edit_path.len() == 1
                    && selected.is_none()
                    && self.app.enabled(Action::Explode, ctx),
                "reopened isolated subgroup",
            )?,
            116 => key(raw, Key::G, ctrl | Modifiers::SHIFT),
            117 | 121 => check(
                self.app.edit_path.len() == 1
                    && self.app.objects.len() == 1
                    && self.app.selected == [self.app.objects[0].id.clone()],
                "reselect stationary member after arc weld",
            )?,
            118 => key(raw, Key::Z, ctrl),
            119 => check(
                self.app.objects.len() == 2 && self.app.edit_path.len() == 1,
                "undo nested weld",
            )?,
            120 => key(raw, Key::Y, ctrl),
            122..=124 => self.pointer(raw, [1.81567, 0.11536, 0.], button(n - 122))?,
            125 => {
                check(selected == Some((8, 0)), "reunited arc still selectable")?;
                key(raw, Key::S, ctrl);
            }
            130..=132 => self.pointer(raw, [1.92, 0.08, 0.], button(n - 130))?,
            133 => check(
                self.app.edit_path.is_empty()
                    && selected.is_none()
                    && self.app.enabled(Action::Explode, ctx),
                "closed parent after final save",
            )?,
            _ => unreachable!(),
        }
        Ok(())
    }

    fn arc_edit_steps(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        selected: Option<(usize, usize)>,
    ) -> Result<(), String> {
        use crate::app::actions::Dialog;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        match n {
            26..=28 => self.pointer(raw, [1.81567, 0.11536, 0.], button(n - 26))?,
            29 | 31 => {
                check(
                    selected == Some((8, 0)) && self.app.dialog.is_none(),
                    "review the same arc",
                )?;
                key(raw, Key::Delete, Modifiers::NONE);
            }
            30 => {
                check(
                    matches!(self.app.dialog, Some(Dialog::Remove(_))),
                    "review arc removal",
                )?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            32 => {
                let Some(Dialog::Remove(mut review)) = self.app.dialog.take() else {
                    return Err("expected a new review after Escape".into());
                };
                self.app.submit_removal(ctx, &mut review);
            }
            33 | 35 | 37 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let owner = &file["scene"]["groups"][0];
                let member = if self.app.edit_path.is_empty() {
                    owner
                } else {
                    &owner["children"][0]
                };
                let index = member["proto"].as_u64().ok_or("arc member definition")? as usize;
                let p = &file["scene"]["protos"][index];
                let edges = p["edges"].as_array().ok_or("arc edit edges")?;
                let faces = p["faces"].as_array().ok_or("arc edit faces")?;
                check(
                    (edges.len(), faces.len()) == if n == 35 { (14, 2) } else { (6, 1) },
                    "heal one complete arc",
                )?;
            }
            34 | 38 | 49 | 51 | 68 => key(raw, Key::Z, ctrl),
            36 | 52 | 69 => key(raw, Key::Y, ctrl),
            39 | 67 | 79 => key(raw, Key::Space, Modifiers::NONE),
            40..=42 => self.pointer(raw, [1.92, 0.08, 0.], button(n - 40))?,
            43..=44 => self.pointer(raw, [1.92, 0.08, 0.], button(n - 42))?,
            45 => {
                check(
                    selected == Some((10, 1)),
                    "select corner face plus complete boundary",
                )?;
                key(raw, Key::G, ctrl);
            }
            46 => check(
                self.app.enabled(Action::Explode, ctx),
                "selected independent group",
            )?,
            47 => self.app.run(ctx, Action::Explode),
            48 => check(
                self.app.objects.len() == 1
                    && self.app.selected == [self.app.objects[0].id.clone()],
                "reunite in place and select the surviving mesh",
            )?,
            50 => check(
                self.app.objects.len() == 2,
                "restore grouped corner on undo",
            )?,
            53 | 70 | 84 => key(raw, Key::S, ctrl),
            54 | 71 | 85 => {
                check(!self.app.dirty, "saved arc group edit")?;
                self.app.run(ctx, Action::CloseProject);
            }
            58..=60 => self.pointer(raw, [1.92, 0.08, 0.], button(n - 58))?,
            61 => {
                check(
                    selected.is_none() && self.app.enabled(Action::Explode, ctx),
                    "reopened group",
                )?;
                key(raw, Key::M, Modifiers::NONE);
            }
            62..=64 => self.pointer(raw, [1.92, 0.08, 0.], button(n - 62))?,
            65 => raw.events.push(Event::Text("1m,0,0".into())),
            66 => key(raw, Key::Enter, Modifiers::NONE),
            75..=77 => self.pointer(raw, [2.92, 0.08, 0.], button(n - 75))?,
            78 => self.app.run(ctx, Action::Explode),
            80..=82 => self.pointer(raw, [2.81567, 0.11536, 0.], button(n - 80))?,
            83 => check(
                selected == Some((8, 0)),
                "reselect isolated arc after explode",
            )?,
            _ => unreachable!(),
        }
        Ok(())
    }

    fn arc_copy_steps(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        selected: Option<(usize, usize)>,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        match n {
            26..=28 => self.pointer(raw, [1.81567, 0.11536, 0.], button(n - 26))?,
            29 | 50 | 74 | 89 => check(selected == Some((8, 0)), "select a single complete arc")?,
            30 | 55 | 75 => key(raw, Key::M, Modifiers::NONE),
            31 | 56 => raw.modifiers = Modifiers::CTRL,
            32 | 57 => raw.modifiers = Modifiers::NONE,
            33 => raw.events.push(Event::Text("500mm,500mm,0".into())),
            34 | 36 | 59 | 61 | 77 => key(raw, Key::Enter, Modifiers::NONE),
            35 => raw.events.push(Event::Text("3x".into())),
            37 | 62 | 78 => key(raw, Key::Space, Modifiers::NONE),
            38 | 63 | 79 => key(raw, Key::Z, ctrl),
            39 | 41 | 64 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let protos = file["scene"]["protos"]
                    .as_array()
                    .ok_or("missing definitions")?;
                let edges = protos[0]["edges"].as_array().ok_or("missing array edges")?;
                check(
                    protos.len() == if n == 64 { 2 } else { 1 }
                        && edges.len() == if n == 39 { 22 } else { 38 },
                    "one undo restores the first copy",
                )?;
            }
            40 | 65 | 80 => key(raw, Key::Y, ctrl),
            42 | 66 | 81 => key(raw, Key::S, ctrl),
            43 | 67 | 82 | 90 => {
                check(!self.app.dirty, "saved arc copies")?;
                self.app.run(ctx, Action::CloseProject);
            }
            47..=49 => self.pointer(raw, [3.31567, 1.61536, 0.], button(n - 47))?,
            51..=53 => self.pointer(raw, [1.92, 0.08, 0.], button(n - 51))?,
            54 => check(selected == Some((0, 1)), "only the small corner face")?,
            58 => raw.events.push(Event::Text("3m,0,0".into())),
            60 => raw.events.push(Event::Text("3/".into())),
            71..=73 => self.pointer(raw, [4.81567, 0.11536, 0.], button(n - 71))?,
            76 => raw.events.push(Event::Text("0,250mm,0".into())),
            86..=88 => self.pointer(raw, [4.81567, 0.36536, 0.], button(n - 86))?,
            _ => unreachable!(),
        }
        Ok(())
    }

    fn arc_pull_steps(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        selected: Option<(usize, usize)>,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        match n {
            26 | 42 => key(raw, Key::P, Modifiers::NONE),
            27..=29 => self.pointer(raw, [1.92, 0.08, 0.], button(n - 27))?,
            30 => raw.events.push(Event::Text("+400mm".into())),
            31 | 47 => key(raw, Key::Enter, Modifiers::NONE),
            32 | 48 => key(raw, Key::Space, Modifiers::NONE),
            33 | 49 => key(raw, Key::Z, ctrl),
            34 | 36 | 50 | 60 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let owner = &file["scene"]["groups"][0];
                let member = if self.app.edit_path.is_empty() {
                    owner
                } else {
                    &owner["children"][0]
                };
                let index = member["proto"].as_u64().ok_or("pulled member definition")? as usize;
                let p = &file["scene"]["protos"][index];
                let edges = p["edges"].as_array().ok_or("missing pulled edges")?;
                let faces = p["faces"].as_array().ok_or("missing pulled faces")?;
                check(
                    self.app.objects.len() == 1
                        && (edges.len(), faces.len()) == if n == 34 { (14, 2) } else { (34, 13) },
                    "one arc pull per undo",
                )?;
                if n != 34 {
                    let h = if n == 60 { 0.5 } else { 0.4 };
                    check(
                        edges[6]["curve"] != edges[14]["curve"],
                        "independent cap ID",
                    )?;
                    for edge in &edges[14..22] {
                        check(
                            edge["curve"].is_number()
                                && edge["curve"] == edges[14]["curve"]
                                && (edge["a"][2].as_f64().ok_or("missing cap")? - h).abs() < 1e-6,
                            "ordered cap segments at requested height",
                        )?;
                    }
                }
                if n == 60 {
                    check(selected == Some((8, 0)), "pick only the raised arc")?;
                }
            }
            35 | 51 => key(raw, Key::Y, ctrl),
            37 | 52 => key(raw, Key::S, ctrl),
            38 | 53 | 61 => {
                check(!self.app.dirty, "saved arc pull")?;
                self.app.run(ctx, Action::CloseProject);
            }
            43..=45 => self.pointer(raw, [1.92, 0.08, 0.4], button(n - 43))?,
            46 => raw.events.push(Event::Text("+100mm".into())),
            57..=59 => self.pointer(raw, [1.81567, 0.11536, 0.5], button(n - 57))?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn arc_partition_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        name: &str,
    ) -> Result<(), String> {
        let path = self.path.with_file_name(format!("{name}.fm"));
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        let selected = self
            .app
            .part_selection
            .as_ref()
            .map(|p| (p.edges.len(), p.faces.len()));
        eprintln!(
            "{name} {n} objects={} selection={selected:?}",
            self.app.objects.len()
        );
        // Resume shared top-view open/fit phases or the common W gesture.
        let n = match (name, n) {
            ("follow-bend", 58..=59) => n - 27,
            ("follow-bend", 28..) => return self.attached_bend_steps(ctx, raw, n, selected),
            ("follow-bend", 11..=27) => return self.attached_follow_steps(ctx, raw, n, selected),
            ("follow-panel", 48) => 31,
            ("follow-panel", 11..) => return self.attached_follow_steps(ctx, raw, n, selected),
            ("circle-parts" | "circle-rejoin" | "circle-pull", 3..=12) => {
                return self.revolve_steps("crossed-circles", ctx, raw, n, selected);
            }
            ("circle-pull", 20..=22) => n + 11,
            ("circle-pull", 40..=42) => n - 9,
            ("circle-pull", 55..=57) => n - 24,
            ("circle-pull", 13..) => return self.circle_pull_steps(ctx, raw, n, selected),
            ("circle-rejoin", 13..=29) => return self.circle_part_steps(ctx, raw, n, selected),
            ("circle-rejoin", 50..=52) => n - 19,
            ("circle-rejoin", 30..) => return self.circle_rejoin_steps(ctx, raw, n, selected),
            ("circle-parts", 35..=37) => n - 4,
            ("circle-parts", 13..) => return self.circle_part_steps(ctx, raw, n, selected),
            ("wire-sphere" | "angled-sphere", 28..=30) => n + 12,
            ("wire-sphere" | "angled-sphere", 13..=31) => {
                return self.wire_circle_steps(name, ctx, raw, n, selected);
            }
            ("wire-sphere" | "angled-sphere", 32..) => n - 19,
            ("equator", 3..) => n + 20,
            _ => n,
        };
        let n = if matches!(
            name,
            "revolve"
                | "sphere"
                | "torus"
                | "equator"
                | "crossed-circles"
                | "wire-sphere"
                | "angled-sphere"
        ) && n >= 3
        {
            match n {
                40..=42 => n - 9,
                67..=69 => n - 36,
                _ => return self.revolve_steps(name, ctx, raw, n, selected),
            }
        } else if name == "follow-arc" && n >= 41 {
            match n {
                89..=91 => n - 58,
                114..=116 => n - 83,
                _ => return self.follow_arc_steps(ctx, raw, n, selected),
            }
        } else if matches!(name, "arc-across-copy" | "arc-across-edit") && n >= 41 {
            match (name, n) {
                ("arc-across-copy", 76..=78) => n - 45,
                ("arc-across-edit", 73..=75) => n - 42,
                _ => {
                    return self.crossed_arc_steps(
                        ctx,
                        raw,
                        n,
                        selected,
                        name == "arc-across-copy",
                    );
                }
            }
        } else if matches!(
            name,
            "follow-arc" | "arc-across" | "arc-across-copy" | "arc-across-edit"
        ) && n >= 11
        {
            match n {
                38..=40 => n - 7,
                51..=53 => n - 20,
                _ => return self.arc_across_steps(ctx, raw, n, selected),
            }
        } else if name == "arc-scope-terrace" && n >= 26 {
            match n {
                26..=39 => return self.arc_scope_steps(ctx, raw, n, selected),
                40..=55 => return self.arc_terrace_steps(ctx, raw, n - 14, selected),
                56..=58 => n - 25,
                59..=64 => return self.arc_scope_steps(ctx, raw, n - 25, selected),
                65..=83 => return self.arc_terrace_steps(ctx, raw, n - 20, selected),
                84..=86 => n - 53,
                87..=92 => return self.arc_scope_steps(ctx, raw, n - 53, selected),
                93..=101 => return self.arc_terrace_steps(ctx, raw, n - 26, selected),
                102..=104 => n - 71,
                105..=110 => return self.arc_scope_steps(ctx, raw, n - 71, selected),
                _ => return self.arc_terrace_steps(ctx, raw, n - 32, selected),
            }
        } else if name == "arc-terrace" && n == 23 {
            // Doubling the original segmentation touches the old seam at
            // every other vertex. Keep the group run at eight segments.
            raw.events.push(Event::Text("24s".into()));
            return Ok(());
        } else if name == "arc-terrace" && n >= 26 {
            match n {
                42..=44 => n - 11,
                64..=66 => n - 33,
                76..=78 => n - 45,
                _ => return self.arc_terrace_steps(ctx, raw, n, selected),
            }
        } else if name == "arc-holes" && n >= 3 {
            match n {
                49..=51 => n - 18,
                61..=63 => n - 30,
                _ => return self.arc_holes_steps(ctx, raw, n, selected),
            }
        } else if name == "arc-boundary" && n >= 3 {
            match n {
                28..=30 => n + 3,
                46..=48 => n - 15,
                _ => return self.arc_boundary_steps(ctx, raw, n, selected),
            }
        } else if name == "arc-junction" && n >= 3 {
            match n {
                30..=32 => n + 1,
                45..=47 => n - 14,
                _ => return self.arc_junction_steps(ctx, raw, n, selected),
            }
        } else if name == "arc-legacy" && n >= 3 {
            match n {
                38..=40 => n - 7,
                66..=68 => n - 35,
                _ => return self.arc_legacy_steps(ctx, raw, n, selected),
            }
        } else if name == "arc-contact" && n >= 3 {
            match n {
                56..=58 => n - 25,
                74..=76 => n - 43,
                _ => return self.arc_contact_steps(ctx, raw, n, selected),
            }
        } else if name == "arc-bridge" && n >= 3 {
            match n {
                47..=49 => n - 16,
                71..=73 => n - 40,
                _ => return self.arc_bridge_steps(ctx, raw, n, selected),
            }
        } else if name == "arc-scope-draw" && n >= 11 {
            match n {
                18 => {
                    check(
                        selected == Some((4, 1)),
                        "select rectangle before opening the group",
                    )?;
                    key(raw, Key::G, ctrl);
                    return Ok(());
                }
                11..=24 => return self.arc_scope_steps(ctx, raw, n + 15, selected),
                25..=47 => n - 14,
                48..=53 => return self.arc_scope_steps(ctx, raw, n - 14, selected),
                54..=71 => n - 20,
                72..=77 => return self.arc_scope_steps(ctx, raw, n - 38, selected),
                _ => n - 26,
            }
        } else if name == "arc-scope-pull" && n >= 26 {
            match n {
                26..=39 => return self.arc_scope_steps(ctx, raw, n, selected),
                40..=52 => return self.arc_pull_steps(ctx, raw, n - 14, selected),
                53..=55 => n - 22,
                56..=60 => return self.arc_scope_steps(ctx, raw, n - 22, selected),
                61..=72 => return self.arc_pull_steps(ctx, raw, n - 19, selected),
                73..=75 => n - 42,
                76..=80 => return self.arc_scope_steps(ctx, raw, n - 42, selected),
                _ => return self.arc_pull_steps(ctx, raw, n - 24, selected),
            }
        } else if name == "arc-scope" && n >= 26 {
            match n {
                80..=82 => n - 49,
                104..=106 => n - 73,
                127..=129 => n - 96,
                _ => return self.arc_scope_steps(ctx, raw, n, selected),
            }
        } else if name == "arc-edit" && n >= 26 {
            match n {
                55..=57 => n - 24,
                72..=74 => n - 41,
                _ => return self.arc_edit_steps(ctx, raw, n, selected),
            }
        } else if name == "arc-copy" && n >= 26 {
            match n {
                44..=46 => n - 13,
                68..=70 => n - 37,
                83..=85 => n - 52,
                _ => return self.arc_copy_steps(ctx, raw, n, selected),
            }
        } else if name == "arc-pull" && n >= 26 {
            match n {
                39..=41 => n - 8,
                54..=56 => n - 23,
                _ => return self.arc_pull_steps(ctx, raw, n, selected),
            }
        } else {
            n
        };
        match n {
            0 | 31 | 49 => {
                if n == 0 {
                    let mut doc = Document::default();
                    if name == "equator" {
                        // Intentional batch fixture. Drawing crossing disks interactively
                        // needs a diameter split, independent of the W gesture under test.
                        let request = json!({"version":1,"action":"apply","base":doc.status().revision,"unit":"m","steps":[
                            {"op":"radial_profile","origin":[0,0,0],"plane":{"normal":[0,0,1],"x_hint":[1,0,0]},"sides":24,"smooth":true,"radius":1},
                            {"op":"radial_profile","origin":[0,0,0],"plane":{"normal":[0,-1,0],"x_hint":[1,0,0]},"sides":24,"smooth":true,"radius":1}
                        ]});
                        let reply = doc.execute_json(
                            formo_core::model::Access::OWNER,
                            request.to_string().as_bytes(),
                        );
                        check(reply.ok, "prepare crossing circle fixture")?;
                    }
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&doc.export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: format!("{name}.fm"),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 | 32 | 50 => key(raw, Key::Num1, ctrl),
            2 => self.app.run(ctx, Action::Parallel),
            3 => key(raw, Key::R, Modifiers::NONE),
            4..=6 => self.pointer(raw, [0., 0., 0.], button(n - 4))?,
            7 => raw.events.push(Event::Text("2m;2m".into())),
            8 | 13 | 24 | 41 => key(raw, Key::Enter, Modifiers::NONE),
            9 | 25 | 42 => key(raw, Key::Space, Modifiers::NONE),
            10 | 33 | 51 => self.app.run(ctx, Action::FitModel),
            11 => key(raw, Key::A, Modifiers::NONE),
            12 => raw.events.push(Event::Text("12s".into())),
            14..=16 => self.pointer(raw, [1.5, 0., 0.], button(n - 14))?,
            17..=19 => self.pointer(raw, [2., 0.515, 0.], button(n - 17))?,
            20..=22 => self.pointer(raw, [1.85, 0.15, 0.], button(n - 20))?,
            23 => raw.events.push(Event::Text("8s".into())),
            26 | 43 => key(raw, Key::Z, ctrl),
            27 | 44 | 46 | 58 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let owner = &file["scene"]["groups"][0];
                let member = if self.app.edit_path.is_empty() {
                    owner
                } else {
                    &owner["children"][0]
                };
                let index = member["proto"].as_u64().ok_or("partition definition")? as usize;
                let p = &file["scene"]["protos"][index];
                let edges = p["edges"].as_array().ok_or("missing partition edges")?;
                let faces = p["faces"].as_array().ok_or("missing partition faces")?;
                check(
                    self.app.objects.len() == 1
                        && (edges.len(), faces.len()) == if n == 27 { (4, 1) } else { (14, 2) },
                    "one edit per undo",
                )?;
                if n != 27 {
                    let x = edges[6]["a"][0].as_f64().ok_or("missing arc start")?;
                    check(
                        (x - if n == 44 { 1.5 } else { 1.375 }).abs() < 1e-5,
                        "shared arc endpoint",
                    )?;
                    for edge in &edges[6..] {
                        for face in faces {
                            let ring = face["vertices"].as_array().ok_or("missing loop")?;
                            check(
                                ring.contains(&edge["a"]) && ring.contains(&edge["b"]),
                                "both children use arc",
                            )?;
                        }
                    }
                }
            }
            28 | 45 => key(raw, Key::Y, ctrl),
            29 | 47 => key(raw, Key::S, ctrl),
            30 | 48 | 59 => {
                check(!self.app.dirty, "saved arc partition")?;
                self.app.run(ctx, Action::CloseProject);
            }
            34..=36 => self.pointer(raw, [1.81567, 0.11536, 0.], button(n - 34))?,
            37 => check(selected == Some((8, 0)), "pick the shared arc")?,
            38 => key(raw, Key::M, Modifiers::NONE),
            39 => self.pointer(raw, [1.69, 0.24, 0.], None)?,
            40 => raw.events.push(Event::Text("-125mm,125mm,0".into())),
            52..=54 => self.pointer(raw, [1.92, 0.08, 0.], button(n - 52))?,
            55 => check(selected == Some((0, 1)), "select the corner face")?,
            56..=57 => self.pointer(raw, [1.92, 0.08, 0.], button(n - 55))?,
            _ => unreachable!(),
        }
        if n == 58 {
            check(selected == Some((10, 1)), "select corner with arc boundary")?;
        }
        Ok(())
    }

    pub(super) fn arc_wire_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name("arc-wire.fm");
        let button = |n: u16| [None, Some(true), Some(false)][usize::from(n)];
        let selected = self.app.part_selection.as_ref().map(|s| s.edges.len());
        let hit = self.app.value_point.map(|p| p.position);
        eprintln!(
            "arc-wire {n} count={} selected={selected:?} hit={hit:?}",
            self.app.objects.len()
        );
        match n {
            0 | 25 | 45 | 66 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes=fs::read(&path).map_err(|e|e.to_string())?;
                self.app.open_picked_project(ctx,crate::api::PickedFile {
                    name:"arc-wire.fm".into(),path:Some(path),bytes,
                });
            }
            // Extra disconnected edges keep the camera scale stable, and
            // detect any accidental promotion from a path to its owner.
            1 => self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","unit":"m","steps":[
                {"op":"linework","points":[[-1,0,0],[0,0,0],[-1,-2,0],[2,-2,0],[-1,2,0],[2,2,0]],"edges":[[0,1],[2,3],[4,5]]}
            ]}))?,
            2 | 26 | 46 => key(raw,Key::Num1,ctrl),
            3 | 27 | 47 | 67 => {self.app.run(ctx,Action::Standard(crate::viewport::CubeFace::Top)); self.app.run(ctx,Action::Parallel); self.app.run(ctx,Action::FitModel);}
            4 | 48 => key(raw,Key::A,Modifiers::NONE),
            5 | 49 => raw.events.push(Event::Text("8s".into())),
            6 | 12 | 14 | 16 | 37 | 50 => key(raw,Key::Enter,Modifiers::NONE),
            7..=9 => self.pointer(raw,[0.,0.,0.],button(n-7))?,
            10 => self.pointer(raw,[1.,0.,0.],None)?,
            11 => raw.events.push(Event::Text("1m".into())),
            13 => raw.events.push(Event::Text("+500mm".into())),
            15 => raw.events.push(Event::Text("12s".into())),
            17 | 38 | 60 => key(raw,Key::Space,Modifiers::NONE),
            18 | 39 | 61 => key(raw,Key::Z,ctrl),
            19 | 22 | 40 | 43 | 63 | 76 => {
                let bytes=self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),self.app.modeling.revision().unwrap(),None)?;
                let file:serde_json::Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
                let edges=file["scene"]["protos"][0]["edges"].as_array().ok_or("missing wire")?;
                let expected=match n {19=>3,63|76=>23,_=>15};
                check(self.app.objects.len()==1 && edges.len()==expected,"single wire and one-step history")?;
                if n!=19 {
                    let y=if n==22 || n==40 {0.} else {0.25};
                    check(edges[0]["b"]==edges[3]["a"] && edges[0]["b"][1].as_f64()==Some(y),"shared moved endpoint")?;
                }
            }
            20 | 41 | 62 => key(raw,Key::Y,ctrl),
            21 | 42 | 64 => key(raw,Key::S,ctrl),
            23 | 44 | 65 | 77 => {check(!self.app.dirty,"save wire")?;self.app.run(ctx,Action::CloseProject);}
            24 => {},
            28..=30 => self.pointer(raw,[0.5647048,0.49148145,0.],button(n-28))?,
            31 => check(selected==Some(12),"pick only the first arc")?,
            32 => key(raw,Key::M,Modifiers::NONE),
            33..=35 => self.pointer(raw,[0.5,0.75,0.],None)?,
            36 => raw.events.push(Event::Text("0,0.25m,0".into())),
            51..=53 => self.pointer(raw,[1.,0.25,0.],button(n-51))?,
            54..=56 => self.pointer(raw,[1.5,-0.25,0.],button(n-54))?,
            57..=59 => {
                if n==58 {check(hit.is_some_and(|p| (p[0]-1.1464466).abs()<1e-5),"tangent on moved curve")?;}
                self.pointer(raw,[1.15,-0.1,0.],button(n-57))?;
            }
            68..=70 => self.pointer(raw,[0.5647048,0.74148145,0.],button(n-68))?,
            71 => check(selected==Some(12),"first curve after second join")?,
            72..=74 => self.pointer(raw,[1.1153559,-0.06566925,0.],button(n-72))?,
            75 => check(selected==Some(8),"second curve separately selectable")?,
            _=>unreachable!(),
        }
        Ok(())
    }

    pub(super) fn arc_tangent_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name("arc-tangent.fm");
        let button = |n: u16| [None, Some(true), Some(false)][usize::from(n)];
        let hit = self.app.value_point.map(|p| p.position);
        eprintln!(
            "arc-tangent {n} count={} hit={hit:?}",
            self.app.objects.len()
        );
        let near = |x: f64, y: f64| {
            hit.is_some_and(|p| (p[0] - x).abs() < 1e-5 && (p[1] - y).abs() < 1e-5)
        };
        match n {
            0 | 36 | 58 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "arc-tangent.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 | 37 => key(raw, Key::Num1, ctrl),
            2 => self.app.run(ctx, Action::Parallel),
            3 => key(raw, Key::R, Modifiers::NONE),
            4..=6 => self.pointer(raw, [0., 0., 0.], button(n - 4))?,
            7 => raw.events.push(Event::Text("2m;2m".into())),
            8 | 16 | 28 | 41 => key(raw, Key::Enter, Modifiers::NONE),
            9 | 34 | 56 => key(raw, Key::Space, Modifiers::NONE),
            10 => key(raw, Key::A, ctrl),
            11 => key(raw, Key::G, ctrl),
            12 | 38 => self.app.run(ctx, Action::FitModel),
            13 => check(
                self.app.objects.len() == 1 && self.app.enabled(Action::Explode, ctx),
                "group reference rectangle",
            )?,
            14 | 39 => key(raw, Key::A, Modifiers::NONE),
            15 | 40 => raw.events.push(Event::Text("12s".into())),
            17..=19 => self.pointer(raw, [1.5, 0., 0.], button(n - 17))?,
            20 => self.pointer(raw, [1., 1., 0.], None)?,
            21..=23 => {
                if n == 22 {
                    check(near(2., 0.5), "equal leg on right edge")?;
                }
                self.pointer(raw, [2., 0.515, 0.], button(n - 21))?;
            }
            24..=26 => {
                if n == 25 {
                    check(near(1.85355339, 0.14644661), "snap to both tangents")?;
                }
                self.pointer(raw, [1.85, 0.15, 0.], button(n - 24))?;
            }
            27 => raw.events.push(Event::Text("8s".into())),
            29 | 51 => key(raw, Key::Z, ctrl),
            30 | 52 => check(
                self.app.objects.len() == if n == 30 { 1 } else { 2 },
                "one undo per arc",
            )?,
            31 | 53 => key(raw, Key::Y, ctrl),
            32 | 54 => key(raw, Key::S, ctrl),
            33 | 55 | 59 => {
                check(!self.app.dirty, "save tangent arcs")?;
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let rows = file["scene"]["protos"].as_array().ok_or("missing curves")?;
                let groups = file["scene"]["groups"]
                    .as_array()
                    .ok_or("missing references")?;
                check(
                    groups.len() == if n == 33 { 2 } else { 3 },
                    "same reference plus independent strokes",
                )?;
                for (i, group) in groups.iter().enumerate().skip(1) {
                    let proto = group["proto"].as_u64().ok_or("missing arc definition")? as usize;
                    let edges = rows
                        .get(proto)
                        .and_then(|row| row["edges"].as_array())
                        .ok_or("missing segments")?;
                    let count = if i == 1 { 8 } else { 12 };
                    let sign = if i == 1 { 1. } else { -1. };
                    check(
                        edges.len() == count
                            && edges[count / 2 - 1]["b"][0]
                                .as_f64()
                                .is_some_and(|x| (x - sign * 0.35355339).abs() < 1e-5),
                        "signed tangent apex",
                    )?;
                }
            }
            35 | 57 | 60 => self.app.run(ctx, Action::CloseProject),
            42..=44 => self.pointer(raw, [0.5, 2., 0.], button(n - 42))?,
            45..=47 => {
                if n == 46 {
                    check(near(0., 1.5), "equal leg after reopening")?;
                }
                self.pointer(raw, [0., 1.485, 0.], button(n - 45))?;
            }
            48..=50 => self.pointer(raw, [0.15, 1.85, 0.], button(n - 48))?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn arc_values_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name("arc-values.fm");
        let button = |n: u16| [None, Some(true), Some(false)][usize::from(n)];
        let shown = ctx
            .data(|d| d.get_temp::<String>(egui::Id::new("qa-confirmed-value")))
            .unwrap_or_default();
        eprintln!("arc-values {n} dirty={} shown={shown:?}", self.app.dirty);
        // Change units through the document dialog, outside the geometry recipe.
        let n = match n {
            0..=1 => n,
            2..=11 => {
                match n {
                    2 => key(raw, Key::U, ctrl),
                    3..=5 => click(ctx, raw, n - 3, "qa-units-length")?,
                    6..=8 => click(ctx, raw, n - 6, "qa-units-mm")?,
                    _ => click(ctx, raw, n - 9, "qa-units-apply")?,
                }
                return Ok(());
            }
            _ => n - 10,
        };
        match n {
            0 | 29 | 52 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "arc-values.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"build_mesh","mesh":{
                        "points":[[-3,-2,0],[3,-2,0],[-3,2,0],[3,2,0]],
                        "edges":[[0,1],[2,3]],"faces":[]
                    }}
                ]}),
            )?,
            2 | 30 => key(raw, Key::Num1, ctrl),
            3 | 31 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4 | 32 => key(raw, Key::A, Modifiers::NONE),
            5 => raw.events.push(Event::Text("8s".into())),
            6 | 12 | 15 | 17 | 19 | 21 | 43 | 45 | 47 => key(raw, Key::Enter, Modifiers::NONE),
            7..=9 => self.pointer(raw, [0., 0., 0.], button(n - 7))?,
            10 => self.pointer(raw, [1.4, 0.02, 0.], None)?,
            11 => raw.events.push(Event::Text("1200".into())),
            13 => {
                check(self.app.objects.len() == 1, "chord stays temporary")?;
                self.pointer(raw, [0.6, -0.4, 0.], None)?;
            }
            14 => raw.events.push(Event::Text("600mmR".into())),
            16 => {
                check(shown == "600mmR", "exact half chord")?;
                raw.events.push(Event::Text("12".into()));
            }
            18 => {
                check(shown == "12 mm", "bare bulge in mm")?;
                raw.events.push(Event::Text("750r".into()));
            }
            20 => {
                check(shown == "750r", "radius after drawing")?;
                raw.events.push(Event::Text("10s".into()));
            }
            22 => {
                check(shown == "10s", "segments after radius")?;
                key(raw, Key::Z, ctrl);
            }
            23 => check(self.app.objects.len() == 1, "undo all corrections")?,
            24 => key(raw, Key::Y, ctrl),
            25 | 48 => key(raw, Key::S, ctrl),
            26 | 49 | 53 => {
                check(!self.app.dirty, "saved arc")?;
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let rows = file["scene"]["protos"]
                    .as_array()
                    .ok_or("missing profiles")?;
                check(rows.len() == if n == 26 { 2 } else { 3 }, "open arc count")?;
                for (index, row) in rows.iter().enumerate().skip(1) {
                    let (count, height) = if index == 1 { (10, -0.3) } else { (8, 0.25) };
                    let edges = row["edges"].as_array().ok_or("missing edges")?;
                    check(
                        edges.len() == count
                            && edges[count / 2 - 1]["b"][1]
                                .as_f64()
                                .is_some_and(|y| (y - height).abs() < 1e-5)
                            && edges[0]["curve"].is_number()
                            && edges.iter().all(|e| e["curve"] == edges[0]["curve"]),
                        "directed bulge and curve identity",
                    )?;
                }
            }
            27 | 50 => key(raw, Key::Space, Modifiers::NONE),
            28 | 51 | 54 => self.app.run(ctx, Action::CloseProject),
            33..=35 => self.pointer(raw, [-2., 1., 0.], button(n - 33))?,
            36..=38 => self.pointer(raw, [-1., 1., 0.], button(n - 36))?,
            39..=41 => self.pointer(raw, [-1.5, 1.49, 0.], button(n - 39))?,
            42 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let arc = file["scene"]["protos"][2]["edges"]
                    .as_array()
                    .ok_or("missing arc")?;
                check(
                    arc.len() >= 2
                        && arc[arc.len() / 2 - 1]["b"][1]
                            .as_f64()
                            .is_some_and(|y| (y - 0.5).abs() < 1e-5),
                    "snap a 490 mm mouse bulge to a half circle",
                )?;
                raw.events.push(Event::Text("200mm".into()));
            }
            44 => raw.events.push(Event::Text("625mmR".into())),
            46 => raw.events.push(Event::Text("8s".into())),
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn pull_values_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name("pull-values.fm");
        let button = |n: u16| [None, Some(true), Some(false)][usize::from(n)];
        let shown = ctx
            .data(|d| d.get_temp::<String>(egui::Id::new("qa-confirmed-value")))
            .unwrap_or_default();
        eprintln!("pull-values {n} dirty={} shown={shown:?}", self.app.dirty);
        let value = |expected: &str| {
            check(
                shown == expected && self.app.value_text.is_empty(),
                "accepted value in status field",
            )
        };
        match n {
            0 | 19 | 58 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "pull-values.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","origin":[-2,-1,0],"size":[4,2]}
                ]}),
            )?,
            2 | 20 | 59 => key(raw, Key::Num1, ctrl),
            3 | 21 | 60 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4 | 22 | 38 => {
                if n == 38 {
                    check(
                        self.app.value_label().is_some_and(|(_, v)| v == "1.50 m × 0.80 m"),
                        "mouse inset dimensions before pushing through",
                    )?;
                }
                key(raw, Key::P, Modifiers::NONE);
            }
            5..=7 => self.pointer(raw, [0., 0., 0.], button(n - 5))?,
            8 => raw.events.push(Event::Text("+350mm".into())),
            9 | 11 | 27 | 29 | 43 | 45 | 47 | 49 => key(raw, Key::Enter, Modifiers::NONE),
            10 => raw.events.push(Event::Text("500mm".into())),
            12 => {
                value("500mm")?;
                key(raw, Key::Z, ctrl);
            }
            13 => {
                value("")?;
                check(
                    self.app.objects.len() == 1 && self.app.objects[0].can_extrude(),
                    "one undo restores original flat profile",
                )?;
            }
            14 | 52 => key(raw, Key::Y, ctrl),
            15 | 30 | 51 | 53 | 61 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let s = &file["scene"];
                let p = &s["protos"][0];
                let edges = p["edges"].as_array().ok_or("missing edges")?;
                let height = if n == 15 { 0.5 } else { 0.8 };
                let max = edges
                    .iter()
                    .flat_map(|e| [&e["a"], &e["b"]])
                    .filter_map(|p| p[2].as_f64())
                    .fold(f64::NEG_INFINITY, f64::max);
                check(
                    (max - height).abs() < 1e-6 && self.app.objects.len() == 1,
                    "height measured from each original face",
                )?;
                let expected = match n {
                    15 | 30 => 12,
                    51 => 16,
                    _ => 24,
                };
                check(
                    edges.len() == expected,
                    "one panel vs through opening after undo and redo",
                )?;
            }
            16 | 54 => key(raw, Key::S, ctrl),
            17 | 55 => check(!self.app.dirty, "save revised pull")?,
            18 | 57 | 62 => self.app.run(ctx, Action::CloseProject),
            23..=25 => self.pointer(raw, [0., 0., 0.5], button(n - 23))?,
            26 => raw.events.push(Event::Text("+150mm".into())),
            28 => raw.events.push(Event::Text("300mm".into())),
            31 => key(raw, Key::R, Modifiers::NONE),
            32..=34 => self.pointer(raw, [-0.75, -0.4, 0.8], button(n - 32))?,
            35..=37 => self.pointer(raw, [0.75, 0.4, 0.8], button(n - 35))?,
            39..=41 => self.pointer(raw, [0., 0., 0.8], button(n - 39))?,
            42 => raw.events.push(Event::Text("-250mm".into())),
            44 | 48 => raw.events.push(Event::Text("800mm".into())),
            46 => {
                value("800mm")?;
                raw.events.push(Event::Text("300mm".into()));
            }
            50 => {
                value("800mm")?;
                key(raw, Key::Z, ctrl);
            }
            56 => check(self.app.objects.len() == 1, "same root")?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn value_readout_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        name: &str,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name(format!("{name}.fm"));
        let (size, revised, pull, line, inches, last) = if name == "calculation" {
            (
                "=200*2;1.2m/4",
                "=1m+250mm, 2m/2",
                "=900/2",
                "=1000-75",
                "=1ft+2 1/2\"",
                "=1 3/8\";=1 9/16\"",
            )
        } else {
            (
                "400;300",
                "1250mm;1m",
                "+450",
                "925",
                "1'2 1/2\"",
                "1 3/8\";1 9/16\"",
            )
        };
        let button = |n: u16| [None, Some(true), Some(false)][usize::from(n)];
        let shown = ctx
            .data(|d| d.get_temp::<String>(egui::Id::new("qa-confirmed-value")))
            .unwrap_or_default();
        eprintln!("{name} {n} dirty={} shown={shown:?}", self.app.dirty);
        let value = |expected: &str| {
            check(
                shown == expected && self.app.value_text.is_empty(),
                "accepted value in status field",
            )
        };
        match n {
            0 | 43 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: format!("{name}.fm"),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"build_mesh","mesh":{
                        "points":[[-3,-2,0],[3,-2,0],[-3,2,0],[3,2,0]],
                        "edges":[[0,1],[2,3]],"faces":[]
                    }}
                ]}),
            )?,
            2 => key(raw, Key::U, ctrl),
            3..=5 => click(ctx, raw, n - 3, "qa-units-length")?,
            6..=8 => click(ctx, raw, n - 6, "qa-units-mm")?,
            9..=11 => click(ctx, raw, n - 9, "qa-units-apply")?,
            12 | 44 => {
                check(
                    self.app.units.length(1.) == "1000.00 mm",
                    "millimetre document",
                )?;
                key(raw, Key::Num1, ctrl);
            }
            13 | 45 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            14 | 46 => key(raw, Key::R, Modifiers::NONE),
            15..=17 => self.pointer(raw, [-2., -1., 0.], button(n - 15))?,
            18 => self.pointer(raw, [-1., 0.5, 0.], None)?,
            19 => raw.events.push(Event::Text(size.into())),
            20 | 22 | 28 | 34 | 37 | 51 => key(raw, Key::Enter, Modifiers::NONE),
            21 => {
                value(if name == "calculation" {
                    "400.00 mm;300.00 mm"
                } else {
                    "400;300 mm"
                })?;
                raw.events.push(Event::Text(revised.into()));
            }
            23 => {
                value(if name == "calculation" {
                    "1250.00 mm;1000.00 mm"
                } else {
                    revised
                })?;
                key(raw, Key::P, Modifiers::NONE);
            }
            24..=26 => self.pointer(raw, [-1.5, -0.5, 0.], button(n - 24))?,
            27 => raw.events.push(Event::Text(pull.into())),
            29 => {
                value(if name == "calculation" {
                    "450.00 mm"
                } else {
                    "+450 mm"
                })?;
                key(raw, Key::L, Modifiers::NONE);
            }
            30..=32 => self.pointer(raw, [0., 0., 0.], button(n - 30))?,
            33 => {
                self.pointer(raw, [1., 0., 0.], None)?;
                raw.events.push(Event::Text(line.into()));
            }
            35 => value(if name == "calculation" {
                "925.00 mm"
            } else {
                "925 mm"
            })?,
            36 => raw.events.push(Event::Text(inches.into())),
            38 => {
                value(if name == "calculation" {
                    "368.30 mm"
                } else {
                    inches
                })?;
                key(raw, Key::Z, ctrl);
            }
            39 => {
                value("")?;
                key(raw, Key::Y, ctrl);
            }
            40 => value("")?,
            41 | 53 => key(raw, Key::S, ctrl),
            42 | 54 => {
                check(!self.app.dirty, "save readout model")?;
                self.app.run(ctx, Action::CloseProject);
            }
            47..=49 => self.pointer(raw, [1., 0., 0.], button(n - 47))?,
            50 => {
                value("")?;
                raw.events.push(Event::Text(last.into()));
            }
            52 => {
                value(if name == "calculation" {
                    "34.93 mm;39.69 mm"
                } else {
                    last
                })?;
                check(
                    self.app.objects.len() == 4,
                    "one extra rectangle after reopen",
                )?;
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn line_color_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "line-color.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let label = if self.app.chinese {
            "线型颜色"
        } else {
            "Line type color"
        };
        eprintln!("line-color {n}");
        match n {
            0..=4 => self.layer_hatch_cycle(ctx, raw, n, file)?,
            5 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"mm","steps":[
                    {"op":"define_lin","name":"Route","pieces":[4.,-1.,0.,-1.]},
                    {"op":"set_layer_lin","name":"Layer 0","lin":"Route"},
                    {"op":"set_layer_lin","name":"Grid","lin":"Route"}
                ]}),
            )?,
            6 | 10 | 32 => {}
            7..=9 => click(ctx, raw, n - 7, &format!("qa-swatch-{label}"))?,
            11..=13 => click(ctx, raw, n - 11, "qa-color-hex")?,
            14 => key(raw, Key::A, ctrl),
            15 => raw.events.push(Event::Text("#C22C0C".into())),
            16..=18 => click(ctx, raw, n - 16, "qa-color-apply")?,
            20 | 22 => key(raw, if n == 22 { Key::Y } else { Key::Z }, ctrl),
            24..=26 | 28..=30 => click(
                ctx,
                raw,
                if n < 28 { n - 24 } else { n - 28 },
                "qa-model-linetypes",
            )?,
            34..=36 => click(ctx, raw, n - 34, "qa-line-auto")?,
            38 => key(raw, Key::Z, ctrl),
            40 => key(raw, Key::S, ctrl),
            41 | 47 => self.layer_hatch_cycle(ctx, raw, 33, file)?,
            42..=45 => self.layer_hatch_cycle(ctx, raw, n - 42 + 34, file)?,
            19 | 21 | 23 | 27 | 31 | 33 | 37 | 39 | 46 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let data: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let scene = &data["scene"];
                let fixed = !matches!(n, 21 | 37);
                let expected = if fixed {
                    json!([194. / 255., 44. / 255., 12. / 255.])
                } else {
                    serde_json::Value::Null
                };
                check(
                    scene["layers"][0]["linetype"] == "lin:Route"
                        && scene["layers"][1]["linetype"] == "lin:Route"
                        && scene["line_types"]["Route"]["color"] == expected
                        && data["igz_format"] == if fixed { 29 } else { 28 }
                        && self.app.viewport.modeling_aids().model_linetypes == (n != 27),
                    &format!("line color {n} {} {}", scene["line_types"], scene["layers"]),
                )?;
                if matches!(n, 19 | 27 | 37 | 46)
                    && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
                {
                    let path = std::path::PathBuf::from(dir).join(format!("line-color-{n}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        path,
                    )));
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn model_lines_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "model-lines.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("model-lines {n}");
        match n {
            0..=4=>self.layer_hatch_cycle(ctx,raw,n,file)?,
            5=>self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","unit":"mm","steps":[
                {"op":"define_lin","name":"Survey","pieces":[3.,-1.5,0.,-1.5]},
                {"op":"set_layer_lin","name":"Layer 0","lin":"Survey"},
                {"op":"set_layer_linetype","name":"Grid","linetype":"dashed"}
            ]}))?,
            6 => self.app.edit(ctx, json!({"op":"modeling_aids","aids":{"show_guides":false,"section_cut_width":4.5}})),
            8..=10|23..=25=>click(ctx,raw,if n<23 {n-8}else{n-23},"qa-model-linetypes")?,
            12|14|27=>key(raw,if n==14 {Key::Y}else{Key::Z},ctrl),
            16|29=>key(raw,Key::S,ctrl),
            17|30=>self.layer_hatch_cycle(ctx,raw,33,file)?,
            18..=21=>self.layer_hatch_cycle(ctx,raw,n-18+34,file)?,
            7|11|13|15|22|26|28=>{
                let visible=matches!(n,7|13|26);
                let aids=self.app.viewport.modeling_aids();
                check(aids.model_linetypes==visible && !aids.show_guides && aids.section_cut_width==4.5,"model line toggle changed another display setting")?;
                let bytes=self.app.native.as_ref().unwrap().save(self.app.session.as_deref().unwrap(), self.app.modeling.revision().unwrap(),None)?;
                let data:serde_json::Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
                let scene=&data["scene"];
                check(scene["layers"][0]["linetype"]=="lin:Survey" && scene["layers"][1]["linetype"]=="dashed" &&
                scene["named_scenes"]["aids"]["model_linetypes"].as_bool().unwrap_or(true)==visible,
                    &format!("model line settings {}",scene["named_scenes"]))?;
                if matches!(n,7|11|22|26) && let Some(dir)=std::env::var_os("FORMO_QA_SCREENSHOTS"){
                    let path=std::path::PathBuf::from(dir).join(format!("model-lines-{n}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
                }
            }
            _=>unreachable!(),
        }
        Ok(())
    }

    pub(super) fn layer_active_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "layer-active.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("layer-active {n}");
        match n {
            0..=4 => self.layer_hatch_cycle(ctx, raw, n, file)?,
            5 | 37 => key(raw, Key::S, ctrl),
            7..=9 | 20..=22 | 29..=31 => {
                let start = if n < 20 {
                    7
                } else if n < 29 {
                    20
                } else {
                    29
                };
                click(ctx, raw, n - start, "qa-layer-pencil-Grid")?;
            }
            11..=13 => click(ctx, raw, n - 11, "qa-layer-row-Layer 0")?,
            14 => {
                check(
                    self.app.active_layer == "Grid"
                        && self.app.layer_rows.names.contains("Layer 0"),
                    "highlighting a different layer must leave the pencil on Grid",
                )?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let path = std::path::PathBuf::from(dir).join("layer-active.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        path,
                    )));
                }
            }
            16..=18 => click(ctx, raw, n - 16, "qa-layer-eye-Grid")?,
            26..=28 => click(ctx, raw, n - 26, "qa-layer-lock-Grid")?,
            23 | 32 | 35 => check(
                self.app.active_layer == "Layer 0" && (n != 35 || !self.app.dirty),
                "inactive, locked or hidden layer cannot take the pencil",
            )?,
            24 | 33 | 34 => key(raw, Key::Z, ctrl),
            36 => key(raw, Key::Y, ctrl),
            39..=43 => self.layer_hatch_cycle(ctx, raw, n - 39 + 33, file)?,
            10 | 25 | 44 => check(
                self.app.active_layer == "Grid"
                    && self.app.objects[0].layer == "Layer 0"
                    && self.app.objects[1].layer == "Grid"
                    && (n != 44 || !self.app.dirty),
                "current layer without reassigning objects",
            )?,
            45 => self.layer_hatch_cycle(ctx, raw, 33, file)?,
            _ => {}
        }
        Ok(())
    }

    pub(super) fn layer_rename_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "layer-rename.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("layer-rename {n}");
        match n {
            0..=4 => self.layer_hatch_cycle(ctx, raw, n, file)?,
            5 | 32 => key(raw, Key::S, ctrl),
            7..=12 => click(ctx, raw, n - 7, "qa-layer-row-Grid")?,
            14 | 25 => {
                check(self.app.dialog.is_some(), "open layer rename dialog")?;
                raw.events.push(Event::Text("轴线 02".into()));
            }
            15 => key(raw, Key::Escape, Modifiers::NONE),
            18..=20 => {
                click(ctx, raw, n - 18, "qa-layer-row-Grid")?;
                if let Some(Event::PointerButton { button, .. }) = raw.events.last_mut() {
                    *button = PointerButton::Secondary;
                }
            }
            22..=24 => click(ctx, raw, n - 22, "qa-layer-rename")?,
            26 => key(raw, Key::Enter, Modifiers::NONE),
            28 => key(raw, Key::Z, ctrl),
            30 => key(raw, Key::Y, ctrl),
            34..=38 => self.layer_hatch_cycle(ctx, raw, n - 34 + 33, file)?,
            40 => key(raw, Key::F2, Modifiers::NONE),
            41 => check(
                self.app.dialog.is_none(),
                "F2 outside a layer still fits the model",
            )?,
            42..=44 => click(ctx, raw, n - 42, "qa-layer-row-轴线 02")?,
            46 => key(raw, Key::F2, Modifiers::NONE),
            47 => {
                check(
                    self.app.dialog.is_some(),
                    "F2 on focused layer opens rename",
                )?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            49 => check(
                !self.app.dirty && self.app.dialog.is_none(),
                "cancel row F2",
            )?,
            50 => self.layer_hatch_cycle(ctx, raw, 33, file)?,
            17 | 27 | 29 | 31 | 39 => {
                let name = if matches!(n, 17 | 29) {
                    "Grid"
                } else {
                    "轴线 02"
                };
                check(
                    self.app.dialog.is_none()
                        && self.app.layers[1].name == name
                        && self.app.objects[1].layer == name
                        && (n == 39 || self.app.layer_rows.names.contains(name))
                        && self.app.dirty == matches!(n, 27 | 31),
                    &format!("layer references or history at {n}"),
                )?;
                if n == 39
                    && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
                {
                    let path = std::path::PathBuf::from(dir).join("layer-rename.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        path,
                    )));
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn layer_order_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "layer-order.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("layer-order {n}");
        match n {
            0..=4 => self.layer_hatch_cycle(ctx, raw, n, file)?,
            5 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"mm","steps":[
                    {"op":"define_layer","name":"Floor 10"},
                    {"op":"define_layer","name":"Wall"},
                    {"op":"define_layer","name":"Floor 2"},
                    {"op":"define_layer","name":"Floor 3"}
                ]}),
            )?,
            6 | 40 => key(raw, Key::S, ctrl),
            8..=10 | 28..=30 => click(ctx, raw, (n - 8) % 20, "qa-layer-sort")?,
            12..=14 => click(ctx, raw, n - 12, "qa-sort-Name")?,
            17..=19 => click(ctx, raw, n - 17, "qa-layer-row-Floor 2")?,
            21..=23 => {
                click(ctx, raw, n - 21, "qa-layer-row-Floor 10")?;
                raw.modifiers = Modifiers::SHIFT;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = Modifiers::SHIFT;
                }
            }
            24..=26 => click(ctx, raw, n - 24, "qa-layer-eye-Floor 2")?,
            32..=34 => click(ctx, raw, n - 32, "qa-sort-Visible first")?,
            36 => key(raw, Key::Z, ctrl),
            38 => key(raw, Key::Y, ctrl),
            42..=46 => {
                if n == 43 {
                    self.app.layer_order = Default::default();
                    self.app.layer_order.load();
                }
                self.layer_hatch_cycle(ctx, raw, n - 42 + 33, file)?;
            }
            48 => self.layer_hatch_cycle(ctx, raw, 33, file)?,
            16 | 27 | 35 | 37 | 39 | 47 => {
                let visible = matches!(n, 16 | 37);
                let scene = &self.app.layers;
                check(
                    scene
                        .iter()
                        .map(|l| l.name.as_str())
                        .eq(["Layer 0", "Grid", "Floor 10", "Wall", "Floor 2", "Floor 3"])
                        && scene
                            .iter()
                            .all(|l| l.visible == (visible || !l.name.starts_with("Floor")))
                        && (!matches!(n, 16 | 47) || !self.app.dirty),
                    &format!("sort changed document at {n}"),
                )?;
                let label_order = if n == 27 || visible {
                    ["Layer 0", "Floor 2", "Floor 3", "Floor 10", "Grid", "Wall"]
                } else {
                    ["Layer 0", "Grid", "Wall", "Floor 2", "Floor 3", "Floor 10"]
                };
                let mut last = 0.;
                for name in label_order {
                    let pos = ctx
                        .data(|d| {
                            d.get_temp::<egui::Pos2>(egui::Id::new(format!("qa-layer-row-{name}")))
                        })
                        .ok_or("layer row missing")?;
                    check(
                        pos.y > last,
                        &format!("panel order at {n}: {name} {} after {last}", pos.y),
                    )?;
                    last = pos.y;
                }
                if matches!(n, 27 | 47)
                    && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
                {
                    let path = std::path::PathBuf::from(dir).join(format!("layer-order-{n}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        path,
                    )));
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn layer_isolation_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "layer-isolation.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("layer-isolation {n}");
        match n {
            0..=4 => self.layer_hatch_cycle(ctx, raw, n, file)?,
            5 => self.layer_rows_cycle(ctx, raw, 5)?,
            7..=9 => click(ctx, raw, n - 7, "qa-layer-eye-Glass")?,
            11..=13 | 24..=26 | 32..=34 | 42..=44 => {
                let (step, id) = match n {
                    11..=13 => (n - 11, "qa-layer-row-Grid"),
                    24..=26 => (n - 24, "qa-layer-row-Walls"),
                    32..=34 => (n - 32, "qa-layer-row-Grid"),
                    _ => (n - 42, "qa-layer-row-Walls"),
                };
                click(ctx, raw, step, id)?;
                if let Some(Event::PointerButton { button, .. }) = raw.events.last_mut() {
                    *button = PointerButton::Secondary;
                }
            }
            15..=17 => click(ctx, raw, n - 15, "qa-layer-isolate")?,
            28..=30 => click(ctx, raw, n - 28, "qa-layer-isolate")?,
            36..=38 => click(ctx, raw, n - 36, "qa-layer-restore")?,
            46..=48 => click(ctx, raw, n - 46, "qa-layer-restore")?,
            19 | 40 => key(raw, Key::Z, ctrl),
            21 => key(raw, Key::Y, ctrl),
            50 => key(raw, Key::S, ctrl),
            52..=56 => self.layer_hatch_cycle(ctx, raw, n - 52 + 33, file)?,
            58..=60 | 68..=70 => click(ctx, raw, (n - 58) % 10, "qa-layer-all-eye")?,
            62..=64 => click(ctx, raw, n - 62, "qa-layer-all-lock")?,
            66 | 72 | 74 => key(raw, Key::Z, ctrl),
            61 | 65 | 67 | 71 | 73 => check(
                self.app
                    .layers
                    .iter()
                    .all(|l| l.visible == (n != 71) && l.locked == (n == 65)),
                "all-layer controls",
            )?,
            76 => key(raw, Key::S, ctrl),
            78 => self.layer_hatch_cycle(ctx, raw, 33, file)?,
            10 | 18 | 20 | 22 | 31 | 39 | 41 | 49 | 57 | 75 => {
                let expected = match n {
                    18 | 22 => [true, true, false, false],
                    31 | 41 => [true, false, true, false],
                    _ => [true, true, true, false],
                };
                let actual = self
                    .app
                    .layers
                    .iter()
                    .map(|l| l.visible)
                    .collect::<Vec<_>>();
                check(
                    actual == expected
                        && self.app.layer_isolation.active == matches!(n, 18 | 22 | 31 | 41),
                    &format!(
                        "isolation {n} {actual:?} active={}",
                        self.app.layer_isolation.active
                    ),
                )?;
                if matches!(n, 31 | 57)
                    && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
                {
                    let path =
                        std::path::PathBuf::from(dir).join(format!("layer-isolation-{n}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        path,
                    )));
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn layer_rows_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "layer-rows.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("layer-rows {n}");
        match n {
            0..=4 => self.layer_hatch_cycle(ctx, raw, n, file)?,
            5 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"mm","steps":[
                    {"op":"define_layer","name":"Walls"},
                    {"op":"define_layer","name":"Glass"},
                    {"op":"box","as":"pane","origin":[100,100,1100],"size":[300,300,100]},
                    {"op":"assign_layer","target":{"ref":"pane"},"layer":"Glass"},
                    {"op":"box","as":"lintel","origin":[2250,1800,1100],"size":[2000,200,100]},
                    {"op":"assign_layer","target":{"ref":"lintel"},"layer":"Walls"}
                ]}),
            )?,
            7..=9 => click(ctx, raw, n - 7, "qa-layer-row-Grid")?,
            11..=13 | 15..=17 => {
                let (step, id, mods) = if n < 15 {
                    (n - 11, "qa-layer-row-Glass", Modifiers::SHIFT)
                } else {
                    (n - 15, "qa-layer-row-Walls", ctrl)
                };
                click(ctx, raw, step, id)?;
                raw.modifiers = mods;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = mods;
                }
            }
            14 => check(self.app.layer_rows.names.len() == 3, "Shift range")?,
            18 => check(
                self.app.layer_rows.names.len() == 2 && !self.app.layer_rows.names.contains("Walls"),
                "Ctrl toggle",
            )?,
            19..=21 => click(ctx, raw, n - 19, "qa-layer-eye-Glass")?,
            22 | 24 | 26 | 28 | 32 | 34 => {
                let layers = &self.app.layers;
                check(
                    layers.len() == 4
                        && layers[2].visible
                        && !layers[2].locked
                        && [1, 3].iter().all(|&i| {
                            layers[i].visible != matches!(n, 22 | 26)
                                && layers[i].locked == (n == 32)
                        })
                        && self.app.layer_rows.names.len() == 2,
                    &format!("layer rows at {n}"),
                )?;
                if n == 22
                    && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
                {
                    let path = std::path::PathBuf::from(dir).join("layer-rows-hidden.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        path,
                    )));
                }
            }
            23 | 27 | 33 | 45 => key(raw, Key::Z, ctrl),
            25 | 47 => key(raw, Key::Y, ctrl),
            29..=31 => click(ctx, raw, n - 29, "qa-layer-lock-Grid")?,
            36..=38 => click(ctx, raw, n - 36, "qa-line-type")?,
            40..=42 => click(ctx, raw, n - 40, "qa-line-dashed")?,
            44 | 46 | 48 | 56 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let data: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let layers = &data["scene"]["layers"];
                let expected = if n == 46 {
                    serde_json::Value::Null
                } else {
                    json!("dashed")
                };
                check(
                    layers[1]["linetype"] == expected
                        && layers[3]["linetype"] == expected
                        && layers[1]["hatch"] == "grid"
                        && layers[2].get("linetype").is_none()
                        && (n != 56 || self.app.layer_rows.names.is_empty()),
                    &format!("layer style batch {n} {layers}"),
                )?;
            }
            49 => key(raw, Key::S, ctrl),
            51..=55 => self.layer_hatch_cycle(ctx, raw, n - 51 + 33, file)?,
            57 => self.layer_hatch_cycle(ctx, raw, 33, file)?,
            _ => {}
        }
        Ok(())
    }

    pub(super) fn remove_line_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "line-remove.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("line-remove {n}");
        match n {
            0..=4 => self.layer_hatch_cycle(ctx, raw, n, file)?,
            5 => self.app.replay_recipe(
                ctx,
                json!({
                    "version":1,"action":"apply","unit":"mm","steps":[
                        {"op":"define_lin","name":"Unused","pieces":[1.,-2.]},
                        {"op":"define_lin","name":"Route","pieces":[6.,-8.],
                            "lettering":{"text":"GAS","size":2.5,"at":1}},
                        {"op":"set_layer_lin","name":"Layer 0","lin":"Route"},
                        {"op":"set_layer_lin","name":"Grid","lin":"Route"},
                        {"op":"set_line_type_color","name":"Layer 0","rgb":[0.75,0.25,0.125]}
                    ]
                }),
            )?,
            6 | 31 => key(raw, Key::S, ctrl),
            7..=9 => click(ctx, raw, n - 7, "qa-edit-lin")?,
            11..=13 | 19..=21 => click(ctx, raw, (n - 11) % 8, "qa-remove-line")?,
            15..=17 => click(ctx, raw, n - 15, "qa-cancel-line-removal")?,
            22 => {
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let path = std::path::PathBuf::from(dir).join("line-remove-confirm.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        path,
                    )));
                }
            }
            23..=25 => click(ctx, raw, n - 23, "qa-confirm-line-removal")?,
            27 => key(raw, Key::Z, ctrl),
            29 => key(raw, Key::Y, ctrl),
            33..=37 => self.layer_hatch_cycle(ctx, raw, n, file)?,
            39..=41 => click(ctx, raw, n - 39, "qa-line-type")?,
            43..=45 => {
                click(ctx, raw, n - 43, "qa-line-lin:Unused")?;
                if let Some(Event::PointerButton { button, .. }) = raw.events.last_mut() {
                    *button = PointerButton::Secondary;
                }
            }
            47..=49 => click(ctx, raw, n - 47, "qa-remove-line")?,
            51..=53 => click(ctx, raw, n - 51, "qa-confirm-line-removal")?,
            55 => key(raw, Key::Z, ctrl),
            57 => key(raw, Key::S, ctrl),
            59 => self.layer_hatch_cycle(ctx, raw, 33, file)?,
            18 | 26 | 28 | 30 | 38 | 46 | 54 | 56 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    Some(&self.app.capture_native_view()),
                )?;
                if matches!(n, 18 | 28) {
                    check(
                        bytes
                            == fs::read(self.path.with_file_name(file))
                                .map_err(|e| e.to_string())?,
                        "Cancel or undo changed the project",
                    )?;
                    check(
                        n != 18 || !self.app.dirty,
                        "Cancel marked the project dirty",
                    )?;
                } else {
                    let data: serde_json::Value =
                        serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                    let scene = &data["scene"];
                    let layers = &scene["layers"];
                    check(
                        scene["line_types"].get("Route").is_none()
                            && scene["line_types"].get("Unused").is_none() == (n == 54)
                            && layers[0].get("linetype").is_none()
                            && layers[1].get("linetype").is_none()
                            && layers[1]["hatch"] == "grid"
                            && self.app.objects.len() == 2,
                        &format!("line removal {n} {layers}"),
                    )?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn lin_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        words: bool,
    ) -> Result<(), String> {
        let (file, name, output) = if words {
            ("line-text.fm", "line-text", "lettering.lin")
        } else {
            ("lin-import.fm", "lin-import", "patterns.lin")
        };
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("{name} {n}");
        match n {
            0..=4 => self.layer_hatch_cycle(ctx, raw, n, file)?,
            6..=8 => {
                if n == 6 {
                    let bytes: &[u8] = if words {
                        b"*Flag,Flag mark\nA,6,-4,[\"GAS\",STANDARD,S=2.5],-4,2,-4\n*Bad\nA,1,[X,test.shx],-2"
                    } else {
                        b"*Flag,Flag mark\nA,3.125,-1.25,0,-1.25,2,-0.75,4,-1\n*Bad\nA,1,[X,test.shx],-2"
                    };
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new("qa-lin-file"), bytes.to_vec()));
                }
                click(ctx, raw, n - 6, "qa-import-lin")?;
            }
            11..=13 => click(ctx, raw, n - 11, "qa-line-type")?,
            15..=17 => click(ctx, raw, n - 15, "qa-line-lin:Flag")?,
            19..=21 => click(ctx, raw, n - 19, "qa-edit-lin")?,
            23..=28 => number(
                ctx,
                raw,
                n - 23,
                if words {
                    "qa-lin-text"
                } else {
                    "qa-lin-pieces"
                },
                if words {
                    "供水"
                } else {
                    "7.5,-1,0,-0.75,2,-1,4,-1"
                },
            )?,
            29..=31 => click(ctx, raw, n - 29, "qa-lin-apply")?,
            33 | 35 => key(raw, if n == 33 { Key::Z } else { Key::Y }, ctrl),
            37 => key(raw, Key::S, ctrl),
            39..=41 => {
                if n == 39 {
                    let path = self.path.with_file_name(output);
                    check(!path.exists(), "LIN fixture exists")?;
                    ctx.data_mut(|d| {
                        d.insert_temp(egui::Id::new("qa-lin-destination"), path);
                        d.insert_temp(
                            egui::Id::new("qa-lin-before"),
                            self.app.modeling.revision().unwrap().to_owned(),
                        );
                    });
                }
                click(ctx, raw, n - 39, "qa-export-lin")?;
            }
            42 => {
                let before =
                    ctx.data_mut(|d| d.remove_temp::<String>(egui::Id::new("qa-lin-before")));
                check(
                    before.is_some()
                        && self.app.modeling.revision() == before.as_deref()
                        && !self.app.dirty,
                    "LIN export edited the document",
                )?;
                let text = std::fs::read_to_string(self.path.with_file_name(output))
                    .map_err(|e| e.to_string())?;
                check(
                    text.contains(if words {
                        "*Flag,Flag mark\nA,6,-4,[\"供水\",STANDARD,S=2.5,"
                    } else {
                        "*Flag,Flag mark\nA,7.5,-1,0,-0.75,2,-1,4,-1\n"
                    }) && !text.contains("*Bad"),
                    "LIN export contents",
                )?;
            }
            49 if words => self.app.run(ctx, Action::Standard(crate::viewport::CubeFace::Right)),
            50 if words => self.app.run(ctx, Action::FitModel),
            51 if words => {
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let path=std::path::PathBuf::from(dir).join("line-text-side.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
                }
            }
            52 if words => {}
            43 | 49 | 53 => self.layer_hatch_cycle(ctx, raw, 33, file)?,
            44..=47 => self.layer_hatch_cycle(ctx, raw, n - 44 + 34, file)?,
            18 | 32 | 34 | 36 | 48 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let data: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let lib = &data["scene"]["line_types"];
                let layers = &data["scene"]["layers"];
                let expected = if words {
                    let mark = &lib["Flag"];
                    check(
                        mark["text"]
                            == (if matches!(n, 18 | 34) {
                                "GAS"
                            } else {
                                "供水"
                            })
                            && mark["text_at"] == 1
                            && mark["text_size"] == 2.5,
                        &format!("line text {n} {mark}"),
                    )?;
                    json!([6., -8., 2., -4.])
                } else if matches!(n, 18 | 34) {
                    json!([3.125, -1.25, 0., -1.25, 2., -0.75, 4., -1.])
                } else {
                    json!([7.5, -1., 0., -0.75, 2., -1., 4., -1.])
                };
                check(
                    data["igz_format"] == (if words { 30 } else { 28 })
                        && layers[0]["linetype"] == "lin:Flag"
                        && layers[1]["hatch"] == "grid"
                        && lib["Flag"]["pattern"] == expected
                        && lib["Flag"]["label"] == "Flag mark"
                        && lib.get("Bad").is_none(),
                    &format!("LIN {n} {layers} {lib}"),
                )?;
                if matches!(n, 18 | 48)
                    && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
                {
                    let path = std::path::PathBuf::from(dir).join(format!("{name}-{n}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        path,
                    )));
                }
            }
            5 | 9 | 10 | 14 | 22 | 38 => {}
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn layer_line_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "layer-lines.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("layer-lines {n}");
        match n {
            // Stop before placing a section. The cut outline has its own stroke.
            0..=4 => self.layer_hatch_cycle(ctx, raw, n, file)?,
            5 | 6 => {}
            7..=9 => click(ctx, raw, n - 7, "qa-line-type")?,
            11..=13 => click(ctx, raw, n - 11, "qa-line-dashed")?,
            15 | 17 => key(raw, if n == 15 { Key::Z } else { Key::Y }, ctrl),
            19..=21 => click(ctx, raw, n - 19, "qa-line-type")?,
            23..=25 => click(ctx, raw, n - 23, "qa-line-center")?,
            26 => key(raw, Key::S, ctrl),
            28 | 34 => self.layer_hatch_cycle(ctx, raw, 33, file)?,
            29..=32 => self.layer_hatch_cycle(ctx, raw, n - 29 + 34, file)?,
            14 | 16 | 18 | 27 | 33 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let data: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let layers = &data["scene"]["layers"];
                let expected = match n {
                    16 => serde_json::Value::Null,
                    14 | 18 => json!("dashed"),
                    _ => json!("center"),
                };
                check(layers[0]["linetype"] == expected
                    && layers[1].get("linetype").is_none()
                    && layers[1]["hatch"] == "grid"
                    && (data["igz_format"] == 27) == (n != 16),
                    &format!("line types {layers}"))?;
                if matches!(n, 14 | 33)
                    && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
                {
                    let path = std::path::PathBuf::from(dir).join(format!("layer-lines-{n}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
                }
            }
            10 | 22 => {}
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn paper_hatch_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        name: &str,
        n: u16,
    ) -> Result<(), String> {
        let (first, second) = match name {
            "paper-hatch" => ("steel", "glass"),
            "aggregate-hatch" => ("concrete", "reinforced"),
            "stone-hatch" => ("stone", "rubble"),
            "grain-hatch" => ("wood_grain", "wood_flame"),
            "band-hatch" => ("wood_cross", "insulation"),
            "paving-hatch" => ("wood_herringbone", "ashlar"),
            "landscape-hatch" => ("shrubs", "wetland"),
            "model-hatch" => ("steel", "tile"),
            "timber-hatch" => ("wood", "wood_boards"),
            "pat-import" => ("pat:Board", "pat:Zig"),
            _ => unreachable!(),
        };
        let file = &format!("{name}.fm");
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("{name} {n}");
        match n {
            0..=6 => self.layer_hatch_cycle(ctx, raw, n, file)?,
            7..=16 | 18..=27 => {
                let (phase, pattern) = if n < 18 {
                    (n - 7, first)
                } else {
                    (n - 18, second)
                };
                match phase {
                    0..=2 => click(ctx, raw, phase, "qa-hatch-type")?,
                    4 => click(ctx, raw, 0, "qa-hatch-menu")?,
                    5 => scroll_to_hatch(ctx, raw, pattern)?,
                    7..=9 => click(ctx, raw, phase - 7, &format!("qa-hatch-{pattern}"))?,
                    _ => {}
                }
            }
            29 | 31 => key(raw, if n == 29 { Key::Z } else { Key::Y }, ctrl),
            33..=35 if second == "tile" => click(ctx, raw, n - 33, "qa-hatch-model")?,
            33..=35 if second == "wood_boards" => click(ctx, raw, n - 33, "qa-hatch-cross")?,
            36 | 38 if matches!(second, "tile" | "wood_boards") => {
                key(raw, if n == 36 { Key::Z } else { Key::Y }, ctrl)
            }
            33..=38 if second == "insulation" => number(ctx, raw, n - 33, "hatch_scale", "1.5")?,
            33..=38 if !matches!(second, "tile" | "wood_boards") => {
                number(ctx, raw, n - 33, "hatch_angle", "25")?
            }
            40 => key(raw, Key::S, ctrl),
            41 | 47 => {}
            42 | 49 => self.layer_hatch_cycle(ctx, raw, 33, file)?,
            43..=46 => self.layer_hatch_cycle(ctx, raw, n - 43 + 34, file)?,
            17 | 28 | 30 | 32 | 37 | 39 | 48 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let data: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let layers = &data["scene"]["layers"];
                if name == "pat-import" {
                    let library = &data["scene"]["hatch_patterns"];
                    check(data["igz_format"] == 26 && library["Board"]["label"] == "Boards"
                        && library["Zig"]["families"].as_array().is_some_and(|v| v.len() == 2),
                        "project PAT library")?;
                }
                let expected = if matches!(n, 17 | 30) { first } else { second };
                check(
                    layers[0]["hatch"] == expected && layers[1]["hatch"] == "grid",
                    &format!("paper pattern {layers}"),
                )?;
                if n == 37 {
                    check(
                        layers[0].get("hatch_on_paper").is_none()
                            && layers[0].get("hatch_cross").is_none()
                            && data["igz_format"] != 25,
                        "undo only the last layer option",
                    )?;
                } else if n >= 39 && matches!(second, "tile" | "wood_boards") {
                    let option = if second == "tile" {
                        "hatch_on_paper"
                    } else {
                        "hatch_cross"
                    };
                    check(
                        layers[0][option] == (second == "wood_boards")
                            && layers[1].get(option).is_none()
                            && data["igz_format"] == 25,
                        "layer sizing and timber options",
                    )?;
                } else if n >= 39 && second == "insulation" {
                    check(layers[0]["hatch_scale"] == 1.5, "stored batt spacing")?;
                } else if n >= 39 {
                    check(layers[0]["hatch_angle"] == 25., "stored pattern rotation")?;
                }
                if matches!(n, 17 | 48)
                    && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
                {
                    let path = std::path::PathBuf::from(dir).join(format!("{name}-{n}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        path,
                    )));
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn brick_detail_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        name: &str,
        n: u16,
    ) -> Result<(), String> {
        let (pattern, size) = match name {
            "brick-block" => ("block", json!([390., 90., 190., 10.])),
            "brick-aac" => ("aac_block", json!([600., 100., 200., 3.])),
            "brick-hollow" => ("hollow_brick", json!([250., 80., 170., 10.])),
            "brick-perforated" => ("perforated_block", json!([330., 180., 190., 10.])),
            "brick-precast" => ("concrete_brick", json!([290., 140., 90., 10.])),
            _ => ("brick_honeycomb", serde_json::Value::Null),
        };
        let file = &format!("{name}.fm");
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("{name} {n}");
        let n = if !size.is_null() && n >= 28 {
            if n < 36 {
                match n {
                    28..=30 => click(ctx, raw, n - 28, "brick-presets")?,
                    32..=34 => click(ctx, raw, n - 32, "brick-preset-1")?,
                    _ => {}
                }
                return Ok(());
            }
            n - 8
        } else {
            n
        };
        match n {
            0..=10 => self.brick_english_cycle(ctx, raw, n, file)?,
            11 => click(ctx, raw, 0, "qa-hatch-menu")?,
            12 => scroll_to_hatch(ctx, raw, pattern)?,
            13..=15 => click(ctx, raw, n - 13, &format!("qa-hatch-{pattern}"))?,
            16 | 18..=23 | 25..=45 => self.brick_english_cycle(ctx, raw, n - 2, file)?,
            47 => key(raw, Key::Z, ctrl),
            49 => key(raw, Key::Y, ctrl),
            51 | 68 => key(raw, Key::S, ctrl),
            52 | 56 | 59 | 62 | 65 | 66 | 69 => {}
            53 | 70 => self.wall_brick_cycle(ctx, raw, 35, file)?,
            54..=55 | 57..=58 | 61 | 63..=64 => self.brick_english_cycle(ctx, raw, n + 29, file)?,
            17 | 24 | 46 | 48 | 50 | 60 | 67 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let data: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let layer = &data["scene"]["layers"][0];
                check(
                    layer["hatch"] == pattern,
                    &format!("expected {pattern}, got {layer}"),
                )?;
                check(
                    if matches!(n, 17 | 24 | 48) {
                        layer["brick"].is_null()
                    } else {
                        layer["brick"] == size
                    },
                    "masonry preset and undo",
                )?;
                check(
                    if matches!(n, 17 | 24 | 48) {
                        layer.get("joints").is_none()
                    } else {
                        layer["mortar"] == true && layer["joints"] == "double"
                    },
                    "masonry joint style",
                )?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let file = std::path::PathBuf::from(dir).join(format!("{name}-{n}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        file,
                    )));
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn brick_mixed_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "brick-mixed.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("brick-mixed {n}");
        match n {
            0..=10 | 14 | 16..=21 | 23..=43 | 45..=47 | 53 => {
                self.brick_english_cycle(ctx, raw, n, FILE)?
            }
            11..=13 => click(ctx, raw, n - 11, "qa-hatch-brick_flemish")?,
            48 => click(ctx, raw, 0, "qa-hatch-brick_bond")?,
            49 => {
                // Scroll one row with precise touchpad deltas. The last row
                // may be clipped even though its upper edge is on screen.
                for _ in 0..6 {
                    raw.events.push(Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0., -7.),
                        modifiers: Modifiers::NONE,
                    });
                }
            }
            50..=52 => click(ctx, raw, n - 50, "qa-hatch-brick_dutch")?,
            55 => key(raw, Key::Z, ctrl),
            57 => key(raw, Key::Y, ctrl),
            59 | 84 => key(raw, Key::S, ctrl),
            60 | 61 | 65 | 68 | 71 | 74 | 79 | 85 => {}
            62 | 86 => self.wall_brick_cycle(ctx, raw, 35, FILE)?,
            63..=64 | 66..=67 | 70 | 72..=73 => self.brick_english_cycle(ctx, raw, n + 20, FILE)?,
            76..=78 => click(ctx, raw, n - 76, "qa-hatch-type")?,
            80..=82 => click(ctx, raw, n - 80, "qa-hatch-brick_flemish")?,
            15 | 22 | 44 | 54 | 56 | 58 | 69 | 75 | 83 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let data: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let layer = &data["scene"]["layers"][0];
                let expected = if matches!(n, 54 | 58 | 69 | 75) {
                    "brick_dutch"
                } else {
                    "brick_flemish"
                };
                eprintln!("mixed {layer}");
                check(layer["hatch"] == expected, "mixed bond selected")?;
                check(
                    if n < 44 {
                        layer.get("joints").is_none()
                    } else {
                        layer["mortar"] == true && layer["joints"] == "double"
                    },
                    "mixed joint style",
                )?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let file = std::path::PathBuf::from(dir).join(format!("brick-mixed-{n}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        file,
                    )));
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn brick_english_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        file: &str,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("brick-english {n}");
        match n {
            0 | 2..=6 => self.wall_brick_cycle(ctx, raw, n, file)?,
            1 => {
                let walls = [
                    (0., 0.06),
                    (0.16, 0.1025),
                    (0.36, 0.215),
                    (0.68, 0.33),
                    (1.11, 0.44),
                    (1.65, 0.67),
                    (2.45, 1.6),
                ];
                let steps =
                    walls.map(|(x, t)| json!({"op":"box","origin":[x,0,0],"size":[t,1.8,1.35]}));
                self.app.replay_recipe(
                    ctx,
                    json!({"version":1,"action":"apply","unit":"m","steps":steps}),
                )?;
            }
            7..=9 => click(ctx, raw, n - 7, "qa-hatch-type")?,
            10
            | 14
            | 18
            | 21
            | 29
            | 33
            | 37..=39
            | 43
            | 48
            | 49
            | 53
            | 58
            | 59
            | 63
            | 66
            | 73
            | 77
            | 80
            | 81
            | 85
            | 88
            | 91
            | 94
            | 99
            | 103
            | 105
            | 107
            | 109
            | 112 => {}
            11..=13 => click(ctx, raw, n - 11, "qa-hatch-brick_auto")?,
            16 => self.app.edit(
                ctx,
                json!({"op":"section_place","point":[0,0.9,0],"normal":[0,-1,0]}),
            ),
            17 => self
                .app
                .edit(ctx, json!({"op":"section_fill","id":2,"pattern":"layers"})),
            19..=20 => self.wall_brick_cycle(ctx, raw, n - 19 + 45, file)?,
            23..=25 => click(ctx, raw, n - 23, "brick-edit")?,
            26..=28 => click(ctx, raw, n - 26, "brick-joints")?,
            30..=32 => click(ctx, raw, n - 30, "brick-joints-2")?,
            34..=36 => click(ctx, raw, n - 34, "brick-mortar")?,
            40..=42 => click(ctx, raw, n - 40, "brick-apply")?,
            45..=47 => click(ctx, raw, n - 45, "qa-hatch-type")?,
            50..=52 => click(ctx, raw, n - 50, "qa-hatch-brick_bond")?,
            55..=57 => click(ctx, raw, n - 55, "qa-hatch-type")?,
            60..=62 => click(ctx, raw, n - 60, "qa-hatch-brick_one_half")?,
            65 => key(raw, Key::Z, ctrl),
            68 => key(raw, Key::Y, ctrl),
            70..=72 => click(ctx, raw, n - 70, "qa-hatch-type")?,
            74..=76 => click(ctx, raw, n - 74, "qa-hatch-brick_cross")?,
            79 | 111 => key(raw, Key::S, ctrl),
            82 | 113 => self.wall_brick_cycle(ctx, raw, 35, file)?,
            83 => self.wall_brick_cycle(ctx, raw, 36, file)?,
            84 => key(raw, Key::Num2, ctrl),
            86..=87 => self.wall_brick_cycle(ctx, raw, n - 86 + 38, file)?,
            90 => self
                .app
                .edit(ctx, json!({"op":"section_enable","id":1,"enabled":true})),
            92..=93 => self.wall_brick_cycle(ctx, raw, n - 92 + 51, file)?,
            96..=98 => click(ctx, raw, n - 96, "qa-hatch-type")?,
            100..=102 => click(ctx, raw, n - 100, "qa-hatch-brick_auto")?,
            106 => key(raw, Key::Z, ctrl),
            110 => key(raw, Key::Y, ctrl),
            15 | 22 | 44 | 54 | 64 | 67 | 69 | 78 | 89 | 95 | 104 | 108 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let data: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let layer = &data["scene"]["layers"][0];
                let expected = match n {
                    15 | 22 | 44 | 104 => "brick_auto",
                    54 | 67 => "brick_bond",
                    64 | 69 => "brick_one_half",
                    _ => "brick_cross",
                };
                eprintln!("english {layer}");
                check(layer["hatch"] == expected, "bond selected")?;
                check(
                    layer.get("joints").is_some() == (n >= 44)
                        && layer.get("mortar").is_some() == (n >= 44),
                    "joint overrides",
                )?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let file = std::path::PathBuf::from(dir).join(format!("brick-english-{n}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        file,
                    )));
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn brick_bonds_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "brick-bonds.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("brick-bonds {n}");
        match n {
            0..=45 => self.brick_joints_cycle(ctx, raw, n, FILE)?,
            46..=48 | 56..=58 | 66..=68 => click(ctx, raw, (n - 46) % 10, "qa-hatch-type")?,
            49 | 53 | 55 | 59 | 63 | 65 | 69 | 73 | 80 | 86 | 91 | 96 | 99 => {}
            50..=52 => click(ctx, raw, n - 50, "qa-hatch-brick_header")?,
            60..=62 => click(ctx, raw, n - 60, "qa-hatch-brick_on_edge")?,
            70..=72 => click(ctx, raw, n - 70, "qa-hatch-brick_rowlock")?,
            75 => key(raw, Key::Z, ctrl),
            77 => key(raw, Key::Y, ctrl),
            79 | 98 => key(raw, Key::S, ctrl),
            81 | 100 => self.wall_brick_cycle(ctx, raw, 35, FILE)?,
            82..=85 => self.wall_brick_cycle(ctx, raw, n - 82 + 36, FILE)?,
            88..=90 => click(ctx, raw, n - 88, "brick-edit")?,
            92 => check(self.app.drafting.modal(), "rowlock size editor")?,
            93..=95 => click(ctx, raw, n - 93, "brick-cancel")?,
            54 | 64 | 74 | 76 | 78 | 87 | 97 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let data: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let layer = &data["scene"]["layers"][0];
                let expected = match n {
                    54 => "brick_header",
                    64 | 76 => "brick_on_edge",
                    _ => "brick_rowlock",
                };
                eprintln!("bond {layer}");
                check(
                    layer["hatch"] == expected
                        && layer["mortar"] == true
                        && layer["joints"] == "double"
                        && layer["brick"] == json!([215., 102.5, 65., 20., 30.]),
                    "bond and joint dimensions",
                )?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let file = std::path::PathBuf::from(dir).join(format!("brick-bonds-{n}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        file,
                    )));
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn brick_scale_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "brick-scale.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name(file);
        let shown = self
            .app
            .drafting
            .brick_overlay(self.app.session.as_deref(), self.app.modeling.revision())
            .is_some();
        eprintln!("brick-scale {n} overlay={shown} error={:?}", self.app.error);
        match n {
            0..=9 | 11..=14 => self.wall_brick_cycle(ctx, raw, n, file)?,
            10 => key(raw, Key::S, ctrl),
            15..=17 | 45..=47 => click(
                ctx,
                raw,
                if n < 45 { n - 15 } else { n - 45 },
                "brick-preview",
            )?,
            18 | 23 | 28 | 33 | 36 | 40 | 44 | 48 | 52 | 54 | 56 | 58 | 60 | 62 | 64 => {}
            20..=22 => click(ctx, raw, n - 20, "brick-preview-15")?,
            25..=27 => click(ctx, raw, n - 25, "brick-preview-75")?,
            30..=32 => click(ctx, raw, n - 30, "brick-preview-20")?,
            35 => key(raw, Key::Escape, Modifiers::NONE),
            37 => check(
                !shown && self.app.drafting.modal(),
                "Esc returned to sizing",
            )?,
            38 | 50 => key(raw, Key::Escape, Modifiers::NONE),
            39 | 51 => check(
                !shown && !self.app.drafting.modal(),
                "cancel cleared overlay",
            )?,
            41..=43 => click(ctx, raw, n - 41, "brick-edit")?,
            49 => {
                check(shown, "second preview")?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            53 | 65 => {
                check(!self.app.dirty, "preview kept saved state")?;
                self.app.run(ctx, Action::CloseProject);
            }
            55 => self.wall_brick_cycle(ctx, raw, 36, file)?,
            57 => self.wall_brick_cycle(ctx, raw, 37, file)?,
            59 => self.wall_brick_cycle(ctx, raw, 38, file)?,
            61 => self.wall_brick_cycle(ctx, raw, 39, file)?,
            19 | 24 | 29 | 34 | 63 => {
                check(
                    shown == (n != 63) && !self.app.dirty,
                    "scale preview is transient",
                )?;
                let saved = fs::read(&path).map_err(|e| e.to_string())?;
                // Match the live camera recorded by Ctrl+S. After reopening,
                // verify the persisted view before applying viewport changes.
                let capture = (n != 63).then(|| self.app.capture_native_view());
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    capture.as_ref(),
                )?;
                let data: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let source: serde_json::Value =
                    serde_json::from_slice(&saved).map_err(|e| e.to_string())?;
                for (key, value) in source["scene"].as_object().unwrap() {
                    if &data["scene"][key] != value {
                        eprintln!("brick-scale mismatch {key}");
                    }
                }
                check(
                    data["scene"] == source["scene"],
                    "preview preserves scene and layer",
                )?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        std::path::PathBuf::from(dir).join(format!("brick-scale-{n}.png")),
                    )));
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn brick_joints_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        file: &str,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("brick-joints {n}");
        match n {
            0..=9 | 11..=14 => self.wall_brick_cycle(ctx, raw, n, file)?,
            15..=20 => number(ctx, raw, n - 15, "brick-bed", "20")?,
            21 | 28 | 32 | 36 | 40 | 45 | 49 | 55 | 59 | 63 | 67 | 71 | 77 | 81 | 85 | 89 | 96
            | 102 | 106 | 110 | 116 | 119 => {}
            22..=27 => number(ctx, raw, n - 22, "brick-head", "30")?,
            29..=31 => click(ctx, raw, n - 29, "brick-joints")?,
            33..=35 => click(ctx, raw, n - 33, "brick-joints-2")?,
            37..=39 => click(ctx, raw, n - 37, "brick-mortar")?,
            42..=44 => click(ctx, raw, n - 42, "brick-apply")?,
            47 | 92 | 112 | 113 => key(raw, Key::Z, ctrl),
            50 => key(raw, Key::Y, ctrl),
            52..=54 => click(ctx, raw, n - 52, "brick-edit")?,
            56..=58 => click(ctx, raw, n - 56, "brick-joints")?,
            60..=62 => click(ctx, raw, n - 60, "brick-joints-3")?,
            64..=66 => click(ctx, raw, n - 64, "brick-apply")?,
            69 | 73 => key(raw, Key::Z, ctrl),
            72 => key(raw, Key::Y, ctrl),
            74..=76 => click(ctx, raw, n - 74, "brick-edit")?,
            78..=80 => click(ctx, raw, n - 78, "brick-joints")?,
            82..=84 => click(ctx, raw, n - 82, "brick-joints-1")?,
            86..=88 => click(ctx, raw, n - 86, "brick-apply")?,
            91 => {}
            94 | 118 => key(raw, Key::S, ctrl),
            95 => {}
            97 | 120 => self.wall_brick_cycle(ctx, raw, 35, file)?,
            98..=101 => self.wall_brick_cycle(ctx, raw, n - 98 + 36, file)?,
            104..=105 => self.wall_brick_cycle(ctx, raw, n - 104 + 42, file)?,
            107..=108 => self.wall_brick_cycle(ctx, raw, n - 107 + 45, file)?,
            109 => {}
            114..=115 => self.wall_brick_cycle(ctx, raw, n - 114 + 51, file)?,
            10 | 41 | 46 | 48 | 51 | 68 | 70 | 90 | 93 | 103 | 111 | 117 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let data: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let layer = &data["scene"]["layers"][0];
                eprintln!("joint layer {layer}");
                let expected = match n {
                    10 | 41 | 48 => serde_json::Value::Null,
                    68 => json!("none"),
                    90 => json!("single"),
                    _ => json!("double"),
                };
                check(
                    layer["hatch"] == "brick" && layer["joints"] == expected,
                    "masonry joint style",
                )?;
                if expected.is_null() {
                    check(
                        layer.get("mortar").is_none() && layer.get("brick").is_none(),
                        "automatic unmodified",
                    )?;
                } else {
                    check(
                        layer["mortar"] == true
                            && layer["brick"] == json!([215., 102.5, 65., 20., 30.]),
                        "keep both joints and mortar",
                    )?;
                }
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let file = std::path::PathBuf::from(dir)
                        .join(format!("{}-{n}.png", file.trim_end_matches(".fm")));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        file,
                    )));
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn wall_brick_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        filename: &str,
    ) -> Result<(), String> {
        let path = self.path.with_file_name(filename);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("wall-brick {n}");
        match n {
            0|36=>{
                if n==0{fs::File::create_new(&path).and_then(|mut f|f.write_all(&Document::default().export_fm())).map_err(|e|e.to_string())?;}
                self.app.open_picked_project(ctx,crate::api::PickedFile{
                    name:filename.into(),bytes:fs::read(&path).map_err(|e|e.to_string())?,path:Some(path)
                });
            }
            1=>self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","unit":"m","steps":[
                {"op":"box","origin":[0,0,0],"size":[2.5,0.22,1.6]},
                {"op":"box","origin":[0,0.38,0],"size":[0.22,1.72,1.6]},
                {"op":"polygon","as":"slant","vertices":[[0.6,0.44],[2.36,1.76],[2.228,1.936],[0.468,0.616]]},
                {"op":"extrude","target":{"ref":"slant"},"height":1.6}
            ]}))?,
            2|37|51=>key(raw,Key::Num1,ctrl),
            3|38|46|52=>{self.app.run(ctx,Action::Parallel);self.app.run(ctx,Action::FitModel);}
            4|39=>self.app.run(ctx,Action::ShowPanel(crate::app::Panel::Layers)),
            5=>self.app.edit(ctx,json!({"op":"section_place","point":[0,0,0.5],"normal":[0,0,1]})),
            6=>self.app.edit(ctx,json!({"op":"section_fill","id":1,"pattern":"layers"})),
            7..=9=>click(ctx,raw,n-7,"qa-layer-brick")?,
            11..=13=>click(ctx,raw,n-11,"brick-edit")?,
            14|21|25|29|34|40|44|47|53|56=>{},
            15..=20=>number(ctx,raw,n-15,"brick-w","65")?,
            22..=24=>click(ctx,raw,n-22,"brick-apply")?,
            27|49|50=>key(raw,Key::Z,ctrl),
            30=>key(raw,Key::Y,ctrl),
            33|55=>key(raw,Key::S,ctrl),
            35|57=>{check(!self.app.dirty,"save wall brick")?;self.app.run(ctx,Action::CloseProject);}
            42=>self.app.edit(ctx,json!({"op":"section_place","point":[0,0.95,0],"normal":[0,-1,0]})),
            43=>self.app.edit(ctx,json!({"op":"section_fill","id":2,"pattern":"layers"})),
            45=>key(raw,Key::Num2,ctrl),
            10|26|28|31|32|41|48|54=>{
                let bytes=self.app.native.as_ref().unwrap().save(self.app.session.as_deref().unwrap(),self.app.modeling.revision().unwrap(),None)?;
                let data:serde_json::Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
                let layer=&data["scene"]["layers"][0];
                check(layer["hatch"]=="brick","wall brick hatch")?;
                let size=if matches!(n,10|28){serde_json::Value::Null}else{json!([215.,65.,65.,10.])};
                check(layer["brick"]==size,"width in history and after reopen")?;
                if let Some(dir)=std::env::var_os("FORMO_QA_SCREENSHOTS"){
                    let file=std::path::PathBuf::from(dir).join(format!("wall-brick-{n}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(file)));
                }
            }
            _=>unreachable!()
        }
        Ok(())
    }

    pub(super) fn brick_size_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let path = self.path.with_file_name("brick-size.fm");
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("brick-size {n}");
        if matches!(n, 25 | 34 | 39 | 79 | 109) {
            check(self.app.drafting.modal(), "brick dialog open")?;
        } else if matches!(n, 30 | 35 | 50 | 84 | 113) {
            check(!self.app.drafting.modal(), "brick dialog closed")?;
        }
        match n {
            0..=10 => self.layer_hatch_cycle(ctx, raw, n, "brick-size.fm")?,
            11..=13 => click(ctx, raw, n - 11, "brick-edit")?,
            36..=38 => click(ctx, raw, n - 36, "brick-edit")?,
            61..=63 => click(ctx, raw, n - 61, "brick-edit")?,
            106..=108 => click(ctx, raw, n - 106, "brick-edit")?,
            14 | 21 | 29 | 46 | 71 | 78 | 97 | 103 | 109 | 114 => {}
            15..=20 => number(ctx, raw, n - 15, "brick-w", "320")?,
            22..=24 => click(ctx, raw, n - 22, "brick-apply")?,
            26..=28 => click(ctx, raw, n - 26, "brick-cancel")?,
            31..=33 => click(ctx, raw, n - 31, "brick-edit")?,
            34 => key(raw, Key::Escape, Modifiers::NONE),
            39..=41 => click(ctx, raw, n - 39, "brick-presets")?,
            43..=45 => click(ctx, raw, n - 43, "brick-preset-1")?,
            47..=49 | 81..=83 => click(
                ctx,
                raw,
                if n <= 49 { n - 47 } else { n - 81 },
                "brick-apply",
            )?,
            51 | 85 => key(raw, Key::Z, ctrl),
            53 | 87 => key(raw, Key::Y, ctrl),
            55..=60 => number(ctx, raw, n - 55, "hatch_x", "45")?,
            65..=70 => number(ctx, raw, n - 65, "brick-bed", "8")?,
            72..=77 => number(ctx, raw, n - 72, "brick-head", "1.2cm")?,
            89..=94 => number(ctx, raw, n - 89, "hatch_angle", "30")?,
            96 | 113 => key(raw, Key::S, ctrl),
            98 | 115 => {
                check(!self.app.dirty, "save brick pattern")?;
                self.app.run(ctx, Action::CloseProject);
            }
            99 => self.app.open_picked_project(
                ctx,
                crate::api::PickedFile {
                    name: "brick-size.fm".into(),
                    bytes: fs::read(&path).map_err(|e| e.to_string())?,
                    path: Some(path),
                },
            ),
            100 => key(raw, Key::Num1, ctrl),
            101 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            102 => self
                .app
                .run(ctx, Action::ShowPanel(crate::app::Panel::Layers)),
            110..=112 => click(ctx, raw, n - 110, "brick-cancel")?,
            25 | 30 | 35 | 42 | 50 | 52 | 54 | 64 | 79 | 80 | 84 | 86 | 88 | 95 | 104 | 105 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let data: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let layers = &data["scene"]["layers"];
                let layer = &layers[0];
                let expected = match n {
                    0..=42 | 52 => serde_json::Value::Null,
                    50 | 54 | 64 | 79 | 80 | 86 => json!([240., 115., 50., 10.]),
                    _ => json!([240., 115., 50., 8., 12.]),
                };
                eprintln!("brick layer {layer}");
                check(
                    layer["hatch"] == "brick" && layer["brick"] == expected,
                    "brick size and joints",
                )?;
                check(
                    layers[1]["hatch"] == "grid" && layers[1].get("brick").is_none(),
                    "separate grid",
                )?;
                if n >= 64 {
                    check(layer["hatch_offset"] == json!([45., 0.]), "keep offsets")?;
                }
                if n >= 95 {
                    check(layer["hatch_angle"] == 30., "keep angle")?;
                }
                if matches!(n, 25 | 30 | 42 | 50 | 79 | 84 | 86 | 88 | 95 | 104)
                    && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
                {
                    let file = std::path::PathBuf::from(dir).join(format!("brick-size-{n}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        file,
                    )));
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn layer_hatch_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        filename: &str,
    ) -> Result<(), String> {
        let path = self.path.with_file_name(filename);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("layer-hatch {n}");
        let (layer_label,ink_label,ground_label)=if self.app.chinese{("图层颜色","排线颜色","排线底色")}else{("Layer color","Hatch ink","Hatch ground")};
        match n {
            0|34|100|150=>{
                if n==0{
                    fs::File::create_new(&path).and_then(|mut f|f.write_all(&Document::default().export_fm())).map_err(|e|e.to_string())?;
                }
                self.app.open_picked_project(ctx,crate::api::PickedFile{
                    name:filename.into(),bytes:fs::read(&path).map_err(|e|e.to_string())?,path:Some(path)
                });
            }
            1=>self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","unit":"m","steps":[
                {"op":"define_layer","name":"Grid"},
                {"op":"set_layer_hatch","name":"Grid","hatch":{"pattern":"grid","scale":2.0}},
                {"op":"polygon","as":"wall","vertices":[[0,0],[2,0],[2,2],[0,2]],"holes":[[[0.5,0.5],[0.5,1.5],[1.5,1.5],[1.5,0.5]]]},
                {"op":"extrude","target":{"ref":"wall"},"height":if filename=="timber-hatch.fm" {3} else {1}},
                {"op":"box","as":"cube","origin":[2.25,0,0],"size":[2,2,1]},
                {"op":"assign_layer","target":{"ref":"cube"},"layer":"Grid"}
            ]}))?,
            2|35|101|151=>key(raw,Key::Num1,ctrl),
            3|36|102|152=>{self.app.run(ctx,Action::Parallel);self.app.run(ctx,Action::FitModel);}
            4|37|103|153=>self.app.run(ctx,Action::ShowPanel(crate::app::Panel::Layers)),
            5=>self.app.edit(ctx,json!({"op":"section_place","point":[0,0,0.5],"normal":[0,0,1]})),
            6=>self.app.edit(ctx,json!({"op":"section_fill","id":1,"pattern":"layers"})),
            32|38|98|104|148|154|174=>{},
            7..=9=>click(ctx,raw,n-7,"qa-layer-brick")?,
            11..=16=>number(ctx,raw,n-11,"hatch_angle","30")?,
            18..=23=>number(ctx,raw,n-18,"hatch_scale","1.5")?,
            25|44|93|127|143|170|171=>key(raw,Key::Z,ctrl),
            27|95|145=>key(raw,Key::Y,ctrl),
            29..=30=>{},
            31|97|147|173=>key(raw,Key::S,ctrl),
            33|99|149|175=>{check(!self.app.dirty,"save hatch")?;self.app.run(ctx,Action::CloseProject);}
            129..=134=>number(ctx,raw,n-129,"hatch_x","115")?,
            136..=141=>number(ctx,raw,n-136,"hatch_y","-2cm")?,
            156..=161=>number(ctx,raw,n-156,"hatch_x","0")?,
            163..=168=>number(ctx,raw,n-163,"hatch_y","0")?,
            135|142|144|146|155|162|169|172=>{
                let bytes=self.app.native.as_ref().unwrap().save(self.app.session.as_deref().unwrap(),self.app.modeling.revision().unwrap(),None)?;
                let data:serde_json::Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
                let layers=&data["scene"]["layers"];
                let l=&layers[0];
                let offset=match n{
                    135|144=>json!([115.,0.]),
                    162=>json!([0.,-20.]),
                    169=>serde_json::Value::Null,
                    _=>json!([115.,-20.])
                };
                eprintln!("offset {:?}",l.get("hatch_offset"));
                check(l["hatch_offset"]==offset && (n!=169||l.get("hatch_offset").is_none()),"signed hatch offset and reset")?;
                check(l["hatch_color"]=="layer" && l["hatch_angle"]==30. && l["hatch_scale"]==1.5 && l["hatch_ground"].is_array(),"offset preserves colors and scale")?;
                check(layers[1].get("hatch_offset").is_none(),"adjacent grid anchored")?;
                if matches!(n,155|169) && let Some(dir)=std::env::var_os("FORMO_QA_SCREENSHOTS"){
                    let file=std::path::PathBuf::from(dir).join(format!("layer-hatch-{n}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(file)));
                }
            }
            46..=57|59..=70|72..=83|106..=117=>{
                let (start,field,hex)=match n{
                    46..=57=>(46,layer_label,"#2080C0"),
                    59..=70=>(59,ink_label,"#962B13"),
                    72..=83=>(72,ground_label,"#FAD0A0"),
                    _=>(106,layer_label,"#801840"),
                };
                let phase=n-start;
                match phase{
                    0..=2=>click(ctx,raw,phase,&format!("qa-swatch-{field}"))?,
                    3=>{},
                    4..=6=>click(ctx,raw,phase-4,"qa-color-hex")?,
                    7=>key(raw,Key::A,ctrl),
                    8=>raw.events.push(Event::Text(hex.into())),
                    _=>click(ctx,raw,phase-9,"qa-color-apply")?,
                }
            }
            85..=91|119..=125=>{
                let (start,field,option)=if n<100{(85,ink_label,1)}else{(119,ground_label,0)};
                let phase=n-start;
                match phase{
                    0..=2=>click(ctx,raw,phase,&format!("qa-source-{field}"))?,
                    3=>{},
                    _=>click(ctx,raw,phase-4,&format!("qa-source-{field}-{option}"))?,
                }
            }
            58|71|84|92|94|96|105|118|126|128=>{
                let bytes=self.app.native.as_ref().unwrap().save(self.app.session.as_deref().unwrap(),self.app.modeling.revision().unwrap(),None)?;
                let data:serde_json::Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
                let layers=&data["scene"]["layers"];
                eprintln!("layer colors {layers}");
                let l=&layers[0];
                let rgb=|v:&serde_json::Value|serde_json::from_value::<[f64;3]>(v.clone()).ok().map(|p|p.map(|x|(x*255.).round() as u8));
                check(layers[1]==json!({"name":"Grid","hatch":"grid","hatch_scale":2.0}),"independent grid")?;
                check(l["hatch"]=="brick" && l["hatch_angle"]==30. && l["hatch_scale"]==1.5,"preserve brick")?;
                check(rgb(&l["color"])==Some(if n<118{[32,128,192]}else{[128,24,64]}),"layer palette")?;
                if n==58{check(l.get("hatch_color").is_none(),"default ink")?;}
                else if matches!(n,71|84|94){check(rgb(&l["hatch_color"])==Some([150,43,19]),"fixed ink")?;}
                else {check(l["hatch_color"]=="layer","linked ink")?;}
                if n<84||n==126{check(l.get("hatch_ground").is_none(),"auto ground")?;}
                else {check(rgb(&l["hatch_ground"])==Some([250,208,160]),"fixed ground")?;}
                if matches!(n,84|105|118|126) && let Some(dir)=std::env::var_os("FORMO_QA_SCREENSHOTS"){
                    let file=std::path::PathBuf::from(dir).join(format!("layer-hatch-{n}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(file)));
                }
            }
            40..=42=>click(ctx,raw,n-40,"qa-layer-clear")?,
            10|17|24|26|28|39|43|45=>{
                let bytes=self.app.native.as_ref().unwrap().save(self.app.session.as_deref().unwrap(),self.app.modeling.revision().unwrap(),None)?;
                let data:serde_json::Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
                let layers=&data["scene"]["layers"];
                eprintln!("hatches {layers}");
                let target=&layers[0];
                check(layers[1]["hatch"]=="grid" && layers[1]["hatch_scale"]==2.,"neighbour layer")?;
                if n==43{
                    check(target.get("hatch").is_none() && target.get("hatch_angle").is_none() && target.get("hatch_scale").is_none(),"clear entire override")?;
                }else{
                    check(target["hatch"]=="brick" && target["hatch_angle"].as_f64().unwrap_or(0.)==if n==10{0.}else{30.}
                        && target["hatch_scale"].as_f64().unwrap_or(1.)==if matches!(n,10|17|26){1.}else{1.5},"hatch fields and history")?;
                }
                if matches!(n,24|39|43) && let Some(dir)=std::env::var_os("FORMO_QA_SCREENSHOTS"){
                    let file=std::path::PathBuf::from(dir).join(format!("layer-hatch-{n}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(file)));
                }
            }
            _=>unreachable!()
        }
        Ok(())
    }

    pub(super) fn pane_fit_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "pane-fit.fm";
        let path = self.path.with_file_name(file);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let cameras = || [1, 0].map(|slot| self.app.lookup_pane(slot).unwrap().camera_pose());
        let keep = egui::Id::new("pane-fit-cameras");
        let previous = || {
            ctx.data(|d| d.get_temp::<[crate::viewport::HomeCamera; 2]>(keep))
                .ok_or("missing pane cameras")
        };
        let edge = [2., 1., 0.];
        let center = [1., 1., 0.];
        eprintln!(
            "pane-fit {n} active={} selected={}",
            self.app.viewport.slot(),
            self.app.selected.len()
        );
        match n {
            0 | 31 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: file.into(),
                        bytes: fs::read(&path).map_err(|e| e.to_string())?,
                        path: Some(path),
                    },
                );
            }
            1 => self
                .app
                .replay_recipe(ctx, json!({"version":1,"action":"apply","unit":"m","steps":[{"op":"rectangle","size":[2,2]}]}))?,
            2 => {
                self.app.read_view_home(json!({"layout":"two"}));
                key(raw, Key::Num1, ctrl);
            }
            3 => {
                self.app.run(ctx, Action::Parallel);
                key(raw, Key::F2, Modifiers::NONE);
            }
            4..=6 => self.pointer(raw, edge, button(n - 4))?,
            7 | 22 => {
                check(
                    self.app.part_selection.as_ref().is_some_and(|p| p.counts() == [0, 1, 0]),
                    "keep just the local edge selected",
                )?;
                key(raw, Key::Z, ctrl | Modifiers::ALT);
            }
            8 => {
                check(cameras().iter().all(|c| c.target == edge), "frame one edge in both panes")?;
                ctx.data_mut(|d| d.insert_temp(keep, cameras()));
            }
            9..=12 | 18..=21 => {
                let (slot, step) = if n < 18 { (0, n - 9) } else { (1, n - 18) };
                let mut pos = self.app.lookup_pane(slot).unwrap().replay_cube_center().ok_or("no cube")?;
                if step >= 2 {
                    pos += egui::vec2(-110., 72.);
                }
                raw.events.push(Event::PointerMoved(pos));
                if step == 1 || step == 3 {
                    raw.events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: step == 1,
                        modifiers: Modifiers::NONE,
                    });
                }
            }
            13 => {
                let [left, right] = cameras();
                let old = previous()?;
                check(
                    self.app.viewport.slot() == 0 && left == old[0] && right != old[1],
                    "rotate only the newly active right pane",
                )?;
                key(raw, Key::F2, Modifiers::NONE);
            }
            14 => {
                check(cameras().iter().all(|c| c.target == center), "frame model from the right pane")?;
                self.app.run(ctx, Action::LockView);
            }
            15 => {
                check(self.app.viewport.locked, "right pane locked")?;
                ctx.data_mut(|d| d.insert_temp(keep, cameras()));
                key(raw, Key::Z, ctrl | Modifiers::ALT);
            }
            16 => check(previous()? == cameras(), "locked active view blocks framing")?,
            17 | 24 | 27 | 29 | 30 | 32 => {}
            23 => {
                let [left, right] = cameras();
                check(
                    self.app.viewport.slot() == 1 && left.target == edge && right == previous()?[1],
                    "leave locked right camera untouched",
                )?;
                key(raw, Key::Num1, ctrl);
            }
            25 => {
                self.app.run(ctx, Action::Parallel);
                key(raw, Key::Z, ctrl | Modifiers::ALT);
            }
            26 => {
                ctx.data_mut(|d| d.insert_temp(keep, cameras()));
                key(raw, Key::S, ctrl);
            }
            39 => {
                check(self.app.dirty && self.app.last_motion().is_some(), "move edge after reopening")?;
                key(raw, Key::Z, ctrl);
            }
            40 => key(raw, Key::Y, ctrl),
            41 => {
                check(
                    self.app.dirty && self.app.lookup_pane(0).unwrap().camera_pose().same_framing(&previous()?[1]),
                    "preserve the locked pane through redo",
                )?;
                key(raw, Key::S, ctrl);
            }
            42 => {}
            28 | 43 => {
                check(!self.app.dirty, "save pane layout")?;
                self.app.run(ctx, Action::CloseProject);
            }
            33 => {
                check(
                    self.app.has_multiple_views() && self.app.lookup_pane(0).is_some_and(|v| v.locked),
                    "reopen two views and the lock",
                )?;
                for (a, b) in cameras().iter().zip(previous()?) {
                    check(a.same_framing(&b), "recover both saved cameras")?;
                }
                self.pointer(raw, edge, None)?;
            }
            34..=35 => self.pointer(raw, edge, button(n - 33))?,
            36 => {
                check(
                    self.app.part_selection.as_ref().is_some_and(|p| p.counts() == [0, 1, 0]),
                    "re-pick local edge in saved view",
                )?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let file = std::path::PathBuf::from(dir).join("pane-fit.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(file)));
                }
                key(raw, Key::M, Modifiers::NONE);
            }
            37 => raw.events.push(Event::Text("125mm,0,0".into())),
            38 => key(raw, Key::Enter, Modifiers::NONE),
            _ => unreachable!(),
        }
        Ok(())
    }

    fn stored_groups(&self) -> Result<serde_json::Value, String> {
        let bytes = self.app.native.as_ref().unwrap().save(
            self.app.session.as_deref().unwrap(),
            self.app.modeling.revision().unwrap(),
            None,
        )?;
        let mut file: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        Ok(file["scene"]["groups"].take())
    }

    pub(super) fn site_trace_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "site-trace.fm";
        let path = self.path.with_file_name(file);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let routes = || -> Result<serde_json::Value, String> {
            let bytes = self.app.native.as_ref().unwrap().save(
                self.app.session.as_deref().unwrap(),
                self.app.modeling.revision().unwrap(),
                None,
            )?;
            let mut fm: serde_json::Value =
                serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            Ok(fm["scene"]["site"]["routes"].take())
        };
        let saved = egui::Id::new("qa-site-route");
        let recall = || ctx.data(|d| d.get_temp::<serde_json::Value>(saved)).ok_or("missing path");
        let a = [0.; 3];
        let b = [2., 0., 0.];
        let c = [2., 1., 0.];
        let moved = [1., -1., 0.];
        let near = |p: &serde_json::Value, expected: [f32; 3]| {
            expected.into_iter().enumerate().all(|(i, v)|
                p[i].as_f64().is_some_and(|x| (x - f64::from(v)).abs() < 1e-5))
        };
        match n {
            0 | 35 | 59 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                self.app.open_picked_project(ctx, crate::api::PickedFile {
                    name: file.into(),
                    bytes: fs::read(&path).map_err(|e| e.to_string())?,
                    path: Some(path),
                });
            }
            1 | 36 => self.app.run(ctx, Action::Standard(crate::viewport::CubeFace::Top)),
            2 | 37 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            3 | 38 => key(raw, Key::Y, Modifiers::NONE),
            4..=6 => {
                check(self.app.tracing_path(), "Y activates path tracing")?;
                self.pointer(raw, a, button(n - 4))?;
                if n == 6 { self.pointer(raw, moved, None)?; }
            }
            7 => self.pointer(raw, b, None)?,
            8 => raw.events.push(Event::Text("2m".into())),
            9 | 13 => key(raw, Key::Enter, Modifiers::NONE),
            10..=12 => {
                self.pointer(raw, c, button(n - 10))?;
                if n == 12 { raw.events.push(Event::PointerGone); }
            }
            14 => {
                let paths = routes()?;
                let points = &paths[0]["points"];
                check(paths[0]["closed"] == false && near(&points[0], a)
                    && near(&points[1], b) && near(&points[2], c), &format!("open path {paths}"))?;
                ctx.data_mut(|d| d.insert_temp(saved, paths));
            }
            15..=16 | 21..=22 => self.pointer(raw, b, button(n - if n < 20 { 15 } else { 21 }))?,
            17 | 23 => self.pointer(raw, moved, None)?,
            18 => key(raw, Key::Escape, Modifiers::NONE),
            19 | 24 => {
                if n == 24 { raw.events.push(Event::PointerGone); }
                self.pointer(raw, moved, Some(false))?;
            }
            20 | 25 => check(routes()? == recall()?, "cancel path drag without history")?,
            26 => {
                self.pointer(raw, b, Some(true))?;
                self.pointer(raw, moved, Some(false))?;
                self.pointer(raw, a, None)?;
            }
            27 | 30 => {
                let paths = routes()?;
                let mut expected = recall()?;
                let node = &paths[0]["points"][1];
                check(near(node, moved), &format!("drop at release {node}"))?;
                expected[0]["points"][1] = node.clone();
                check(paths == expected, "only the original node moved")?;
                if n == 30 {
                    ctx.data_mut(|d| d.insert_temp(saved, paths));
                    key(raw, Key::S, ctrl);
                } else {
                    key(raw, Key::Escape, Modifiers::NONE);
                }
            }
            28 => key(raw, Key::Z, ctrl),
            29 => {
                check(routes()? == recall()?, "undo one node drag")?;
                key(raw, Key::Y, ctrl);
            }
            33 | 57 | 61 => {
                check(!self.app.dirty, "saved trace before close")?;
                self.app.run(ctx, Action::CloseProject);
            }
            39 => check(routes()? == recall()?, "reopen the edited path")?,
            40..=42 | 49..=51 => self.pointer(raw, [-1., 0., 0.], button(n - if n < 43 { 40 } else { 49 }))?,
            43..=45 => self.pointer(raw, [-2., 0., 0.], button(n - 43))?,
            46..=48 => self.pointer(raw, [-1., 1., 0.], button(n - 46))?,
            52 => {
                let paths = routes()?;
                check(paths[0] == recall()?[0] && paths[1]["closed"] == true
                    && paths[1]["points"].as_array().is_some_and(|p| p.len() == 3),
                    "close the next route at its first point")?;
                ctx.data_mut(|d| d.insert_temp(saved, paths));
                key(raw, Key::Escape, Modifiers::NONE);
            }
            53 => key(raw, Key::S, ctrl),
            60 => check(routes()? == recall()?, "preserve both routes")?,
            _ => {}
        }
        Ok(())
    }

    fn stored_view_scene(&self) -> Result<serde_json::Value, String> {
        let bytes = self.app.native.as_ref().unwrap().save(
            self.app.session.as_deref().unwrap(),
            self.app.modeling.revision().unwrap(),
            Some(&self.app.capture_native_view()),
        )?;
        let mut fm: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        Ok(fm["scene"].take())
    }

    pub(super) fn model_file_cycle(
        &mut self, ctx: &Context, raw: &mut RawInput, n: u16, suite: &str,
    ) -> Result<bool, String> {
        let (file, input, legacy) = match suite {
            "model-legacy-paint" => ("model-legacy-paint.fm", "qt-painted.igz",
                Some(include_bytes!("../../../examples/pestanas-prueba.igz").as_slice())),
            "model-legacy" => ("model-legacy.fm", "pestanas-prueba.igz",
                Some(include_bytes!("../../../examples/pestanas-prueba.igz").as_slice())),
            "model-picture" => ("model-picture.fm", "qt-insert-picture.igz",
                Some(include_bytes!("../../formo_core/tests/fixtures/qt-insert-picture.igz").as_slice())),
            _ => ("model-file.fm", "arch-source.fm", None),
        };
        let path = self.path.with_file_name(input);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let id = egui::Id::new(file);
        let recall = |key| ctx.data(|d| d.get_temp::<serde_json::Value>(id.with(key)))
            .ok_or("missing model file snapshot");
        let capture = |name| {
            let output = self.path.with_file_name(name);
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(output)));
        };
        match n {
            0..=3 => self.reference_image_cycle(ctx,raw,n,file)?,
            4 if legacy.is_some() => {
                let mut bytes = legacy.unwrap().to_vec();
                if suite == "model-legacy-paint" {
                    // Keep the historical fixture immutable. Only augment a copy
                    // in the replay's isolated folder with legacy attributes.
                    let mut input: serde_json::Value =
                        serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                    let scene = &mut input["scene"];
                    scene["edges"][0]["soft"] = json!(true);
                    scene["faces"][0]["color"] = json!([1., 0., 0.]);
                    scene["faces"][0]["back"] = json!({"color":[0., 0., 1.]});
                    scene["faces"][1]["color"] = json!([0., 1., 0.]);
                    scene["faces"][1]["back"] = json!(true);
                    bytes = serde_json::to_vec(&input).map_err(|e| e.to_string())?;
                }
                fs::File::create_new(&path).and_then(|mut f|f.write_all(&bytes)).map_err(|e|e.to_string())?;
                ctx.data_mut(|d|d.insert_temp(id.with("original"),bytes));
                if suite=="model-picture" {
                    self.app.run(ctx,Action::Standard(crate::viewport::CubeFace::Front));
                    self.app.run(ctx,Action::FitModel);
                }
            }
            4 => {
                let mut doc = Document::default();
                let mut apply = |steps| {
                    let request = json!({"version":1,"unit":"m","base":doc.status().revision,
                        "action":"apply","steps":steps});
                    let reply = doc.execute_json(formo_core::model::Access::OWNER,request.to_string().as_bytes());
                    check(reply.ok,"prepare isolated model file")?;
                    Ok::<_, String>(json!(reply)["events"][0]["changes"]["created"].clone())
                };
                let ids = apply(json!([
                    {"op":"rectangle","origin":[-0.75,0.25,0.],"size":[0.5,0.5]},
                    {"op":"rectangle","origin":[0.25,0.25,0.],"size":[0.5,0.5]}
                ]))?;
                let roots = apply(json!([{"op":"group_objects","name":"Arch","ids":ids}]))?;
                apply(json!([{"op":"translate","target":{"id":roots[0]},"delta":[0.125,0.,0.25]}]))?;
                let bytes = doc.export_fm();
                fs::File::create_new(&path).and_then(|mut f|f.write_all(&bytes)).map_err(|e|e.to_string())?;
                ctx.data_mut(|d|d.insert_temp(id.with("original"),bytes));
            }
            5 | 15 => {
                if n == 5 && suite=="model-picture" {
                    let before = self.stored_view_scene()?;
                    ctx.data_mut(|d| d.insert_temp(id.with("before"),before));
                }
                check(self.app.enabled(Action::InsertModel,ctx),"insert a model from a file")?;
                self.app.run(ctx,Action::InsertModel);
                ctx.data_mut(|d|d.insert_temp(egui::Id::new("qa-model-file"),
                    egui::DroppedFile {path:Some(path.clone()),..Default::default()}));
            }
            7..=9 | 17..=19 => {
                if n == 7 && legacy.is_none() { capture("file-choice.png"); }
                click(ctx,raw,n-if n<15 {7} else {17},"qa-model-browse")?;
            }
            10 | 20 => {
                if !self.app.model_insert_active() {
                    let elapsed = ctx.data_mut(|d|d.get_temp_mut_or_insert_with(
                        id.with(("wait",n)),std::time::Instant::now).elapsed());
                    check(elapsed.as_secs()<15,"model file not ready")?;
                    return Ok(false);
                }
                self.pointer(raw,[1.,0.,0.],None)?;
            }
            11 => key(raw,Key::Escape,Modifiers::NONE),
            13 => check(!self.app.model_insert_active() && self.stored_view_scene()?==recall("before")?,
                "cancel file insertion without changing the target")?,
            21 => capture(match suite {
                "model-legacy" => "legacy-preview.png",
                "model-legacy-paint" => "legacy-paint-preview.png",
                "model-picture" => "picture-preview.png",
                _ => "file-preview.png",
            }),
            22..=24 => self.pointer(raw,[1.,0.,0.],[None,Some(true),Some(false)][usize::from(n-22)])?,
            26 => {
                let scene = self.stored_view_scene()?;
                let row = &scene["groups"][1];
                check(scene["groups"].as_array().is_some_and(|g|g.len()==2)
                    && json!(self.app.selected)==json!([row["uid"]])
                    && scene["views"]==recall("before")?["views"],"file selection and views")?;
                let child=&row["children"][0];
                match suite {
                    "model-legacy-paint" => {
                        let index = child["proto"].as_u64().ok_or("missing painted prototype")?;
                        let mesh = &scene["protos"][index as usize];
                        let original = ctx.data(|d| d.get_temp::<Vec<u8>>(id.with("original")))
                            .ok_or("missing painted model")?;
                        let mut expected: serde_json::Value =
                            serde_json::from_slice(&original).map_err(|e| e.to_string())?;
                        let faces = &mut expected["scene"]["faces"];
                        faces[0]["mat"] = json!("FORMO #FF0000");
                        faces[0]["back"]["mat"] = json!("FORMO #0000FF");
                        faces[1]["mat"] = json!("FORMO #00FF00");
                        check(row["name"] == "qt-painted" && row["xform"][12] == 1.
                            && mesh["edges"] == expected["scene"]["edges"]
                            && mesh["faces"] == expected["scene"]["faces"],
                            "all original edges, soft flag, loops and both sides of Qt paint")?;
                        capture("legacy-paint-placed.png");
                    }
                    "model-legacy" => {
                        let index=child["proto"].as_u64().ok_or("missing legacy prototype")?;
                        let mesh=&scene["protos"][index as usize];
                        let src:serde_json::Value=serde_json::from_slice(legacy.unwrap()).map_err(|e|e.to_string())?;
                        check(row["name"]=="pestanas-prueba" && row["xform"][12]==1.
                            && mesh["edges"]==src["scene"]["edges"] && mesh["faces"]==src["scene"]["faces"],
                            "all original Qt scene edges and loops")?;
                        capture("legacy-placed.png");
                    }
                    "model-picture" => {
                        check(row["name"]=="qt-insert-picture" && row["xform"][12]==1.
                            && row["children"].as_array().is_some_and(|c|c.len()==1)
                            && child["name"]=="Marker" && child["picture"]["face_me"]==true
                            && child["picture"]["material"]=="Marker (2)"
                            && scene["material_images"][0][1]["pixels"]==json!([128,128]),
                            "retain the manual picture and its embedded checker")?;
                        capture("picture-placed.png");
                    }
                    _ => {
                        check(row["name"]=="Arch" && row["xform"][12]==1.125 && row["xform"][14]==0.25
                            && row["children"].as_array().is_some_and(|c|c.len()==2),
                            "file origin and single-group hierarchy")?;
                        capture("file-placed.png");
                    }
                }
                ctx.data_mut(|d|d.insert_temp(id.with("placed"),scene));
            }
            27 => key(raw,Key::Z,ctrl),
            28 => {
                check(self.stored_view_scene()?==recall("before")?,"undo file insertion")?;
                key(raw,Key::Y,ctrl);
            }
            30 => {
                check(self.stored_view_scene()?==recall("placed")?,"redo file insertion")?;
                key(raw,Key::S,ctrl);
            }
            32 | 38 => self.app.run(ctx,Action::CloseProject),
            34 => self.child_values_cycle(ctx,raw,46,file)?,
            35 if suite=="model-picture" => self.app.run(ctx,Action::FindObject),
            36 => {
                check(self.stored_view_scene()?==recall("placed")?,"file insertion after reopening")?;
                if suite=="model-picture" {
                    raw.events.push(Event::Text("图片".into()));
                }
                let original = ctx.data(|d|d.get_temp::<Vec<u8>>(id.with("original"))).ok_or("original file")?;
                check(fs::read(path).map_err(|e|e.to_string())?==original,"source file remained intact")?;
                if matches!(suite, "model-legacy" | "model-legacy-paint") {
                    self.app.run(ctx,Action::Isometric);
                    self.app.run(ctx,Action::FitModel);
                }
            }
            37 if suite=="model-legacy" => capture("legacy-reopened.png"),
            37 if suite=="model-legacy-paint" => capture("legacy-paint-reopened.png"),
            37 if suite=="model-picture" => {
                let saved = recall("placed")?;
                let outer = &saved["groups"][1];
                let parent = outer["uid"].as_str().ok_or("missing picture parent")?;
                let child = outer["children"][0]["uid"].as_str().ok_or("missing picture")?;
                check(self.app.search=="图片" && !self.app.dirty && self.app.selected.is_empty(),
                    "search pictures without editing or selecting")?;
                for query in [self.app.search.as_str(), "image"] {
                    let rows = self.app.matching_groups(query);
                    check(rows.hits.len()==1 && rows.hits.contains(child)
                        && rows.parents.len()==1 && rows.parents.contains(parent),
                        "find just the picture and retain the outer group path")?;
                }
                capture("picture-filter.png");
            }
            _ => {}
        }
        Ok(true)
    }

    pub(super) fn model_insert_cycle(
        &mut self, ctx: &Context, raw: &mut RawInput, n: u16,
    ) -> Result<(), String> {
        let file = "model-insert.fm";
        let source = "model-origin.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let id = egui::Id::new(file);
        let recall = |key| ctx.data(|d|d.get_temp::<serde_json::Value>(id.with(key)))
            .ok_or("missing model insertion snapshot");
        let capture = |name| {
            let path = self.path.with_file_name(name);
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        match n {
            0 => {
                let doc = Document::with_scale_figure(None,"Engineer".into(),formo_api::TextureImage {
                    pixels: [2,1], metres: [2.,1.], rgba: "/wAA/wAA//8=".into(),
                }, [-0.65,-0.6,0.]).map_err(|e|e.message)?;
                fs::File::create_new(self.path.with_file_name(source))
                    .and_then(|mut f| f.write_all(&doc.export_fm())).map_err(|e|e.to_string())?;
                self.child_values_cycle(ctx,raw,46,source)?;
            }
            1 => self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","unit":"m","steps":[
                {"op":"define_layer","name":"Facade"},
                {"op":"activate_layer","name":"Facade"},
                {"op":"define_material","name":"Inset","rgb":[30,130,160]},
                {"op":"rectangle","as":"east","origin":[0.25,0.25,0.],"size":[0.5,0.5]},
                {"op":"paint","target":{"ref":"east"},"material":"Inset"},
                {"op":"rectangle","origin":[-0.75,0.25,0.],"size":[0.5,0.5]}
            ]}))?,
            2 => key(raw,Key::S,ctrl),
            4 => {
                let model = self.stored_view_scene()?;
                check(!self.app.dirty && model["groups"].as_array().is_some_and(|g|g.len()==3),
                    "source contains figure and two panels")?;
                ctx.data_mut(|d|d.insert_temp(id.with("source"),model));
            }
            5 | 7..=8 => self.reference_image_cycle(ctx,raw,n-5,file)?,
            6 => self.reference_surface(ctx,vec![
                json!({"op":"define_material","name":"Inset","rgb":[175,65,35]})
            ])?,
            9 | 17 => {
                // Keep the empty component catalog visible while placing a project.
                if n == 9 {
                    self.app.run(ctx,Action::ShowPanel(crate::app::Panel::Components));
                }
                check(self.app.enabled(Action::InsertModel,ctx),"insert an open project")?;
                self.app.run(ctx,Action::InsertModel);
            }
            11..=13 | 19..=21 => {
                let key = egui::Id::new(("qa-insert-model",source.to_owned()));
                let pos = ctx.data(|d|d.get_temp::<egui::Pos2>(key)).ok_or("source model choice")?;
                ctx.data_mut(|d|d.insert_temp(egui::Id::new("qa-model-source"),pos));
                if n == 11 { capture("model-list.png"); }
                click(ctx,raw,n-if n<17 {11} else {19},"qa-model-source")?;
            }
            14 | 22 => {
                check(self.app.panel == crate::app::Panel::Components && self.app.inspector_visible(ctx)
                    && self.app.model_insert_active(), "model placement with an empty component catalog")?;
                self.pointer(raw,[1.,0.,0.],None)?;
            }
            15 => key(raw,Key::Escape,Modifiers::NONE),
            16 => check(!self.app.model_insert_active() && self.stored_view_scene()?==recall("before")?,
                "cancel model placement without history")?,
            23 => capture("model-preview.png"),
            24..=26 => self.pointer(raw,[1.,0.,0.],[None,Some(true),Some(false)][usize::from(n-24)])?,
            28 => {
                let scene = self.stored_view_scene()?;
                let row = &scene["groups"][1];
                check(scene["groups"].as_array().is_some_and(|g|g.len()==2)
                    && row["name"]=="model-origin" && row["xform"][12]==1.
                    && row["children"][0]["layer"]=="Facade" && row["children"][1]["layer"]=="Facade"
                    && row["children"][0]["material"]["mat"]=="Inset (2)"
                    && row["children"][0]["material"]["color"]==recall("source")?["groups"][1]["material"]["color"]
                    && scene["materials"][0]==recall("before")?["materials"][0]
                    && scene["materials"][1]["name"]=="Inset (2)"
                    && scene["camera"]["perspective"]==false
                    && scene["camera"]==recall("before")?["camera"]
                    && scene["views"]==recall("before")?["views"]
                    && scene["layers"][1]["name"]=="Facade"
                    && scene["material_images"]==recall("before")?["material_images"]
                    && row["children"].as_array().is_some_and(|c|c.len()==2 && c.iter().all(|r|r.get("picture").is_none()))
                    && json!(self.app.selected)==json!([row["uid"]]), "model is one selected group without template figure")?;
                ctx.data_mut(|d|d.insert_temp(id.with("placed"),scene));
                // Screenshots are rendered after input dispatch. Keep the
                // selected group visible until the next frame.
                capture("model-placed.png");
            }
            29 => key(raw,Key::Z,ctrl),
            30 => {
                check(self.stored_view_scene()?==recall("before")?,"undo model insertion")?;
                key(raw,Key::Y,ctrl);
            }
            32 => {
                check(self.stored_view_scene()?==recall("placed")?,"redo model insertion")?;
                key(raw,Key::S,ctrl);
            }
            34 | 40 => self.app.run(ctx,Action::CloseProject),
            36 | 42 => {
                check(self.stored_view_scene()?==recall("source")? && !self.app.dirty,"source project intact")?;
                if n==36 { self.child_values_cycle(ctx,raw,46,file)?; }
                else { self.app.run(ctx,Action::CloseProject); }
            }
            38 => check(self.stored_view_scene()?==recall("placed")?,"model insertion after FM reopen")?,
            _ => {}
        }
        Ok(())
    }

    pub(super) fn scale_figure_cycle(
        &mut self, ctx: &Context, raw: &mut RawInput, n: u16,
    ) -> Result<bool, String> {
        use crate::viewport::CubeFace;
        let file = "scale-figure.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let saved = egui::Id::new(file);
        let recall = |key| ctx.data(|d|d.get_temp::<serde_json::Value>(saved.with(key)))
            .ok_or("missing scale figure snapshot");
        let capture = |name| {
            let path = self.path.with_file_name(name);
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let button = |i| [None,Some(true),Some(false)][usize::from(i)];
        let ready = |key: &'static str| {
            let id = saved.with(("wait",n));
            let pos = ctx.data(|d| d.get_temp::<egui::Pos2>(egui::Id::new(("qa-figure",key))));
            if let Some(pos) = pos {
                ctx.data_mut(|d|d.insert_temp(egui::Id::new("qa-ready-figure"),pos));
                return Ok(true);
            }
            let elapsed = ctx.data_mut(|d|d.get_temp_mut_or_insert_with(id, std::time::Instant::now).elapsed());
            check(elapsed.as_secs()<15,"scale figures did not load")?;
            Ok::<bool,String>(false)
        };
        match n {
            0..=3 => self.reference_image_cycle(ctx,raw,n,file)?,
            4 => {
                check(self.app.enabled(Action::InsertFigure,ctx),"enable insert figure")?;
                self.app.run(ctx,Action::InsertFigure);
            }
            6 => {
                if !ready("hawking")? { return Ok(false); }
                capture("scale-gallery.png");
            }
            8 => if !ready("ingeniero")? { return Ok(false); },
            9..=11 => click(ctx,raw,n-9,"qa-ready-figure")?,
            13 => {
                check(self.app.reference_image.figure_height()==Some(1.7),"choose engineer at catalogue height")?;
                self.app.run(ctx,Action::Standard(CubeFace::Front));
            }
            14 => {
                self.pointer(raw,[1.,0.,0.],None)?;
                for _ in 0..26 {
                    raw.events.push(Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0., -7.),
                        modifiers: Modifiers::NONE,
                    });
                }
            }
            15 => self.pointer(raw,[1.,0.,0.],None)?,
            16 => {
                check(self.stored_view_scene()?["groups"]==recall("before")?["groups"],"hover cannot place")?;
                capture("scale-preview.png");
            }
            18..=20 => self.pointer(raw,[1.,0.,0.],button(n-18))?,
            22 => {
                let placed = self.stored_view_scene()?;
                let g = &placed["groups"][1];
                check(g["name"]=="Engineer" && g["picture"]["face_me"]==true
                    && g["picture"]["v"][2]==1.7 && json!(self.app.selected)==json!([g["uid"]]),
                    "single-click engineer placement")?;
                ctx.data_mut(|d|d.insert_temp(saved.with("placed"),placed));
                key(raw,Key::Z,ctrl);
            }
            24 => {
                let mut expected=recall("before")?;
                let after= self.stored_view_scene()?;
                for field in ["camera","views"] { expected[field]=after[field].clone(); }
                check(after==expected,"undo figure and pixels")?;
                key(raw,Key::Y,ctrl);
            }
            26 => {
                check(self.stored_view_scene()?==recall("placed")?,"redo figure")?;
                self.app.run(ctx,Action::FitModel);
            }
            28 => {
                let model = self.stored_view_scene()?;
                ctx.data_mut(|d| d.insert_temp(saved.with("saved"),model));
                key(raw,Key::S,ctrl);
            }
            31 | 43 | 59 => key(raw,Key::Comma,ctrl),
            32..=34 | 44..=46 | 60..=62 => click(ctx,raw,n-if n<40 {32} else if n<55 {44} else {60},"qa-figure-tab")?,
            36 | 48 => if !ready("hawking")? { return Ok(false); },
            37..=39 | 49..=51 => click(ctx,raw,n-if n<45 {37} else {49},"qa-ready-figure")?,
            40 => key(raw,Key::Escape,Modifiers::NONE),
            42 => check(!self.app.import_modal() && !self.app.native.as_ref().unwrap().figure().enabled,
                "cancel preference change")?,
            52 => capture("scale-preferences.png"),
            53..=55 | 71..=73 => click(ctx,raw,n-if n<60 {53} else {71},"qa-save-preferences")?,
            56 => {
                check(!self.app.import_modal() && !self.app.dirty
                    && self.stored_view_scene()?==recall("saved")?,"preferences leave current contents alone")?;
                self.app.run(ctx,Action::New);
            }
            58 => {
                let scene = self.stored_view_scene()?;
                let g = &scene["groups"][0];
                check(!self.app.dirty && !self.app.can_undo && !self.app.can_redo && self.app.objects.len()==1
                    && g["name"]=="Stephen" && g["picture"]["v"][2]==1.35,"clean new document with chosen figure")?;
                capture("scale-new.png");
            }
            64 => if !ready("ingeniero")? { return Ok(false); },
            65..=67 => click(ctx,raw,n-65,"qa-ready-figure")?,
            68..=70 => click(ctx,raw,n-68,"qa-figure-enabled")?,
            75 => {
                check(!self.app.native.as_ref().unwrap().figure().enabled && self.app.objects.len()==1,
                    "restore blank default without editing current project")?;
                self.app.run(ctx,Action::CloseProject);
            }
            77 | 82 => {
                check(self.stored_view_scene()?==recall("saved")?,"switch and reopen original figure project")?;
                self.app.run(ctx,Action::CloseProject);
            }
            79 => self.child_values_cycle(ctx,raw,46,file)?,
            84 => self.app.run(ctx,Action::New),
            86 => {
                check(self.app.objects.is_empty() && !self.app.can_undo && !self.app.dirty,
                    "new document blank again")?;
                self.app.run(ctx,Action::CloseProject);
            }
            _ => {}
        }
        Ok(true)
    }

    pub(super) fn face_me_cycle(
        &mut self, ctx: &Context, raw: &mut RawInput, n: u16,
    ) -> Result<(), String> {
        use crate::viewport::CubeFace;
        let file = "face-me.fm";
        let plain = Modifiers::NONE;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let saved = egui::Id::new(file);
        let recall = |key| ctx.data(|d| d.get_temp::<serde_json::Value>(saved.with(key)))
            .ok_or("missing face-me snapshot");
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let pngs = ["face-me-front.png", "face-me-right.png"];
        let at = |side: usize, offset| if side == 0 { [1.5 + offset, 0., 0.5] } else { [1.5, offset, 0.5] };
        for event in &raw.events {
            let Event::Screenshot { image, user_data, .. } = event else { continue };
            let Some(path) = user_data.data.as_ref().and_then(|d| d.downcast_ref::<std::path::PathBuf>()) else { continue };
            let Some(side) = pngs.iter().position(|name| path.ends_with(name)) else { continue };
            for (offset, red) in [(-0.5,true),(0.5,false)] {
                let p = self.app.viewport.replay_position(at(side,offset)).ok_or("figure probe outside viewport")?
                    * ctx.pixels_per_point();
                let color = image[(p.x as usize,p.y as usize)];
                check(if red { color.r() > color.b().saturating_add(80) } else { color.b() > color.r().saturating_add(80) },
                    &format!("figure side {side} offset {offset} color {color:?}"))?;
            }
            ctx.data_mut(|d| d.insert_temp(saved.with(pngs[side]), true));
        }
        match n {
            0..=3 => self.reference_image_cycle(ctx,raw,n,file)?,
            4 | 12 => {
                check(self.app.enabled(Action::ImportFaceMe,ctx),"enable face-me file action")?;
                self.app.test_face_me_image(&super::Workbench::test_stripe_png(),"Tree.png");
            }
            6..=8 | 14..=16 => self.pointer(raw,[1.5,0.,0.],button(n-if n<10 {6} else {14}))?,
            9 => self.pointer(raw,[2.,0.,0.],None)?,
            10 => key(raw,Key::Escape,plain),
            11 => check(!self.app.reference_image.active() && self.stored_view_scene()? == recall("before")?,
                "cancel face-me placement without leaving pixels")?,
            17 => raw.events.push(Event::Text("1000mm".into())),
            18 => key(raw,Key::Enter,plain),
            20 => {
                let model = self.stored_view_scene()?;
                let group = &model["groups"][1];
                check(group["picture"]["face_me"] == true && group["name"] == "Tree"
                    && group["uid"].as_str().is_some_and(|id| self.app.matching_groups("image").hits.contains(id))
                    && !self.app.enabled(Action::Explode,ctx), "new image group in outliner")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("placed"), model));
                key(raw,Key::Z,ctrl);
            }
            22 => {
                check(self.stored_view_scene()? == recall("before")?,"undo figure and texture")?;
                key(raw,Key::Y,ctrl);
            }
            24 => {
                check(self.stored_view_scene()? == recall("placed")?,"redo figure")?;
                key(raw,Key::S,ctrl);
            }
            27 | 70 => {
                check(!self.app.dirty, "save figure")?;
                self.app.run(ctx,Action::CloseProject);
            }
            30 => self.child_values_cycle(ctx,raw,46,file)?,
            32 | 46 => {
                if n == 32 {
                    check(self.stored_view_scene()? == recall("placed")?, "reopen figure and saved view")?;
                }
                self.app.run(ctx,Action::SelectNone);
                self.app.run(ctx,Action::Standard(if n==32 {CubeFace::Front} else {CubeFace::Right}));
                self.app.run(ctx,Action::Parallel);
                self.app.run(ctx,Action::FitModel);
            }
            35 | 49 => {
                let model = self.stored_view_scene()?;
                let mut expected = recall("placed")?;
                for field in ["camera", "views"] { expected[field] = model[field].clone(); }
                check(model == expected && model["camera"]["pitch"] == 0., "view change preserves all model data")?;
                if n == 49 { ctx.data_mut(|d| d.insert_temp(saved.with("right"),model)); }
                let path = self.path.with_file_name(pngs[usize::from(n==49)]);
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
            }
            39..=41 | 53..=55 => self.pointer(raw,at(usize::from(n>50),0.4),button(n-if n>50 {53} else {39}))?,
            43 | 57 => {
                let side = usize::from(n==57);
                check(ctx.data(|d| d.get_temp::<bool>(saved.with(pngs[side]))) == Some(true),
                    "face-me colors read back")?;
                check(json!(self.app.selected)==json!([recall("placed")?["groups"][1]["uid"]]),"pick displayed picture")?;
                if n==57 { key(raw,Key::M,plain); }
            }
            58..=60 => self.pointer(raw,at(1,0.4),button(n-58))?,
            61 => raw.events.push(Event::Text("<0;250mm;0>".into())),
            62 => key(raw,Key::Enter,plain),
            64 => {
                let mut expected = recall("right")?;
                let y = &mut expected["groups"][1]["xform"][13];
                *y = json!(y.as_f64().ok_or("missing origin")? + 0.25);
                check(self.stored_view_scene()?==expected,"move figure only")?;
                key(raw,Key::Z,ctrl);
            }
            66 => {
                check(self.stored_view_scene()?==recall("right")?,"undo moved figure")?;
                key(raw,Key::Y,ctrl);
            }
            68 => key(raw,Key::S,ctrl),
            _ => {}
        }
        Ok(())
    }

    pub(super) fn reference_review_cycle(
        &mut self, ctx: &Context, raw: &mut RawInput, n: u16,
    ) -> Result<(), String> {
        let file = "reference-review.fm";
        if n <= 40 { return self.reference_multi_cycle(ctx,raw,n,file); }
        let saved = egui::Id::new(file);
        let recall = |key| ctx.data(|d| d.get_temp::<serde_json::Value>(saved.with(key)))
            .ok_or("missing reviewed picture snapshot");
        let plain = Modifiers::NONE;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i| [None,Some(true),Some(false)][usize::from(i)];
        let west = [1.,0.875,0.];
        let east = [2.375,0.875,0.];
        let review = |app: &super::Workbench| matches!(
            &app.dialog, Some(crate::app::actions::Dialog::ReviewReference(rows, _))
                if rows.iter().map(|r| r.material.as_str()).eq(["West","East"]));
        match n {
            41 => {
                check(self.app.reference_selection().len()==2,"select both pictures before locking")?;
                let pos = self.app.viewport.replay_position(west).ok_or("picture context position")?;
                raw.events.push(Event::PointerMoved(pos));
                raw.events.extend([true,false].map(|pressed| Event::PointerButton {
                    pos,pressed,button:PointerButton::Secondary,modifiers:plain,
                }));
            }
            43..=45 => click(ctx,raw,n-43,"qa-ref-multi-lock")?,
            47 => {
                let mut expected = recall("before")?;
                for picture in expected["reference_images"].as_array_mut().ok_or("missing pictures")? {
                    picture["locked"] = json!(true);
                }
                check(self.stored_view_scene()?==expected && self.app.reference_selection().is_empty(),
                    "lock only the two selected pictures and drop selection")?;
                key(raw,Key::Z,ctrl);
            }
            49 => check(self.stored_view_scene()?==recall("before")?,"one undo unlocks both pictures")?,
            50 => self.pointer(raw,[0.125,0.55,0.],Some(true))?,
            51 => self.pointer(raw,[2.75,1.25,0.],None)?,
            52 => self.pointer(raw,[2.75,1.25,0.],Some(false))?,
            53 | 62 => key(raw,Key::Delete,plain),
            56 | 94 => {
                check(review(&self.app) && self.stored_view_scene()?==recall("before")?,
                    "review both picture names before editing")?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let path = std::path::PathBuf::from(dir).join(if n==56 {
                        "reference-review-remove.png"
                    } else { "reference-review-explode.png" });
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
                }
            }
            57 => key(raw,Key::Enter,plain),
            59 => {
                check(review(&self.app),"Enter must not implicitly confirm removal")?;
                key(raw,Key::Escape,plain);
            }
            61 => check(self.app.dialog.is_none() && self.app.reference_selection().len()==2
                && self.stored_view_scene()?==recall("before")?,"cancel keeps both placements")?,
            65..=67 => click(ctx,raw,n-65,"qa-ref-remove-confirm")?,
            69 | 73 => {
                let mut expected = recall("before")?;
                expected.as_object_mut().unwrap().remove("reference_images");
                check(self.stored_view_scene()?==expected && self.app.reference_selection().is_empty(),
                    "remove only the two placements and keep tracing and materials")?;
                key(raw,Key::Z,ctrl);
            }
            71 => {
                check(self.stored_view_scene()?==recall("before")?,"one undo restores both placements")?;
                key(raw,Key::Y,ctrl);
            }
            75 => {
                check(self.stored_view_scene()?==recall("before")?,"undo reviewed redo")?;
                key(raw,Key::Space,plain);
            }
            77 => self.pointer(raw,[0.125,0.55,0.],Some(true))?,
            78 => self.pointer(raw,[2.75,1.25,0.],None)?,
            79 => self.pointer(raw,[2.75,1.25,0.],Some(false))?,
            80 => key(raw,Key::G,ctrl | Modifiers::SHIFT),
            86 => {
                check(review(&self.app),"review selected pictures before conversion")?;
                key(raw,Key::Escape,plain);
            }
            88 => {
                check(self.app.reference_selection().len()==2,"reselect both pictures before conversion")?;
                let pos = self.app.viewport.replay_position(west).ok_or("picture context position")?;
                raw.events.push(Event::PointerMoved(pos));
                raw.events.extend([true,false].map(|pressed| Event::PointerButton {
                    pos,pressed,button:PointerButton::Secondary,modifiers:plain,
                }));
            }
            90..=92 => click(ctx,raw,n-90,"qa-ref-multi-explode")?,
            97..=99 => click(ctx,raw,n-97,"qa-ref-explode-confirm")?,
            101 => {
                let model = self.stored_view_scene()?;
                let before = recall("before")?;
                check(model["reference_images"].is_null() && model["material_images"]==before["material_images"]
                    && model["groups"][0]==before["groups"][0] && model["protos"][0]==before["protos"][0]
                    && model["groups"].as_array().is_some_and(|g| g.len()==3)
                    && self.app.selected.len()==2,"separate groups and unchanged tracing")?;
                for (i,name) in [(1usize,"West"),(2,"East")] {
                    let group = &model["groups"][i];
                    let proto = group["children"][0]["proto"].as_u64().ok_or("converted picture mesh")?;
                    let face = &model["protos"][proto as usize]["faces"][0];
                    check(group["name"]==name && self.app.selected.iter().any(|id| group["uid"]==*id)
                        && face["mat"]==name && face["back"]["mat"]==name
                        && face["front_uv"].is_array() && face["front_uv"]==face["back_uv"],
                        "select both textured groups with front and back mapping")?;
                }
                ctx.data_mut(|d| d.insert_temp(saved.with("converted"),model));
                key(raw,Key::Z,ctrl);
            }
            103 => {
                check(self.stored_view_scene()?==recall("before")?,"one undo restores original picture stack")?;
                key(raw,Key::Y,ctrl);
            }
            105 => {
                check(self.stored_view_scene()?==recall("converted")?,"redo both picture conversions")?;
                key(raw,Key::S,ctrl);
            }
            108 | 131 => {
                check(!self.app.dirty,"save reviewed picture project")?;
                self.app.run(ctx,Action::CloseProject);
            }
            111 => self.child_values_cycle(ctx,raw,46,file)?,
            113 => {
                check(self.stored_view_scene()?==recall("converted")?,"reopen both textured groups")?;
                key(raw,Key::Space,plain);
            }
            114..=116 => self.pointer(raw,west,button(n-114))?,
            117 => check(json!(self.app.selected)==json!([recall("converted")?["groups"][1]["uid"]]),"pick west")?,
            118..=120 | 122..=124 => self.pointer(raw,east,button(n-if n<122 {118} else {122}))?,
            121 => {
                check(json!(self.app.selected)==json!([recall("converted")?["groups"][2]["uid"]]),"pick east")?;
                key(raw,Key::M,plain);
            }
            125 => raw.events.push(Event::Text("<0;125mm;0>".into())),
            126 => key(raw,Key::Enter,plain),
            128 => {
                let mut expected = recall("converted")?;
                let y = expected["groups"][2]["xform"][13].as_f64().ok_or("east y")?;
                expected["groups"][2]["xform"][13] = json!(y+0.125);
                check(self.stored_view_scene()?==expected,"move only east after reopening")?;
                key(raw,Key::S,ctrl);
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn reference_multi_cycle(
        &mut self, ctx: &Context, raw: &mut RawInput, n: u16, file: &'static str,
    ) -> Result<(), String> {
        let saved = egui::Id::new(file);
        let recall = |key| ctx.data(|d| d.get_temp::<serde_json::Value>(saved.with(key)))
            .ok_or("missing multiple picture snapshot");
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let plain = Modifiers::NONE;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let west = [1., 0.875, 0.];
        let east = [2.375, 0.875, 0.];
        let shot = "reference-multi-preview.png";
        let capture = |name: &str| {
            if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                let path = std::path::PathBuf::from(dir).join(name);
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
            }
        };
        for event in &raw.events {
            let Event::Screenshot { image, user_data, .. } = event else { continue };
            let Some(path) = user_data.data.as_ref().and_then(|v| v.downcast_ref::<std::path::PathBuf>()) else { continue };
            let Some(name) = path.file_name().and_then(|v| v.to_str()) else { continue };
            if matches!(name, "reference-multi-scale.png" | "reference-multi-turn.png") {
                let turned = name=="reference-multi-turn.png";
                for x in [0.625,1.3125] {
                    let point = if turned { [3.-x,1.125,0.] } else { [x,0.875,0.] };
                    let p = self.app.viewport.replay_position(point).ok_or("shared preview pixel")? * ctx.pixels_per_point();
                    let (u,v) = (p.x as usize,p.y as usize);
                    check(u < image.size[0] && v < image.size[1],"shared preview outside frame")?;
                    let c = image[(u,v)];
                    check(c.b()>c.r().saturating_add(60),&format!("{name} at {point:?} expected blue, got {c:?}"))?;
                }
                ctx.data_mut(|d| d.insert_temp(saved.with(name),true));
                continue;
            }
            if !path.ends_with(shot) { continue; }
            for x in [west[0],east[0]] {
                for (y,blue) in [(1.25,true),(0.75,false)] {
                    let p = self.app.viewport.replay_position([x,y,0.]).ok_or("picture preview pixel")? * ctx.pixels_per_point();
                    let (u,v) = (p.x as usize,p.y as usize);
                    check(u < image.size[0] && v < image.size[1], "preview pixel outside frame")?;
                    let c = image[(u,v)];
                    check((c.b() > c.r().saturating_add(60)) == blue,
                        &format!("moving both images at {x},{y}: {c:?}"))?;
                }
            }
            ctx.data_mut(|d| d.insert_temp(saved.with(shot),true));
        }
        match n {
            0 => self.child_values_cycle(ctx,raw,0,file)?,
            1 => self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","unit":"m",
                "steps":[{"op":"rectangle","size":[3,0.5]}]}))?,
            3 | 23 | 90 => {
                self.app.run(ctx,Action::Standard(crate::viewport::CubeFace::Top));
                self.app.run(ctx,Action::Parallel);
                self.app.run(ctx,Action::FitModel);
                key(raw,Key::Space,plain);
            }
            4 | 13 => self.app.test_reference_image(&super::Workbench::test_stripe_png(),
                if n==4 { "West.png" } else { "East.png" }),
            6..=8 | 15..=17 => self.pointer(raw, [if n<10 {0.25} else {1.625},0.625,0.],button(n-if n<10 {6} else {15}))?,
            9..=11 | 18..=20 => self.pointer(raw, [if n<15 {1.25} else {2.625},1.125,0.],button(n-if n<15 {9} else {18}))?,
            25 => {
                let before = self.stored_view_scene()?;
                check(before["reference_images"][0]["material"]=="West" && before["reference_images"][1]["material"]=="East",
                    "place both pictures with pointer input")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("before"),before));
            }
            26..=28 | 44..=46 | 63..=65 => {
                let start = if n<30 {26} else if n<50 {44} else {63};
                self.pointer(raw,west,button(n-start))?;
            }
            29..=31 | 33..=35 | 37..=39 => {
                let mods = if n<33 {ctrl} else if n<37 {ctrl | Modifiers::SHIFT} else {Modifiers::SHIFT};
                let pos = self.app.viewport.replay_position(east).ok_or("second picture")?;
                raw.modifiers = mods;
                raw.events.push(Event::PointerMoved(pos));
                if let Some(pressed) = button((n-29)%4) {
                    raw.events.push(Event::PointerButton { pos,pressed,button:PointerButton::Primary,modifiers:mods });
                }
            }
            32 | 36 | 40 => check(self.app.reference_selection().len()==if n==36 {1} else {2},
                &format!("picture selection modifiers at {n}"))?,
            41 | 61 => {
                check(self.app.enabled(Action::Delete,ctx) && self.app.reference_selection().len()==2,
                    "a pair supports explicit review")?;
                key(raw,Key::M,plain);
            }
            47..=54 => {
                self.pointer(raw,[1.,1.125,0.],None)?;
                check(self.stored_view_scene()?==recall("before")?,"picture preview outside history")?;
                if n==49 { capture(shot); }
            }
            55 => {
                check(ctx.data(|d| d.get_temp::<bool>(saved.with(shot)))==Some(true),"both raster previews verified")?;
                key(raw,Key::Escape,plain);
            }
            56 => {
                check(self.stored_view_scene()?==recall("before")?, "cancel multi move")?;
                key(raw,Key::Space,plain);
            }
            57 => key(raw,Key::Escape,plain),
            58 => self.pointer(raw,[0.125,0.55,0.],Some(true))?,
            59 => self.pointer(raw,[2.75,1.25,0.],None)?,
            60 => self.pointer(raw,[2.75,1.25,0.],Some(false))?,
            66 => raw.events.push(Event::Text("<0;125mm;0>".into())),
            67 => key(raw,Key::Enter,plain),
            69 => {
                let moved = self.stored_view_scene()?;
                let mut expected = recall("before")?;
                for i in [0,1] {
                    let y = expected["reference_images"][i]["origin"][1].as_f64().ok_or("reference origin")?;
                    expected["reference_images"][i]["origin"][1] = json!(y + 0.125);
                }
                check(moved==expected,"move both pictures by the same typed distance")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("moved"),moved));
                key(raw,Key::Z,ctrl);
            }
            71 => {
                check(self.stored_view_scene()?==recall("before")?,"one undo restores both pictures")?;
                key(raw,Key::Y,ctrl);
            }
            73 => {
                check(self.stored_view_scene()?==recall("moved")?,"redo both pictures")?;
                key(raw,Key::Space,plain);
            }
            74 => self.pointer(raw,[2.25,1.125,0.],Some(true))?,
            75 => self.pointer(raw,[0.625,0.875,0.],None)?,
            76 => self.pointer(raw,[0.625,0.875,0.],Some(false))?,
            77 => {
                check(self.app.reference_selection().len()==2,"crossing selects both partially covered pictures")?;
                key(raw,Key::G,plain);
            }
            79 => raw.events.push(Event::Text("Elevations".into())),
            80 => key(raw,Key::Enter,plain),
            82 => {
                let model = self.stored_view_scene()?;
                let group = &model["groups"][1];
                check(group["name"]=="Elevations" && group["component"]==true
                    && group["pictures"][0]["material"]=="West" && group["pictures"][1]["material"]=="East"
                    && model["reference_images"].is_null(),"group selected pictures into one definition")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("grouped"),model));
                key(raw,Key::S,ctrl);
            }
            85 | 149 => {
                check(!self.app.dirty,"saved multiple picture project")?;
                self.app.run(ctx,Action::CloseProject);
            }
            88 => self.child_values_cycle(ctx,raw,46,file)?,
            89 => check(self.stored_view_scene()?==recall("grouped")?,"reopen picture component")?,
            91..=93 | 96..=98 => self.pointer(raw, [if n<95 {1.} else {2.375},1.,0.],button(n-if n<95 {91} else {96}))?,
            94 | 99 => {
                check(json!(self.app.selected)==json!([recall("grouped")?["groups"][1]["uid"]]),
                    "both images select the same owner")?;
                if n==94 { key(raw,Key::Escape,plain); } else { key(raw,Key::G,ctrl | Modifiers::SHIFT); }
            }
            101 => {
                let model = self.stored_view_scene()?;
                let moved = recall("moved")?;
                check(model["reference_images"]==moved["reference_images"] && model["groups"]==moved["groups"]
                    && model["material_images"]==moved["material_images"] && self.app.reference_selection().len()==2,
                    "release the two pictures and restore selection")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("released"),model));
                key(raw,Key::S,plain);
            }
            103..=105 => self.pointer(raw,[2.625,1.,0.],button(n-103))?,
            106..=111 => {
                self.pointer(raw,[1.4375,1.,0.],None)?;
                if n==108 { capture("reference-multi-scale.png"); }
            }
            112 => {
                check(self.stored_view_scene()?==recall("released")?,"scale preview must stay outside history")?;
                raw.events.push(Event::Text("0.75".into()));
            }
            113 | 116 | 135 => key(raw,Key::Enter,plain),
            115 => {
                check(self.stored_view_scene()?["reference_images"][0]["u"][0]==0.75,"first multi-scale factor")?;
                raw.events.push(Event::Text("0.5".into()));
            }
            118 => {
                let scaled = self.stored_view_scene()?;
                let mut expected = recall("released")?;
                let fixed = expected["reference_images"][0]["origin"][0].as_f64().ok_or("original fixed grip")?;
                for row in expected["reference_images"].as_array_mut().ok_or("released pictures")? {
                    let x = row["origin"][0].as_f64().ok_or("picture x")?;
                    row["origin"][0] = json!(fixed+(x-fixed)*0.5);
                    row["u"][0] = json!(row["u"][0].as_f64().ok_or("width")?*0.5);
                }
                check(scaled==expected && self.app.reference_selection().len()==2,
                    "retype relative to the shared original bounds")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("scaled"),scaled));
                key(raw,Key::Q,plain);
            }
            119 => key(raw,Key::ArrowUp,plain),
            120..=122 => self.pointer(raw,[1.5,1.,0.],button(n-120))?,
            123..=125 => self.pointer(raw,[2.5,1.,0.],button(n-123))?,
            126..=133 => {
                self.pointer(raw,[0.5,1.,0.],None)?;
                if n==129 { capture("reference-multi-turn.png"); }
            }
            134 => {
                check(self.stored_view_scene()?==recall("scaled")?,"rotation preview changed the drawing")?;
                let crate::app::Gesture::Rotate { center, .. } = &self.app.gesture else { return Err("missing picture pivot".into()) };
                let [x,y,z] = center.position;
                check((x-1.5).abs()<1e-6 && (y-1.).abs()<1e-6 && z.abs()<1e-6,"shared world pivot")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("pivot"),[x,y]));
                raw.events.push(Event::Text("+180°".into()));
            }
            137 => {
                let mut expected = recall("scaled")?;
                let pivot = ctx.data(|d| d.get_temp::<[f64;2]>(saved.with("pivot"))).ok_or("missing shared pivot")?;
                for row in expected["reference_images"].as_array_mut().ok_or("scaled pictures")? {
                    for (i,total) in pivot.map(|v| 2.*v).into_iter().enumerate() {
                        row["origin"][i] = json!(total-row["origin"][i].as_f64().ok_or("origin")?);
                        for axis in ["u","v"] {
                            row[axis][i] = json!(-row[axis][i].as_f64().ok_or("axis")?);
                        }
                    }
                }
                check(self.stored_view_scene()?==expected,"turn both images around one picked pivot")?;
                for name in ["reference-multi-scale.png","reference-multi-turn.png"] {
                    check(ctx.data(|d| d.get_temp::<bool>(saved.with(name)))==Some(true),name)?;
                }
                key(raw,Key::Z,ctrl);
            }
            139 => {
                check(self.stored_view_scene()?==recall("scaled")?,"one undo reverses the turn")?;
                key(raw,Key::Z,ctrl);
            }
            141 => {
                check(self.stored_view_scene()?==recall("released")?,"one undo reverses both scale entries")?;
                key(raw,Key::Z,ctrl);
            }
            144 => {
                check(self.stored_view_scene()?["groups"]==recall("grouped")?["groups"],"undo group release")?;
                key(raw,Key::S,ctrl);
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn reference_group_cycle(
        &mut self, ctx: &Context, raw: &mut RawInput, n: u16,
    ) -> Result<(), String> {
        use crate::viewport::CubeFace;
        let file = "reference-group.fm";
        if n < 60 { return self.reference_image_cycle(ctx, raw, n, file); }
        let saved = egui::Id::new(file);
        let recall = |key| ctx.data(|d| d.get_temp::<serde_json::Value>(saved.with(key)))
            .ok_or("missing picture group snapshot");
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let plain = Modifiers::NONE;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let exposed = [2.25, 0.25, 0.];
        let shot = "reference-group-selected.png";
        let wire = "reference-group-wire.png";
        for event in &raw.events {
            let Event::Screenshot { image, user_data, .. } = event else { continue };
            let Some(path) = user_data.data.as_ref().and_then(|v| v.downcast_ref::<std::path::PathBuf>()) else { continue };
            let Some(shot) = [shot, wire].into_iter().find(|name| path.ends_with(name)) else { continue };
            let p = self.app.viewport.replay_position(exposed).ok_or("group pixel")? * ctx.pixels_per_point();
            let (x, y) = (p.x as usize, p.y as usize);
            check(x < image.size[0] && y < image.size[1], "group pixel outside frame")?;
            let pixel = image[(x, y)];
            check(pixel.b() > pixel.r().saturating_add(60), "blue stripe after reopening picture component")?;
            ctx.data_mut(|d| d.insert_temp(saved.with(shot), true));
        }
        match n {
            60 => {
                self.app.run(ctx, Action::Standard(CubeFace::Top));
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
                key(raw, Key::Space, plain);
            }
            61..=63 | 70..=72 | 90..=92 | 99..=101 => {
                let start = if n < 70 { 61 } else if n < 90 { 70 } else if n < 99 { 90 } else { 99 };
                self.pointer(raw, exposed, button(n - start))?;
            }
            64 => key(raw, Key::G, ctrl),
            66 | 79 => {
                let model = self.stored_view_scene()?;
                let before = recall("painted")?;
                let group = &model["groups"][1];
                check(model["reference_images"].is_null() && model["material_images"] == before["material_images"]
                    && model["groups"][0] == before["groups"][0] && model["protos"][0] == before["protos"][0]
                    && model["protos"][1] == json!({"edges":[], "faces":[]})
                    && group["picture"]["material"] == "Survey" && group["component"] == (n == 79)
                    && group["name"] == if n == 79 { "Facade" } else { "Survey" }
                    && json!(self.app.selected) == json!([group["uid"]]), "group one picture without making faces")?;
                if n == 79 { ctx.data_mut(|d| d.insert_temp(saved.with("grouped"), model)); }
                key(raw, Key::Z, ctrl);
            }
            68 | 81 => {
                check(self.stored_view_scene()? == recall("painted")?, "undo picture grouping")?;
                if n == 81 { key(raw, Key::Y, ctrl); }
            }
            73 => key(raw, Key::G, plain),
            75 => {
                check(self.app.dialog.is_some(), "name the picture component")?;
                raw.events.push(Event::Text("Facade".into()));
            }
            77 | 103 => key(raw, Key::Enter, plain),
            83 => {
                check(self.stored_view_scene()? == recall("grouped")?, "redo picture component")?;
                key(raw, Key::S, ctrl);
            }
            120 => self.app.edit(ctx, json!({"op":"style_apply","collection":"builtin","name":"Wireframe"})),
            123 => {
                check(self.app.viewport.face_mode() == formo_api::FaceMode::Wireframe, "wireframe mode")?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let path = std::path::PathBuf::from(dir).join(wire);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
                }
            }
            128 => {
                check(ctx.data(|d| d.get_temp::<bool>(saved.with(wire))) == Some(true), "picture in wireframe")?;
                key(raw, Key::Z, ctrl);
            }
            130 => key(raw, Key::S, ctrl),
            86 | 133 => {
                check(!self.app.dirty, "picture component saved")?;
                self.app.run(ctx, Action::CloseProject);
            }
            88 => self.child_values_cycle(ctx, raw, 46, file)?,
            89 => key(raw, Key::Space, plain),
            93 => {
                let grouped = recall("grouped")?;
                check(self.stored_view_scene()? == grouped && json!(self.app.selected) == json!([grouped["groups"][1]["uid"]])
                    && self.app.current_reference().is_none() && self.app.part_selection.is_none(), "pick reopened picture instance")?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let path = std::path::PathBuf::from(dir).join(shot);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
                }
            }
            98 => {
                check(ctx.data(|d| d.get_temp::<bool>(saved.with(shot))) == Some(true), "picture component screenshot")?;
                key(raw, Key::M, plain);
            }
            102 => raw.events.push(Event::Text("<0;125mm;0>".into())),
            105 => {
                let model = self.stored_view_scene()?;
                let old = recall("grouped")?;
                check(model["groups"][1]["xform"][13] == json!(0.125) && model["groups"][0] == old["groups"][0]
                    && model["protos"] == old["protos"], "move only picture instance")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("moved"), model));
                key(raw, Key::Space, plain);
            }
            106..=108 => self.pointer(raw, [2.25, 0.375, 0.], button(n - 106))?,
            109 => key(raw, Key::G, ctrl | Modifiers::SHIFT),
            111 | 115 => {
                let mut expected = recall("painted")?;
                expected["reference_images"][0]["origin"] = json!([1.5, 0.125, 0.]);
                check(self.stored_view_scene()? == expected, "group releases one loose picture at its moved origin")?;
                if n == 111 { check(self.app.current_reference().is_some(), "released picture selected")?; }
                key(raw, Key::Z, ctrl);
            }
            113 | 117 => {
                check(self.stored_view_scene()? == recall("moved")?, "undo release restores the component")?;
                key(raw, if n == 113 { Key::Y } else { Key::S }, ctrl);
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn reference_remove_cycle(
        &mut self, ctx: &Context, raw: &mut RawInput, n: u16,
    ) -> Result<(), String> {
        let file = "reference-remove.fm";
        if n < 60 { return self.reference_image_cycle(ctx,raw,n,file); }
        let saved = egui::Id::new(file);
        let recall = |key| ctx.data(|d| d.get_temp::<serde_json::Value>(saved.with(key)))
            .ok_or("missing image removal snapshot");
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let plain = Modifiers::NONE;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let exposed = [2.25,0.25,0.];
        match n {
            60 => {
                self.app.run(ctx,Action::Standard(crate::viewport::CubeFace::Top));
                self.app.run(ctx,Action::Parallel);
                self.app.run(ctx,Action::FitModel);
                key(raw,Key::Space,plain);
            }
            61..=63 | 122..=124 => self.pointer(raw,exposed,button(n-if n<70 {61} else {122}))?,
            64 => {
                check(self.app.current_reference().is_some() && self.app.enabled(Action::Delete,ctx),
                    "Delete available on selected image")?;
                key(raw,Key::Delete,plain);
            }
            66 => {
                check(self.app.dialog.is_some(),"review before deleting the selected image")?;
                key(raw,Key::Escape,plain);
            }
            68 => check(self.app.dialog.is_none() && self.app.current_reference().is_some()
                && self.stored_view_scene()?==recall("painted")?,"escape keeps reference and selection")?,
            69 | 83 | 94 => {
                let at = if n==94 {[1.75,0.25,0.]} else {exposed};
                let pos = self.app.viewport.replay_position(at).ok_or("image removal menu")?;
                raw.events.push(Event::PointerMoved(pos));
                raw.events.extend([true,false].map(|pressed| Event::PointerButton {
                    pos,pressed,button:PointerButton::Secondary,modifiers:plain,
                }));
            }
            71..=73 => click(ctx,raw,n-71,"qa-ref-remove")?,
            76..=78 => click(ctx,raw,n-76,"qa-ref-remove-confirm")?,
            80 => {
                let mut expected = recall("painted")?;
                expected.as_object_mut().unwrap().remove("reference_images");
                check(self.stored_view_scene()?==expected && self.app.current_reference().is_none(),
                    "only the reviewed placement changes")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("removed"),expected));
                key(raw,Key::Z,ctrl);
            }
            81 => check(self.stored_view_scene()?==recall("painted")?,"undo image removal")?,
            85..=87 => click(ctx,raw,n-85,"qa-ref-lock")?,
            89 => {
                let mut expected = recall("painted")?;
                expected["reference_images"][0]["locked"] = json!(true);
                check(self.stored_view_scene()?==expected && self.app.current_reference().is_none(),
                    "lock image before explicit removal")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("locked"),expected));
            }
            96..=98 => click(ctx,raw,n-96,"qa-ref-locked-remove")?,
            101 => {
                check(self.app.dialog.is_some() && self.app.part_selection.is_some()
                    && self.stored_view_scene()?==recall("locked")?,"underlying selection is separate from locked image review")?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let path = std::path::PathBuf::from(dir).join("reference-remove-confirm.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
                }
            }
            104..=106 => click(ctx,raw,n-104,"qa-ref-locked-remove-confirm")?,
            108 => {
                check(self.app.part_selection.is_some() && self.stored_view_scene()?==recall("removed")?,
                    "remove locked placement without changing the face or promoting its selection")?;
                key(raw,Key::Z,ctrl);
            }
            109 => {
                check(self.stored_view_scene()?==recall("locked")?,"one undo restores locked placement")?;
                key(raw,Key::Y,ctrl);
            }
            110 => {
                check(self.stored_view_scene()?==recall("removed")?,"redo confirmed removal")?;
                key(raw,Key::S,ctrl);
            }
            113 | 132 => {
                check(!self.app.dirty,"saved without placement")?;
                self.app.run(ctx,Action::CloseProject);
            }
            116 => self.child_values_cycle(ctx,raw,46,file)?,
            118 => {
                check(self.stored_view_scene()?==recall("removed")?,"reopen without placement, original texture survives")?;
                key(raw,Key::Space,plain);
            }
            125 => {
                check(self.app.current_reference().is_none() && self.app.selected.is_empty(),"no stale image hit")?;
                key(raw,Key::B,plain);
            }
            127..=129 => click(ctx,raw,n-127,"qa-paint-sample")?,
            130 => {
                check(self.app.paint_sample_armed,"sample remaining textured face")?;
                let pos = self.app.viewport.replay_position([0.5,0.5,0.]).ok_or("painted face")?;
                raw.events.push(Event::PointerMoved(pos));
                raw.events.extend([true,false].map(|pressed| Event::PointerButton {
                    pos,pressed,button:PointerButton::Primary,modifiers:plain,
                }));
            }
            131 => check(self.app.paint_material.as_deref()==Some("Survey")
                && !self.app.paint_sample_armed && self.stored_view_scene()?==recall("removed")?,
                "original material still samples after removing image and reopening")?,
            _ => {}
        }
        Ok(())
    }

    pub(super) fn reference_explode_cycle(
        &mut self, ctx: &Context, raw: &mut RawInput, n: u16,
    ) -> Result<(), String> {
        use crate::viewport::CubeFace;
        let file = "reference-explode.fm";
        if n < 60 { return self.reference_image_cycle(ctx,raw,n,file); }
        let saved = egui::Id::new(file);
        let recall = |key| ctx.data(|d| d.get_temp::<serde_json::Value>(saved.with(key)))
            .ok_or("missing image conversion snapshot");
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let plain = Modifiers::NONE;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let exposed = [2.25,0.25,0.];
        let front = "reference-explode-front.png";
        let back = "reference-explode-back.png";
        for event in &raw.events {
            let Event::Screenshot { image, user_data, .. } = event else { continue };
            let Some(path) = user_data.data.as_ref().and_then(|v| v.downcast_ref::<std::path::PathBuf>()) else { continue };
            let Some(side) = [front, back].into_iter().find(|side| path.ends_with(side)) else { continue };
            let p = self.app.viewport.replay_position(exposed).ok_or("group pixel position")? * ctx.pixels_per_point();
            let (x,y) = (p.x as usize,p.y as usize);
            check(x < image.size[0] && y < image.size[1],"group pixel outside frame")?;
            let c = image[(x,y)];
            check(c.b() > c.r().saturating_add(60),&format!("exposed blue stripe on {side} {c:?}"))?;
            ctx.data_mut(|d| d.insert_temp(saved.with(side),true));
        }
        match n {
            60 => {
                self.app.run(ctx,Action::Standard(CubeFace::Top));
                self.app.run(ctx,Action::Parallel);
                self.app.run(ctx,Action::FitModel);
                key(raw,Key::Space,plain);
            }
            62 | 72 => {
                let pos = self.app.viewport.replay_position(exposed).ok_or("image menu")?;
                raw.events.push(Event::PointerMoved(pos));
                raw.events.extend([true,false].map(|pressed| Event::PointerButton {
                    pos,pressed,button:PointerButton::Secondary,modifiers:plain,
                }));
            }
            64..=66 | 74..=76 => click(ctx,raw,n-if n<70 {64} else {74},"qa-ref-explode")?,
            69 => {
                check(self.app.dialog.is_some(),"explicit picture replacement confirmation")?;
                key(raw,Key::Escape,plain);
            }
            71 => check(self.app.dialog.is_none() && self.app.current_reference().is_some()
                && self.stored_view_scene()? == recall("painted")?,"cancel picture replacement")?,
            79..=81 => {
                check(self.app.dialog.is_some(), &format!("picture confirmation at {n}"))?;
                click(ctx,raw,n-79,"qa-ref-explode-confirm")?;
            }
            83 => {
                let model = self.stored_view_scene()?;
                let before = recall("painted")?;
                let group = &model["groups"][1];
                let proto = group["children"][0]["proto"].as_u64().ok_or("picture mesh definition")?;
                let mesh = &model["protos"][proto as usize];
                let face = &mesh["faces"][0];
                check(model["reference_images"].is_null() && model["material_images"] == before["material_images"]
                    && model["groups"][0] == before["groups"][0] && model["protos"][0] == before["protos"][0]
                    && group["children"].as_array().is_some_and(|v| v.len()==1) && group["name"] == "Survey"
                    && mesh["faces"].as_array().is_some_and(|v| v.len()==1)
                    && face["mat"] == "Survey" && face["back"]["mat"] == "Survey"
                    && face["front_uv"].is_array() && face["front_uv"] == face["back_uv"],
                    "single independent group with the original image on both sides")?;
                check(self.app.current_reference().is_none() && self.app.part_selection.is_none()
                    && json!(self.app.selected) == json!([group["uid"]]),"select the new group")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("converted"),model));
                key(raw,Key::Z,ctrl);
            }
            84 => {
                check(self.stored_view_scene()?==recall("painted")?,"undo picture conversion")?;
                key(raw,Key::Y,ctrl);
            }
            85 => {
                check(self.stored_view_scene()?==recall("converted")?,"redo picture conversion")?;
                key(raw,Key::S,ctrl);
            }
            88 | 119 => {
                check(!self.app.dirty,"saved picture group")?;
                self.app.run(ctx,Action::CloseProject);
            }
            91 => self.child_values_cycle(ctx,raw,46,file)?,
            93 => {
                check(self.stored_view_scene()?==recall("converted")?,"reopen picture group")?;
                key(raw,Key::Space,plain);
            }
            95 | 101 => {
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let path = std::path::PathBuf::from(dir).join(if n==95 {front} else {back});
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
                }
            }
            99 => self.app.run(ctx,Action::Standard(CubeFace::Bottom)),
            105 => {
                check([front,back].iter().all(|s| ctx.data(|d| d.get_temp::<bool>(saved.with(s)))==Some(true)),
                    "verify both rendered sides")?;
                self.app.run(ctx,Action::Standard(CubeFace::Top));
            }
            107..=109 | 111..=113 => self.pointer(raw,exposed,button(n-if n<110 {107} else {111}))?,
            110 => {
                check(json!(self.app.selected)==json!([recall("converted")?["groups"][1]["uid"]]),
                    "reselect group after reopen")?;
                key(raw,Key::M,plain);
            }
            114 => raw.events.push(Event::Text("<0;125mm;0>".into())),
            115 => key(raw,Key::Enter,plain),
            117 => {
                let model = self.stored_view_scene()?;
                let original = recall("converted")?;
                check(model["groups"][1]["xform"][13] == json!(0.125)
                    && model["groups"][0]==original["groups"][0] && model["protos"]==original["protos"],
                    "move picture group without changing painted geometry")?;
                key(raw,Key::Z,ctrl);
            }
            118 => check(self.stored_view_scene()?["groups"]==recall("converted")?["groups"],"undo group motion")?,
            _ => {}
        }
        Ok(())
    }

    pub(super) fn reference_lock_cycle(
        &mut self, ctx: &Context, raw: &mut RawInput, n: u16,
    ) -> Result<(), String> {
        let file = "reference-lock.fm";
        if n < 60 { return self.reference_image_cycle(ctx,raw,n,file); }
        let saved = egui::Id::new(file);
        let recall = |key| ctx.data(|d| d.get_temp::<serde_json::Value>(saved.with(key)))
            .ok_or("missing reference lock snapshot");
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let plain = Modifiers::NONE;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let exposed = [2.25,0.25,0.];
        let covered = [1.75,0.25,0.];
        match n {
            60 => {
                self.app.run(ctx,Action::Standard(crate::viewport::CubeFace::Top));
                self.app.run(ctx,Action::Parallel);
                self.app.run(ctx,Action::FitModel);
                key(raw,Key::Space,plain);
            }
            61..=63 | 65..=67 => self.pointer(raw,exposed,button(n-if n<64 {61} else {65}))?,
            64 => key(raw,Key::M,plain),
            68 => raw.events.push(Event::Text("<0;0;250mm>".into())),
            69 => key(raw,Key::Enter,plain),
            71 => {
                let mut expected = recall("painted")?;
                expected["reference_images"][0]["origin"][2] = json!(0.25);
                check(self.stored_view_scene()? == expected,"raise scan above mesh")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("raised"),expected));
                key(raw,Key::Space,plain);
            }
            73 | 104 => {
                let at = if n==73 {exposed} else {covered};
                let pos = self.app.viewport.replay_position(at).ok_or("image menu position")?;
                raw.events.push(Event::PointerMoved(pos));
                raw.events.extend([true,false].map(|pressed| Event::PointerButton {
                    pos, pressed, button:PointerButton::Secondary, modifiers:plain,
                }));
            }
            75..=77 => click(ctx,raw,n-75,"qa-ref-lock")?,
            79 => {
                let mut expected = recall("raised")?;
                expected["reference_images"][0]["locked"] = json!(true);
                check(self.app.current_reference().is_none() && self.stored_view_scene()?==expected,
                    "lock only the picture and release the selection")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("locked"),expected));
                key(raw,Key::Z,ctrl);
            }
            80 => {
                check(self.stored_view_scene()?==recall("raised")?,"undo scan lock")?;
                key(raw,Key::Y,ctrl);
            }
            81 => {
                check(self.stored_view_scene()?==recall("locked")?,"redo scan lock")?;
                key(raw,Key::S,ctrl);
            }
            84 | 113 => {
                check(!self.app.dirty,"saved locked image")?;
                self.app.run(ctx,Action::CloseProject);
            }
            87 => self.child_values_cycle(ctx,raw,46,file)?,
            88 => {
                check(self.stored_view_scene()?==recall("locked")?,"reopen locked image")?;
                key(raw,Key::Space,plain);
            }
            89..=91 | 95..=97 => self.pointer(raw,covered,button(n-if n<92 {89} else {95}))?,
            92 => {
                check(self.app.current_reference().is_none() && self.app.part_selection.is_some(),
                    "select the underlying face through the scan")?;
                key(raw,Key::Escape,plain);
            }
            94 => key(raw,Key::R,plain),
            98 => {
                check(matches!(&self.app.gesture, crate::app::Gesture::Drawing(p, _) if (p.position[2]-0.25).abs()<1e-5),
                    "locked image retains its drawing plane")?;
                key(raw,Key::Escape,plain);
            }
            99 => key(raw,Key::Space,plain),
            100..=102 => self.pointer(raw,exposed,button(n-100))?,
            103 => check(self.app.current_reference().is_none() && self.stored_view_scene()?==recall("locked")?,
                "no accidental image pick or edit")?,
            106 => {
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        std::path::PathBuf::from(dir).join("reference-lock-menu.png"),
                    )));
                }
            }
            107..=109 => click(ctx,raw,n-107,"qa-ref-unlock")?,
            111 => {
                check(self.stored_view_scene()?==recall("raised")?
                    && self.app.current_reference().is_some_and(|row| row.material=="Survey")
                    && self.app.selected.is_empty() && self.app.part_selection.is_none(),
                    "unlock and reselect from the underlying face menu")?;
                key(raw,Key::Z,ctrl);
            }
            112 => check(self.stored_view_scene()?==recall("locked")?,"undo unlock restores saved scan")?,
            _ => {}
        }
        Ok(())
    }

    pub(super) fn reference_scale_cycle(
        &mut self, ctx: &Context, raw: &mut RawInput, n: u16,
    ) -> Result<(), String> {
        let file = "reference-scale.fm";
        if n < 60 { return self.reference_image_cycle(ctx, raw, n, file); }
        let saved = egui::Id::new(file);
        let recall = |key| ctx.data(|d| d.get_temp::<serde_json::Value>(saved.with(key)))
            .ok_or("missing image scale snapshot");
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let plain = Modifiers::NONE;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let capture = |name| {
            if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                    std::path::PathBuf::from(dir).join(name),
                )));
            }
        };
        for event in &raw.events {
            let Event::Screenshot { image, user_data, .. } = event else { continue };
            let Some(path) = user_data.data.as_ref().and_then(|d| d.downcast_ref::<std::path::PathBuf>()) else { continue };
            let Some(name @ ("reference-scale-preview.png" | "reference-scale.png")) =
                path.file_name().and_then(|p| p.to_str()) else { continue };
            let pixel = |x| -> Result<_, String> {
                let p = self.app.viewport.replay_position([x,0.14,0.]).ok_or("scale probe outside viewport")? * ctx.pixels_per_point();
                let (x,y) = (p.x as usize,p.y as usize);
                check(x < image.size[0] && y < image.size[1], "scale probe outside frame")?;
                Ok(image[(x,y)])
            };
            let sample = pixel(2.1)?;
            let gap = pixel(2.35)?;
            let flipped = name == "reference-scale.png";
            let (high,low) = if flipped { (sample.r(),sample.b()) } else { (sample.b(),sample.r()) };
            check(high > low.saturating_add(80) && gap.r().abs_diff(gap.b())<24 && gap.g()>120,
                &format!("{name} scaled pixels {sample:?} {gap:?}"))?;
            ctx.data_mut(|d| d.insert_temp(saved.with(name),true));
        }
        let right = [2.5,0.25,0.];
        let target = [2.25,0.25,0.];
        match n {
            60 => {
                self.app.run(ctx,Action::Standard(crate::viewport::CubeFace::Top));
                self.app.run(ctx,Action::Parallel);
                self.app.run(ctx,Action::FitModel);
                key(raw,Key::Space,plain);
            }
            61..=63 => self.pointer(raw,target,button(n-61))?,
            64 => key(raw,Key::S,plain),
            65..=67 => self.pointer(raw,right,button(n-65))?,
            68 => self.pointer(raw,target,None)?,
            70 => {
                check(self.stored_view_scene()?==recall("painted")?,"grip preview changed the model")?;
                capture("reference-scale-preview.png");
            }
            73 => key(raw,Key::Escape,plain),
            74 => check(self.app.current_reference().is_some() && self.stored_view_scene()?==recall("painted")?,
                "cancel image grip without losing image")?,
            75..=76 => self.pointer(raw,right,button(n-75))?,
            77 => self.pointer(raw,target,None)?,
            78 => self.pointer(raw,target,Some(false))?,
            80 => {
                let scene = self.stored_view_scene()?;
                let mut expected = recall("painted")?;
                let width = scene["reference_images"][0]["u"][0].as_f64().ok_or("width after drag")?;
                expected["reference_images"][0]["u"][0] = json!(width);
                check((width-0.75).abs()<1e-5 && scene==expected,"drag one image side only")?;
                ctx.data_mut(|d|d.insert_temp(saved.with("scaled"),scene));
            }
            81 => raw.events.push(Event::Text("800mm".into())),
            82 | 85 => key(raw,Key::Enter,plain),
            84 => {
                let current = self.stored_view_scene()?;
                check(current["reference_images"][0]["u"][0]==0.8,"retype width on original span")?;
                raw.events.push(Event::Text("0.75".into()));
            }
            87 => {
                let mut expected = recall("scaled")?;
                expected["reference_images"][0]["u"][0] = json!(0.75);
                check(self.stored_view_scene()?==expected,"replace scale with original factor")?;
                ctx.data_mut(|d|d.insert_temp(saved.with("scaled"),expected));
                key(raw,Key::Z,ctrl);
            }
            88 => {
                check(self.stored_view_scene()?==recall("painted")?,"one undo restores pre-drag picture")?;
                key(raw,Key::Y,ctrl);
            }
            89 => check(self.stored_view_scene()?==recall("scaled")?,"redo corrected width")?,
            91..=93 => self.pointer(raw,target,button(n-91))?,
            94 => crate::note_control_press(true),
            95 => raw.events.push(Event::Text("-1".into())),
            96 => key(raw,Key::Enter,plain),
            98 => {
                let scene = self.stored_view_scene()?;
                let mut expected = recall("scaled")?;
                let row = &mut expected["reference_images"][0];
                let w = row["u"][0].as_f64().ok_or("image width")?;
                row["origin"][0] = json!(1.5+w);
                row["u"][0] = json!(-w);
                check(scene==expected && self.app.current_reference().is_some(),"mirror about image center")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("mirror"),scene));
                capture("reference-scale.png");
            }
            101 => key(raw,Key::Z,ctrl),
            102 => {
                check(self.stored_view_scene()?==recall("scaled")?,"undo image mirror")?;
                key(raw,Key::Y,ctrl);
            }
            103 => {
                check(self.stored_view_scene()?==recall("mirror")?,"redo image mirror")?;
                key(raw,Key::S,ctrl);
            }
            106 | 129 => {
                check(!self.app.dirty, "save stretched image")?;
                self.app.run(ctx,Action::CloseProject);
            }
            109 | 126 => self.child_values_cycle(ctx,raw,46,file)?,
            110 => {
                check(self.stored_view_scene()?==recall("mirror")?, "reopen stretched image")?;
                key(raw,Key::B,plain);
            }
            111..=113 => click(ctx,raw,n-111,"qa-paint-sample")?,
            114..=116 => self.pointer(raw,[2.1,0.25,0.],button(n-114))?,
            117..=119 => self.pointer(raw,[1.5,0.75,0.],button(n-117))?,
            120 => {
                let scene = self.stored_view_scene()?;
                let original = recall("mirror")?;
                let faces = &scene["protos"][0]["faces"];
                let uv = faces[1]["front_uv"].as_array().ok_or("missing mirrored UV")?;
                check(faces[0]==original["protos"][0]["faces"][0] && faces[1]["mat"]=="Survey"
                    && scene["material_images"]==original["material_images"] && uv.len()==8
                    && uv.iter().zip([-4./3.,0.,0.,3.,0.,2.,0.,0.]).all(|(v,x)| v.as_f64().is_some_and(|q| (q-x).abs()<1e-5)),
                    "old paint fixed and new mirror sampled after reopen")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("both"),scene));
                key(raw,Key::S,ctrl);
            }
            123 => self.app.run(ctx,Action::CloseProject),
            128 => {
                check(self.stored_view_scene()?==recall("both")?,"reopen mirrored paint")?;
                for name in ["reference-scale-preview.png","reference-scale.png"] {
                    check(ctx.data(|d| d.get_temp::<bool>(saved.with(name)))==Some(true),name)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn reference_turn_cycle(
        &mut self, ctx: &Context, raw: &mut RawInput, n: u16,
    ) -> Result<(), String> {
        use crate::viewport::CubeFace;
        let file = "reference-turn.fm";
        if n < 60 { return self.reference_image_cycle(ctx, raw, n, file); }
        let saved = egui::Id::new(file);
        let recall = |key| ctx.data(|d| d.get_temp::<serde_json::Value>(saved.with(key)))
            .ok_or("missing turn snapshot");
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let plain = Modifiers::NONE;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let capture = |name| {
            if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                    std::path::PathBuf::from(dir).join(name),
                )));
            }
        };
        for event in &raw.events {
            let Event::Screenshot { image, user_data, .. } = event else { continue };
            let Some(path) = user_data.data.as_ref().and_then(|d| d.downcast_ref::<std::path::PathBuf>()) else { continue };
            let Some(name @ ("reference-turn-preview.png" | "reference-turn.png" | "reference-turn-front.png")) =
                path.file_name().and_then(|p| p.to_str()) else { continue };
            let pixel = |world| -> Result<_, String> {
                let p = self.app.viewport.replay_position(world).ok_or("turn probe outside viewport")? * ctx.pixels_per_point();
                let (x,y) = (p.x as usize,p.y as usize);
                check(x < image.size[0] && y < image.size[1], "turn probe outside frame")?;
                Ok(image[(x,y)])
            };
            let probe = |v| if name == "reference-turn-front.png" { [2.27,0.,v] } else { [2.27,v,0.] };
            let blue = pixel(probe(0.75))?;
            let red = pixel(probe(0.25))?;
            check(blue.b() > blue.r().saturating_add(80) && red.r() > red.b().saturating_add(80),
                &format!("{name} turn pixels {blue:?} {red:?}"))?;
            ctx.data_mut(|d| d.insert_temp(saved.with(name),true));
        }
        let check_plane = |scene: &serde_json::Value, upright: bool| -> Result<(), String> {
            let row = &scene["reference_images"][0];
            let u = if upright { [0.,0.,1.] } else { [0.,1.,0.] };
            for (key,expected) in [("origin",[2.5,0.,0.]),("u",u),("v",[-0.5,0.,0.])] {
                check(row[key].as_array().is_some_and(|p| p.len()==3 && p.iter().zip(expected)
                    .all(|(a,b)| a.as_f64().is_some_and(|x| (x-b).abs()<1e-5))),
                    &format!("turned image {key} {row}"))?;
            }
            Ok(())
        };
        match n {
            60 => {
                self.app.run(ctx,Action::Standard(CubeFace::Top));
                self.app.run(ctx,Action::Parallel);
                self.app.run(ctx,Action::FitModel);
                key(raw,Key::Space,plain);
            }
            61..=63 => self.pointer(raw,[2.25,0.25,0.],button(n-61))?,
            64 | 105 => key(raw,Key::Q,plain),
            65 | 79 => key(raw,Key::ArrowUp,plain),
            66..=68 | 80..=82 => self.pointer(raw,[2.,0.5,0.],button(if n<70 {n-66} else {n-80}))?,
            69..=71 | 83..=85 => self.pointer(raw,[2.5,0.5,0.],button(if n<72 {n-69} else {n-83}))?,
            72 | 86..=88 => self.pointer(raw,[2.,1.,0.],button(n.saturating_sub(86)))?,
            74 => {
                check(self.stored_view_scene()? == recall("painted")?, "image preview left a model edit")?;
                capture("reference-turn-preview.png");
            }
            77 => key(raw,Key::Escape,plain),
            78 => check(self.app.current_reference().is_some() && self.stored_view_scene()? == recall("painted")?,
                "cancel the turn and retain the reference")?,
            90 => {
                let scene = self.stored_view_scene()?;
                check_plane(&scene,false)?;
                let mut expected = recall("painted")?;
                expected["reference_images"] = scene["reference_images"].clone();
                check(scene == expected && self.app.current_reference().is_some(), "rotate only the reference")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("flat"),scene));
                capture("reference-turn.png");
            }
            93 => key(raw,Key::B,plain),
            94..=96 => click(ctx,raw,n-94,"qa-paint-sample")?,
            97..=99 => self.pointer(raw,[2.25,0.75,0.],button(n-97))?,
            100..=102 => self.pointer(raw,[1.5,0.75,0.],button(n-100))?,
            103 => {
                let scene = self.stored_view_scene()?;
                let original = recall("painted")?;
                let faces = &scene["protos"][0]["faces"];
                let uv = faces[1]["front_uv"].as_array().ok_or("missing rotated UV")?;
                check(faces[0]==original["protos"][0]["faces"][0] && faces[1]["mat"]=="Survey"
                    && scene["material_images"]==original["material_images"] && uv.len()==8
                    && uv.iter().zip([0.,1.,0.,0.,-2.,0.,0.,5.]).all(|(v,x)| v.as_f64().is_some_and(|q| (q-x).abs()<1e-5)),
                    "preserve old paint and resample the rotated image")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("both"),scene));
                key(raw,Key::Space,plain);
            }
            106 => key(raw,Key::ArrowRight,plain),
            // Hit the visible side of the border, then snap to its midpoint.
            107..=109 => self.pointer(raw,[2.25,0.002,0.],button(n-107))?,
            110..=112 => {
                check(self.app.current_reference().is_some() && matches!(self.app.gesture,
                    crate::app::Gesture::Rotate { center, .. } if center.normal[0] > 0.999 && center.position[1].abs() < 1e-5),
                    &format!("Q image pivot, tool {:?}, error {:?}",self.app.tool,self.app.error))?;
                self.pointer(raw,[2.25,0.75,0.],button(n-110))?;
            }
            113 => {
                check(matches!(self.app.gesture, crate::app::Gesture::Rotate { arm: Some(_), .. }), "edge-on initial radius")?;
                raw.events.push(Event::Text("+90°".into()));
            }
            114 => key(raw,Key::Enter,plain),
            116 => {
                let scene = self.stored_view_scene()?;
                check_plane(&scene,true)?;
                let mut expected = recall("both")?;
                expected["reference_images"] = scene["reference_images"].clone();
                check(scene==expected, "stand image upright without moving the mesh")?;
                ctx.data_mut(|d|d.insert_temp(saved.with("upright"),scene));
                key(raw,Key::Z,ctrl);
            }
            117 => {
                check(self.stored_view_scene()?==recall("both")?, "undo upright image")?;
                key(raw,Key::Y,ctrl);
            }
            118 => {
                check(self.stored_view_scene()?==recall("upright")?, "redo upright image")?;
                self.app.run(ctx,Action::Standard(CubeFace::Front));
                self.app.run(ctx,Action::FitModel);
            }
            120 => {
                let front = self.stored_view_scene()?;
                let mut expected = recall("upright")?;
                for field in ["camera", "views"] {
                    expected[field] = front[field].clone();
                }
                check(front == expected && front["camera"]["pitch"] == 0.0, "inspect upright image from Front")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("front"),front));
                capture("reference-turn-front.png");
            }
            122 => key(raw,Key::S,ctrl),
            124 | 130 => {
                check(!self.app.dirty, "save upright image")?;
                self.app.run(ctx,Action::CloseProject);
            }
            127 => self.child_values_cycle(ctx,raw,46,file)?,
            129 => {
                check(self.stored_view_scene()?==recall("front")?, "reopen upright image and front view")?;
                for name in ["reference-turn-preview.png","reference-turn.png","reference-turn-front.png"] {
                    check(ctx.data(|d| d.get_temp::<bool>(saved.with(name)))==Some(true), name)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn reference_move_cycle(
        &mut self, ctx: &Context, raw: &mut RawInput, n: u16,
    ) -> Result<(), String> {
        let file = "reference-move.fm";
        if n < 60 {
            return self.reference_image_cycle(ctx, raw, n, file);
        }
        let saved = egui::Id::new(file);
        let recall = |key| ctx.data(|d| d.get_temp::<serde_json::Value>(saved.with(key)))
            .ok_or("missing image move snapshot");
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let exposed = [2.25, 0.25, 0.];
        let end = [2.25, 0.75, 0.];
        let capture = |name| {
            if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                    std::path::PathBuf::from(dir).join(name),
                )));
            }
        };
        for event in &raw.events {
            let Event::Screenshot { image, user_data, .. } = event else { continue };
            let Some(path) = user_data.data.as_ref().and_then(|d| d.downcast_ref::<std::path::PathBuf>()) else { continue };
            let Some(name @ ("reference-move.png" | "reference-move-cancel.png" | "reference-move-preview.png")) =
                path.file_name().and_then(|p| p.to_str()) else { continue };
            let pixel = |world| -> Result<_, String> {
                let p = self.app.viewport.replay_position(world).ok_or("missing image probe")? * ctx.pixels_per_point();
                let (x, y) = (p.x as usize, p.y as usize);
                check(x < image.size[0] && y < image.size[1], "image probe outside frame")?;
                Ok(image[(x, y)])
            };
            let a = pixel([2.31, 0.19, 0.])?;
            let b = pixel([2.31, 0.69, 0.])?;
            let painted = pixel([0.25, 0.75, 0.])?;
            let (photo, blank) = if name == "reference-move-cancel.png" { (a,b) } else { (b,a) };
            check(photo.b() > photo.r().saturating_add(80) && blank.r().abs_diff(blank.b()) < 24
                && painted.b() > painted.r().saturating_add(80),
                &format!("{name} image, empty, paint {photo:?} {blank:?} {painted:?}"))?;
            ctx.data_mut(|d| d.insert_temp(saved.with(name), true));
        }
        match n {
            60 => {
                self.app.run(ctx, Action::Standard(crate::viewport::CubeFace::Top));
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
                key(raw, Key::Space, Modifiers::NONE);
            }
            61..=63 => self.pointer(raw, exposed, button(n-61))?,
            64 | 80 => key(raw, Key::M, Modifiers::NONE),
            65..=67 => self.pointer(raw, exposed, button(n-65))?,
            68 => self.pointer(raw, end, None)?,
            70 => {
                check(self.stored_view_scene()? == recall("painted")?, "preview is transient")?;
                capture("reference-move-preview.png");
            }
            73 | 78 => key(raw, Key::Escape, Modifiers::NONE),
            75 => capture("reference-move-cancel.png"),
            79 => check(self.app.current_reference().is_none() && self.stored_view_scene()? == recall("painted")?,
                "cancel image motion and clear selection")?,
            81..=82 => self.pointer(raw, exposed, button(n-81))?,
            83..=84 => self.pointer(raw, end, if n == 83 { None } else { Some(false) })?,
            86 => {
                let moved = self.stored_view_scene()?;
                let mut expected = recall("painted")?;
                let origin = &moved["reference_images"][0]["origin"];
                check(origin[1].as_f64().is_some_and(|y| (y-0.5).abs()<1e-5), &format!("image drag {origin} {:?}",self.app.error))?;
                expected["reference_images"][0]["origin"][1] = origin[1].clone();
                check(moved == expected, "only image origin changed")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("moved"), moved));
                capture("reference-move.png");
            }
            89 => {
                for name in ["reference-move-preview.png", "reference-move-cancel.png", "reference-move.png"] {
                    check(ctx.data(|d| d.get_temp::<bool>(saved.with(name))) == Some(true), name)?;
                }
                key(raw, Key::Z, ctrl);
            }
            90 => {
                check(self.stored_view_scene()? == recall("painted")?, "undo reference move")?;
                key(raw, Key::Y, ctrl);
            }
            91 => {
                check(self.stored_view_scene()? == recall("moved")?, "redo reference move")?;
                key(raw, Key::S, ctrl);
            }
            94 | 100 => {
                check(!self.app.dirty, "saved reference move")?;
                self.app.run(ctx, Action::CloseProject);
            }
            97 => self.child_values_cycle(ctx, raw, 46, file)?,
            99 => check(self.stored_view_scene()? == recall("moved")?, "reopen reference move")?,
            _ => {}
        }
        Ok(())
    }

    pub(super) fn reference_property_cycle(
        &mut self, ctx: &Context, raw: &mut RawInput, n: u16, resize: bool,
    ) -> Result<(), String> {
        let (file, menu, property, entry, value, png, dialog) = if resize {
            ("reference-size.fm", "qa-ref-size", "qa-ref-entity-size", "qa-ref-width", "1250mm",
                "reference-size.png", "reference-size-dialog.png")
        } else {
            ("reference-opacity.fm", "qa-ref-opacity", "qa-ref-entity-opacity", "qa-ref-percent", "40",
                "reference-opacity.png", "reference-opacity-dialog.png")
        };
        if n < 60 {
            return self.reference_image_cycle(ctx, raw, n, file);
        }
        let saved = egui::Id::new(file);
        let recall = |key| ctx.data(|d| d.get_temp::<serde_json::Value>(saved.with(key)))
            .ok_or("missing image snapshot");
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let exposed = [2.25, 0.25, 0.];
        for event in &raw.events {
            let Event::Screenshot { image, user_data, .. } = event else { continue };
            let Some(path) = user_data.data.as_ref().and_then(|d| d.downcast_ref::<std::path::PathBuf>()) else { continue };
            if !path.ends_with(png) { continue; }
            let pixel = |world| -> Result<_, String> {
                let p = self.app.viewport.replay_position(world).ok_or("missing image probe")?
                    * ctx.pixels_per_point();
                let (x, y) = (p.x as usize, p.y as usize);
                check(x < image.size[0] && y < image.size[1], "image probe bounds")?;
                Ok(image[(x, y)])
            };
            let photo = pixel(if resize { [2.42,0.56,0.] } else { exposed })?;
            let painted = pixel([0.25, 0.75, 0.])?;
            let face = pixel([1.75, 0.25, 0.])?;
            let reference_ok = if resize {
                photo.b() > photo.r().saturating_add(80)
            } else {
                photo.g() > painted.g().saturating_add(65) && photo.b() > photo.r().saturating_add(20)
            };
            check(reference_ok
                && face.r().abs_diff(face.b()) < 24 && painted.b() > painted.r().saturating_add(80),
                &format!("independent reference pixels {photo:?} {painted:?} {face:?}"))?;
            ctx.data_mut(|d| d.insert_temp(saved.with("property-pixels"), true));
        }
        match n {
            60 => {
                self.app.run(ctx, Action::Standard(crate::viewport::CubeFace::Top));
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
                key(raw, Key::Space, Modifiers::NONE);
            }
            61..=63 => self.pointer(raw, exposed, button(n-61))?,
            64 => {
                check(self.app.current_reference().is_some() && self.app.selected.is_empty(),
                    "reference selection stays separate from the mesh")?;
                let pos = self.app.viewport.replay_position(exposed).ok_or("reference menu position")?;
                raw.events.push(Event::PointerMoved(pos));
                raw.events.extend([true, false].map(|pressed| Event::PointerButton {
                    pos, pressed, button: PointerButton::Secondary, modifiers: Modifiers::NONE,
                }));
            }
            66..=68 => click(ctx, raw, n - 66, menu)?,
            79..=81 => click(ctx, raw, n - 79, property)?,
            70..=74 | 83..=87 => {
                number(ctx, raw, n - if n < 75 {70} else {83}, entry, value)?;
                if n == 74 && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        std::path::PathBuf::from(dir).join(dialog),
                    )));
                }
            }
            75 | 88 => {
                check(self.app.dialog.is_some() && self.stored_view_scene()? == recall("painted")?,
                    "property draft makes no transaction")?;
                key(raw, if n == 75 {Key::Escape} else {Key::Enter}, Modifiers::NONE);
            }
            76 => check(self.app.dialog.is_none() && !self.app.dirty, "cancel property change without changing model")?,
            90 => {
                let scene = self.stored_view_scene()?;
                let original = recall("painted")?;
                let mut expected = original.clone();
                let row = &mut expected["reference_images"][0];
                if resize {
                    row["u"] = json!([1.25,0.,0.]);
                    row["v"] = json!([0.,0.625,0.]);
                    check(self.app.current_reference().is_some_and(|p| p.size == [1.25,0.625]),
                        &format!("size and selection after resize {:?}",self.app.error))?;
                } else {
                    row["opacity"] = json!(40);
                    check(self.app.current_reference().is_some_and(|p| p.opacity == 40), "selection after opacity")?;
                }
                check(scene == expected, "change only the requested image property")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("changed"), scene));
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        std::path::PathBuf::from(dir).join(png),
                    )));
                }
            }
            95 => {
                check(ctx.data(|d| d.get_temp::<bool>(saved.with("property-pixels"))) == Some(true), "missing image pixel check")?;
                key(raw, Key::Z, ctrl);
            }
            96 => {
                check(self.stored_view_scene()? == recall("painted")?, "undo property")?;
                key(raw, Key::Y, ctrl);
            }
            97 => {
                check(self.stored_view_scene()? == recall("changed")?, "redo property")?;
                key(raw, Key::B, Modifiers::NONE);
            }
            99..=101 => click(ctx, raw, n-99, "qa-paint-sample")?,
            102..=104 => self.pointer(raw, if resize { [2.42,0.56,0.] } else { exposed }, button(n-102))?,
            105..=107 => self.pointer(raw, [1.5, 0.75, 0.], button(n-105))?,
            109 => {
                let scene = self.stored_view_scene()?;
                let faces = &scene["protos"][0]["faces"];
                let original = recall("painted")?;
                check(faces[0] == original["protos"][0]["faces"][0], "keep original paint")?;
                if resize {
                    let uv = faces[1]["front_uv"].as_array().ok_or("missing resized mapping")?;
                    check(faces[1]["mat"] == "Survey" && scene["material_images"] == original["material_images"]
                        && uv.len() == 8 && uv.iter().zip([0.8,0.,0.,-1.2,0.,1.6,0.,0.])
                            .all(|(v,x)| v.as_f64().is_some_and(|q| (q-x).abs()<1e-5)),
                        "sample resized image onto the second face with its own mapping")?;
                } else {
                    check(faces[1]["mat"] == "Survey · 40%" && faces[1]["front_uv"].is_array()
                        && scene["material_images"][1][1]["rgba"] == "/wAAZgAA/2Y=",
                        "sample faded pixels onto a second face")?;
                }
                ctx.data_mut(|d| d.insert_temp(saved.with("both"), scene));
                key(raw, Key::Z, ctrl);
            }
            110 => {
                check(self.stored_view_scene()? == recall("changed")?, "undo second paint and any derived material together")?;
                key(raw, Key::Y, ctrl);
            }
            111 => {
                check(self.stored_view_scene()? == recall("both")?, "redo second paint")?;
                key(raw, Key::S, ctrl);
            }
            114 | 120 => {
                check(!self.app.dirty, "saved image project")?;
                self.app.run(ctx, Action::CloseProject);
            }
            117 => self.child_values_cycle(ctx, raw, 46, file)?,
            119 => check(self.stored_view_scene()? == recall("both")?, "reopen independent reference and painted faces")?,
            _ => {}
        }
        Ok(())
    }

    // Finish setting up the target in one frame so the following camera
    // actions cannot be superseded by a pending recipe update.
    fn reference_surface(&mut self, ctx: &Context, mut steps: Vec<serde_json::Value>) -> Result<(), String> {
        steps.push(json!({"op":"build_mesh","mesh":{
            "points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0],[2.5,0,0],[2.5,1,0]],
            "edges":[[1,4],[6,7]],"faces":[[[0,1,4,3]],[[1,2,5,4]]]
        }}));
        self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","unit":"m","steps":steps}))
    }

    pub(super) fn reference_image_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        file: &str,
    ) -> Result<(), String> {
        let png = match file {
            "reference-image.fm" => "reference-image.png",
            "reference-move.fm" => "reference-move-before.png",
            "reference-size.fm" => "reference-size-before.png",
            "reference-lock.fm" => "reference-lock-before.png",
            "reference-explode.fm" => "reference-explode-before.png",
            "reference-group.fm" => "reference-group-before.png",
            "reference-remove.fm" => "reference-remove-before.png",
            "reference-scale.fm" => "reference-scale-before.png",
            "reference-turn.fm" => "reference-turn-before.png",
            _ => "reference-opacity-before.png",
        };
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let saved = egui::Id::new(file);
        let recall = |key| ctx.data(|d| d.get_temp::<serde_json::Value>(saved.with(key)))
            .ok_or("missing reference image snapshot");
        // Verify that the depth-tested image and the actual rendered face
        // agree with the pick. A valid FM alone missed the old coplanar overlay.
        if n > 46 {
            for event in &raw.events {
                let Event::Screenshot { image, user_data, .. } = event else { continue };
                let Some(path) = user_data.data.as_ref().and_then(|d| d.downcast_ref::<std::path::PathBuf>()) else { continue };
                if !path.ends_with(png) {
                    continue;
                }
                let pixel = |world| -> Result<_, String> {
                    let point = self.app.viewport.replay_position(world).ok_or("image probe outside viewport")?;
                    let p = point * ctx.pixels_per_point();
                    let (x, y) = (p.x as usize, p.y as usize);
                    check(x < image.size[0] && y < image.size[1], "image probe outside frame")?;
                    Ok(image[(x, y)])
                };
                let face = pixel([1.75, 0.25, 0.])?;
                let photo = pixel([2.25, 0.25, 0.])?;
                let paint = pixel([0.25, 0.75, 0.])?;
                check(face.r().abs_diff(face.b()) < 24 && face.g() > 100
                    && photo.b() > photo.r().saturating_add(80)
                    && paint.b() > paint.r().saturating_add(80),
                    &format!("reference depth/phase pixels {face:?} {photo:?} {paint:?}"))?;
                ctx.data_mut(|d| d.insert_temp(saved.with("pixels"), true));
            }
        }
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        match n {
            0 => self.child_values_cycle(ctx, raw, 0, file)?,
            1 => self.reference_surface(ctx, Vec::new())?,
            2 | 32 => {
                self.app.run(ctx, Action::Standard(crate::viewport::CubeFace::Top));
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            3 => {
                let model = self.stored_view_scene()?;
                ctx.data_mut(|d| d.insert_temp(saved.with("before"), model));
            }
            4 | 12 => {
                check(self.app.enabled(Action::ImportImage, ctx), "file menu allows image import")?;
                self.app.test_reference_image(&super::Workbench::test_stripe_png(), "Survey.png");
            }
            6..=8 | 14..=16 => self.pointer(raw, [1.5, 0., 0.], button(n - if n < 10 { 6 } else { 14 }))?,
            9 => {
                check(self.app.reference_image.sizing(), "first corner sets the plane")?;
                self.pointer(raw, [2.5, 0.5, 0.], None)?;
            }
            10 => key(raw, Key::Escape, Modifiers::NONE),
            11 => check(!self.app.reference_image.active() && self.stored_view_scene()? == recall("before")?,
                "cancel a reference placement without editing")?,
            17..=19 => self.pointer(raw, [2.5, 0.5, 0.], button(n - 17))?,
            21 => {
                let model = self.stored_view_scene()?;
                check(model["reference_images"][0]["material"] == "Survey"
                    && model["protos"] == recall("before")?["protos"]
                    && model["material_images"][0][1]["rgba"] == "/wAA/wAA//8=",
                    "reference image pixels without added geometry")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("placed"), model));
                key(raw, Key::Z, ctrl);
            }
            22 => {
                check(self.stored_view_scene()? == recall("before")?, "undo reference and pixels")?;
                key(raw, Key::Y, ctrl);
            }
            23 => {
                check(self.stored_view_scene()? == recall("placed")?, "redo reference and pixels")?;
                key(raw, Key::S, ctrl);
            }
            26 | 54 | 60 => {
                check(!self.app.dirty, "saved reference project")?;
                self.app.run(ctx, Action::CloseProject);
            }
            29 | 57 => self.child_values_cycle(ctx, raw, 46, file)?,
            30 => check(self.stored_view_scene()? == recall("placed")?, "reopen before sampling")?,
            33 => key(raw, Key::B, Modifiers::NONE),
            35..=37 => click(ctx, raw, n - 35, "qa-paint-sample")?,
            38..=40 => {
                check(self.app.paint_sample_armed, &format!("{file} {n} eyedropper not armed, tool {:?}", self.app.tool))?;
                self.pointer(raw, [2.25, 0.25, 0.], button(n - 38))?;
            }
            41 => {
                check(self.app.paint_material.as_deref() == Some("Survey")
                    && self.app.paint_sample.is_some() && !self.app.paint_sample_armed,
                    &format!("{file} sample on exposed image, tool {:?}, material {:?}, sample {}, armed {}",
                        self.app.tool, self.app.paint_material, self.app.paint_sample.is_some(), self.app.paint_sample_armed))?;
                check(self.stored_view_scene()? == recall("placed")?,
                    &format!("{file} one-shot sample changed the saved scene or view"))?;
            }
            42..=44 => self.pointer(raw, [0.5, 0.5, 0.], button(n - 42))?,
            46 => {
                let model = self.stored_view_scene()?;
                let faces = &model["protos"][0]["faces"];
                let uv = faces[0]["front_uv"].as_array().ok_or("missing reference mapping")?;
                check(faces[0]["mat"] == "Survey" && uv.len() == 8
                    && uv.iter().zip([1.,0.,0.,-1.5,0.,2.,0.,0.]).all(|(v,x)| v.as_f64().is_some_and(|q| (q-x).abs() < 1e-5))
                    && faces[0].get("back_uv").is_none()
                    && faces[1] == recall("placed")?["protos"][0]["faces"][1],
                    "coplanar paint follows image phase and preserves the neighbor")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("painted"), model));
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let path = std::path::PathBuf::from(dir).join(png);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
                }
            }
            49 => key(raw, Key::Z, ctrl),
            50 => {
                check(self.stored_view_scene()? == recall("placed")?, "undo paint only")?;
                key(raw, Key::Y, ctrl);
            }
            51 => {
                check(self.stored_view_scene()? == recall("painted")?, "redo paint")?;
                key(raw, Key::S, ctrl);
            }
            59 => {
                check(ctx.data(|d| d.get_temp::<bool>(saved.with("pixels"))) == Some(true),
                    "missing reference image pixel check")?;
                check(self.stored_view_scene()? == recall("painted")?, "reopen reference and paint")?;
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn texture_pins_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "texture-pins.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let saved = egui::Id::new(file);
        let recall = |key| ctx.data(|d| d.get_temp::<serde_json::Value>(saved.with(key)))
            .ok_or("missing texture snapshot");
        let preview = || self.app.texture_position.preview().ok_or("missing texture preview");
        let initial = || ctx.data(|d| d.get_temp::<[glam::Vec3; 4]>(saved.with("pins")))
            .ok_or("missing initial pins");
        let right_click = |raw: &mut RawInput, world| -> Result<(), String> {
            let pos = self.app.viewport.replay_position(world).ok_or("texture menu offscreen")?;
            raw.events.push(Event::PointerMoved(pos));
            raw.events.extend([true, false].map(|pressed| Event::PointerButton {
                pos, pressed, button: PointerButton::Secondary, modifiers: Modifiers::NONE,
            }));
            Ok(())
        };
        match n {
            0 => self.child_values_cycle(ctx, raw, 0, file)?,
            1 => self.app.replay_recipe(ctx, json!({"version":1,"action":"apply","unit":"m","steps":[
                {"op":"build_mesh","mesh":{"points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0]],
                 "faces":[[[0,1,4,3]],[[1,2,5,4]]]}}
            ]}))?,
            2 => {
                self.app.run(ctx, Action::Standard(crate::viewport::CubeFace::Top));
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            3..=5 => self.pointer(raw, [0.5, 0.5, 0.], [None, Some(true), Some(false)][usize::from(n - 3)])?,
            6 => self.app.test_material_image(ctx, "Stripe", [0.4, 0.4]),
            7 => {
                let model = self.stored_view_scene()?;
                ctx.data_mut(|d| d.insert_temp(saved.with("before"), model));
            }
            8 => right_click(raw, [0.55, 0.55, 0.])?,
            11..=13 => click(ctx, raw, n - 11, "qa-uv-submenu")?,
            16..=18 => click(ctx, raw, n - 16, "qa-uv-open")?,
            20 => {
                let p = preview()?;
                check(p.face == Some(0) && !p.back, "position only the picked front")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("pins"), p.pins));
            }
            21 | 22 => self.pointer(raw, initial()?[1].to_array(), (n == 22).then_some(true))?,
            23..=25 => {
                let [red, green, ..] = initial()?;
                let target = red + glam::Quat::from_rotation_z(21.2_f32.to_radians()) * (green - red);
                self.pointer(raw, target.to_array(), (n == 25).then_some(false))?;
                if n < 25 {
                    raw.modifiers = ctrl;
                } else if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    // Release Ctrl between the mouse-up event and the next repaint.
                    *modifiers = ctrl;
                }
            }
            26 | 42 => {
                let [red, green, ..] = initial()?;
                let [a, b, ..] = preview()?.pins;
                let (start, arm) = (green - red, b - a);
                let angle = start.cross(arm).z.atan2(start.dot(arm)).to_degrees();
                check((angle - 21.2).abs() < 0.01 && a.distance(red) < 1e-5
                    && self.stored_view_scene()? == recall("before")?, "free turn remains a draft")?;
            }
            27..=29 => self.pointer(raw, initial()?[0].to_array(), [None, Some(true), Some(false)][usize::from(n - 27)])?,
            30 => {
                check(preview()?.lifted == Some(0), "lift red pin")?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            31 | 37 | 43 => {
                check(preview()?.lifted.is_none(), "drop lifted pin")?;
                right_click(raw, [0.31, 0.42, 0.])?;
            }
            33 => {
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let file = std::path::PathBuf::from(dir).join("texture-pins.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(file)));
                }
            }
            34..=36 => click(ctx, raw, n - 34, "qa-uv-reset")?,
            38 => check(preview()?.pins == initial()?, "reset the draft")?,
            39..=41 => click(ctx, raw, n - 39, "qa-uv-undo")?,
            46..=48 => click(ctx, raw, n - 46, "qa-uv-done")?,
            50 => {
                let model = self.stored_view_scene()?;
                let before = recall("before")?;
                let faces = &model["protos"][0]["faces"];
                check(!self.app.texture_position.open()
                    && faces[0]["front_uv"].as_array().is_some_and(|v| v.len() == 8)
                    && faces[0].get("back_uv").is_none()
                    && faces[1] == before["protos"][0]["faces"][1], "commit just the placed front")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("after"), model));
                key(raw, Key::Z, ctrl);
            }
            51 => {
                check(self.stored_view_scene()? == recall("before")?, "undo placement once")?;
                key(raw, Key::Y, ctrl);
            }
            52 => {
                check(self.stored_view_scene()? == recall("after")?, "redo placement")?;
                key(raw, Key::S, ctrl);
            }
            55 | 60 => {
                check(!self.app.dirty, "saved texture placement")?;
                self.app.run(ctx, Action::CloseProject);
            }
            58 => self.child_values_cycle(ctx, raw, 46, file)?,
            59 => check(self.stored_view_scene()? == recall("after")?, "reopen placed texture")?,
            _ => {}
        }
        Ok(())
    }

    pub(super) fn paint_sample_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "paint-sample.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let saved = egui::Id::new(file);
        let recall = |key| ctx.data(|d| d.get_temp::<serde_json::Value>(saved.with(key)))
            .ok_or("missing paint sample snapshot");
        let brush = |name| self.app.paint_material.as_deref() == Some(name)
            && !self.app.paint_sample_armed;
        match n {
            0 => self.child_values_cycle(ctx, raw, 0, file)?,
            1 => self.app.replay_recipe(ctx, json!({"version":1,"action":"apply","unit":"m","steps":[
                {"op":"define_material","name":"Brick","rgb":[86,74,64]},
                {"op":"build_mesh","mesh":{"points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0]],
                 "faces":[[[0,1,4,3]],[[1,2,5,4]]]},
                 "attributes":{"faces":[{"face":0,"material":"Brick","double_sided":true}]}}
            ]}))?,
            2 => {
                self.app.run(ctx, Action::Standard(crate::viewport::CubeFace::Top));
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            3 => key(raw, Key::B, Modifiers::NONE),
            4 => {
                let model = self.stored_view_scene()?;
                ctx.data_mut(|d| d.insert_temp(saved.with("before"), model));
            }
            5..=7 => click(ctx, raw, n - 5, "qa-paint-sample")?,
            8 => check(self.app.paint_sample_armed, "arm eyedropper from the palette")?,
            9..=11 | 22..=24 => {
                self.pointer(raw, [0.5, 0.5, 0.], button(n - if n < 12 { 9 } else { 22 }))?;
            }
            12 => {
                check(brush("Brick") && self.stored_view_scene()? == recall("before")?,
                    "palette samples once without editing")?;
                raw.modifiers = Modifiers::ALT;
            }
            14 => {
                check(self.app.paint_sample_armed, "tap Alt to arm")?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            15 => check(brush("Brick"), "escape exits the sampler first")?,
            16..=18 => {
                self.pointer(raw, [1.5, 0.5, 0.], button(n - 16))?;
                if n < 18 {
                    raw.modifiers = Modifiers::ALT;
                    if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                        *modifiers = Modifiers::ALT;
                    }
                }
            }
            19 => check(self.app.paint_default && !self.app.paint_sample_armed
                && self.stored_view_scene()? == recall("before")?,
                "early Alt release samples the default without painting")?,
            20 => raw.modifiers = Modifiers::ALT,
            25..=27 => {
                check(brush("Brick"), "sample once before brushing")?;
                self.pointer(raw, [1.5, 0.5, 0.], button(n - 25))?;
            }
            28 => {
                let model = self.stored_view_scene()?;
                let faces = &model["protos"][0]["faces"];
                check(faces[0] == recall("before")?["protos"][0]["faces"][0]
                    && faces[1]["mat"] == "Brick", "paint only the second front")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("after"), model));
                key(raw, Key::Z, ctrl);
            }
            29 => {
                check(self.stored_view_scene()? == recall("before")?, "undo one brush stroke")?;
                key(raw, Key::Y, ctrl);
            }
            30 => {
                check(self.stored_view_scene()? == recall("after")?, "redo one brush stroke")?;
                key(raw, Key::S, ctrl);
            }
            33 | 38 => {
                check(!self.app.dirty, "saved paint sample")?;
                self.app.run(ctx, Action::CloseProject);
            }
            36 => self.child_values_cycle(ctx, raw, 46, file)?,
            37 => check(self.stored_view_scene()? == recall("after")?
                && !self.app.paint_sample_armed, "reopen painted surface without an armed sampler")?,
            _ => {}
        }
        Ok(())
    }

    pub(super) fn terrain_build_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let contours = (36..72).contains(&n);
        let mixed = n >= 72;
        // The third run picks one edge and one guide instead of selecting everything.
        if (76..82).contains(&n) {
            let add = n >= 79;
            let point = if add { [0.5, 0.5, 1.] } else { [0.5, 0., 0.] };
            self.pointer(raw, point, [None, Some(true), Some(false)][usize::from((n - 76) % 3)])?;
            if add {
                raw.modifiers = Modifiers::CTRL | Modifiers::COMMAND;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = raw.modifiers;
                }
            }
            return Ok(());
        }
        let n = if n >= 82 { n - 78 } else { n % 36 };
        let file = if mixed { "terrain-mixed.fm" } else if contours { "terrain-cells.fm" } else { "terrain-rim.fm" };
        let path = self.path.with_file_name(file);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let scene = || self.stored_view_scene();
        let saved = egui::Id::new(file);
        let recall = |key| ctx.data(|d| d.get_temp::<serde_json::Value>(saved.with(key)))
            .ok_or("missing terrain build snapshot");
        match n {
            0 | 32 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                self.app.open_picked_project(ctx, crate::api::PickedFile {
                    name: file.into(),
                    bytes: fs::read(&path).map_err(|e| e.to_string())?,
                    path: Some(path),
                });
            }
            1 if mixed => self.app.replay_recipe(ctx, json!({"version":1,"action":"apply","unit":"m","steps":[
                {"op":"linework","points":[[0,0,0],[1,0,0],[2,0,0]],"edges":[[0,1],[1,2]]},
                {"op":"add_guide","point":[0.5,0.5,1]},
                {"op":"add_guide","point":[1.5,1,2]}
            ]}))?,
            1 => self.app.replay_recipe(ctx, json!({"version":1,"action":"apply","unit":"m","steps":[
                {"op":"linework","points":[[0,0,0],[1,0,0],[0,1,1],[1,1,1],[4,0.5,1]],
                 "edges":[[0,1],[2,3],[3,4]]}
            ]}))?,
            2 => self.app.run(ctx, Action::ShowPanel(crate::app::Panel::Terrain)),
            3 if mixed => {
                self.app.run(ctx, Action::Standard(crate::viewport::CubeFace::Top));
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            3 => {
                self.app.run(ctx, Action::FitModel);
                key(raw, Key::A, ctrl);
            }
            4 => {
                let original = scene()?;
                ctx.data_mut(|d| d.insert_temp(saved.with("source"), original));
            }
            5..=7 => click(ctx, raw, n - 5, "qa-terrain-menu")?,
            9..=11 => click(ctx, raw, n - 9,
                if contours { "terrain_contours" } else { "terrain_points" })?,
            12 => {
                let first = scene()?;
                check(first["groups"][1]["terrain"].is_object(), "build from selected wire")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("first"), first));
            }
            13 | 19 => raw.events.push(Event::Text(if contours { "250mm" } else { "1m" }.into())),
            14 | 17 | 20 => key(raw, Key::Enter, Modifiers::NONE),
            15 => {
                let changed = scene()?;
                let first = recall("first")?;
                let mesh = &changed["protos"][2];
                check(changed["groups"][1]["uid"] == first["groups"][1]["uid"]
                    && changed["groups"][1]["children"] == first["groups"][1]["children"]
                    && changed["protos"][0] == first["protos"][0]
                    && (mixed || *mesh != first["protos"][2])
                    && (contours || mesh["faces"].as_array().is_some_and(|f| f.len() == if mixed { 1 } else { 2 })),
                    "rebuild only the terrain mesh, retaining source and identities")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("changed"), changed));
            }
            16 => raw.events.push(Event::Text("0".into())),
            18 => {
                let reset = scene()?;
                let shown = ctx.data(|d| d.get_temp::<String>(egui::Id::new("qa-confirmed-value")));
                let zero = if contours { self.app.t("Automatic", "自动") } else { self.app.t("No limit", "不限") };
                check(shown.as_deref() == Some(zero), "display the meaning of zero")?;
                check((mixed || reset != recall("changed")?) && (contours || reset == recall("first")?),
                    "reset grid or remove the rim limit")?;
            }
            21 => {
                check(scene()? == recall("changed")?, "repeat terrain correction")?;
                if mixed {
                    check(self.app.selected_guides.len() == 1
                        && self.app.part_selection.as_ref().is_some_and(|p| p.edges.len() == 1),
                        "preserve source edge and guide selection")?;
                }
                key(raw, Key::Escape, Modifiers::NONE);
            }
            22 => {
                check(self.app.sculpt_value().is_none(), "finish terrain correction")?;
                key(raw, Key::Z, ctrl);
            }
            23 => {
                check(scene()? == recall("source")?, "one undo restores source")?;
                key(raw, Key::Y, ctrl);
            }
            24 => {
                check(scene()? == recall("changed")?, "redo revised terrain")?;
                key(raw, Key::S, ctrl);
            }
            28 | 35 => {
                check(!self.app.dirty, "save before closing terrain")?;
                self.app.run(ctx, Action::CloseProject);
            }
            33 => check(scene()? == recall("changed")? && self.app.sculpt_value().is_none(),
                "reopen terrain without a pending input")?,
            _ => {}
        }
        Ok(())
    }

    pub(super) fn terrain_contour_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "terrain-contour.fm";
        let path = self.path.with_file_name(file);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let scene = || -> Result<serde_json::Value, String> {
            let bytes = self.app.native.as_ref().unwrap().save(
                self.app.session.as_deref().unwrap(),
                self.app.modeling.revision().unwrap(),
                Some(&self.app.capture_native_view()),
            )?;
            let mut fm: serde_json::Value =
                serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            Ok(fm["scene"].take())
        };
        let saved = egui::Id::new("qa-terrain-contour");
        let recall = || ctx.data(|d| d.get_temp::<serde_json::Value>(saved)).ok_or("missing contour");
        let on_line = [2., 0.5, 4.];
        let guide = [3.5, 3.5, 1.];
        let ground = [0.6, 3.2, 0.];
        let footprint = [2., 2., 3.];
        match n {
            0 | 82 | 101 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                self.app.open_picked_project(ctx, crate::api::PickedFile {
                    name: file.into(),
                    bytes: fs::read(&path).map_err(|e| e.to_string())?,
                    path: Some(path),
                });
            }
            // Only the independent footprint, source edges and guide are fixtures.
            1 => self.app.replay_recipe(ctx, json!({"version":1,"action":"apply","unit":"m","steps":[
                {"op":"rectangle","origin":[1.25,1.25,3],"size":[1.5,1.5]},
                {"op":"linework","points":[[0.25,0.5,4],[3.75,0.5,4],[4.5,4.5,4]],"edges":[[0,1],[1,2]]},
                {"op":"add_guide","point":[3.5,3.5,1]}
            ]}))?,
            2 | 83 => {
                if n == 83 { check(scene()? == recall()?, "reopen stamped terrain")?; }
                self.app.run(ctx, Action::ShowPanel(crate::app::Panel::Terrain));
                if n == 2 { key(raw, Key::Num1, ctrl); }
            }
            3 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4..=6 | 26..=28 | 46..=48 | 58..=60 | 85..=87 => {
                let start = [4, 26, 46, 58, 85].into_iter().rfind(|&k| n >= k).unwrap();
                click(ctx, raw, n - start, "qa-terrain-menu")?;
            }
            8..=10 | 89..=91 => click(ctx, raw, n - if n < 11 { 8 } else { 89 }, "qa-terrain-height")?,
            11..=13 => {
                self.pointer(raw, on_line, button(n - 11))?;
                if n == 13 { self.pointer(raw, guide, None)?; }
            }
            14 => raw.events.push(Event::Text("3500mm".into())),
            15 | 24 | 37 | 69 | 74 | 96 => key(raw, Key::Enter, Modifiers::NONE),
            16..=18 | 20..=22 => self.pointer(raw, guide, button(n - if n < 19 { 16 } else { 20 }))?,
            19 => key(raw, Key::Escape, Modifiers::NONE),
            23 => raw.events.push(Event::Text("2m".into())),
            25 => {
                let model = scene()?;
                let wires = model["protos"][1]["edges"].as_array().ok_or("missing wire")?;
                check(wires.len() == 2 && wires.iter().all(|e| e["a"][2] == 3.5 && e["b"][2] == 3.5)
                    && model["guides"][0]["point"][2] == 2.0, "repeat height after Esc")?;
            }
            30..=32 => click(ctx, raw, n - 30, "qa-terrain-grid")?,
            33..=35 => self.pointer(raw, [0.; 3], button(n - 33))?,
            36 => raw.events.push(Event::Text("4m × 4m".into())),
            38 => {
                check(self.stored_groups()?[2]["terrain"].is_object(), "create grid under source")?;
                key(raw, Key::Space, Modifiers::NONE);
            }
            40..=42 => self.pointer(raw, [2., 0.5, 3.5], button(n - 40))?,
            43 => {
                let model = scene()?;
                ctx.data_mut(|d| d.insert_temp(saved, model));
            }
            50..=52 => click(ctx, raw, n - 50, "qa-terrain-drape")?,
            53..=55 | 70..=72 => self.pointer(raw, ground, button(n - if n < 56 { 53 } else { 70 }))?,
            56 => {
                let model = scene()?;
                let original = recall()?;
                check(model["protos"][1] == original["protos"][1]
                    && model["protos"][3] != original["protos"][3],
                    "drape just the selected edge, leaving the outside edge intact")?;
                ctx.data_mut(|d| d.insert_temp(saved, model));
            }
            62..=64 => click(ctx, raw, n - 62, "qa-terrain-stamp")?,
            65..=67 => self.pointer(raw, footprint, button(n - 65))?,
            68 => raw.events.push(Event::Text("750mm".into())),
            73 => raw.events.push(Event::Text("1.5m".into())),
            75 => {
                let model = scene()?;
                check(model["protos"][3]["edges"].as_array().is_some_and(|edges|
                    edges.iter().any(|e| e["a"][2] == 1.5)), "stamp a 1.5 m platform")?;
                ctx.data_mut(|d| d.insert_temp(saved.with("stamp"), model));
                key(raw, Key::Z, ctrl);
            }
            76 => {
                check(scene()? == recall()?, "undo only the stamp")?;
                key(raw, Key::Y, ctrl);
            }
            77 | 97 => {
                let model = scene()?;
                if n == 97 {
                    let mut expected = recall()?;
                    expected["guides"][0]["point"][2] = json!(1.25);
                    check(model == expected, "after reopen move only the guide")?;
                } else {
                    check(ctx.data(|d| d.get_temp::<serde_json::Value>(saved.with("stamp"))).as_ref()
                        == Some(&model), "redo platform")?;
                }
                ctx.data_mut(|d| d.insert_temp(saved, model));
                key(raw, Key::S, ctrl);
            }
            80 | 99 | 103 => {
                check(!self.app.dirty, "save before closing terrain")?;
                self.app.run(ctx, Action::CloseProject);
            }
            92..=94 => self.pointer(raw, [3.5, 3.5, 2.], button(n - 92))?,
            95 => raw.events.push(Event::Text("1250mm".into())),
            102 => check(scene()? == recall()?, "preserve the terrain, source and guide")?,
            _ => {}
        }
        Ok(())
    }

    pub(super) fn special_explode_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        phase: u16,
        terrain: bool,
    ) -> Result<bool, String> {
        // Exercise the same production tools as terrain-brush and solid-text.
        // Splice in a round trip between creation and the next edit.
        let (file, start, tag, index) = if terrain {
            ("terrain-explode.fm", 24, "terrain", 0usize)
        } else {
            ("solid-explode.fm", 29, "text3d", 1)
        };
        if phase < start {
            if !terrain {
                return self.solid_text_cycle(ctx, raw, phase, "solid-explode");
            }
            match phase {
                0..=19 => return self.terrain_cycle(ctx, raw, phase, true),
                20 => key(raw, Key::Space, Modifiers::NONE),
                _ => self.pointer(
                    raw,
                    [1.2, 0.9, 0.],
                    [None, Some(true), Some(false)][usize::from(phase - 21)],
                )?,
            }
            return Ok(true);
        }
        let n = phase - start;
        if n >= 12 {
            return if terrain {
                // Reset the top view before the real brush gesture, then lift
                // the centre to 600 mm and save after undo/redo.
                self.terrain_cycle(ctx, raw, if n < 14 { n - 11 } else { n + 6 }, true)
            } else {
                // Pick the restored letter and change I to O8墙.
                self.solid_text_cycle(ctx, raw, n + 12, "solid-explode")
            };
        }
        let id = egui::Id::new(file);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let recall = |label: &str| {
            ctx.data(|d| d.get_temp::<serde_json::Value>(id.with(label)))
                .ok_or("missing container snapshot")
        };
        let capture = |suffix: &str| {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                self.path.with_file_name(format!("{tag}-{suffix}.png")),
            )))
        };
        eprintln!(
            "{file} {n} selected={} enabled={}",
            self.app.selected.len(),
            self.app.enabled(Action::Explode, ctx)
        );
        match n {
            0 => {
                let scene = self.stored_view_scene()?;
                let group = &scene["groups"][index];
                check(
                    group[tag].is_object()
                        && group["children"].as_array().is_some_and(|c| c.len() == 1)
                        && json!(self.app.selected) == json!([group["uid"]])
                        && self.app.enabled(Action::Explode, ctx),
                    "select one editable container before exploding",
                )?;
                ctx.data_mut(|d| d.insert_temp(id.with("grouped"), scene));
                key(raw, Key::G, ctrl | Modifiers::SHIFT);
            }
            1 => {
                let before = recall("grouped")?;
                let scene = self.stored_view_scene()?;
                let child = &before["groups"][index]["children"][0];
                let lifted = &scene["groups"][index];
                check(
                    scene["groups"]
                        .as_array()
                        .is_some_and(|g| g.len() == index + 1)
                        && lifted["uid"] == child["uid"]
                        && lifted.get(tag).is_none()
                        && lifted.get("children").is_none()
                        && (terrain || scene["groups"][0] == before["groups"][0]),
                    "release only the original child, without parent metadata",
                )?;
                ctx.data_mut(|d| d.insert_temp(id.with("loose"), scene));
                capture("exploded");
            }
            2 => key(raw, Key::Z, ctrl),
            3 | 5 | 11 => {
                check(
                    self.stored_view_scene()? == recall("grouped")?,
                    "restore the complete container and its editable metadata",
                )?;
                if n == 3 {
                    key(raw, Key::Y, ctrl);
                }
                if n == 11 {
                    capture("restored");
                }
            }
            4 => {
                check(
                    self.stored_view_scene()? == recall("loose")?,
                    "repeat the one-step release",
                )?;
                key(raw, Key::Z, ctrl);
            }
            6 => key(raw, Key::S, ctrl),
            8 => self.app.run(ctx, Action::CloseProject),
            10 => self.child_values_cycle(ctx, raw, 46, file)?,
            7 | 9 => {}
            _ => unreachable!(),
        }
        Ok(true)
    }

    pub(super) fn terrain_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        explode: bool,
    ) -> Result<bool, String> {
        use crate::viewport::CubeFace;
        let file = if explode { "terrain-explode.fm" } else if n < 67 { "terrain-brush.fm" } else { "terrain-route.fm" };
        let path = self.path.with_file_name(file);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let flat = egui::Id::new("qa-terrain-flat");
        let hill = egui::Id::new("qa-terrain-hill");
        let recall = |id| ctx.data(|d| d.get_temp::<serde_json::Value>(id)).ok_or("missing terrain snapshot");
        match n {
            0 | 44 | 67 | 83 => {
                if n == 67 {
                    let hill = fs::read(self.path.with_file_name("terrain-brush.fm")).map_err(|e| e.to_string())?;
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&hill))
                        .map_err(|e| e.to_string())?;
                }
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                self.app.open_picked_project(ctx, crate::api::PickedFile {
                    name: file.into(),
                    bytes: fs::read(&path).map_err(|e| e.to_string())?,
                    path: Some(path),
                });
            }
            1 | 45 => {
                if n == 45 {
                    check(self.stored_groups()? == recall(hill)?, "reopen the raised grid")?;
                }
                self.app.run(ctx, Action::ShowPanel(crate::app::Panel::Terrain));
                self.app.run(ctx, Action::Standard(CubeFace::Top));
            }
            2 | 19 | 46 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            3..=5 | 20..=22 | 47..=49 => {
                click(ctx, raw, n - if n < 6 { 3 } else if n < 23 { 20 } else { 47 }, "qa-terrain-menu")?;
            }
            7..=9 => click(ctx, raw, n - 7, "qa-terrain-grid")?,
            24..=26 | 51..=53 => click(ctx, raw, n - if n < 27 { 24 } else { 51 }, "qa-terrain-deform")?,
            10 => raw.events.push(Event::Text("500mm".into())),
            11 | 28 | 61 => key(raw, Key::Enter, Modifiers::NONE),
            12..=14 => self.pointer(raw, [0.; 3], button(n - 12))?,
            15..=17 => {
                self.pointer(raw, [3., 2., 0.], button(n - 15))?;
                if n == 17 {
                    self.pointer(raw, [2., 1., 0.], None)?;
                }
            }
            18 => {
                let groups = self.stored_groups()?;
                check(groups[0]["terrain"].is_object(), "create a terrain group")?;
                let b = self.app.objects[0].bounds.ok_or("no grid bounds")?;
                check((b[1][0] - 3.).abs() < 1e-4 && (b[1][1] - 2.).abs() < 1e-4,
                    &format!("use the released corner: {b:?}"))?;
                ctx.data_mut(|d| d.insert_temp(flat, groups));
            }
            27 => raw.events.push(Event::Text("1m".into())),
            29..=31 | 54..=56 => {
                let (start, z) = if n < 32 { (29, 0.) } else { (54, 0.6) };
                self.pointer(raw, [1.5, 1., z], button(n - start))?;
                if n == 31 {
                    self.pointer(raw, [0.5, 1., 0.], None)?;
                }
            }
            32 => self.app.run(ctx, Action::Standard(CubeFace::Front)),
            33 => self.app.run(ctx, Action::FitModel),
            34..=36 => {
                self.pointer(raw, [1.5, 1., 0.6], button(n - 34))?;
                if n == 36 {
                    raw.events.push(Event::PointerGone);
                }
            }
            37 | 62 => {
                let host = self.app.native.as_ref().unwrap();
                let doc = host.run(crate::native::Job::Refresh(self.app.session.clone().unwrap()))?;
                let mesh = doc.mesh.ok_or("missing terrain geometry")?;
                let z = if n == 37 { 0.6 } else { 0.5 };
                check(mesh.edges.iter().flat_map(|e| e.points).any(|[x,y,h]|
                    (x-1.5).abs() < 1e-4 && (y-1.).abs() < 1e-4 && (h-z).abs() < 1e-4),
                    "lift the released point and continue on the same hill")?;
                let groups = self.stored_groups()?;
                ctx.data_mut(|d| d.insert_temp(hill, groups));
                key(raw, if n == 37 { Key::Z } else { Key::S }, ctrl);
            }
            38 => {
                check(self.stored_groups()? == recall(flat)?, "undo just the brush")?;
                key(raw, Key::Y, ctrl);
            }
            39 => {
                check(self.stored_groups()? == recall(hill)?, "redo the hill")?;
                key(raw, Key::S, ctrl);
            }
            42 | 65 | 81 | 86 => {
                check(!self.app.dirty, "save before closing terrain")?;
                self.app.run(ctx, Action::CloseProject);
            }
            57..=59 => self.pointer(raw, [1., 1., 0.3], button(n - 57))?,
            60 => {
                check(!self.app.dirty && self.stored_groups()? == recall(hill)?,
                    "a top-view click cannot resolve the rise")?;
                raw.events.push(Event::Text("-100mm".into()));
            }
            68 => check(self.stored_groups()? == recall(hill)?, "reopen the second brush edit")?,
            69 => self.app.run(ctx, Action::Standard(CubeFace::Top)),
            70 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            71 => self.app.run(ctx, Action::TerrainProfile),
            72..=74 => self.pointer(raw, [0., 1., 0.], button(n - 72))?,
            75..=77 => {
                self.pointer(raw, [3., 1., 0.], button(n - 75))?;
                if n == 77 {
                    self.pointer(raw, [2., 1., 0.25], None)?;
                }
            }
            78 | 85 => {
                let Some((id, bytes)) = self.app.test_profile() else { return Ok(false) };
                let csv = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
                let data = csv.lines().filter(|line| !line.starts_with('#')).skip(1).collect::<Vec<_>>();
                // Reopening resets the brush radius to 3 m. The second
                // stroke lowers both endpoints by 50 mm as well as the peak.
                check(data == [
                    "0.000,0.000,1.000,-0.050",
                    "1.000,1.000,1.000,0.207",
                    "2.000,2.000,1.000,0.207",
                    "3.000,3.000,1.000,-0.050",
                ], &format!("profile stations: {data:?}"))?;
                let key_id = egui::Id::new("qa-terrain-route");
                let sampled = (id.to_owned(), bytes.to_vec());
                if n == 78 {
                    ctx.data_mut(|d| d.insert_temp(key_id, sampled));
                    key(raw, Key::S, ctrl);
                } else {
                    check(ctx.data(|d| d.get_temp(key_id)) == Some(sampled), "same profile and CSV after reopen")?;
                }
            }
            84 => self.app.run(ctx, Action::ShowPanel(crate::app::Panel::Terrain)),
            _ => {}
        }
        Ok(true)
    }

    // The editor prepares outlines asynchronously. Only proceed once the
    // actual dialog controls are visible and the new preview can be accepted.
    pub(super) fn solid_text_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        suite: &str,
    ) -> Result<bool, String> {
        let mixed = suite == "solid-mixed";
        let file = match suite {
            "solid-mixed" => "solid-mixed.fm",
            "solid-explode" => "solid-explode.fm",
            _ => "solid-text.fm",
        };
        let bidi = mixed && cfg!(windows);
        let replacement = if bidi { "A אב 12 方" } else if mixed { "A 12 方" } else { "O8墙" };
        if mixed && (34..46).contains(&n) {
            if bidi {
                if ctx.data(|d| d.get_temp::<egui::Pos2>(egui::Id::new("qa-sign-text"))).is_none() {
                    return Ok(false);
                }
                match n {
                    34..=36 => click(ctx, raw, n - 34, "qa-sign-font")?,
                    38 => click(ctx, raw, 0, "qa-sign-menu")?,
                    39 => scroll_to_option(ctx, raw, "sign", "Arial")?,
                    42..=44 => click(ctx, raw, n - 42, "qa-sign-Arial")?,
                    _ => {}
                }
            }
            return Ok(true);
        }
        let n = if mixed && n >= 46 { n - 12 } else { n };
        let path = self.path.with_file_name(file);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let snapshot = || self.stored_groups();
        let original = egui::Id::new("qa-sign-original");
        let updated = egui::Id::new("qa-sign-updated");
        let recall = |id| ctx.data(|d| d.get_temp::<serde_json::Value>(id)).ok_or("missing saved sign");
        match n {
            0 | 23 | 49 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                self.app.open_picked_project(ctx, crate::api::PickedFile {
                    name: file.into(),
                    bytes: fs::read(&path).map_err(|e| e.to_string())?,
                    path: Some(path),
                });
            }
            1 => self.app.replay_recipe(ctx, json!({
                "version":1,"action":"apply","unit":"m","steps":[{"op":"box","size":[4,3,2]}]
            }))?,
            2 | 24 => self.app.run(ctx, Action::Standard(crate::viewport::CubeFace::Right)),
            3 | 25 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            29 => {
                check(self.app.solid_text_target().is_some() && self.app.enabled(Action::EnterGroup, ctx),
                    "pick the reopened sign as a group")?;
                self.app.run(ctx, Action::EnterGroup);
            }
            30..=32 => self.pointer(raw, [4.05, 1.5, 1.125], button(n - 30))?,
            4 | 33 => {
                if n == 33 {
                    check(self.app.edit_path.len() == 1 && self.app.part_selection.is_some(),
                        "pick the letter itself inside the sign")?;
                }
                let action = if n == 4 { Action::NewSolidText } else { Action::EditSolidText };
                check(self.app.enabled(action, ctx), "enable the sign editor after a viewport pick")?;
                ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new("qa-sign-text")));
                self.app.run(ctx, action);
            }
            5..=9 | 34..=38 => {
                check(self.app.edit_path.is_empty() && self.app.solid_text_modal(), "open the 3D text editor at the root")?;
                if ctx.data(|d| d.get_temp::<egui::Pos2>(egui::Id::new("qa-sign-text"))).is_none() {
                    return Ok(false);
                }
                let (start, text) = if n < 10 { (5, "I") } else { (34, replacement) };
                number(ctx, raw, n - start, "qa-sign-text", text)?;
            }
            10..=12 | 39..=41 => {
                check(self.app.solid_text_modal(), "wait for the sign preview")?;
                if ctx.data(|d| d.get_temp::<egui::Pos2>(egui::Id::new("qa-sign-apply"))).is_none() {
                    return Ok(false);
                }
                click(ctx, raw, n - if n < 13 { 10 } else { 39 }, "qa-sign-apply")?;
            }
            13..=15 => {
                check(self.app.solid_text_placement(), "preview the sign on the right wall")?;
                self.pointer(raw, [4., 1.5, 1.], button(n - 13))?;
                if n == 15 {
                    raw.events.push(Event::PointerGone);
                }
            }
            16 => {
                let groups = snapshot()?;
                check(groups[1]["text3d"]["settings"]["text"] == "I"
                    && groups[1]["children"].as_array().is_some_and(|c| c.len() == 1),
                    "create one letter on the wall")?;
                let host = self.app.native.as_ref().unwrap();
                let doc = host.run(crate::native::Job::Refresh(self.app.session.clone().unwrap()))?;
                let mesh = doc.mesh.ok_or("missing sign geometry")?;
                let points = mesh.edges.iter().flat_map(|edge| edge.points);
                check(points.clone().any(|[x,y,z]| (x-4.05).abs() < 1e-5
                    && (y-1.5).abs() < 0.2 && (z-1.).abs() < 1e-5)
                    && points.filter(|p| p[0] > 4.).all(|p| (p[0]-4.05).abs() < 1e-5),
                    "extrude along the released face normal")?;
                ctx.data_mut(|d| d.insert_temp(original, groups));
                key(raw, Key::Z, ctrl);
            }
            17 => {
                check(snapshot()? == json!([recall(original)?[0]]), "undo just the sign")?;
                key(raw, Key::Y, ctrl);
            }
            18 | 44 => {
                check(snapshot()? == recall(if n == 18 { original } else { updated })?, "redo the sign")?;
                if mixed && n == 44 {
                    if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                            std::path::PathBuf::from(dir).join("solid-mixed.png"),
                        )));
                    }
                }
                key(raw, Key::S, ctrl);
            }
            21 | 47 | 51 => {
                check(!self.app.dirty, "save before closing the sign project")?;
                self.app.run(ctx, Action::CloseProject);
            }
            26..=28 => {
                if n == 26 {
                    check(snapshot()? == recall(original)?, "reopen the first sign")?;
                }
                self.pointer(raw, [4.05, 1.5, 1.125], button(n - 26))?;
            }
            42 => {
                let groups = snapshot()?;
                let old = recall(original)?;
                check(groups[0] == old[0] && groups[1]["uid"] == old[1]["uid"]
                    && groups[1]["xform"] == old[1]["xform"]
                    && groups[1]["text3d"]["settings"]["text"] == replacement
                    && (!bidi || groups[1]["text3d"]["settings"]["font"] == "Arial")
                    && groups[1]["children"].as_array().is_some_and(|c| {
                        c.len() == replacement.split_whitespace().flat_map(str::chars).count()
                    }),
                    "keep the sign placement and wall when rebuilding the letters")?;
                ctx.data_mut(|d| d.insert_temp(updated, groups));
                key(raw, Key::Z, ctrl);
            }
            43 => {
                check(snapshot()? == recall(original)? && !self.app.dirty, "undo the letter rebuild")?;
                key(raw, Key::Y, ctrl);
            }
            50 => {
                check(snapshot()? == recall(updated)?, "reopen the rebuilt letters")?;
                if bidi {
                    let doc: serde_json::Value = serde_json::from_slice(&fs::read(path)
                        .map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                    let scene = &doc["scene"];
                    let mut letters = Vec::new();
                    for child in scene["groups"][1]["children"].as_array().ok_or("letter groups")? {
                        let proto = child["proto"].as_u64().ok_or("letter proto")? as usize;
                        let left = scene["protos"][proto]["edges"].as_array().ok_or("letter edges")?
                            .iter().filter_map(|e| e["a"][0].as_f64()).reduce(f64::min).ok_or("glyph x")?;
                        letters.push((left, child["name"].as_str().ok_or("letter name")?));
                    }
                    let order = |v: &[(f64, &str)]| v.iter().map(|(_, name)| *name).collect::<String>();
                    check(order(&letters) == "Aאב12方", "preserve logical glyph owners")?;
                    letters.sort_by(|a, b| a.0.total_cmp(&b.0));
                    check(order(&letters) == "A12בא方", "keep numbers LTR inside the RTL span")?;
                    check(ctx.fonts_mut(|fonts| {
                        [egui::FontId::proportional(14.), crate::chrome::medium(14.)]
                            .iter().all(|id| replacement.chars().all(|c| fonts.has_glyph(id, c)))
                    }), "show the sign name and letter rows without missing glyphs")?;
                }
            }
            _ => {}
        }
        Ok(true)
    }

    pub(super) fn annotation_values_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        suite: &str,
    ) -> Result<(), String> {
        let ime = suite == "leader-ime";
        let file = if ime { "leader-ime.fm" } else { "annotation-values.fm" };
        let path = self.path.with_file_name(file);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let inspect = |delta: f64| -> Result<(), String> {
            let bytes = self.app.native.as_ref().unwrap().save(
                self.app.session.as_deref().unwrap(),
                self.app.modeling.revision().unwrap(),
                None,
            )?;
            let file: serde_json::Value =
                serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            let scene = &file["scene"];
            let d = &scene["dimensions"][0];
            let l = &scene["text_labels"][0];
            let close =
                |x: &serde_json::Value, v: f64| x.as_f64().is_some_and(|a| (a - v).abs() < 1e-5);
            check(
                d["anchors"]["a"]["edge"].is_number()
                    && d["anchors"]["b"]["edge"].is_number()
                    && close(&d["a"][1], 0.)
                    && close(&d["b"][1], 0.)
                    && close(&d["offset"][1], 0.5 + delta),
                "move the dimension line and preserve its anchors",
            )?;
            check(
                l["text"] == (if ime { "北墙\nWall A" } else { "Facade" })
                    && l["anchor"] == json!([0., 2., 0.])
                    && close(&l["offset"][0], 1.)
                    && close(&l["offset"][1], -0.5 + delta),
                "move only the leader text by the same distance",
            )?;
            Ok(())
        };
        eprintln!(
            "{suite} {n} dims={:?} labels={:?}",
            self.app.annotations.selected_dimensions, self.app.annotations.selected_labels
        );
        // Exercise an IME candidate on the same anchored dimension and
        // label. Continue through movement, history and reopening.
        if ime && (19..=23).contains(&n) {
            check(self.app.annotation_modal(), "keep editing the leader until explicit apply")?;
            match n {
                19 => raw.events.extend([
                    Event::Ime(egui::ImeEvent::Enabled),
                    Event::Ime(egui::ImeEvent::Preedit("beiqiang".into())),
                ]),
                20 => key(raw, Key::Enter, ctrl),
                21 => {
                    raw.events.push(Event::Ime(egui::ImeEvent::Commit("北墙".into())));
                    key(raw, Key::Enter, ctrl);
                }
                22 => key(raw, Key::Enter, plain),
                23 => raw.events.push(Event::Text("Wall A".into())),
                _ => unreachable!(),
            }
            return Ok(());
        }
        let n = if ime && n >= 24 { n - 4 } else { n };
        match n {
            0 | 41 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: file.into(),
                        bytes: fs::read(&path).map_err(|e| e.to_string())?,
                        path: Some(path),
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[{"op":"rectangle","size":[2,2]}]}),
            )?,
            2 | 42 => key(raw, Key::Num1, ctrl),
            3 | 43 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4 => key(raw, Key::D, plain),
            5..=7 => self.pointer(raw, [1., 0., 0.], button(n - 5))?,
            8..=10 => self.pointer(raw, [1., 0.5, 0.], button(n - 8))?,
            11 => key(raw, Key::X, plain),
            12..=14 => self.pointer(raw, [0., 2., 0.], button(n - 12))?,
            15..=17 => self.pointer(raw, [1., 1.5, 0.], button(n - 15))?,
            18 => key(raw, Key::A, ctrl),
            19 => raw.events.push(Event::Text("Facade".into())),
            20 => key(raw, Key::Enter, ctrl),
            21 => key(raw, Key::Space, plain),
            22..=24 => self.pointer(raw, [0.5, 1.75, 0.], button(n - 22))?,
            25..=27 => {
                self.pointer(raw, [1., 0.5, 0.], button(n - 25))?;
                raw.modifiers = ctrl;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = ctrl;
                }
            }
            28 => {
                check(
                    self.app.annotations.selected_dimensions == [0] && self.app.annotations.selected_labels == [0] && self.app.selected.is_empty(),
                    "select just the two annotations",
                )?;
                inspect(0.)?;
                key(raw, Key::M, plain);
            }
            29 | 30 => self.pointer(raw, [1., 0.5, 0.], button(n - 29))?,
            31 | 32 => self.pointer(raw, [1., 0.625, 0.], if n == 32 { Some(false) } else { None })?,
            33 => {
                check(self.app.last_motion().is_some(), "correct a released dimension drag")?;
                inspect(0.125)?;
                raw.events.push(Event::Text("250mm".into()));
            }
            34 => key(raw, Key::Enter, plain),
            35 | 37 => {
                inspect(0.25)?;
                key(raw, if n == 35 { Key::Z } else { Key::S }, ctrl);
            }
            36 => {
                inspect(0.)?;
                key(raw, Key::Y, ctrl);
            }
            38 | 40 => {}
            39 | 56 => {
                check(!self.app.dirty, "saved annotation placement")?;
                self.app.run(ctx, Action::CloseProject);
            }
            44..=46 => self.pointer(raw, [1., 0.75, 0.], button(n - 44))?,
            47 => {
                inspect(0.25)?;
                check(
                    self.app.annotations.selected_dimensions == [0],
                    "pick the moved dimension after reopening",
                )?;
                let pixel = self.app.viewport.replay_position([1., 0.375, 0.]).ok_or("missing dimension center")?;
                ctx.data_mut(|d| d.insert_temp(egui::Id::new("annotation-pivot"), (pixel, self.app.viewport.camera_pose())));
            }
            48..=51 => {
                let mut pos = self.app.viewport.replay_cube_center().ok_or("missing view cube")?;
                if n >= 50 {
                    pos += egui::vec2(-120., 84.);
                }
                raw.events.push(Event::PointerMoved(pos));
                if n == 49 || n == 51 {
                    raw.events.push(Event::PointerButton {
                        pos, button: PointerButton::Primary, pressed: n == 49, modifiers: plain,
                    });
                }
            }
            52 => {
                let (pixel, camera) = ctx.data(|d| d.get_temp::<(egui::Pos2, crate::viewport::HomeCamera)>(egui::Id::new("annotation-pivot"))).ok_or("missing original camera")?;
                let after = self.app.viewport.replay_position([1., 0.375, 0.]).ok_or("lost dimension")?;
                check(self.app.viewport.camera_pose() != camera && pixel.distance(after) < 0.05, "hold the dimension center during cube drag")?;
                check(self.app.annotations.selected_dimensions == [0], "keep selected dimension")?;
                for mode in [Action::TwoPoint, Action::Perspective, Action::Parallel] {
                    self.app.run(ctx, mode);
                    let p = self.app.viewport.replay_position([1., 0.375, 0.])
                        .ok_or("dimension left the pane after switching projection")?;
                    check(pixel.distance(p) < 0.1, "hold the dimension center across projections")?;
                }
                key(raw, Key::Num1, ctrl);
            }
            53 => key(raw, Key::Z, ctrl | Modifiers::ALT),
            54 => {}
            55 => {
                check(
                    self.app.viewport.camera_pose().target == [1., 0.375, 0.],
                    "zoom to the selected dimension including the offset",
                )?;
                inspect(0.25)?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let file = std::path::PathBuf::from(dir).join(format!("{suite}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(file)));
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn aid_values_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        suite: &str,
    ) -> Result<(), String> {
        let weld = suite == "aid-weld";
        let file = if weld { "aid-weld.fm" } else { "aid-values.fm" };
        let path = self.path.with_file_name(file);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let inspect = |y: f64, turned: bool| -> Result<(), String> {
            let bytes = self.app.native.as_ref().unwrap().save(
                self.app.session.as_deref().unwrap(),
                self.app.modeling.revision().unwrap(),
                None,
            )?;
            let file: serde_json::Value =
                serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            let scene = &file["scene"];
            if weld && y != 1.5 {
                check(
                    self.app.objects.len() == 2
                        && self.app.objects.iter().any(|o| {
                            o.bounds.is_some_and(|[a, b]| {
                                (a[1] - 3.5).abs() < 1e-5 && (b[1] - 5.5).abs() < 1e-5
                            })
                        }),
                    "restore the original neighbour",
                )?;
            }
            let point = &scene["guides"][0]["point"];
            let dim = &scene["dimensions"][0];
            let close =
                |x: &serde_json::Value, v: f64| x.as_f64().is_some_and(|a| (a - v).abs() < 1e-5);
            check(
                dim["anchors"]["a"]["edge"].is_number() && dim["anchors"]["b"]["edge"].is_number(),
                "dimension keeps both anchors",
            )?;
            if turned {
                check(
                    close(&point[0], -0.25) && close(&point[1], -0.75),
                    "guide turns around the same corner",
                )?;
                check(
                    close(&dim["a"][1], y)
                        && close(&dim["b"][1], y)
                        && close(&dim["offset"][1], 0.5)
                        && (dim["a"][0].as_f64().unwrap() - dim["b"][0].as_f64().unwrap()).abs()
                            == 2.,
                    "dimension follows the half turn",
                )?;
            } else {
                check(
                    close(&point[0], 0.25) && close(&point[1], 1. + y),
                    "move guide by corrected amount",
                )?;
                check(
                    close(&dim["a"][1], y)
                        && close(&dim["b"][1], y)
                        && close(&dim["offset"][1], 0.5),
                    "both anchors move once without doubling the offset",
                )?;
            }
            Ok(())
        };
        eprintln!(
            "{suite} {n} selections={} guides={}",
            self.app.selected.len(),
            self.app.selected_guides.len()
        );
        match n {
            0 | 56 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: file.into(),
                        bytes: fs::read(&path).map_err(|e| e.to_string())?,
                        path: Some(path),
                    },
                );
            }
            1 => {
                let mut steps = vec![
                    json!({"op":"rectangle","size":[2,2]}),
                    json!({"op":"add_guide","point":[0.25,1,0],"origin":[0.125,1,0]}),
                ];
                if weld {
                    steps.push(json!({"op":"rectangle","size":[2,2],"origin":[0,3.5,0]}));
                }
                self.app.replay_recipe(
                    ctx,
                    json!({"version":1,"action":"apply","unit":"m","steps":steps}),
                )?;
            }
            2 | 57 => key(raw, Key::Num1, ctrl),
            3 | 58 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4 => key(raw, Key::D, plain),
            5..=7 => self.pointer(raw, [1., 0., 0.], button(n - 5))?,
            8..=10 => self.pointer(raw, [1., 0.5, 0.], button(n - 8))?,
            11 | 31 => key(raw, Key::Space, plain),
            12..=14 => self.pointer(raw, [1., 1., 0.], button(n - 12))?,
            15..=17 | 18..=20 | 35..=37 | 62..=64 => {
                let (start, point) = match n {
                    15..=17 => (15, [1., 0.5, 0.]),
                    18..=20 => (18, [0.25, 1., 0.]),
                    35..=37 => (35, [0.25, 1.25, 0.]),
                    _ => (62, [-0.25, -0.75, 0.]),
                };
                self.pointer(raw, point, button(n - start))?;
                raw.modifiers = ctrl;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = ctrl;
                }
            }
            21 => {
                check(
                    self.app.annotations.selected_dimensions == [0]
                        && self.app.selected_guides.len() == 1
                        && self
                            .app
                            .part_selection
                            .as_ref()
                            .is_some_and(|p| p.counts() == [0, 0, 1]),
                    "pick one face, dimension and guide",
                )?;
                check(
                    self.app.multi_selection_text().is_some_and(|(n, _)| n == 3),
                    "include annotations in selected count",
                )?;
                key(raw, Key::M, plain);
            }
            22 => raw.events.push(Event::Text(
                if weld { "0,1.5m,0" } else { "0,125mm,0" }.into(),
            )),
            23 | 25 | 47 | 49 => key(raw, Key::Enter, plain),
            24 => {
                if weld {
                    check(
                        self.app.objects.len() == 1 && self.app.last_motion().is_some(),
                        "correct a dimensioned join",
                    )?;
                }
                inspect(if weld { 1.5 } else { 0.125 }, false)?;
                raw.events.push(Event::Text("250mm".into()));
            }
            26 | 30 | 51 => {
                inspect(0.25, false)?;
                if n != 30 {
                    key(raw, if n == 26 { Key::Z } else { Key::Y }, ctrl);
                }
            }
            27 => inspect(0., false)?,
            28 => key(raw, Key::Y, ctrl),
            29 | 54 | 66 => {}
            32..=34 => self.pointer(raw, [1., 1.25, 0.], button(n - 32))?,
            38 => {
                check(
                    self.app.annotations.selected_dimensions.is_empty()
                        && self.app.selected_guides.len() == 1,
                    "select just the guide and face",
                )?;
                key(raw, Key::Q, plain);
            }
            39 => key(raw, Key::ArrowUp, plain),
            40..=42 => self.pointer(raw, [0., 0.25, 0.], button(n - 40))?,
            43..=45 => self.pointer(raw, [2., 0.25, 0.], button(n - 43))?,
            46 => raw.events.push(Event::Text("45°".into())),
            48 => {
                check(self.app.last_motion().is_some(), "correct a mixed turn")?;
                raw.events.push(Event::Text("180°".into()));
            }
            50 | 52 | 59 | 65 => {
                inspect(0.25, true)?;
                if n == 50 {
                    key(raw, Key::Z, ctrl);
                }
                if n == 59 {
                    self.pointer(raw, [-1., -0.75, 0.], None)?;
                }
                if n == 65 {
                    check(
                        self.app.selected_guides.len() == 1
                            && self
                                .app
                                .part_selection
                                .as_ref()
                                .is_some_and(|p| p.counts() == [0, 0, 1]),
                        "pick saved guide and face",
                    )?;
                    if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                        let file = std::path::PathBuf::from(dir).join(format!("{suite}.png"));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                            egui::UserData::new(file),
                        ));
                    }
                }
            }
            53 => key(raw, Key::S, ctrl),
            55 | 67 => {
                check(!self.app.dirty, "save corrected guide and anchors")?;
                self.app.run(ctx, Action::CloseProject);
            }
            60..=61 => self.pointer(raw, [-1., -0.75, 0.], button(n - 59))?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn multi_values_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "multi-values.fm";
        let path = self.path.with_file_name(file);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let bounds = |x: f32, y: f32, w: f32, h: f32| {
            self.app.objects.iter().any(|o| {
                o.bounds.is_some_and(|[a, b]| {
                    (a[0] - x).abs() < 1e-5
                        && (a[1] - y).abs() < 1e-5
                        && (b[0] - x - w).abs() < 1e-5
                        && (b[1] - y - h).abs() < 1e-5
                })
            })
        };
        let moved = |d: f32| {
            bounds(2. + d, 0., 1. - d, 1.)
                && bounds(4. + d, 0., 1. - d, 1.)
                && bounds(6. + d, 0., 1., 1.)
                && bounds(8., 0., 1., 1.)
        };
        let turned = || {
            bounds(0., 1.5, 1., 0.5)
                && bounds(0., 3.5, 1., 0.5)
                && bounds(0., 5.5, 1., 1.)
                && bounds(8., 0., 1., 1.)
        };
        eprintln!("multi-values {n} selected={}", self.app.selected.len());
        match n {
            0 | 56 => {
                if n==0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e|e.to_string())?;
                }
                self.app.open_picked_project(ctx,crate::api::PickedFile{
                    name:file.into(),bytes:fs::read(&path).map_err(|e|e.to_string())?,path:Some(path),
                });
            }
            1 => self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","unit":"m","steps":[
                {"op":"build_mesh","mesh":{"points":[[-1,-2,0],[-1,8,0],[0,0,0],[1,0,0],[1,1,0]],"edges":[[0,1],[2,3],[3,4]],"faces":[]}},
                {"op":"rectangle","size":[1,1],"origin":[2,0,0]},
                {"op":"rectangle","size":[1,1],"origin":[4,0,0]},
                {"op":"rectangle","as":"p","size":[1,1],"origin":[6,0,0]},
                {"op":"make_component","target":{"ref":"p"}},
                {"op":"instance","target":{"ref":"p"},"origin":[8,0,0]}
            ]}))?,
            2 | 57 => key(raw,Key::Num1,ctrl),
            3 | 58 => {
                self.app.run(ctx,Action::Parallel);
                self.app.run(ctx,Action::FitModel);
            }
            4..=12 | 28..=36 | 59..=67 => {
                let (i,points) = match n {
                    4..=12 => (n-4,[[2.,0.5,0.],[4.,0.5,0.],[6.5,0.5,0.]]),
                    28..=36 => (n-28,[[7.,0.5,0.],[4.75,0.5,0.],[2.75,0.5,0.]]),
                    _ => (n-59,[[0.5,1.75,0.],[0.5,3.75,0.],[0.5,6.,0.]]),
                };
                self.pointer(raw,points[usize::from(i/3)],button(i%3))?;
                if i>=3 {
                    raw.modifiers=ctrl;
                    if let Some(Event::PointerButton{modifiers,..})=raw.events.last_mut(){*modifiers=ctrl;}
                }
            }
            13 | 37 | 68 => {
                let expected=if n==13 {[0,2,0]}else{[0,0,2]};
                check(self.app.selected.len()==3 && self.app.part_selection.as_ref().is_some_and(|p|p.counts()==expected),
                    "two local picks plus one whole instance")?;
                let summary = match (n, self.app.chinese) {
                    (13, true) => "2 条边 · 1 个组件实例",
                    (13, false) => "2 edges · 1 component instance",
                    (_, true) => "2 个面 · 1 个组件实例",
                    (_, false) => "2 faces · 1 component instance",
                };
                check(self.app.tool_hint(false).contains(summary), "mixed selection labels")?;
                if n != 68 {
                    key(raw, if n == 13 { Key::M } else { Key::Q }, plain);
                }
            }
            14 => key(raw,Key::ArrowRight,plain),
            15..=17 => {
                let crate::app::Gesture::MoveLinked { grip, .. } = &self.app.gesture else {
                    return Err("expected the active multi-selection grip".into());
                };
                let mut target = grip.anchor.position.map(|v| v as f32);
                eprintln!("multi-values initial anchor {target:?}");
                target[0] += 0.35;
                self.pointer(raw,target,button(n-15))?;
            }
            18 => {
                check(self.app.last_motion().is_some_and(|(ids,_)|ids.len()==3),"capture three owners")?;
                raw.events.push(Event::Text("250mm".into()));
            }
            19 | 21 | 49 => key(raw,Key::Enter,plain),
            20 => {
                check(moved(0.25),"move two left edges and the full instance")?;
                raw.events.push(Event::Text("500mm".into()));
            }
            22 | 26 | 51 => check(moved(0.5),"half metre with stationary right edges and outside peer")?,
            23 => key(raw,Key::Z,ctrl),
            24 => check(moved(0.),"undo the complete selection once")?,
            25 | 52 => key(raw,Key::Y,ctrl),
            27 => key(raw,Key::Space,plain),
            38 => key(raw,Key::ArrowUp,plain),
            39..=41 => self.pointer(raw,[1.,0.,0.],button(n-39))?,
            42..=44 => self.pointer(raw,[3.,0.,0.],button(n-42))?,
            45..=47 => self.pointer(raw,[2.,1.,0.],button(n-45))?,
            48 => {
                check(self.app.last_motion().is_some_and(|(ids,a)|ids.len()==3 && (a-45.).abs()<2.),"turn all three about the picked corner")?;
                raw.events.push(Event::Text("90°".into()));
            }
            50 | 53 | 69 => {
                check(turned(),"turn both faces and the instance with the same pivot")?;
                if n==50 {key(raw,Key::Z,ctrl);}
                if n==53 {key(raw,Key::S,ctrl);}
                if n==69 && let Some(dir)=std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let file=std::path::PathBuf::from(dir).join("multi-values.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(file)));
                }
            }
            54 | 70 => {}
            55 | 71 => {
                check(!self.app.dirty,"saved multi-selection")?;
                self.app.run(ctx,Action::CloseProject);
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    // Each first copy and its 2x extension are distinct edits. Compare the
    // selected rows against the actual children in that revision's FM scene.
    pub(super) fn child_copy_history_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        suite: &str,
    ) -> Result<(), String> {
        let mixed = suite == "child-mixed-history";
        let turn = suite == "child-turn-history";
        let file = format!("{suite}.fm");
        let n = if !mixed && n >= 11 { n + 9 } else { n };
        let plain = Modifiers::NONE;
        let ctrl = Modifiers::COMMAND | Modifiers::CTRL;
        let parent = usize::from(!mixed);
        let id = egui::Id::new(suite);
        let recall = |step: u16| {
            ctx.data(|d| d.get_temp::<serde_json::Value>(id.with(step)))
                .ok_or("missing child copy snapshot")
        };
        let capture = |label: &str| {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                self.path.with_file_name(format!("{suite}-{label}.png")),
            )))
        };
        let verify = |scene: &serde_json::Value, count: usize| -> Result<(), String> {
            let before = recall(20)?;
            let source = &before["groups"][parent];
            let container = &scene["groups"][parent];
            let rows = container["children"]
                .as_array()
                .ok_or("missing group members")?;
            check(
                self.app.edit_path.len() == 1
                    && self.app.python_console.edit_ids.len() == 1
                    && source["uid"] == self.app.python_console.edit_ids[0]
                    && container["uid"] == source["uid"]
                    && container["xform"] == source["xform"]
                    && scene["groups"]
                        .as_array()
                        .is_some_and(|g| g.len() == parent + 1)
                    && rows.len() == 2 + count,
                "remain in the original parent, without extra roots or children",
            )?;
            let selected =
                |row: &serde_json::Value| self.app.selected.iter().any(|id| row["uid"] == *id);
            if mixed {
                let p = self
                    .app
                    .part_selection
                    .as_ref()
                    .ok_or("missing mixed subgroup selection")?;
                let local = p
                    .parts()
                    .find(|p| !p.closed())
                    .ok_or("missing loose selection")?;
                let sheet = rows
                    .iter()
                    .find(|r| !r["children"].is_array())
                    .ok_or("missing loose panel")?;
                let mesh = &scene["protos"]
                    [sheet["proto"].as_u64().ok_or("missing loose definition")? as usize];
                let first = source["children"]
                    .as_array()
                    .and_then(|c| c.iter().find(|r| r["children"].is_array()))
                    .ok_or("missing original subgroup")?;
                let groups = rows
                    .iter()
                    .filter(|r| r["children"].is_array())
                    .collect::<Vec<_>>();
                check(
                    groups.len() == count + 1
                        && groups.contains(&first)
                        && groups.iter().all(|r| {
                            selected(r)
                                == if count == 0 {
                                    r["uid"] == first["uid"]
                                } else {
                                    r["uid"] != first["uid"]
                                }
                        })
                        && p.matches(&self.app.selected)
                        && p.partial()
                        && p.parts().count() == 1 + count.max(1)
                        && p.parts().filter(|r| r.closed()).count() == count.max(1)
                        && sheet["uid"] == local.id
                        && p.counts() == [0, 3 * count, count.max(1)]
                        && (4..4 + 3 * count).all(|i| local.edges.contains(&i))
                        && if count == 0 {
                            local.faces == [0]
                        } else {
                            (1..=count).all(|i| local.faces.contains(&i))
                        },
                    "select only the intended subgroup rows and loose face or new welded rims",
                )?;
                check(
                    mesh["edges"]
                        .as_array()
                        .is_some_and(|e| e.len() == 4 + 3 * count)
                        && mesh["faces"]
                            .as_array()
                            .is_some_and(|f| f.len() == 1 + count)
                        && (0..=count).all(|i| {
                            let y = i as f64;
                            groups.iter().filter(|g| g["xform"][13] == y).count() == 1
                                && mesh["faces"][i]["vertices"].as_array().is_some_and(|v| {
                                    v.len() == 4
                                        && [
                                            [0., y, 0.],
                                            [1., y, 0.],
                                            [1., y + 1., 0.],
                                            [0., y + 1., 0.],
                                        ]
                                        .iter()
                                        .all(|c| v.contains(&json!(c)))
                                })
                        }),
                    "one shared seam per panel and the matching closed copy beside it",
                )?;
            } else {
                check(
                    scene["groups"][0] == before["groups"][0]
                        && scene["protos"] == before["protos"]
                        && rows[0] == source["children"][0]
                        && rows[1] == source["children"][1]
                        && self.app.editable_child_selection(count.max(1))
                        && self.app.selected.len() == count.max(1)
                        && rows.iter().enumerate().all(|(i, r)| {
                            r["component"] == true
                                && r["proto"] == scene["groups"][0]["proto"]
                                && selected(r) == if count == 0 { i == 0 } else { i >= 2 }
                        }),
                    "select only the intended instances and preserve the source, peer and external definition",
                )?;
                for (i, row) in rows.iter().skip(2).enumerate() {
                    let transform = &row["xform"];
                    let (c, s, y) = if !turn {
                        (1., 0., 2. * (i + 1) as f64)
                    } else if i == 0 {
                        (0., 1., 0.)
                    } else {
                        (-1., 0., 0.)
                    };
                    check(
                        [
                            (0usize, c),
                            (1, s),
                            (4, -s),
                            (5, c),
                            (12, 2.),
                            (13, y),
                            (14, 0.),
                        ]
                        .iter()
                        .all(|&(j, v)| transform[j].as_f64().is_some_and(|x| (x - v).abs() < 1e-8)),
                        "place each child at its own distance or rotation about the picked pivot",
                    )?;
                }
            }
            Ok(())
        };
        eprintln!(
            "{suite} {n} scope={:?} selected={:?} rows={:?}",
            self.app.edit_path,
            self.app.selected,
            self.app.part_selection.as_ref().map(|p| p.counts())
        );
        match n {
            0..=19 if mixed => self.mixed_review_cycle(ctx, raw, n, &file)?,
            0..=10 => self.child_values_cycle(ctx, raw, n, &file)?,
            20 | 32 | 35 => {
                let scene = self.stored_view_scene()?;
                ctx.data_mut(|d| d.insert_temp(id.with(n), scene.clone()));
                verify(
                    &scene,
                    if n == 20 {
                        0
                    } else if n == 32 {
                        1
                    } else {
                        2
                    },
                )?;
                if n == 20 {
                    key(raw, if turn { Key::Q } else { Key::M }, plain);
                }
            }
            21 if turn => key(raw, Key::ArrowUp, plain),
            22..=24 if !mixed => self.pointer(
                raw,
                [2., 0., 0.],
                [None, Some(true), Some(false)][usize::from(n - 22)],
            )?,
            25..=27 if turn => self.pointer(
                raw,
                [3., 0., 0.],
                [None, Some(true), Some(false)][usize::from(n - 25)],
            )?,
            28 => raw.modifiers = Modifiers::CTRL,
            30 => raw.events.push(Event::Text(
                if turn {
                    "90°"
                } else if mixed {
                    "0,1m,0"
                } else {
                    "0,2m,0"
                }
                .into(),
            )),
            31 | 34 => key(raw, Key::Enter, plain),
            33 => raw.events.push(Event::Text("2x".into())),
            36 => key(raw, Key::Z, ctrl),
            37 | 38 | 40 | 41 => {
                let (step, count) = match n {
                    38 => (20, 0),
                    41 => (35, 2),
                    _ => (32, 1),
                };
                let scene = self.stored_view_scene()?;
                check(
                    scene == recall(step)?,
                    "restore the precise child copy revision",
                )?;
                verify(&scene, count)?;
                match n {
                    37 => key(raw, Key::Z, ctrl),
                    38 => capture("source"),
                    40 => key(raw, Key::Y, ctrl),
                    _ => {}
                }
            }
            39 => key(raw, Key::Y, ctrl),
            42 => self.app.run(ctx, Action::FitModel),
            43 => {
                let scene = self.stored_view_scene()?;
                verify(&scene, 2)?;
                ctx.data_mut(|d| d.insert_temp(id.with(n), scene));
                capture("array");
            }
            44 => key(raw, Key::S, ctrl),
            46 | 55 => {
                check(!self.app.dirty, "save the group before closing")?;
                self.app.run(ctx, Action::CloseProject);
            }
            48 => self.child_values_cycle(ctx, raw, 46, &file)?,
            49 => check(
                self.stored_view_scene()? == recall(43)?
                    && self.app.edit_path.is_empty()
                    && self.app.selected.is_empty(),
                "reopen the exact array at model level",
            )?,
            50..=52 => self.pointer(
                raw,
                [if mixed { 0.5 } else { 4.5 }, 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(n - 50)],
            )?,
            53 => self.app.run(ctx, Action::EnterGroup),
            54 => check(
                self.app.python_console.edit_ids.len() == 1
                    && recall(43)?["groups"][parent]["uid"] == self.app.python_console.edit_ids[0]
                    && self.app.objects.len() == 4,
                "re-enter the same parent, with all four members intact",
            )?,
            21..=27 | 29 | 45 | 47 => {}
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn child_turn_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let unchanged = Some([[2., 0., 0.], [3., 1., 0.]]);
        let check_child = |turned: bool| {
            let boxes = &self.app.objects;
            check(
                self.app.edit_path.len() == 1
                    && boxes.len() == 2
                    && boxes[1].bounds == Some([[4., 0., 0.], [5., 1., 0.]])
                    && if turned {
                        boxes[0].bounds.is_some_and(|[a, b]| {
                            let r = std::f32::consts::FRAC_1_SQRT_2;
                            (a[0] - (2.5 - r)).abs() < 1e-5 && (b[1] - (0.5 + r)).abs() < 1e-5
                        })
                    } else {
                        boxes[0].bounds == unchanged
                    },
                "only the first child turns about its own center",
            )
        };
        match n {
            0..=11 => self.child_values_cycle(ctx, raw, n, "child-turn.fm")?,
            12..=14 => self.pointer(
                raw,
                [2.8, 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(n - 12)],
            )?,
            15 => {
                check(
                    matches!(&self.app.gesture, crate::app::Gesture::Rotate { center, arm:Some(_),.. } if center.position==[2.5,0.5,0.]),
                    "take the closed child's handle",
                )?;
                self.pointer(raw, [2.5, 0.2, 0.], None)?;
            }
            16 => raw.events.push(Event::Text("45".into())),
            17 => key(raw, Key::Enter, plain),
            18 => {
                check_child(true)?;
                key(raw, Key::Z, ctrl);
            }
            21 | 31 => check_child(true)?,
            19 => check_child(false)?,
            20 => key(raw, Key::Y, ctrl),
            22 => key(raw, Key::S, ctrl),
            23 | 36 => {
                check(!self.app.dirty, "save rotated child")?;
                let bytes = fs::read(self.path.with_file_name("child-turn.fm"))
                    .map_err(|e| e.to_string())?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let transform = &file["scene"]["groups"][1]["children"][0]["xform"];
                let sine = transform[1].as_f64().ok_or("missing child rotation")?;
                check(
                    (sine + std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-7,
                    "typed 45 follows the clockwise preview in the saved occurrence",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            24..=30 => self.child_values_cycle(ctx, raw, n + 22, "child-turn.fm")?,
            32 => key(raw, Key::M, plain),
            33 => self.pointer(raw, [2.5, 0.5, 0.], None)?,
            34 => {
                check(
                    self.app.viewport.has_turn_grips(),
                    "reacquire the rotated box",
                )?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let path = std::path::PathBuf::from(dir).join("child-turn.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        path,
                    )));
                }
            }
            35 => {}
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn library_rims_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "library-rims.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let verify = |replaced: bool| {
            let rows = &self.app.objects;
            check(
                rows.len() == 2
                    && rows[0].bounds.is_some_and(|[lo, hi]| {
                        (hi[2] - lo[2] - if replaced { 1.5 } else { 1. }).abs() < 1e-5
                    })
                    && (self.app.outliner_groups[0].definition
                        == self.app.outliner_groups[1].definition)
                        == replaced,
                "live and stored curved definitions",
            )
        };
        eprintln!(
            "{file} {n} objects={} error={:?}",
            self.app.objects.len(),
            self.app.error
        );
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => {
                let scene = json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"cylinder","as":"a","name":"Post","origin":[0.5,0.5,0],"radius":0.375,"height":1,"segments":24},
                    {"op":"make_component","target":{"ref":"a"}},
                    {"op":"cylinder","as":"b","name":"Column","origin":[4.5,0.5,0],"radius":0.5,"height":1.5,"segments":32},
                    {"op":"make_component","target":{"ref":"b"}}
                ]});
                self.app.replay_recipe(ctx, scene)?;
            }
            3 | 20 => {
                self.child_values_cycle(ctx, raw, 3, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Components));
            }
            4..=6 | 21..=23 => self.pointer(
                raw,
                [0.5, 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(if n < 7 { n - 4 } else { n - 21 })],
            )?,
            7 | 24 => self.app.run(ctx, Action::ReplaceComponent),
            8..=10 => click(
                ctx,
                raw,
                n - 8,
                &format!("qa-library-card-{}", self.app.objects[1].id),
            )?,
            11 | 17 | 28 => {}
            12..=14 | 29..=31 => click(
                ctx,
                raw,
                n - if n < 15 { 12 } else { 29 },
                "qa-library-apply",
            )?,
            15 | 34 => verify(true)?,
            16 => key(raw, Key::S, ctrl),
            18 | 35 => self.child_values_cycle(ctx, raw, 44, file)?,
            19 => self.child_values_cycle(ctx, raw, 46, file)?,
            25..=27 => click(ctx, raw, n - 25, "qa-kept-Post")?,
            32 => verify(false)?,
            33 => key(raw, Key::Z, ctrl),
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn library_kept_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "library-kept.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let verify = |placed: bool| {
            let rows = &self.app.objects;
            check(
                rows.len() == if placed { 3 } else { 2 }
                    && self.app.outliner_groups.len() == rows.len()
                    && rows[0].bounds == Some([[0., 0., 0.], [2., 1., 0.]])
                    && self.app.outliner_groups[0].definition
                        == self.app.outliner_groups[1].definition
                    && (!placed
                        || (rows[2].bounds == Some([[3.5, 0., 0.], [4.5, 1., 0.]])
                            && rows[2].layer == "Copies"
                            && self.app.outliner_groups[0].definition
                                != self.app.outliner_groups[2].definition)),
                "stored component stays outside the scene until its pin is placed",
            )
        };
        eprintln!(
            "{file} {n} objects={} error={:?}",
            self.app.objects.len(),
            self.app.error
        );
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => {
                let scene = json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","as":"a","name":"Frame","size":[1,1]},
                    {"op":"make_component","target":{"ref":"a"}},
                    {"op":"change_axes","target":{"ref":"a"},"instances":1,"origin":[0.5,0,0],"red":[1,0,0],"green":[0.5,1,0]},
                    {"op":"rectangle","as":"b","name":"Door","size":[2,1],"origin":[4,0,0]},
                    {"op":"make_component","target":{"ref":"b"}},
                    {"op":"define_layer","name":"Copies"},
                    {"op":"activate_layer","name":"Copies"}
                ]});
                self.app.replay_recipe(ctx, scene)?;
            }
            3 | 20 => {
                self.child_values_cycle(ctx, raw, 3, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Components));
            }
            4..=6 => self.pointer(
                raw,
                [0.5, 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(n - 4)],
            )?,
            7 => self.app.run(ctx, Action::ReplaceComponent),
            8..=10 => click(
                ctx,
                raw,
                n - 8,
                &format!("qa-library-card-{}", self.app.objects[1].id),
            )?,
            11 => {}
            12..=14 => click(ctx, raw, n - 12, "qa-library-apply")?,
            15 | 21 | 27 | 36 | 40 => verify(false)?,
            16 => key(raw, Key::S, ctrl),
            17 => {}
            18 | 41 => self.child_values_cycle(ctx, raw, 44, file)?,
            19 => self.child_values_cycle(ctx, raw, 46, file)?,
            22..=24 | 28..=30 => {
                click(ctx, raw, n - if n < 25 { 22 } else { 28 }, "qa-kept-Frame")?
            }
            25 | 31..=33 => self.pointer(
                raw,
                [4., 0., 0.],
                match n {
                    32 => Some(true),
                    33 => Some(false),
                    _ => None,
                },
            )?,
            26 => key(raw, Key::Escape, Modifiers::NONE),
            34 | 38 => verify(true)?,
            35 | 39 => key(raw, Key::Z, ctrl),
            37 => key(raw, Key::Y, ctrl),
            _ => unreachable!(),
        }
        if matches!(n, 12 | 22 | 25 | 34)
            && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                std::path::PathBuf::from(dir).join(format!("library-kept-{n}.png")),
            )));
        }
        Ok(())
    }

    pub(super) fn part_skins_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "part-skins.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let rows = &self.app.outliner_groups;
        eprintln!(
            "{file} {n} rows={} selected={} error={:?}",
            rows.len(),
            self.app.selected.len(),
            self.app.error
        );
        let intact = || {
            check(
                rows.len() == 2
                    && rows[1].parent.as_ref() == Some(&rows[0].id)
                    && !rows[1].component
                    && matches!(rows[1].name.as_str(), "Piece 1" | "零件 1"),
                "one joined piece",
            )
        };
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => {
                let steps: serde_json::Value =
                    serde_json::from_str(include_str!("../../formo_core/tests/two-skins.json"))
                        .map_err(|e| e.to_string())?;
                self.app.replay_recipe(
                    ctx,
                    json!({"version":1,"unit":"m","action":"apply","steps":steps}),
                )?;
            }
            4 => key(raw, Key::A, ctrl),
            5 => {
                check(
                    self.app.enabled(Action::MakeGroup, ctx),
                    "select both original sheets",
                )?;
                key(raw, Key::G, ctrl);
            }
            6 => {
                check(
                    rows.len() == 3 && self.app.selected == [rows[0].id.clone()],
                    "group both sheets",
                )?;
                key(raw, Key::S, ctrl);
            }
            7 => {
                let bytes = fs::read(self.path.with_file_name(file)).map_err(|e| e.to_string())?;
                fs::File::create_new(self.path.with_file_name("before-part-skins.fm"))
                    .and_then(|mut f| f.write_all(&bytes))
                    .map_err(|e| e.to_string())?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Parts));
            }
            8 | 12 | 14 | 18 | 20 | 24 | 26 | 28 | 30 | 32 | 34 | 36 | 38 => {}
            9..=11 | 15..=17 => click(ctx, raw, n - if n < 15 { 9 } else { 15 }, "qa-parts-split")?,
            13 | 19 => {
                check(
                    rows.len() == 3 && self.app.dialog.is_some(),
                    "review before replacing sheet members",
                )?;
                if n == 13 {
                    key(raw, Key::Escape, Modifiers::NONE);
                } else if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        std::path::PathBuf::from(dir).join("review-part-skins.png"),
                    )));
                }
            }
            21..=23 => click(ctx, raw, n - 21, "qa-review-split")?,
            25 => {
                intact()?;
                key(raw, Key::Z, ctrl);
            }
            27 => {
                check(
                    rows.len() == 3 && rows[1].name == "Part 1" && rows[2].name == "Part 2",
                    "restore both sheets",
                )?;
                key(raw, Key::Y, ctrl);
            }
            29 => {
                intact()?;
                key(raw, Key::S, ctrl);
            }
            31 | 39 => self.child_values_cycle(ctx, raw, 44, file)?,
            33 => self.child_values_cycle(ctx, raw, 46, file)?,
            35 => {
                intact()?;
                self.app.run(ctx, Action::SelectAll);
            }
            37 => {
                intact()?;
                check(
                    self.app.selected == [rows[0].id.clone()],
                    "select reopened group",
                )?;
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn split_parts_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "split-parts.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let rows = &self.app.outliner_groups;
        eprintln!(
            "{file} {n} scope={:?} rows={} error={:?}",
            self.app.edit_path,
            rows.len(),
            self.app.error
        );
        let intact = || {
            check(
                rows.len() == 3
                    && rows[0].name == "Twin beams"
                    && rows[1..].iter().all(|r| {
                        r.parent.as_ref() == Some(&rows[0].id) && !r.hidden && !r.component
                    }),
                "two independent beam children",
            )
        };
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => {
                let steps: serde_json::Value =
                    serde_json::from_str(include_str!("../../formo_core/tests/twin-beams.json"))
                        .map_err(|e| e.to_string())?;
                self.app.replay_recipe(
                    ctx,
                    json!({"version":1,"unit":"m","action":"apply","steps":steps}),
                )?;
            }
            3 => {
                self.child_values_cycle(ctx, raw, 3, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            4..=6 => {
                check(rows.len() == 1, "one parent before split")?;
                click(ctx, raw, n - 4, &format!("qa-tree-row-{}", rows[0].id))?;
                if let Some(Event::PointerButton { button, .. }) = raw.events.last_mut() {
                    *button = PointerButton::Secondary;
                }
            }
            7 | 12 | 14 | 16 | 18 | 20 | 22 | 34 => {}
            8..=10 => click(ctx, raw, n - 8, "qa-split-command")?,
            11 => {
                intact()?;
                check(
                    self.app.selected == [rows[0].id.clone()]
                        && self.app.panel == crate::app::Panel::Parts,
                    "split result kept the parent selected",
                )?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        std::path::PathBuf::from(dir).join("split-parts.png"),
                    )));
                }
            }
            13 => key(raw, Key::Z, ctrl),
            15 => {
                check(rows.len() == 1, "undo recovered one original mesh")?;
                key(raw, Key::Y, ctrl);
            }
            17 => {
                intact()?;
                key(raw, Key::S, ctrl);
            }
            19 | 35 => self.child_values_cycle(ctx, raw, 44, file)?,
            21 => self.child_values_cycle(ctx, raw, 46, file)?,
            23 => {
                intact()?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            24..=26 => click(ctx, raw, n - 24, &format!("qa-tree-row-{}", rows[0].id))?,
            27 => self
                .app
                .run(ctx, Action::ShowPanel(crate::app::Panel::Parts)),
            28..=30 => click(ctx, raw, n - 28, &format!("qa-part-row-{}", rows[1].id))?,
            31 => {
                intact()?;
                check(
                    self.app.selected == [rows[1].id.clone()]
                        && self.app.edit_path == ["Twin beams"],
                    "pick first beam after reopening",
                )?;
            }
            32 => self.app.run(ctx, Action::LeaveGroup),
            33 => {
                intact()?;
                check(self.app.edit_path.is_empty(), "exit reopened beams")?;
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn parts_panel_cycle(
        &mut self, ctx: &Context, raw: &mut RawInput, n: u16,
    ) -> Result<(), String> {
        let file = "parts-panel.fm";
        // Exercise F3 with the other language, including the actual Enter
        // target, before checking selection and visibility in the panel.
        if (7..=11).contains(&n) {
            match n {
                7 => key(raw, Key::F3, Modifiers::NONE),
                8 => check(self.app.tools_open, "F3 opened command search")?,
                9 => raw.events.push(Event::Text(if self.app.chinese {
                    "Parts Panel".into()
                } else {
                    "零件面板".into()
                })),
                10 => key(raw, Key::Enter, Modifiers::NONE),
                _ => {}
            }
            return Ok(());
        }
        let n = if n > 11 { n - 5 } else { n };
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("{file} {n} scope={:?} error={:?}", self.app.edit_path, self.app.error);
        let state = |a: bool, b: bool| {
            let rows = &self.app.outliner_groups;
            check(rows.len() == 5 && rows[0].definition.is_some()
                && rows[0].definition == rows[2].definition
                && rows[0].definition == rows[3].definition
                && rows[0].definition != rows[4].definition
                && !rows[0].hidden && !rows[1].hidden && !rows[4].hidden
                && rows[2].hidden == a && rows[3].hidden == b, "parts visibility and shared ownership")
        };
        match n {
            0 | 2..=6 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => self.tree_instances_cycle(ctx, raw, 1)?,
            7 | 40 => {
                check(self.app.selected == [self.app.outliner_groups[1].id.clone()], "picked container")?;
                if n == 7 {
                    check(!self.app.tools_open && self.app.panel == crate::app::Panel::Parts, "bilingual command search")?;
                } else {
                    self.app.run(ctx, Action::ShowPanel(crate::app::Panel::Parts));
                }
            }
            8..=10 => click(ctx,raw,n-8,&format!("qa-part-row-{}", self.app.outliner_groups[2].id))?,
            11 => {
                state(false,false)?;
                check(self.app.edit_path == ["Room"] && self.app.selected == [self.app.outliner_groups[2].id.clone()], "picked one part")?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        std::path::PathBuf::from(dir).join("parts-panel.png"),
                    )));
                }
            }
            12..=14 | 16..=18 => click(ctx,raw,n-if n<16 {12} else {16},
                &format!("qa-part-state-{}", self.app.outliner_groups[2].id))?,
            15 | 26 => state(true, false)?,
            19 | 44 => state(false,false)?,
            20..=22 | 41..=43 => click(ctx,raw,n-if n<41 {20} else {41},"qa-parts-all")?,
            23 => { state(true,true)?; key(raw,Key::Z,ctrl); }
            24 | 28 | 30 | 32 | 34 | 46 => {}
            25 => { state(false,false)?; key(raw,Key::Z,ctrl); }
            27 => key(raw,Key::Y,ctrl),
            29 => {state(false,false)?; key(raw,Key::Y,ctrl);}
            31 => {state(true,true)?; key(raw,Key::S,ctrl);}
            33 | 47 => self.child_values_cycle(ctx,raw,44,file)?,
            35 => self.child_values_cycle(ctx,raw,46,file)?,
            36 => {
                state(true,true)?;
                self.app.run(ctx,Action::ShowPanel(crate::app::Panel::Structure));
            }
            37..=39 => click(ctx,raw,n-37,&format!("qa-tree-row-{}", self.app.outliner_groups[1].id))?,
            45 => key(raw,Key::S,ctrl),
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn selection_boundary_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        phase: u16,
    ) -> Result<(), String> {
        // The extra loose edge is outside the window but belongs to the same
        // mesh. A whole-owner fallback would duplicate it with the panel.
        let (file, n, all_hidden) = match phase {
            0..=15 => ("selection-hidden-one.fm", phase, false),
            16..=31 => ("selection-soft-one.fm", phase - 16, false),
            _ => ("selection-hidden.fm", phase - 32, true),
        };
        let n = if !all_hidden && n >= 9 { n + 9 } else { n };
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let id = egui::Id::new(file);
        let same_scene = |label: &str| -> Result<(), String> {
            let expected = ctx
                .data(|d| d.get_temp::<serde_json::Value>(id.with(label)))
                .ok_or("missing selection scene")?;
            check(
                self.stored_view_scene()? == expected,
                "selection history and reopen",
            )
        };
        eprintln!("{file} {n}");
        match n {
            0 => self.child_values_cycle(ctx, raw, 0, file)?,
            1 => {
                let mut mesh = json!({
                    "points":[[0,0,0],[1,0,0],[1,1,0],[0,1,0],[2,0,0],[2,1,0]],
                    "edges":[[0,1],[1,2],[2,3],[3,0],[4,5]],"faces":[[[0,1,2,3]]]
                });
                if all_hidden {
                    mesh["hidden"] = json!([0, 1, 2, 3]);
                } else if phase < 16 {
                    mesh["hidden"] = json!([0]);
                } else {
                    mesh["soft"] = json!([0]);
                }
                self.app.replay_recipe(ctx, json!({
                    "version":1,"action":"apply","unit":"m","steps":[{"op":"build_mesh","mesh":mesh}]
                }))?;
            }
            2 => {
                self.app
                    .run(ctx, Action::Standard(crate::viewport::CubeFace::Top));
                self.app.run(ctx, Action::Parallel);
            }
            3 => self.app.run(ctx, Action::FitModel),
            4 => {
                let scene = self.stored_view_scene()?;
                ctx.data_mut(|d| d.insert_temp(id.with("before"), scene));
                self.pointer(raw, [-0.05, -0.05, 0.], None)?;
            }
            5 => self.pointer(raw, [-0.05, -0.05, 0.], Some(true))?,
            6 => self.pointer(raw, [1.05, 1.05, 0.], None)?,
            7 => self.pointer(raw, [1.05, 1.05, 0.], Some(false))?,
            8 => {
                check(
                    self.app.local_selection()
                        && self.app.part_selection.as_ref().is_some_and(|p| {
                            p.partial()
                                && p.faces == [0]
                                && if all_hidden {
                                    p.counts() == [0, 0, 1] && p.grip.segments.is_empty()
                                } else {
                                    p.counts() == [0, 3, 1]
                                        && p.edges.iter().all(|e| (1..=3).contains(e))
                                }
                        }),
                    "window selects the face with only its visible edges",
                )?;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                    self.path.with_file_name(file).with_extension("png"),
                )));
            }
            9 => key(raw, Key::M, Modifiers::NONE),
            10 => raw.modifiers = ctrl,
            12 => raw.events.push(Event::Text("0,2m,0".into())),
            13 => key(raw, Key::Enter, Modifiers::NONE),
            14 => {
                let scene = self.stored_view_scene()?;
                let edges = scene["protos"]
                    .as_array()
                    .ok_or("missing protos")?
                    .iter()
                    .flat_map(|p| p["edges"].as_array().into_iter().flatten());
                check(
                    edges.clone().count() == 9
                        && edges.filter(|e| e["hidden"] == true).count() == 8,
                    "copy the panel without duplicating the separate wire",
                )?;
                ctx.data_mut(|d| d.insert_temp(id.with("after"), scene));
                key(raw, Key::Z, ctrl);
            }
            15 => {
                same_scene("before")?;
                key(raw, Key::Y, ctrl);
            }
            16 => same_scene("after")?,
            17 => key(raw, Key::Space, Modifiers::NONE),
            18 => key(raw, Key::S, ctrl),
            20 | 24 => self.app.run(ctx, Action::CloseProject),
            22 => self.child_values_cycle(ctx, raw, 46, file)?,
            23 => same_scene(if all_hidden { "after" } else { "before" })?,
            11 | 19 | 21 => {}
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn selection_endpoint_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "selection-endpoint.fm";
        let id = egui::Id::new(file);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let recall = |label: &str| {
            ctx.data(|d| d.get_temp::<serde_json::Value>(id.with(label)))
                .ok_or("missing endpoint snapshot")
        };
        eprintln!(
            "{file} {n} selected={:?}",
            self.app.part_selection.as_ref().map(|p| p.counts())
        );
        match n {
            // A divided sheet, a disconnected wire in the same mesh and
            // two guides which must survive grouping the wire alone.
            0..=6 => self.mixed_preview_cycle(ctx, raw, n, file)?,
            7..=9 | 15..=17 => {
                if n == 15 {
                    ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new("qa-context-group")));
                }
                self.pointer(
                    raw,
                    [-1.6, 1., 0.],
                    [None, Some(true), Some(false)]
                        [usize::from(if n < 10 { n - 7 } else { n - 15 })],
                )?;
                if let Some(Event::PointerButton { button, .. }) = raw.events.last_mut() {
                    *button = PointerButton::Secondary;
                }
            }
            10 => {
                check(
                    self.app
                        .part_selection
                        .as_ref()
                        .is_some_and(|p| p.counts() == [1, 0, 0]),
                    "an unrelated endpoint picks the vertex",
                )?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            12..=14 => self.pointer(
                raw,
                [-1.6, 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(n - 12)],
            )?,
            18 => {
                check(
                    self.app
                        .part_selection
                        .as_ref()
                        .is_some_and(|p| p.counts() == [0, 1, 0])
                        && self.app.enabled(Action::MakeGroup, ctx),
                    "right-click the selected wire's endpoint without replacing the selection",
                )?;
                let scene = self.stored_view_scene()?;
                ctx.data_mut(|d| d.insert_temp(id.with("before"), scene));
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                    self.path.with_file_name("selection-endpoint.png"),
                )));
            }
            19..=21 => click(ctx, raw, n - 19, "qa-context-group")?,
            22 => {
                let scene = self.stored_view_scene()?;
                let child = &scene["groups"][1]["children"][0];
                let proto = child["proto"].as_u64().ok_or("missing grouped wire")? as usize;
                let sheet = &scene["protos"][0];
                let wire = &scene["protos"][proto];
                check(
                    scene["groups"].as_array().is_some_and(|g| g.len() == 2)
                        && sheet["faces"].as_array().is_some_and(|f| f.len() == 2)
                        && sheet["edges"].as_array().is_some_and(|e| e.len() == 7)
                        && wire["edges"].as_array().is_some_and(|e| e.len() == 1)
                        && wire["faces"].as_array().is_some_and(Vec::is_empty)
                        && scene["guides"] == recall("before")?["guides"],
                    "group only the disconnected wire",
                )?;
                ctx.data_mut(|d| d.insert_temp(id.with("after"), scene));
                key(raw, Key::Z, ctrl);
            }
            23 => {
                check(
                    self.stored_view_scene()? == recall("before")?,
                    "undo endpoint grouping",
                )?;
                key(raw, Key::Y, ctrl);
            }
            24 | 30 => check(
                self.stored_view_scene()? == recall("after")?,
                "redo and reopen endpoint grouping",
            )?,
            25 => key(raw, Key::S, ctrl),
            27 | 31 => self.app.run(ctx, Action::CloseProject),
            29 => self.child_values_cycle(ctx, raw, 46, file)?,
            11 | 26 | 28 => {}
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn local_history_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        suite: &str,
    ) -> Result<(), String> {
        use crate::app::actions::{Dialog, NameTarget};
        let component = suite == "component-undo-selection";
        let wire = suite == "delete-undo-edge";
        // Only the component case branches after redo to exercise M on the restored face.
        let n = if !component && n >= 18 { n + 9 } else { n };
        let file = format!("{suite}.fm");
        let id = egui::Id::new(suite);
        let plain = Modifiers::NONE;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let recall = |label: &str| {
            ctx.data(|d| d.get_temp::<serde_json::Value>(id.with(label)))
                .ok_or("missing local history snapshot")
        };
        let capture = |suffix: &str| {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                self.path.with_file_name(format!("{suite}-{suffix}.png")),
            )))
        };
        let pick = || -> Result<_, String> {
            let p = self
                .app
                .part_selection
                .as_ref()
                .ok_or("missing local pick")?;
            check(
                p.partial()
                    && p.others.is_empty()
                    && p.matches(&self.app.selected)
                    && self.app.selected_guides.is_empty()
                    && p.counts() == if wire { [0, 1, 0] } else { [0, 0, 1] },
                "one local element without selecting the owner, neighbor or guides",
            )?;
            Ok(json!([p.id, p.edges, p.faces]))
        };
        eprintln!(
            "{file} {n} selected={:?} parts={:?}",
            self.app.selected,
            self.app.part_selection.as_ref().map(|p| p.counts())
        );
        match n {
            // New isolated divided sheet, with a disconnected wire and two guides.
            0..=3 => self.mixed_preview_cycle(ctx, raw, n, &file)?,
            4..=6 => self.pointer(
                raw,
                [if wire { -1.6 } else { 0.5 }, 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(n - 4)],
            )?,
            7 => {
                let before = self.stored_view_scene()?;
                let local = pick()?;
                ctx.data_mut(|d| {
                    d.insert_temp(id.with("before"), before);
                    d.insert_temp(id.with("pick"), local);
                    d.remove::<egui::Pos2>(egui::Id::new("qa-review-deletion"));
                });
                key(raw, if component { Key::G } else { Key::Delete }, plain);
            }
            8..=12 => {
                check(
                    self.stored_view_scene()? == recall("before")? && pick()? == recall("pick")?,
                    "do not commit or retarget before confirmation",
                )?;
                if component {
                    check(
                        matches!(
                            self.app.dialog,
                            Some(Dialog::Name {
                                target: NameTarget::LocalComponent { .. },
                                ..
                            })
                        ),
                        "review only a local component",
                    )?;
                    if n == 10 {
                        raw.events.push(Event::Text("Panel A".into()));
                    }
                    if n == 12 {
                        key(raw, Key::Enter, plain);
                    }
                } else {
                    check(
                        matches!(self.app.dialog, Some(Dialog::Remove(_))),
                        "require the local deletion review",
                    )?;
                    if n >= 10 {
                        click(ctx, raw, n - 10, "qa-review-deletion")?;
                    }
                }
            }
            13 | 17 => {
                let scene = self.stored_view_scene()?;
                let before = recall("before")?;
                let mesh = &scene["protos"][0];
                let original = &before["protos"][0];
                let edges = mesh["edges"].as_array().ok_or("missing loose edges")?;
                let faces = mesh["faces"].as_array().ok_or("missing loose faces")?;
                let mut remaining = original["edges"]
                    .as_array()
                    .ok_or("missing original edges")?
                    .iter()
                    .filter(|e| !wire || e["a"][0].as_f64().is_some_and(|x| x >= 0.));
                check(
                    self.app.dialog.is_none()
                        && scene["guides"] == before["guides"]
                        && scene["groups"][0]["uid"] == before["groups"][0]["uid"]
                        && edges.len() == if wire { 7 } else { 8 }
                        && remaining.all(|e| edges.contains(e))
                        && faces.len() == if wire { 2 } else { 1 }
                        && faces.contains(&original["faces"][1])
                        && (!wire || faces.contains(&original["faces"][0])),
                    "keep the neighbor, all unaffected edges and both guides",
                )?;
                if component {
                    check(
                        self.app.selected.len() == 1
                            && !self.app.local_selection()
                            && self.app.component_targets() == self.app.selected
                            && self.app.outliner_groups.iter().any(|r| {
                                r.component && r.name == "Panel A" && r.id == self.app.selected[0]
                            }),
                        "select only the new component on creation and redo",
                    )?;
                } else {
                    check(
                        self.app.selected.is_empty()
                            && self.app.part_selection.is_none()
                            && scene["groups"].as_array().is_some_and(|g| g.len() == 1),
                        "no selection after confirmed deletion or redo",
                    )?;
                }
                if n == 13 {
                    ctx.data_mut(|d| d.insert_temp(id.with("after"), scene));
                } else {
                    check(
                        scene == recall("after")?,
                        "redo the exact component or deletion",
                    )?;
                }
            }
            14 | 18 | 24 => key(raw, Key::Z, ctrl),
            15 | 19 => {
                check(
                    self.stored_view_scene()? == recall("before")? && pick()? == recall("pick")?,
                    "restore the exact hit, owner and scene on undo",
                )?;
                if n == 15 {
                    capture("undo");
                } else {
                    key(raw, Key::M, plain);
                }
            }
            16 => key(raw, Key::Y, ctrl),
            20 => raw.events.push(Event::Text("125mm,0,0".into())),
            21 => key(raw, Key::Enter, plain),
            22 => {
                let scene = self.stored_view_scene()?;
                let before = recall("before")?;
                let mesh = &scene["protos"][0];
                let mut expected = before["protos"][0].clone();
                let shift = |point: &mut serde_json::Value| {
                    if let Some(x) = point[0].as_f64().filter(|x| *x == 0. || *x == 1.) {
                        point[0] = json!(x + 0.125);
                    }
                };
                for edge in expected["edges"].as_array_mut().ok_or("missing edges")? {
                    shift(&mut edge["a"]);
                    shift(&mut edge["b"]);
                }
                for face in expected["faces"].as_array_mut().ok_or("missing faces")? {
                    for point in face["vertices"].as_array_mut().ok_or("missing face ring")? {
                        shift(point);
                    }
                }
                // Moving the panel writes a topology revision, even when
                // all rows survive in order. Check it apart from placement.
                let history = &scene["groups"][0]["ext"]["formo.topology.v1"];
                let [update] = history.as_array().ok_or("missing move lineage")?.as_slice() else {
                    return Err("expected one topology revision for the face move".into());
                };
                check(
                    update["before"].is_string()
                        && update["after"].is_string()
                        && update["before"] != update["after"]
                        && update["input"] == json!([8, 8, 2])
                        && update["output"] == update["input"]
                        && update["relations"] == json!([]),
                    "the move preserves all original vertex, edge and face indices",
                )?;
                let mut groups = before["groups"].clone();
                groups[0]["ext"]["formo.topology.v1"] = history.clone();
                check(scene["groups"] == groups, "preserve owner and placement")?;
                check(scene["guides"] == before["guides"], "preserve both guides")?;
                check(mesh["edges"] == expected["edges"], "move only the selected rim and seam")?;
                check(mesh["faces"] == expected["faces"], "link only the shared corners")?;
                ctx.data_mut(|d| d.insert_temp(id.with("moved"), scene));
            }
            25 => {
                check(
                    self.stored_view_scene()? == recall("before")?,
                    "undo only the local move",
                )?;
                key(raw, Key::Y, ctrl);
            }
            26 | 32 => check(
                self.stored_view_scene()? == recall(if component { "moved" } else { "after" })?,
                "redo and reopen the exact final scene",
            )?,
            27 => {
                capture("result");
                key(raw, Key::S, ctrl);
            }
            29 | 33 => self.app.run(ctx, Action::CloseProject),
            31 => self.child_values_cycle(ctx, raw, 46, &file)?,
            23 | 28 | 30 => {}
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn mixed_group_history_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        explode: bool,
    ) -> Result<(), String> {
        let file = if explode {
            "group-explode-selection.fm"
        } else {
            "group-undo-move.fm"
        };
        let id = egui::Id::new(file);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let recall = |name: &str| {
            ctx.data(|d| d.get_temp::<serde_json::Value>(id.with(name)))
                .ok_or("missing mixed group snapshot")
        };
        let capture = |suffix: &str| {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                self.path
                    .with_file_name(file)
                    .with_extension(format!("{suffix}.png")),
            )))
        };
        let wrapper = || -> Result<(), String> {
            let rows = &self.app.outliner_groups;
            check(
                self.app.selected.len() == 1
                    && !self.app.local_selection()
                    && self.app.enabled(Action::Explode, ctx)
                    && rows
                        .iter()
                        .any(|r| r.id == self.app.selected[0] && !r.component && r.depth == 0)
                    && rows
                        .iter()
                        .filter(|r| r.parent.as_ref() == self.app.selected.first())
                        .count()
                        == 2,
                "select just the new container of the local geometry and the instance",
            )
        };
        let mixed = |released: bool| -> Result<_, String> {
            let p = self
                .app
                .part_selection
                .as_ref()
                .ok_or("missing local selection")?;
            let picked = recall("before")?["groups"][2]["uid"].clone();
            let local = p
                .parts()
                .find(|r| !r.closed())
                .ok_or("missing loose owner")?;
            let expected = if released {
                [0, 4, 1]
            } else if explode {
                [0, 0, 1]
            } else {
                [0, 1, 0]
            };
            check(
                self.app.selected.len() == 2
                    && self.app.local_selection()
                    && p.parts().count() == 2
                    && p.counts() == expected
                    && p.parts().any(|r| r.closed() && picked == r.id),
                &format!(
                    "expected {expected:?} and the original selected component, got {:?}",
                    p.counts()
                ),
            )?;
            Ok(json!([local.id, local.edges, local.faces]))
        };
        let check_result = |scene: &serde_json::Value| -> Result<(), String> {
            let before = recall("before")?;
            let roots = scene["groups"].as_array().ok_or("missing group result")?;
            // A lifted straight panel keeps its own ID when welding back.
            // Derive it from the saved group, independently of the selection.
            let grouped = recall("grouped")?;
            let owner = if explode {
                &grouped["groups"]
                    .as_array()
                    .and_then(|rows| {
                        rows.iter()
                            .find_map(|r| r["children"].as_array().filter(|c| c.len() == 2))
                    })
                    .and_then(|children| children.iter().find(|c| c["component"] != true))
                    .ok_or("missing grouped loose panel")?["uid"]
            } else {
                &before["groups"][0]["uid"]
            };
            let root = |i: usize| {
                let uid = if i == 0 {
                    owner
                } else {
                    &before["groups"][i]["uid"]
                };
                roots
                    .iter()
                    .find(|r| uid.is_string() && &r["uid"] == uid)
                    .ok_or("missing expected panel or original instance")
            };
            let mesh = &scene["protos"][root(0)?["proto"]
                .as_u64()
                .ok_or("missing loose prototype")?
                as usize];
            let edges = mesh["edges"].as_array().ok_or("missing original edges")?;
            let vertical = |x: f64, hidden: bool| {
                edges
                    .iter()
                    .filter(|e| {
                        (e["hidden"] == true) == hidden
                            && e["a"][0] == x
                            && e["b"][0] == x
                            && ((e["a"][1] == 0. && e["b"][1] == 1.)
                                || (e["a"][1] == 1. && e["b"][1] == 0.))
                    })
                    .count()
                    == 1
            };
            check(
                roots.len() == 3
                    && root(1)?["proto"] == root(2)?["proto"]
                    && root(1)?["xform"] == before["groups"][1]["xform"]
                    && root(2)?["xform"][12] == if explode { 4. } else { 4.125 }
                    && mesh["faces"].as_array().is_some_and(|f| f.len() == 2)
                    && edges.len() == 9
                    && vertical(1.25, true)
                    && vertical(3.75, false)
                    && vertical(1.5, false)
                    && vertical(2.5, false)
                    && vertical(if explode { 3.5 } else { 3.625 }, false),
                "one shared seam, stationary unrelated wires and only the intended instance motion",
            )?;
            if explode && n == 17 {
                let local = mixed(true)?;
                let rim = local[1].as_array().ok_or("missing released rim")?;
                let face = local[2][0].as_u64().ok_or("missing released face")? as usize;
                check(
                    local[0] == root(0)?["uid"]
                        && mesh["faces"][face]["vertices"]
                            .as_array()
                            .is_some_and(|ring| {
                                ring.len() == 4
                                    && ring.iter().all(|point| point[0] == 1.5 || point[0] == 2.5)
                            })
                        && rim.iter().all(|i| {
                            let Some(edge) = i.as_u64().and_then(|i| edges.get(i as usize)) else {
                                return false;
                            };
                            edge["hidden"] != true
                                && ["a", "b"]
                                    .iter()
                                    .all(|&end| edge[end][0] == 1.5 || edge[end][0] == 2.5)
                        }),
                    "the released rim excludes the neighboring face and both detached wires",
                )?;
            }
            Ok(())
        };
        eprintln!(
            "{file} {n} selected={} parts={:?}",
            self.app.selected.len(),
            self.app.part_selection.as_ref().map(|p| p.counts())
        );
        // Two neighboring faces plus a hidden and a visible wire in the
        // same owner. Moving a whole owner would displace all four.
        if n == 1 {
            return self.app.replay_recipe(ctx, json!({"version":1,"action":"apply","unit":"m","steps":[
                {"op":"build_mesh","mesh":{
                    "points":[[1.5,0,0],[2.5,0,0],[3.5,0,0],[1.5,1,0],[2.5,1,0],[3.5,1,0],
                        [1.25,0,0],[1.25,1,0],[3.75,0,0],[3.75,1,0]],
                    "edges":[[2,5],[6,7],[8,9],[1,4]],"hidden":[1],"faces":[[[0,1,4,3]],[[1,2,5,4]]]
                }},
                {"op":"rectangle","as":"panel","size":[1,1]},
                {"op":"make_component","target":{"ref":"panel"}},
                {"op":"instance","target":{"ref":"panel"},"origin":[4,0,0]}
            ]}));
        }
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, file)?,
            4..=9 => {
                let add = n >= 7;
                let x = if add {
                    4.5
                } else if explode {
                    2.
                } else {
                    3.5
                };
                self.pointer(
                    raw,
                    [x, 0.5, 0.],
                    [None, Some(true), Some(false)][usize::from((n - 4) % 3)],
                )?;
                if add {
                    raw.modifiers = ctrl;
                    if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                        *modifiers = ctrl;
                    }
                }
            }
            10 => {
                let before = self.stored_view_scene()?;
                ctx.data_mut(|d| d.insert_temp(id.with("before"), before));
                let pick = mixed(false)?;
                ctx.data_mut(|d| d.insert_temp(id.with("pick"), pick));
                key(raw, Key::G, ctrl);
            }
            11 => {
                wrapper()?;
                let grouped = self.stored_view_scene()?;
                ctx.data_mut(|d| d.insert_temp(id.with("grouped"), grouped));
            }
            12 | 18 => key(raw, Key::Z, ctrl),
            13 => {
                check(
                    self.stored_view_scene()? == recall("before")?
                        && mixed(false)? == recall("pick")?,
                    "undo restores the original subelement, not its owner",
                )?;
                capture("undo");
            }
            14 if explode => key(raw, Key::Y, ctrl),
            15 if explode => {
                wrapper()?;
                check(
                    self.stored_view_scene()? == recall("grouped")?,
                    "redo the same group",
                )?;
            }
            16 if explode => key(raw, Key::G, ctrl | Modifiers::SHIFT),
            14 => key(raw, Key::M, plain),
            15 => raw.events.push(Event::Text("125mm,0,0".into())),
            16 => key(raw, Key::Enter, plain),
            17 => {
                let scene = self.stored_view_scene()?;
                check_result(&scene)?;
                ctx.data_mut(|d| d.insert_temp(id.with("result"), scene));
                capture("result");
            }
            19 => {
                check(
                    self.stored_view_scene()?
                        == recall(if explode { "grouped" } else { "before" })?,
                    "undo just the follow-up edit",
                )?;
                key(raw, Key::Y, ctrl);
            }
            20 | 26 => {
                let scene = self.stored_view_scene()?;
                check(
                    scene == recall("result")?,
                    "preserve the follow-up edit through redo and reopen",
                )?;
                check_result(&scene)?;
            }
            21 => key(raw, Key::S, ctrl),
            23 | 27 => self.app.run(ctx, Action::CloseProject),
            25 => self.child_values_cycle(ctx, raw, 46, file)?,
            22 | 24 => {}
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn mixed_unique_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "mixed-unique.fm";
        let id = egui::Id::new(file);
        let ctrl = Modifiers::COMMAND | Modifiers::CTRL;
        let mixed = || -> Result<_, String> {
            let part = self
                .app
                .part_selection
                .as_ref()
                .ok_or("missing mixed selection")?;
            let rows = &self.app.objects;
            check(
                rows.len() == 3
                    && self.app.selected.len() == 2
                    && part.counts() == [0, 1, 0]
                    && part.parts().any(|p| p.id == rows[2].id && p.closed()),
                "keep the selected edge and the right-hand component",
            )?;
            let edge = part
                .parts()
                .find(|p| p.id == rows[0].id)
                .ok_or("missing edge owner")?;
            Ok(json!([edge.id, edge.edges, rows[2].id]))
        };
        let recall = |label: &str| {
            ctx.data(|d| d.get_temp::<serde_json::Value>(id.with(label)))
                .ok_or("missing unique snapshot")
        };
        let state = || -> Result<_, String> {
            Ok(json!([
                self.stored_view_scene()?,
                mixed()?,
                self.app.modeling.revision(),
                self.app.can_undo,
                self.app.can_redo,
                self.app.dirty
            ]))
        };
        let capture = |name| {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                self.path.with_file_name(name),
            )))
        };
        eprintln!(
            "{file} {n} selected={} local={:?}",
            self.app.selected.len(),
            self.app.part_selection.as_ref().map(|p| p.counts())
        );
        match n {
            0..=3 => self.group_feedback_cycle(ctx, raw, n, file)?,
            4..=9 | 12..=14 => {
                let add = (7..=9).contains(&n);
                let step = if n >= 12 { n - 12 } else { (n - 4) % 3 };
                self.pointer(
                    raw,
                    [if add { 4.5 } else { 3. }, 0.5, 0.],
                    [None, Some(true), Some(false)][usize::from(step)],
                )?;
                if add {
                    raw.modifiers = ctrl;
                    if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                        *modifiers = ctrl;
                    }
                } else if n >= 12
                    && let Some(Event::PointerButton { button, .. }) = raw.events.last_mut()
                {
                    *button = PointerButton::Secondary;
                }
            }
            10 => {
                let rows = &self.app.outliner_groups;
                check(
                    rows[1].definition.is_some() && rows[1].definition == rows[2].definition,
                    "two linked components before detaching one",
                )?;
                let before = state()?;
                ctx.data_mut(|d| d.insert_temp(id.with("before"), before));
                key(raw, Key::G, Modifiers::NONE);
            }
            11 => {
                check(
                    self.app.command_notice.as_ref().is_some_and(|(until, s)| {
                        *until > ctx.input(|i| i.time)
                            && (s.contains("嵌套") || s.to_ascii_lowercase().contains("nested"))
                    }) && self.app.dialog.is_none()
                        && state()? == recall("before")?,
                    "G explains nested components without dropping the edge or editing history",
                )?;
                capture("mixed-unique-notice.png");
                ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new("qa-context-unique")));
            }
            15 => {
                check(
                    state()? == recall("before")? && self.app.enabled(Action::MakeUnique, ctx),
                    "right click preserves both owners",
                )?;
                capture("mixed-unique-menu.png");
            }
            16..=18 => click(ctx, raw, n - 16, "qa-context-unique")?,
            19 => {
                let rows = &self.app.outliner_groups;
                let before = recall("before")?;
                let after = self.stored_view_scene()?;
                check(
                    rows.len() == 3
                        && rows[2].definition.is_some()
                        && rows[1].definition != rows[2].definition
                        && mixed()? == before[1]
                        && after["groups"][0] == before[0]["groups"][0]
                        && after["protos"][0] == before[0]["protos"][0]
                        && after["groups"][1] == before[0]["groups"][1]
                        && after["groups"][2]["xform"] == before[0]["groups"][2]["xform"],
                    "only the selected component becomes unique, at the same pose and with the original edge selected",
                )?;
                ctx.data_mut(|d| d.insert_temp(id.with("after"), after));
                capture("mixed-unique-selected.png");
            }
            20 => key(raw, Key::Z, ctrl),
            21 => {
                check(
                    self.stored_view_scene()? == recall("before")?[0],
                    "undo unique once",
                )?;
                key(raw, Key::Y, ctrl);
            }
            22 | 28 => check(
                self.stored_view_scene()? == recall("after")?,
                "redo unique and reopen without changing the edge",
            )?,
            23 => key(raw, Key::S, ctrl),
            25 | 29 => self.app.run(ctx, Action::CloseProject),
            27 => self.child_values_cycle(ctx, raw, 46, file)?,
            24 | 26 => {}
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn group_feedback_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        file: &str,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let id = egui::Id::new(file);
        let state = || -> Result<serde_json::Value, String> {
            Ok(json!([
                self.stored_view_scene()?,
                self.app.modeling.revision(),
                self.app.can_undo,
                self.app.can_redo,
                self.app.dirty,
                self.app.python_console.edit_ids,
                self.app.edit_path,
                self.app.selected,
                self.app
                    .part_selection
                    .as_ref()
                    .map(|p| (&p.id, &p.faces, &p.edges, p.counts()))
            ]))
        };
        let recall = |label: &str| {
            ctx.data(|d| d.get_temp::<serde_json::Value>(id.with(label)))
                .ok_or("missing grouping snapshot")
        };
        let face = || {
            self.app
                .part_selection
                .as_ref()
                .is_some_and(|p| p.partial() && p.counts() == [0, 0, 1])
        };
        let mut pick = |x, i: u16| {
            self.pointer(
                raw,
                [x, 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(i)],
            )
        };
        eprintln!(
            "{file} {n} depth={} selected={} error={:?}",
            self.app.edit_path.len(),
            self.app.selected.len(),
            self.app.error
        );
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","origin":[2,0,0],"size":[1,1]},
                    {"op":"rectangle","as":"panel","size":[1,1]},
                    {"op":"make_component","target":{"ref":"panel"}},
                    {"op":"instance","target":{"ref":"panel"},"origin":[4,0,0]}
                ]}),
            )?,
            4..=6 => pick(1.5, n - 4)?,
            7 | 31 | 47 => {
                let shared = n == 47;
                check(
                    self.app.edit_path.len() == usize::from(n != 7)
                        && self.app.edit_instances == shared.then_some(2)
                        && if shared {
                            face()
                        } else {
                            self.app.selected.is_empty() && self.app.part_selection.is_none()
                        },
                    "expected selection in model, group or shared component",
                )?;
                let before = state()?;
                ctx.data_mut(|d| d.insert_temp(id.with("before"), before));
                key(raw, Key::G, ctrl);
            }
            8 | 32 | 48 => {
                check(
                    state()? == recall("before")? && if n == 48 {
                        self.app.error.as_deref().is_some_and(|s| s.contains("组件") || s.contains("component"))
                    } else {
                        self.app.error.is_none() && self.app.command_notice.as_ref().is_some_and(|(until, s)|
                            *until > ctx.input(|i| i.time) && (s.contains("选择") || s.contains("Select")))
                    },
                    "Ctrl+G explains the refusal without changing selection, scope, history or geometry",
                )?;
                let name = match n {
                    8 => "group-empty.png",
                    32 => "group-inside.png",
                    _ => "group-component.png",
                };
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                    self.path.with_file_name(name),
                )));
            }
            9 | 33 | 49 => {
                if n == 49 {
                    check(self.app.error.take().is_some(), "missing component grouping feedback")?;
                } else {
                    check(self.app.command_notice.is_some(), "missing grouping feedback")?;
                }
                if n != 9 {
                    self.app.run(ctx, Action::LeaveGroup);
                }
            }
            10..=12 => pick(2.5, n - 10)?,
            13 => {
                check(
                    face() && self.app.enabled(Action::MakeGroup, ctx),
                    "pick the loose face without its boundary",
                )?;
                key(raw, Key::G, ctrl);
            }
            14 => {
                let scene = self.stored_view_scene()?;
                let roots = scene["groups"].as_array().ok_or("missing grouped roots")?;
                let child = roots
                    .iter()
                    .find_map(|r| r["children"].as_array())
                    .ok_or("missing face group")?;
                let prototype =
                    child[0]["proto"].as_u64().ok_or("missing face prototype")? as usize;
                let original = recall("before")?;
                let outside = &scene["protos"][0];
                check(
                    roots.len() == 4
                        && child.len() == 1
                        && outside["edges"] == original[0]["protos"][0]["edges"]
                        && outside["edges"].as_array().is_some_and(|e| e.len() == 4)
                        && outside["faces"].as_array().is_some_and(Vec::is_empty)
                        && scene["protos"][prototype]["faces"]
                            .as_array()
                            .is_some_and(|f| f.len() == 1),
                    "only the face goes into the group and all four original edges stay outside",
                )?;
                ctx.data_mut(|d| d.insert_temp(id.with("grouped"), scene));
                key(raw, Key::Z, ctrl);
            }
            15 => {
                check(
                    self.stored_view_scene()? == recall("before")?[0],
                    "undo the single face group",
                )?;
                key(raw, Key::Y, ctrl);
            }
            16 | 23 | 39 | 55 => check(
                self.stored_view_scene()? == recall("grouped")?,
                "grouped model after history or reopen",
            )?,
            18..=20 => pick(2.5, n - 18)?,
            24..=26 => pick(2.5, n - 24)?,
            // Entering the group already clears selection. A click outside exits it.
            28..=30 => {}
            34..=36 => pick(4.5, n - 34)?,
            40..=42 => pick(4.5, n - 40)?,
            44..=46 => pick(4.5, n - 44)?,
            21 | 37 => {
                check(
                    self.app.selected.len() == 1 && self.app.enabled(Action::MakeGroup, ctx),
                    "wrap one closed object",
                )?;
                ctx.data_mut(|d| d.insert_temp(id.with("closed"), self.app.selected[0].clone()));
                key(raw, Key::G, ctrl);
            }
            22 | 38 => {
                let target = ctx
                    .data(|d| d.get_temp::<String>(id.with("closed")))
                    .ok_or("missing original object")?;
                check(
                    self.app.selected.len() == 1
                        && self.app.outliner_groups.iter().any(|r| {
                            r.id == target
                                && r.parent.as_ref() == self.app.selected.first()
                                && r.depth == 1
                                && r.component == (n == 38)
                        }),
                    "the selected group or component remains intact under one new parent",
                )?;
                key(raw, Key::Z, ctrl);
            }
            27 | 43 => self.app.run(ctx, Action::EnterGroup),
            50 => key(raw, Key::S, ctrl),
            52 | 56 => self.app.run(ctx, Action::CloseProject),
            54 => self.child_values_cycle(ctx, raw, 46, file)?,
            17 | 51 | 53 => {}
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn selection_nested_boundary_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "selection-nested-boundary.fm";
        let id = egui::Id::new(file);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let same_scene = |label: &str| -> Result<(), String> {
            let expected = ctx
                .data(|d| d.get_temp::<serde_json::Value>(id.with(label)))
                .ok_or("missing nested selection scene")?;
            check(
                self.stored_view_scene()? == expected,
                "mixed nested selection history and reopen",
            )
        };
        eprintln!(
            "{file} {n} depth={} selected={}",
            self.app.edit_path.len(),
            self.app.selected.len()
        );
        match n {
            0 | 2 | 3 => self.nested_review_cycle(ctx, raw, n, file)?,
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","size":[1,1]},
                    {"op":"build_mesh","mesh":{
                        "points":[[2,0,0],[3,0,0],[3,1,0],[2,1,0]],
                        "edges":[[0,1],[1,2],[2,3],[3,0]],"hidden":[0,1,2,3],"faces":[[[0,1,2,3]]]
                    }}
                ]}),
            )?,
            // Triple click the right-hand panel, group it, then wrap both
            // pieces and enter the parent through the normal selection path.
            4..=12 => self.pointer(
                raw,
                [2.5, 0.5, 0.],
                [None, Some(true), Some(false)][usize::from((n - 4) % 3)],
            )?,
            13 | 15 => key(raw, Key::G, ctrl),
            14 => key(raw, Key::A, ctrl),
            16 => self.app.run(ctx, Action::EnterGroup),
            17 => {
                check(
                    self.app.edit_path.len() == 1,
                    "enter parent of hidden-rim panel",
                )?;
                let scene = self.stored_view_scene()?;
                ctx.data_mut(|d| d.insert_temp(id.with("before"), scene));
                self.pointer(raw, [0.9, -0.05, 0.], None)?;
            }
            18 => self.pointer(raw, [0.9, -0.05, 0.], Some(true))?,
            19 => self.pointer(raw, [3.05, 1.05, 0.], None)?,
            20 => self.pointer(raw, [3.05, 1.05, 0.], Some(false))?,
            21 => {
                check(
                    self.app.selected.len() == 2
                        && self.app.part_selection.as_ref().is_some_and(|p| {
                            p.counts() == [0, 1, 0] && p.parts().filter(|r| r.closed()).count() == 1
                        }),
                    "window selects one loose edge and the subgroup with a visible face",
                )?;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                    self.path.with_file_name(file).with_extension("png"),
                )));
            }
            22 => key(raw, Key::M, Modifiers::NONE),
            23 => raw.modifiers = ctrl,
            25 => raw.events.push(Event::Text("0,2m,0".into())),
            26 => key(raw, Key::Enter, Modifiers::NONE),
            27 => {
                let scene = self.stored_view_scene()?;
                let roots = scene["groups"].as_array().ok_or("missing parent")?;
                let rows = roots
                    .first()
                    .and_then(|r| r["children"].as_array())
                    .ok_or("missing children")?;
                let mut panels = 0;
                let mut loose_edges = 0;
                let mut loose_faces = 0;
                for row in rows {
                    let panel = row["children"].is_array();
                    let leaf = if panel { &row["children"][0] } else { row };
                    let proto = leaf["proto"].as_u64().ok_or("missing child geometry")? as usize;
                    let mesh = &scene["protos"][proto];
                    let edges = mesh["edges"].as_array().ok_or("missing child edges")?;
                    let faces = mesh["faces"].as_array().map_or(0, Vec::len);
                    if panel {
                        check(
                            faces == 1
                                && edges.len() == 4
                                && edges.iter().all(|e| e["hidden"] == true),
                            "all four child edges remain hidden",
                        )?;
                        panels += 1;
                    } else {
                        loose_edges += edges.len();
                        loose_faces += faces;
                    }
                }
                check(
                    self.app.edit_path.len() == 1
                        && roots.len() == 1
                        && panels == 2
                        && loose_edges == 5
                        && loose_faces == 1,
                    "both panels, one loose rectangle and one extra edge in the open parent",
                )?;
                let session = self.app.session.clone().ok_or("missing session")?;
                let view = self
                    .app
                    .native
                    .as_ref()
                    .unwrap()
                    .run(crate::native::Job::Refresh(session))
                    .map_err(|e| format!("{e:?}"))?;
                let mesh = view.mesh.ok_or("missing mesh")?;
                check(
                    mesh.edges.len() == 5
                        && mesh.edges.iter().any(|e| {
                            e.points.contains(&[1., 2., 0.]) && e.points.contains(&[1., 3., 0.])
                        }),
                    "copy only the picked right edge to its precise destination",
                )?;
                ctx.data_mut(|d| d.insert_temp(id.with("after"), scene));
                key(raw, Key::Z, ctrl);
            }
            28 => {
                same_scene("before")?;
                key(raw, Key::Y, ctrl);
            }
            29 => same_scene("after")?,
            30 => key(raw, Key::Space, Modifiers::NONE),
            31 if !self.app.edit_path.is_empty() => self.app.run(ctx, Action::LeaveGroup),
            32 => key(raw, Key::S, ctrl),
            34 | 39 => self.app.run(ctx, Action::CloseProject),
            36 => self.child_values_cycle(ctx, raw, 46, file)?,
            37 => same_scene("after")?,
            24 | 31 | 33 | 35 | 38 => {}
            _ => unreachable!(),
        }
        Ok(())
    }

    fn library_bench_family_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        file: &str,
        nested: bool,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let id = egui::Id::new(file);
        // Add the second bench with Ctrl before grouping. Both branches
        // otherwise use the same placement, history and reopen gestures.
        let n = match n {
            4..=6 if nested => {
                self.pointer(
                    raw,
                    [3.7, -0.142, 0.332],
                    [None, Some(true), Some(false)][usize::from(n - 4)],
                )?;
                raw.modifiers = ctrl;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = ctrl;
                }
                return Ok(());
            }
            7.. if nested => n - 3,
            _ => n,
        };
        let ids = || {
            self.app
                .objects
                .iter()
                .map(|o| o.id.clone())
                .collect::<Vec<_>>()
        };
        let verify = |changed: bool, third: bool| -> Result<(), String> {
            let rows = &self.app.outliner_groups;
            let count = if third { 4 } else { 3 };
            let original = ctx
                .data(|d| d.get_temp::<Vec<String>>(id.with("pair")))
                .ok_or("missing original bench IDs")?;
            let actual = ids();
            if nested && changed {
                let scene = self.stored_view_scene()?;
                let groups = &scene["groups"];
                let wrapper = &groups[1];
                let pair = wrapper["children"]
                    .as_array()
                    .ok_or("missing grouped benches")?;
                let pose =
                    |x: f64, y: f64| json!([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, y, 0., 1]);
                check(
                    actual.len() == 2 + usize::from(third)
                        && rows.len() == count + 1
                        && actual[0] == original[0]
                        && !rows[1].component
                        && rows[1].depth == 0
                        && rows[2..4]
                            .iter()
                            .all(|r| r.depth == 1 && r.parent.as_ref() == Some(&rows[1].id))
                        && rows[2].definition.is_some()
                        && rows[2..].iter().all(|r| {
                            r.component && r.definition == rows[2].definition && r.layer == "Garden"
                        })
                        && wrapper["xform"] == pose(0., 0.)
                        && pair.len() == 2
                        && pair[0]["uid"] == original[1]
                        && pair[0]["xform"] == pose(0., 0.)
                        && pair[1]["uid"] == original[2]
                        && pair[1]["xform"] == pose(4., 0.)
                        && (!third
                            || (rows[4].depth == 0
                                && rows[4].parent.is_none()
                                && groups[2]["xform"] == pose(4., 2.)
                                && groups[2]["proto"] == pair[0]["proto"])),
                    "one bench definition at the two original child poses and the picked root",
                )?;
                if n == 5 {
                    ctx.data_mut(|d| d.insert_temp(id.with("wrapper"), wrapper.clone()));
                } else {
                    check(
                        ctx.data(|d| d.get_temp::<serde_json::Value>(id.with("wrapper")))
                            .as_ref()
                            == Some(wrapper),
                        "unchanged wrapper after placement, history and reopen",
                    )?;
                }
                return Ok(());
            }
            check(
                actual.len() == count
                    && rows.len() == count
                    && actual.starts_with(&original)
                    && rows[1..]
                        .iter()
                        .all(|r| r.definition.is_some() && r.layer == "Garden")
                    && (rows[1].definition != rows[2].definition) == changed
                    && (!third || rows[3].definition == rows[2].definition),
                &format!(
                    "bench family in {file} at {n}: {:?}",
                    rows.iter().map(|r| r.definition).collect::<Vec<_>>()
                ),
            )?;
            for (i, x, y) in [(1, 0., 0.), (2, 4., 0.), (3, 4., 2.)]
                .into_iter()
                .take(count - 1)
            {
                let [lo, hi] = self.app.objects[i].bounds.ok_or("missing bench bounds")?;
                check(
                    (lo[0] + hi[0] - 2. * x).abs() < 1e-4
                        && (lo[1] + hi[1] - 2. * y).abs() < 1e-4
                        && lo[2].abs() < 1e-4,
                    "unchanged bench anchors after detaching the first occurrence",
                )?;
            }
            Ok(())
        };
        eprintln!("{file} family {n} objects={}", self.app.objects.len());
        match n {
            0 => {
                ctx.data_mut(|d| d.insert_temp(id.with("pair"), ids()));
                verify(false, false)?;
                self.app
                    .run(ctx, Action::Standard(crate::viewport::CubeFace::Top));
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            // Center of a seat slat, clear of the floor and the frame.
            1..=3 => self.pointer(
                raw,
                [-0.3, -0.142, 0.332],
                [None, Some(true), Some(false)][usize::from(n - 1)],
            )?,
            4 if nested => {
                check(
                    self.app.selected.len() == 2
                        && self.app.objects[1..]
                            .iter()
                            .all(|o| self.app.selected.contains(&o.id))
                        && self.app.enabled(Action::MakeGroup, ctx),
                    "select both benches before grouping",
                )?;
                key(raw, Key::G, ctrl);
            }
            4 => {
                check(
                    self.app.selected == [self.app.objects[1].id.clone()]
                        && self.app.enabled(Action::MakeUnique, ctx),
                    "pick the original bench",
                )?;
                self.app.run(ctx, Action::MakeUnique);
            }
            5 | 9 => verify(true, false)?,
            6 => key(raw, Key::Z, ctrl),
            7 | 19 => {
                verify(false, false)?;
                key(raw, Key::Y, ctrl);
            }
            10..=12 => click(ctx, raw, n - 10, "qa-library-card-banco")?,
            13..=15 => {
                check(
                    self.app.component_placement_active() && !self.app.model_insert_active(),
                    "reuse the live family instead of importing a third definition",
                )?;
                self.pointer(
                    raw,
                    [4., 2., 0.],
                    [None, Some(true), Some(false)][usize::from(n - 13)],
                )?;
            }
            16 => {
                verify(true, true)?;
                ctx.data_mut(|d| d.insert_temp(id.with("three"), ids()));
            }
            17 => key(raw, Key::Z, ctrl),
            18 | 20 => {
                verify(true, false)?;
                key(raw, if n == 18 { Key::Z } else { Key::Y }, ctrl);
            }
            21 | 27 => {
                verify(true, true)?;
                check(
                    ctx.data(|d| d.get_temp::<Vec<String>>(id.with("three"))) == Some(ids()),
                    "bench occurrence IDs after redo and reopen",
                )?;
            }
            22 => key(raw, Key::S, ctrl),
            24 | 29 => self.app.run(ctx, Action::CloseProject),
            26 => self.child_values_cycle(ctx, raw, 46, file)?,
            28 => ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                self.path.with_file_name(if nested {
                    "bench-nested-reopened.png"
                } else {
                    "bench-unique-reopened.png"
                }),
            ))),
            8 | 23 | 25 | 30 => {}
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn library_bench_cycle(
        &mut self, ctx: &Context, raw: &mut RawInput, n: u16, suite: &str,
    ) -> Result<bool, String> {
        let (file, prefix) = match suite {
            "library-bench-nested" => ("library-bench-nested.fm", "bench-nested-"),
            "library-bench-unique" => ("library-bench-unique.fm", "bench-unique-"),
            _ => ("library-bench.fm", "bench-"),
        };
        // Share the input sequence through the second placement, including
        // the async preview and the search reset. Keep separate models on disk.
        if suite != "library-bench" && n >= 38 {
            self.library_bench_family_cycle(ctx, raw, n - 38, file, suite == "library-bench-nested")?;
            return Ok(true);
        }
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let capture = |name: &str| {
            let path = self.path.with_file_name(name.replacen("bench-", prefix, 1));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        // Another catalog scenario can leave a search filter in the shared panel.
        let n = match n {
            7..=12 => {
                match n {
                    7..=9 => click(ctx, raw, n - 7, "qa-library-search")?,
                    10 => key(raw, Key::A, ctrl),
                    11 => key(raw, Key::Backspace, Modifiers::NONE),
                    _ => {}
                }
                return Ok(true);
            }
            13.. => n - 6,
            _ => n,
        };
        let check_pair = || {
            let rows = &self.app.outliner_groups;
            check(rows.len() == 3 && rows[1].definition.is_some()
                && rows[1].definition == rows[2].definition
                && rows[1].layer == "Garden" && rows[2].layer == "Garden",
                "the two benches share a definition on the active layer")?;
            for (i, x) in [(1, 0.), (2, 4.)] {
                let [lo, hi] = self.app.objects[i].bounds.ok_or("missing bench bounds")?;
                check((lo[0]+hi[0]-2.*x).abs() < 1e-4 && (lo[1]+hi[1]).abs()<1e-4
                    && lo[2].abs()<1e-4, "bench base centre at picked endpoint")?;
            }
            Ok::<_,String>(())
        };
        eprintln!("{file} {n} objects={}", self.app.objects.len());
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","unit":"m","steps":[
                {"op":"rectangle","as":"site","size":[4,2]},
                {"op":"make_component","target":{"ref":"site"}},
                {"op":"define_layer","name":"Garden"},
                {"op":"activate_layer","name":"Garden"}
            ]}))?,
            3 => {
                self.child_values_cycle(ctx, raw, n, file)?;
                self.app.run(ctx, Action::ShowPanel(crate::app::Panel::Components));
            }
            4..=6 => click(ctx,raw,n-4,"qa-library-tab-builtin")?,
            7..=9 => click(ctx,raw,n-7,"qa-library-card-banco")?,
            10 => {
                capture("bench-card.png");
                let shown = ctx.data(|d| d.get_temp::<String>(egui::Id::new("qa-library-detail")));
                check(shown.as_deref() == Some("banco"), "bench detail after clearing search")?;
            }
            11 => check(self.app.component_placement_active(), "one click starts bench placement")?,
            17..=19 | 26..=28 => {
                let start = if n<26 {17} else {26};
                click(ctx,raw,n-start,"qa-starter-insert")?;
            }
            14 | 20 => {
                check(self.app.component_placement_active(),"start placing the bench")?;
                if !self.app.model_insert_active() { return Ok(false); }
                self.pointer(raw,[0.;3],None)?;
            }
            15 => key(raw,Key::Escape,Modifiers::NONE),
            16 => check(!self.app.component_placement_active() && self.app.objects.len()==1,
                "cancel before committing the bench")?,
            21 => capture("bench-preview.png"),
            22..=24 | 29..=31 => {
                let (start,x) = if n<29 {(22,0.)} else {(29,4.)};
                self.pointer(raw,[x,0.,0.],[None,Some(true),Some(false)][usize::from(n-start)])?;
            }
            25 => check(self.app.objects.len()==2 && self.app.selected.len()==1,
                "place one selected bench")?,
            32 => { check_pair()?; key(raw,Key::Z,ctrl); }
            33 => { check(self.app.objects.len()==2,"undo second bench")?; key(raw,Key::Z,ctrl); }
            34 => { check(self.app.objects.len()==1,"undo first bench")?; key(raw,Key::Y,ctrl); }
            35 => key(raw,Key::Y,ctrl),
            36 => {
                check_pair()?;
                let id = self.app.objects[1].id.clone();
                self.app.replay_recipe(ctx, json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rotate","target":{"id":id},"axis":"z","degrees":90,"pivot":[0,0,0]}
                ]}))?;
            }
            37..=39 => click(ctx, raw, n - 37, "qa-library-card-banco")?,
            40..=42 => {
                check(self.app.component_placement_active(), "repeat from the active card")?;
                self.pointer(raw, [4., 2., 0.], [None, Some(true), Some(false)][usize::from(n-40)])?;
            }
            43 => {
                let rows = &self.app.outliner_groups;
                check(rows.len() == 4 && rows[3].definition == rows[1].definition
                    && rows[3].layer == "Garden", "same definition after a rotation")?;
                for (i, x, y) in [(1, 0., 0.), (2, 4., 0.), (3, 4., 2.)] {
                    let [lo, hi] = self.app.objects[i].bounds.ok_or("missing bench bounds")?;
                    check((lo[0]+hi[0]-2.*x).abs()<1e-4 && (lo[1]+hi[1]-2.*y).abs()<1e-4
                        && lo[2].abs()<1e-4 && ((hi[1]-lo[1] > hi[0]-lo[0]) == (i==1)),
                        "only the rotated bench changes direction")?;
                }
                capture("bench-rotation.png");
            }
            45 | 46 => key(raw, Key::Z, ctrl),
            47 => { check_pair()?; key(raw,Key::S,ctrl); }
            49 | 55 => self.app.run(ctx,Action::CloseProject),
            51 => self.child_values_cycle(ctx,raw,46,file)?,
            52 => {
                check_pair()?;
                self.app.run(ctx,Action::Isometric);
                self.app.run(ctx,Action::FitModel);
            }
            54 => capture("bench-reopened.png"),
            _ => {}
        }
        Ok(true)
    }

    pub(super) fn library_starter_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "library-starter.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("{file} {n} error={:?}", self.app.error);
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => self.tree_instances_cycle(ctx, raw, 1)?,
            3 => {
                self.child_values_cycle(ctx, raw, 3, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Components));
            }
            4..=6 => click(
                ctx,
                raw,
                n - 4,
                &format!("qa-library-card-{}", self.app.objects[0].id),
            )?,
            7..=9 => click(ctx, raw, n - 7, "qa-library-tab-builtin")?,
            10..=12 => click(ctx, raw, n - 10, "qa-library-card-banco")?,
            13 | 21 => {
                let shown = ctx.data(|d| d.get_temp::<String>(egui::Id::new("qa-library-detail")));
                check(
                    shown.as_deref() == Some(if n == 13 { "banco" } else { "suv" })
                        && self.app.objects.len() == 3
                        && self.app.component_placement_active() == (n == 13),
                    "only placeable cards start placement and browsing never writes",
                )?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        std::path::PathBuf::from(dir).join(format!("library-starter-{n}.png")),
                    )));
                }
            }
            14..=16 => click(ctx, raw, n - 14, "qa-library-search")?,
            17 => raw.events.push(Event::Text("suv".into())),
            18..=20 => click(ctx, raw, n - 18, "qa-library-card-suv")?,
            22..=24 => click(ctx, raw, n - 22, "qa-library-tab-document")?,
            25 => key(raw, Key::S, ctrl),
            26 => {}
            27 => self.child_values_cycle(ctx, raw, 44, file)?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn library_replace_selection_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "library-replace-selection.fm";
        // Replace A with B, leaving A only in the two children of Room.
        // Reopen before starting a second replacement in the other direction.
        if n < 25 {
            return self.library_replace_cycle(ctx, raw, n, file);
        }
        let id = egui::Id::new(file);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let stale_id = egui::Id::new("qa-library-stale");
        let apply_id = egui::Id::new("qa-library-apply");
        let clear_buttons = || {
            ctx.data_mut(|d| {
                d.remove::<bool>(stale_id);
                d.remove::<egui::Pos2>(apply_id);
            })
        };
        let check_draft = |stale| {
            check(
                ctx.data(|d| d.get_temp::<bool>(stale_id)) == Some(stale)
                    && ctx.data(|d| d.get_temp::<egui::Pos2>(apply_id)).is_some(),
                "replacement draft must reflect the current selection",
            )
        };
        let capture = |name| {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                self.path.with_file_name(name),
            )))
        };
        let recall = |name: &str| {
            ctx.data(|d| d.get_temp::<serde_json::Value>(id.with(name)))
                .ok_or("missing replacement snapshot")
        };
        let state = || -> Result<_, String> {
            Ok(json!([
                self.stored_view_scene()?,
                self.app.modeling.revision(),
                self.app.can_undo,
                self.app.can_redo,
                self.app.dirty
            ]))
        };
        let verify_pick = |step: u16| -> Result<(), String> {
            check(
                state()? == recall("before")?,
                "stale replacement must leave geometry and history intact",
            )?;
            if step >= 53 {
                return check(
                    self.app.selected == [self.app.objects[2].id.clone()]
                        && self.app.can_replace_components(),
                    "a different whole component must not take over the old draft",
                );
            }
            let mixed = step < 46;
            check(
                !self.app.can_replace_components()
                    && self.app.selected.len() == 1 + usize::from(mixed)
                    && self.app.selected.contains(&self.app.objects[0].id) == mixed
                    && self.app.part_selection.as_ref().is_some_and(|p| {
                        p.counts() == if mixed { [0, 1, 0] } else { [0, 0, 1] }
                            && p.parts().filter(|r| r.closed()).count() == usize::from(mixed)
                    }),
                "keep the loose face or the mixed component and edge selection",
            )
        };
        eprintln!(
            "{file} {n} selected={} local={:?}",
            self.app.selected.len(),
            self.app.part_selection.as_ref().map(|p| p.counts())
        );
        match n {
            25 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","origin":[0,2,0],"size":[1,1]}
                ]}),
            )?,
            26 => self.app.run(ctx, Action::FitModel),
            27 => {
                let before = state()?;
                ctx.data_mut(|d| d.insert_temp(id.with("before"), before));
            }
            28..=30 | 36..=38 | 43..=45 | 50..=52 => {
                let (start, pos) = match n {
                    28..=30 => (28, [0.5, 0.5, 0.]),
                    36..=38 => (36, [0.5, 2., 0.]),
                    43..=45 => (43, [0.5, 2.5, 0.]),
                    _ => (50, [6.5, 0.5, 0.]),
                };
                if n == start + 2 {
                    clear_buttons();
                }
                self.pointer(
                    raw,
                    pos,
                    [None, Some(true), Some(false)][usize::from(n - start)],
                )?;
                if start == 36 {
                    raw.modifiers = ctrl;
                    if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                        *modifiers = ctrl;
                    }
                }
            }
            31 | 59 => {
                if n == 59 {
                    check(
                        ctx.data(|d| d.get_temp::<egui::Pos2>(apply_id)).is_none(),
                        "Esc must close the draft",
                    )?;
                    verify_pick(n)?;
                } else {
                    check(
                        self.app.selected == [self.app.objects[0].id.clone()],
                        "pick the first root component",
                    )?;
                }
                clear_buttons();
                self.app.run(ctx, Action::ReplaceComponent);
            }
            32..=34 | 60..=62 => click(
                ctx,
                raw,
                n - if n < 35 { 32 } else { 60 },
                &format!("qa-library-card-{}", self.app.outliner_groups[2].id),
            )?,
            35 | 63 => check_draft(false)?,
            39..=41 | 46..=48 | 53..=55 => {
                let i = (n - 39) % 7;
                if i == 0 {
                    check_draft(true)?;
                    verify_pick(n)?;
                    capture(match n {
                        39 => "replace-mixed.png",
                        46 => "replace-face.png",
                        _ => "replace-retarget.png",
                    });
                }
                click(ctx, raw, i, "qa-library-apply")?;
            }
            42 | 49 | 56 => {
                check_draft(true)?;
                verify_pick(n)?;
            }
            57 => key(raw, Key::Escape, Modifiers::NONE),
            58 => clear_buttons(),
            64..=66 => click(ctx, raw, n - 64, "qa-library-apply")?,
            67 => {
                let rows = &self.app.outliner_groups;
                let before = recall("before")?;
                let scene = self.stored_view_scene()?;
                check(
                    rows.len() == 6
                        && rows[2].definition.is_some()
                        && rows[2].definition == rows[3].definition
                        && rows[2].definition == rows[4].definition
                        && rows[0].definition != rows[4].definition
                        && self.app.objects[0].bounds == Some([[0., 0., 0.], [1.5, 1., 0.]])
                        && self.app.objects[2].bounds == Some([[6., 0., 0.], [7., 1., 0.]])
                        && scene["groups"][1] == before[0]["groups"][1]
                        && scene["groups"][2]["uid"] == before[0]["groups"][2]["uid"]
                        && scene["groups"][3] == before[0]["groups"][3],
                    "only the new target joins the nested family, at its original anchor",
                )?;
                ctx.data_mut(|d| d.insert_temp(id.with("after"), scene));
            }
            68 => key(raw, Key::Z, ctrl),
            69 => {
                check(
                    self.stored_view_scene()? == recall("before")?[0],
                    "undo the new replacement in one step",
                )?;
                key(raw, Key::Y, ctrl);
            }
            71 | 77 => check(
                self.stored_view_scene()? == recall("after")?,
                "nested replacement after redo and reopen",
            )?,
            72 => key(raw, Key::S, ctrl),
            74 | 79 => self.app.run(ctx, Action::CloseProject),
            76 => self.child_values_cycle(ctx, raw, 46, file)?,
            78 => capture("replace-retarget-reopened.png"),
            70 | 73 | 75 => {}
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn library_nested_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "library-nested.fm";
        if n < 25 {
            return self.library_replace_cycle(ctx, raw, n, file);
        }
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!(
            "{file} {n} objects={} error={:?}",
            self.app.objects.len(),
            self.app.error
        );
        match n {
            25..=27 | 37..=39 => click(
                ctx,
                raw,
                n - if n < 28 { 25 } else { 37 },
                &format!("qa-library-card-{}", self.app.outliner_groups[2].id),
            )?,
            28..=30 => self.pointer(
                raw,
                [6., 0., 0.],
                [None, Some(true), Some(false)][usize::from(n - 28)],
            )?,
            31 => {
                let rows = &self.app.outliner_groups;
                check(
                    rows.len() == 6
                        && rows[5].definition == rows[2].definition
                        && self.app.objects[3].bounds == Some([[6., 0., 0.], [7., 1., 0.]]),
                    "insert a root linked to the two nested peers",
                )?;
            }
            32 | 45 => key(raw, Key::Z, ctrl),
            33..=35 => self.pointer(
                raw,
                [0.5, 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(n - 33)],
            )?,
            36 => self.app.run(ctx, Action::ReplaceComponent),
            40 => {}
            41..=43 => click(ctx, raw, n - 41, "qa-library-apply")?,
            44 | 46 => {
                let rows = &self.app.outliner_groups;
                check(
                    rows.len() == 5
                        && rows[2].definition == rows[3].definition
                        && rows[0].definition == rows[if n == 44 { 2 } else { 4 }].definition
                        && rows[2].definition != rows[4].definition
                        && self.app.objects[0].bounds
                            == Some([[0., 0., 0.], [if n == 44 { 1. } else { 1.5 }, 1., 0.]]),
                    "replace from inside the group and undo once",
                )?;
                if n == 44
                    && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
                {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        std::path::PathBuf::from(dir).join("library-nested-44.png"),
                    )));
                }
            }
            47 => self.child_values_cycle(ctx, raw, 44, file)?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn library_replace_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        file: &str,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let verify = |replaced: bool| {
            let rows = &self.app.outliner_groups;
            check(
                rows.len() == 5
                    && rows[0].definition.is_some()
                    && (rows[0].definition == rows[4].definition) == replaced
                    && rows[2].definition == rows[3].definition
                    && rows[2].definition != rows[4].definition
                    && self.app.objects[0].bounds
                        == Some([[0., 0., 0.], [if replaced { 1.5 } else { 1. }, 1., 0.]])
                    && self.app.objects[2].bounds == Some([[6., 0., 0.], [7.5, 1., 0.]]),
                "replace only the picked occurrence, leaving the nested definition intact",
            )
        };
        eprintln!(
            "{file} {n} selected={} error={:?}",
            self.app.selected.len(),
            self.app.error
        );
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => {
                let scene = json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","as":"a","name":"Panel","size":[1,1]},
                    {"op":"make_component","target":{"ref":"a"}},
                    {"op":"place_assembly","name":"Room","children":[
                        {"op":"instance","target":{"ref":"a"},"origin":[2,0,0]},
                        {"op":"instance","target":{"ref":"a"},"origin":[4,0,0]}
                    ]},
                    {"op":"rectangle","as":"b","name":"Panel","size":[1.5,1],"origin":[6,0,0]},
                    {"op":"make_component","target":{"ref":"b"}}
                ]});
                self.app.replay_recipe(ctx, scene)?;
            }
            3 | 24 => {
                self.child_values_cycle(ctx, raw, 3, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Components));
            }
            4..=6 => self.pointer(
                raw,
                [0.5, 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(n - 4)],
            )?,
            7 => {
                verify(false)?;
                check(
                    self.app.selected == [self.app.objects[0].id.clone()],
                    "pick owner",
                )?;
            }
            8..=10 | 25..=27 => {
                let id = &self.app.objects[if n < 11 { 2 } else { 0 }].id;
                click(
                    ctx,
                    raw,
                    n - if n < 11 { 8 } else { 25 },
                    &format!("qa-library-card-{id}"),
                )?;
                if let Some(Event::PointerButton { button, .. }) = raw.events.last_mut() {
                    *button = PointerButton::Secondary;
                }
            }
            11 | 21 | 28 => {}
            12..=14 => {
                click(ctx, raw, n - 12, "qa-library-context-replace")?;
                if n == 13 {
                    let shot = self.path.with_file_name(format!("{file}-replace.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(shot)));
                }
            }
            15 | 19 => verify(true)?,
            16 => key(raw, Key::Z, ctrl),
            17 => verify(false)?,
            18 => key(raw, Key::Y, ctrl),
            20 => key(raw, Key::S, ctrl),
            22 | 33 => self.child_values_cycle(ctx, raw, 44, file)?,
            23 => self.child_values_cycle(ctx, raw, 46, file)?,
            29..=31 => click(ctx, raw, n - 29, "qa-library-context-select")?,
            32 => {
                verify(true)?;
                check(
                    self.app.selected
                        == [
                            self.app.objects[0].id.clone(),
                            self.app.objects[2].id.clone(),
                        ],
                    "restored replacement family",
                )?;
            }
            _ => unreachable!(),
        }
        if matches!(n, 12 | 15 | 32)
            && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                std::path::PathBuf::from(dir).join(format!("{}-{n}.png",file.trim_end_matches(".fm"))),
            )));
        }
        Ok(())
    }

    pub(super) fn library_hidden_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "library-hidden.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!(
            "{file} {n} items={} error={:?}",
            self.app.objects.len(),
            self.app.error
        );
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => {
                let scene = json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"define_layer","name":"Panels"},
                    {"op":"build_mesh","as":"a","name":"Screen","mesh":{
                        "points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0]],
                        "faces":[[[0,1,4,3]],[[1,2,5,4]]]}},
                    {"op":"edit_topology","target":{"ref":"a"},"edit":{"kind":"set_attributes","attributes":{"faces":[{"face":1,"layer":"Panels"}]}}},
                    {"op":"make_component","target":{"ref":"a"}},
                    {"op":"set_layer_state","name":"Panels","visible":false}
                ]});
                self.app.replay_recipe(ctx, scene)?;
            }
            3 | 19 => {
                self.child_values_cycle(ctx, raw, 3, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Components));
            }
            4..=6 | 20..=22 => {
                let id = &self.app.objects[0].id;
                click(
                    ctx,
                    raw,
                    n - if n < 7 { 4 } else { 20 },
                    &format!("qa-library-card-{id}"),
                )?;
                if let Some(Event::PointerButton { button, .. }) = raw.events.last_mut() {
                    *button = PointerButton::Secondary;
                }
            }
            7 | 15 | 17 | 23 => {}
            8..=10 => click(ctx, raw, n - 8, "qa-library-context-place")?,
            11 => self.pointer(raw, [0.5, 0.5, 0.], None)?,
            12 => key(raw, Key::Escape, Modifiers::NONE),
            13 | 27 => {
                check(
                    self.app.outliner_groups.len() == 1
                        && !self.app.outliner_groups[0].component_preview,
                    "filtered face kept out of the complete mesh thumbnail",
                )?;
                if n == 27 {
                    check(
                        self.app.selected == [self.app.objects[0].id.clone()],
                        "hidden face retains selectable occurrence",
                    )?;
                }
            }
            14 => key(raw, Key::S, ctrl),
            16 | 28 => self.child_values_cycle(ctx, raw, 44, file)?,
            18 => self.child_values_cycle(ctx, raw, 46, file)?,
            24..=26 => click(ctx, raw, n - 24, "qa-library-context-select")?,
            _ => unreachable!(),
        }
        if matches!(n, 8 | 12 | 27)
            && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                std::path::PathBuf::from(dir).join(format!("library-hidden-{n}.png")),
            )));
        }
        Ok(())
    }

    pub(super) fn library_unique_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "library-unique.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let verify = |unique| {
            let rows = &self.app.outliner_groups;
            check(
                rows.len() == 5
                    && rows[0].name == if unique { "Panel #2" } else { "Panel" }
                    && rows[0].definition.is_some()
                    && (rows[0].definition != rows[2].definition) == unique
                    && rows[2].definition == rows[3].definition
                    && rows[2].definition != rows[4].definition
                    && rows[2..].iter().all(|r| r.name == "Panel"),
                "detached root name and nested definition",
            )
        };
        eprintln!(
            "{file} {n} selected={} error={:?}",
            self.app.selected.len(),
            self.app.error
        );
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => self.tree_instances_cycle(ctx, raw, 1)?,
            3 | 17 => {
                self.child_values_cycle(ctx, raw, 3, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Components));
            }
            4..=6 => self.pointer(
                raw,
                [0.5, 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(n - 4)],
            )?,
            7 => {
                verify(false)?;
                check(
                    self.app.selected == [self.app.objects[0].id.clone()],
                    "pick the owner",
                )?;
                self.app.run(ctx, Action::MakeUnique);
            }
            8 | 12 | 18 => verify(true)?,
            9 => key(raw, Key::Z, ctrl),
            10 => verify(false)?,
            11 => key(raw, Key::Y, ctrl),
            13 => key(raw, Key::S, ctrl),
            14 => {}
            15 | 26 => self.child_values_cycle(ctx, raw, 44, file)?,
            16 => self.child_values_cycle(ctx, raw, 46, file)?,
            19..=21 => click(
                ctx,
                raw,
                n - 19,
                &format!("qa-library-card-{}", self.app.objects[0].id),
            )?,
            22..=24 => click(ctx, raw, n - 22, "qa-library-select")?,
            25 => {
                verify(true)?;
                check(
                    self.app.selected == [self.app.objects[0].id.clone()],
                    "select only the renamed definition",
                )?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        std::path::PathBuf::from(dir).join(format!("library-unique-{n}.png")),
                    )));
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn library_insert_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "library-insert.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let verify = || {
            let rows = &self.app.objects;
            check(
                rows.len() == 3
                    && rows[2].bounds == Some([[4., 0., 0.], [6., 1., 0.]])
                    && rows[0].material.as_deref() == Some("Blue")
                    && rows[2].material.is_none()
                    && rows[2].layer == "Copies"
                    && self.app.outliner_groups[0].definition.is_some()
                    && self.app.outliner_groups[0].definition
                        == self.app.outliner_groups[2].definition,
                "component pin, paint, layer and definition",
            )
        };
        eprintln!(
            "{file} {n} objects={} selected={} error={:?}",
            self.app.objects.len(),
            self.app.selected.len(),
            self.app.error
        );
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => {
                let scene = json!({"version":1,"action":"apply","unit":"m","steps":[
                {"op":"rectangle","as":"p","name":"Leaf","size":[2,1]},
                {"op":"make_component","target":{"ref":"p"}},
                {"op":"change_axes","target":{"ref":"p"},"instances":1,"origin":[1,0,0],"red":[2,0,0],"green":[1,1,0]},
                {"op":"define_material","name":"Blue","rgb":[26,43,200]},
                {"op":"paint","target":{"ref":"p"},"material":"Blue"},
                {"op":"add_dimension","target":{"ref":"p"},"binding":{"kind":"span","axis":"x"},"offset":[0,0.25,0]},
                {"op":"define_layer","name":"Copies"},
                {"op":"activate_layer","name":"Copies"},
                {"op":"rectangle","name":"Stop","size":[1,1],"origin":[5,0,0]}
            ]});
                self.app.replay_recipe(ctx, scene)?;
            },
            3 | 27 => {
                self.child_values_cycle(ctx, raw, 3, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Components));
            }
            4..=6 => click(ctx, raw, n - 4, "qa-library-insert")?,
            10..=12 => click(
                ctx,
                raw,
                n - 10,
                &format!("qa-library-card-{}", self.app.objects[0].id),
            )?,
            7 | 13..=15 => self.pointer(
                raw,
                [5., 0., 0.],
                match n {
                    14 => Some(true),
                    15 => Some(false),
                    _ => None,
                },
            )?,
            8 => key(raw, Key::Escape, Modifiers::NONE),
            9 | 18 => check(self.app.objects.len() == 2, "cancel or undo insertion")?,
            16 | 20 | 22 | 28 => verify()?,
            17 => key(raw, Key::Z, ctrl),
            19 => key(raw, Key::Y, ctrl),
            21 => key(raw, Key::S, ctrl),
            23 | 33 => self.child_values_cycle(ctx, raw, 44, file)?,
            24 | 26 => {}
            25 => self.child_values_cycle(ctx, raw, 46, file)?,
            29..=31 => click(ctx, raw, n - 29, "qa-library-select")?,
            32 => {
                verify()?;
                check(
                    self.app.selected.len() == 2
                        && [0, 2]
                            .iter()
                            .all(|&i| self.app.selected.contains(&self.app.objects[i].id)),
                    "both instances selected after reopen",
                )?;
            }
            _ => unreachable!(),
        }
        if matches!(n, 8 | 16 | 32)
            && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                std::path::PathBuf::from(dir).join(format!("library-insert-{n}.png")),
            )));
        }
        Ok(())
    }

    pub(super) fn library_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "library.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!(
            "{file} {n} scope={:?} selected={} error={:?}",
            self.app.edit_path,
            self.app.selected.len(),
            self.app.error
        );
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => self.tree_instances_cycle(ctx, raw, 1)?,
            3 | 26 => {
                self.child_values_cycle(ctx, raw, 3, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Components));
            }
            11 => {}
            12..=14 => click(ctx, raw, n - 12, "qa-library-context-select")?,
            4..=6 | 18..=20 | 27..=29 => {
                let start = match n {
                    4..=6 => 4,
                    18..=20 => 18,
                    _ => 27,
                };
                click(ctx, raw, n - start, "qa-library-select")?;
            }
            7 | 21 | 30 => {
                check(
                    self.app.edit_path == ["Room"]
                        && self.app.selected.len() == 2
                        && self
                            .app
                            .objects
                            .iter()
                            .all(|o| self.app.selected.contains(&o.id)),
                    "library chooses two matching children",
                )?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        std::path::PathBuf::from(dir).join(format!("library-{n}.png")),
                    )));
                }
            }
            8..=10 | 15..=17 => {
                let first = n >= 15;
                if n == 15 {
                    check(
                        self.app.edit_path.is_empty()
                            && self.app.selected == [self.app.objects[2].id.clone()],
                        "separate namesake selected through card context",
                    )?;
                }
                let row = self
                    .app
                    .outliner_groups
                    .iter()
                    .filter(|g| g.depth == 0 && g.component)
                    .nth(if first { 0 } else { 1 })
                    .ok_or("missing component")?;
                click(
                    ctx,
                    raw,
                    n - if first { 15 } else { 8 },
                    &format!("qa-library-card-{}", row.id),
                )?;
                if !first && let Some(Event::PointerButton { button, .. }) = raw.events.last_mut() {
                    *button = PointerButton::Secondary;
                }
            }
            22 | 31 => self.app.run(ctx, Action::LeaveGroup),
            23 => key(raw, Key::S, ctrl),
            24 | 32 => self.child_values_cycle(ctx, raw, 44, file)?,
            25 => self.child_values_cycle(ctx, raw, 46, file)?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn tree_child_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "tree-child.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let verify = |names: [&str; 2], locked: [bool; 2]| {
            check(
                self.app.edit_path == ["Room"]
                    && self.app.objects.len() == 2
                    && self.app.objects.iter().enumerate().all(|(i, o)| {
                        o.name == names[i] && o.locked == locked[i] && o.editable != locked[i]
                    })
                    && self
                        .app
                        .outliner_groups
                        .iter()
                        .filter(|g| g.depth == 0)
                        .all(|g| !g.locked && matches!(g.name.as_str(), "Panel" | "Room")),
                "names and locks belong only to Room children",
            )
        };
        let original = ["Panel", "Panel"];
        let single = ["Panel-A", "Panel"];
        let batch = ["Panel01", "Panel02"];
        let open = [false, false];
        eprintln!(
            "{file} {n} scope={:?} selected={} rows={:?} error={:?}",
            self.app.edit_path,
            self.app.selected.len(),
            self.app
                .objects
                .iter()
                .map(|o| (&o.name, o.locked))
                .collect::<Vec<_>>(),
            self.app.error
        );
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => self.tree_paint_cycle(ctx, raw, 1)?,
            3 | 53 => {
                self.child_values_cycle(ctx, raw, 3, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            4..=10 => self.tree_instances_cycle(ctx, raw, n)?,
            11 | 20 => verify(original, open)?,
            12..=14 | 23..=25 | 54..=56 => {
                let (start, index) = if n < 23 {
                    (12, 0)
                } else if n < 54 {
                    (23, 1)
                } else {
                    (54, 1)
                };
                click(
                    ctx,
                    raw,
                    n - start,
                    &format!("qa-tree-row-{}", self.app.objects[index].id),
                )?;
            }
            15 | 27 => key(raw, Key::F2, Modifiers::NONE),
            16 => raw.events.push(Event::Text("Panel-A".into())),
            17 | 57 => key(raw, Key::Enter, Modifiers::NONE),
            18 | 22 | 35 => verify(single, open)?,
            19 | 34 | 42 | 63 | 69 => key(raw, Key::Z, ctrl),
            21 | 36 | 44 => key(raw, Key::Y, ctrl),
            26 => key(raw, Key::ArrowUp, Modifiers::SHIFT),
            28 | 29 => check(self.app.dialog.is_some(), "nested batch preview")?,
            30..=32 => click(ctx, raw, n - 30, "qa-rename-apply")?,
            33 | 37 | 43 => verify(batch, open)?,
            38..=40 | 59..=61 | 65..=67 => {
                let (start, index) = if n < 59 {
                    (38, 1)
                } else if n < 65 {
                    (59, 0)
                } else {
                    (65, 1)
                };
                click(
                    ctx,
                    raw,
                    n - start,
                    &format!("qa-tree-lock-{}", self.app.objects[index].id),
                )?;
            }
            41 | 45 | 58 | 64 | 70 => verify(batch, [true, true])?,
            46 | 71 => self.app.run(ctx, Action::LeaveGroup),
            47 => key(raw, Key::S, ctrl),
            48 | 50 | 52 | 72 => {}
            49 | 73 => self.child_values_cycle(ctx, raw, 44, file)?,
            51 => self.child_values_cycle(ctx, raw, 46, file)?,
            62 => verify(batch, [false, true])?,
            68 => verify(batch, [true, false])?,
            _ => unreachable!(),
        }
        if matches!(n, 29 | 45 | 62)
            && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                std::path::PathBuf::from(dir).join(format!("tree-child-{n}.png")),
            )));
        }
        Ok(())
    }

    pub(super) fn tree_layer_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "tree-layer.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let verify = |layer: &str, exists: bool| {
            check(
                self.app.edit_path == ["Room"]
                    && self.app.objects.len() == 2
                    && self.app.objects.iter().all(|o| o.layer == layer)
                    && self
                        .app
                        .outliner_groups
                        .iter()
                        .filter(|g| g.depth == 0)
                        .all(|g| g.layer == formo_api::DEFAULT_LAYER)
                    && self.app.layers.iter().any(|l| l.name == "Panels") == exists,
                "both child layers, new resource and unaffected root",
            )
        };
        eprintln!(
            "{file} {n} scope={:?} selected={} layers={:?} error={:?}",
            self.app.edit_path,
            self.app.selected.len(),
            self.app
                .objects
                .iter()
                .map(|o| &o.layer)
                .collect::<Vec<_>>(),
            self.app.error
        );
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => self.tree_paint_cycle(ctx, raw, 1)?,
            3 | 38 => {
                self.child_values_cycle(ctx, raw, 3, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            4..=10 => self.tree_instances_cycle(ctx, raw, n)?,
            39..=45 => self.tree_instances_cycle(ctx, raw, n - 7)?,
            11 | 29 => verify(formo_api::DEFAULT_LAYER, false)?,
            12..=14 | 47..=49 => {
                check(self.app.selected.len() == 2, "select both peers")?;
                click(
                    ctx,
                    raw,
                    n - if n < 47 { 12 } else { 47 },
                    &format!("qa-tree-row-{}", self.app.objects[0].id),
                )?;
                if let Some(Event::PointerButton { button, .. }) = raw.events.last_mut() {
                    *button = PointerButton::Secondary;
                }
            }
            15 | 19 | 20 | 24 | 50 | 54 | 55 => {}
            16..=18 | 51..=53 => click(
                ctx,
                raw,
                n - if n < 51 { 16 } else { 51 },
                "qa-assign-command",
            )?,
            21..=23 => click(ctx, raw, n - 21, "qa-assign-new")?,
            25 => raw.events.push(Event::Text("Panels".into())),
            26 => key(raw, Key::Enter, Modifiers::NONE),
            27 | 31 | 46 | 61 => verify("Panels", true)?,
            28 | 60 => key(raw, Key::Z, ctrl),
            30 => key(raw, Key::Y, ctrl),
            32 | 73 => self.app.run(ctx, Action::LeaveGroup),
            33 => key(raw, Key::S, ctrl),
            34 | 36 | 74 => {}
            35 | 75 => self.child_values_cycle(ctx, raw, 44, file)?,
            37 => self.child_values_cycle(ctx, raw, 46, file)?,
            56..=58 => click(
                ctx,
                raw,
                n - 56,
                &format!("qa-assign-{}", formo_api::DEFAULT_LAYER),
            )?,
            59 | 70 => verify(formo_api::DEFAULT_LAYER, true)?,
            62 => self
                .app
                .run(ctx, Action::ShowPanel(crate::app::Panel::Layers)),
            63..=65 => {
                click(
                    ctx,
                    raw,
                    n - 63,
                    &format!("qa-layer-row-{}", formo_api::DEFAULT_LAYER),
                )?;
                if let Some(Event::PointerButton { button, .. }) = raw.events.last_mut() {
                    *button = PointerButton::Secondary;
                }
            }
            66 => {}
            67..=69 => click(ctx, raw, n - 67, "qa-assign-here")?,
            71 => key(raw, Key::Z, ctrl),
            72 => {
                verify("Panels", true)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            _ => unreachable!(),
        }
        if matches!(n, 20 | 25 | 31)
            && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                std::path::PathBuf::from(dir).join(format!("tree-layer-{n}.png")),
            )));
        }
        Ok(())
    }

    pub(super) fn tree_paint_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "tree-paint.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let verify = |blue: bool| {
            check(
                self.app.edit_path == ["Room"]
                    && self.app.objects.len() == 2
                    && self
                        .app
                        .objects
                        .iter()
                        .all(|o| o.material.as_deref() == blue.then_some("Blue"))
                    && self
                        .app
                        .outliner_groups
                        .iter()
                        .filter(|g| g.depth == 0)
                        .all(|g| g.material.is_none()),
                "both child overrides change together, independent of the root",
            )
        };
        eprintln!(
            "{file} {n} scope={:?} selected={} error={:?}",
            self.app.edit_path,
            self.app.selected.len(),
            self.app.error
        );
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"define_material","name":"Blue","rgb":[26,87,200]},
                    {"op":"rectangle","as":"a","name":"Panel","size":[1,1]},
                    {"op":"make_component","target":{"ref":"a"}},
                    {"op":"place_assembly","name":"Room","children":[
                        {"op":"instance","target":{"ref":"a"},"origin":[2,0,0]},
                        {"op":"instance","target":{"ref":"a"},"origin":[4,0,0]}
                    ]},
                    {"op":"rectangle","as":"b","name":"Panel","size":[1,1],"origin":[6,0,0]},
                    {"op":"make_component","target":{"ref":"b"}}
                ]}),
            )?,
            3 | 31 => {
                self.child_values_cycle(ctx, raw, 3, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            4..=10 | 32..=38 => self.tree_instances_cycle(ctx, raw, n)?,
            11 | 21 | 47 => verify(false)?,
            12..=14 | 40..=42 => {
                check(self.app.selected.len() == 2, "select both peers")?;
                click(
                    ctx,
                    raw,
                    n - if n < 40 { 12 } else { 40 },
                    &format!("qa-tree-paint-{}", self.app.objects[0].id),
                )?;
            }
            15 | 24 | 43 => {
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        std::path::PathBuf::from(dir).join(format!("tree-paint-{n}.png")),
                    )));
                }
            }
            16..=18 => click(ctx, raw, n - 16, "qa-paint-option-Blue")?,
            19 | 23 | 39 | 49 => verify(true)?,
            20 | 48 => key(raw, Key::Z, ctrl),
            22 => key(raw, Key::Y, ctrl),
            25 | 50 => self.app.run(ctx, Action::LeaveGroup),
            26 => key(raw, Key::S, ctrl),
            27 | 29 | 51 => {}
            28 | 52 => self.child_values_cycle(ctx, raw, 44, file)?,
            30 => self.child_values_cycle(ctx, raw, 46, file)?,
            44..=46 => click(ctx, raw, n - 44, "qa-paint-option-")?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn tree_instances_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "tree-instances.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let check_members = |y: f32| {
            check(
                self.app.edit_path == ["Room"]
                    && self.app.objects.len() == 2
                    && self.app.objects.iter().enumerate().all(|(i, o)| {
                        let x = 2. + i as f32 * 2.;
                        o.bounds == Some([[x, y, 0.], [x + 1., y + 1., 0.]])
                    }),
                "only the two nested peers moved",
            )
        };
        let check_roots = || {
            check(
                self.app.edit_path.is_empty()
                    && self.app.objects.len() == 3
                    && self.app.objects[0].bounds == Some([[0., 0., 0.], [1., 1., 0.]])
                    && self.app.objects[2].bounds == Some([[6., 0., 0.], [7., 1., 0.]]),
                "root peer and unrelated namesake stay put",
            )
        };
        eprintln!(
            "{file} {n} scope={:?} selected={} error={:?}",
            self.app.edit_path,
            self.app.selected.len(),
            self.app.error
        );
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","as":"a","name":"Panel","size":[1,1]},
                    {"op":"make_component","target":{"ref":"a"}},
                    {"op":"place_assembly","name":"Room","children":[
                        {"op":"instance","target":{"ref":"a"},"origin":[2,0,0]},
                        {"op":"instance","target":{"ref":"a"},"origin":[4,0,0]}
                    ]},
                    {"op":"rectangle","as":"b","name":"Panel","size":[1,1],"origin":[6,0,0]},
                    {"op":"make_component","target":{"ref":"b"}}
                ]}),
            )?,
            3 | 31 => {
                self.child_values_cycle(ctx, raw, 3, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            4..=6 | 32..=34 => {
                check_roots()?;
                let id = if n < 32 {
                    &self.app.objects[0].id
                } else {
                    &self
                        .app
                        .outliner_groups
                        .iter()
                        .find(|g| g.depth == 1)
                        .ok_or("missing nested peer")?
                        .id
                };
                click(
                    ctx,
                    raw,
                    n - if n < 32 { 4 } else { 32 },
                    &format!("qa-tree-row-{id}"),
                )?;
                if let Some(Event::PointerButton { button, .. }) = raw.events.last_mut() {
                    *button = PointerButton::Secondary;
                }
            }
            7 | 35 | 27 | 29 => {}
            8..=10 | 36..=38 => click(
                ctx,
                raw,
                n - if n < 36 { 8 } else { 36 },
                "qa-tree-instances",
            )?,
            11 | 39 => {
                check_members(if n == 11 { 0. } else { 0.25 })?;
                check(
                    self.app.selected.len() == 2
                        && self
                            .app
                            .command_notice
                            .as_ref()
                            .is_some_and(|(_, msg)| msg.contains('2') && msg.contains('1')),
                    "selection and peer count",
                )?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        std::path::PathBuf::from(dir).join(format!("tree-instances-{n}.png")),
                    )));
                }
            }
            12 => key(raw, Key::M, Modifiers::NONE),
            13..=15 => self.pointer(
                raw,
                [2., 0., 0.],
                [None, Some(true), Some(false)][(n - 13) as usize],
            )?,
            16 => raw.events.push(Event::Text("0,250mm,0".into())),
            17 => key(raw, Key::Enter, Modifiers::NONE),
            18 | 22 | 23 => check_members(0.25)?,
            19 => key(raw, Key::Z, ctrl),
            20 => check_members(0.)?,
            21 => key(raw, Key::Y, ctrl),
            24 | 40 => self.app.run(ctx, Action::LeaveGroup),
            25 | 41 => check_roots()?,
            26 => key(raw, Key::S, ctrl),
            28 | 42 => self.child_values_cycle(ctx, raw, 44, file)?,
            30 => self.child_values_cycle(ctx, raw, 46, file)?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn tree_drop_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "tree-drop.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let group = || {
            self.app
                .outliner_groups
                .iter()
                .find(|r| self.app.tree_order.branches.contains(&r.id))
                .map(|g| g.id.clone())
                .ok_or_else(|| "missing parent".to_owned())
        };
        let panel = || {
            self.app
                .outliner_groups
                .iter()
                .find(|r| r.name == "Panel" && r.component)
                .ok_or_else(|| "missing Panel".to_owned())
        };
        let state = |nested: bool| {
            let parent = group()?;
            let p = panel()?;
            check(
                self.app.objects.len() == if nested { 2 } else { 3 }
                    && self
                        .app
                        .objects
                        .iter()
                        .any(|o| o.hidden && o.name == "Hidden")
                    && self.app.objects.iter().any(|o| {
                        o.id == parent
                            && o.bounds
                                == Some([[0., 0., 0.], [if nested { 3. } else { 1. }, 1., 0.]])
                    })
                    && if nested {
                        p.parent.as_ref() == Some(&parent)
                    } else {
                        p.parent.is_none()
                            && self.app.objects.iter().any(|o| {
                                o.id == p.id && o.bounds == Some([[2., 0., 0.], [3., 1., 0.]])
                            })
                    },
                "drop preserves the component, world bounds and hidden sibling",
            )
        };
        eprintln!(
            "{file} {n} roots={} selected={} error={:?}",
            self.app.objects.len(),
            self.app.selected.len(),
            self.app.error
        );
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 | 4..=16 => self.tree_range_cycle(ctx, raw, n)?,
            3 => {
                self.child_values_cycle(ctx, raw, n, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            17..=21 | 27..=31 | 42..=46 => {
                let i = if n < 27 {
                    n - 17
                } else if n < 42 {
                    n - 27
                } else {
                    n - 42
                };
                let src = format!("qa-tree-row-{}", panel()?.id);
                let dest = if n < 27 || n >= 42 {
                    "qa-tree-root".into()
                } else {
                    format!("qa-tree-row-{}", group()?)
                };
                match i {
                    0 | 1 => click(ctx, raw, i, &src)?,
                    2 => {
                        click(ctx, raw, 0, &src)?;
                        if let Some(Event::PointerMoved(pos)) = raw.events.last_mut() {
                            pos.x += 15.;
                        }
                    }
                    3 => click(ctx, raw, 0, &dest)?,
                    _ => click(ctx, raw, 2, &dest)?,
                }
            }
            22 | 26 | 34 | 47 => {
                state(false)?;
                check(
                    self.app.selected == [panel()?.id.clone()],
                    "lifted occurrence selected",
                )?;
            }
            23 | 33 => key(raw, Key::Z, ctrl),
            24 | 32 | 36 => {
                state(true)?;
                check(
                    self.app.selected == [group()?],
                    "destination group selected",
                )?;
                if n == 32
                    && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
                {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        std::path::PathBuf::from(dir).join("tree-drop.png"),
                    )));
                }
            }
            25 | 35 => key(raw, Key::Y, ctrl),
            37 => key(raw, Key::S, ctrl),
            38 | 63 => self.child_values_cycle(ctx, raw, 44, file)?,
            39 => {}
            40 => self.child_values_cycle(ctx, raw, 46, file)?,
            41 => {
                state(true)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            48 => key(raw, Key::Z, ctrl),
            49 | 62 => state(true)?,
            50..=52 => click(ctx, raw, n - 50, &format!("qa-tree-row-{}", group()?))?,
            53 => key(raw, Key::Enter, Modifiers::NONE),
            54 => check(self.app.edit_path.len() == 1, "open source group")?,
            55..=57 => click(ctx, raw, n - 55, &format!("qa-tree-row-{}", panel()?.id))?,
            58 => {
                key(raw, Key::Tab, Modifiers::SHIFT);
                raw.modifiers = Modifiers::NONE;
            }
            59 => check(self.app.edit_path.is_empty(), "outdent closes source")?,
            60 => state(false)?,
            61 => key(raw, Key::Z, ctrl),
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn tree_heading_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "tree-heading.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let check_layer = |visible: bool, locked: bool| {
            let rows = &self.app.outliner_groups;
            check(
                self.app
                    .layers
                    .iter()
                    .any(|l| l.name == "Glass" && l.visible == visible && l.locked == locked)
                    && self.app.objects[0].editable
                    && self.app.objects[1].editable == (visible && !locked)
                    && rows.len() == 2
                    && rows[1].component
                    && rows.iter().all(|g| !g.locked && !g.hidden),
                "layer controls keep object flags and component",
            )
        };
        eprintln!("{file} {n}");
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 | 5..=10 => self.tree_order_cycle(ctx, raw, n)?,
            3 => {
                self.child_values_cycle(ctx, raw, n, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            4 | 28 => key(raw, Key::S, ctrl),
            11 | 19 => check_layer(true, false)?,
            12..=14 | 16..=18 => click(
                ctx,
                raw,
                if n < 16 { n - 12 } else { n - 16 },
                "qa-tree-layer-eye-Glass",
            )?,
            15 => check_layer(false, false)?,
            20..=22 => click(ctx, raw, n - 20, "qa-tree-layer-lock-Glass")?,
            23 | 27 | 32 => check_layer(true, true)?,
            24 => key(raw, Key::Z, ctrl),
            25 => check_layer(true, false)?,
            26 => key(raw, Key::Y, ctrl),
            29 | 33 => self.child_values_cycle(ctx, raw, 44, file)?,
            30 => {}
            31 => self.child_values_cycle(ctx, raw, 46, file)?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn tree_flags_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "tree-flags.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let shown = |hidden: bool, locked: bool| {
            let groups = &self.app.outliner_groups;
            let roots = groups.iter().filter(|g| g.parent.is_none());
            let children = groups.iter().filter(|g| g.parent.is_some());
            check(
                roots.clone().count() == 2
                    && roots
                        .clone()
                        .all(|g| g.hidden == hidden && g.locked == locked)
                    && children.clone().count() == 2
                    && children.clone().all(|g| !g.hidden && !g.locked)
                    && children.clone().any(|g| g.component),
                "only explicit root flags change",
            )
        };
        eprintln!("{file} {n}");
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 | 4..=16 => self.tree_range_cycle(ctx, raw, n)?,
            3 => {
                self.child_values_cycle(ctx, raw, n, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            17..=22 | 24..=29 | 31..=36 | 38..=43 | 51..=56 => {
                let start = match n {
                    17..=22 => 17,
                    24..=29 => 24,
                    31..=36 => 31,
                    38..=43 => 38,
                    _ => 51,
                };
                let target = if n - start < 3 {
                    "qa-tree-order"
                } else if matches!(start, 24 | 31) {
                    "qa-tree-all-lock"
                } else {
                    "qa-tree-all-eye"
                };
                click(ctx, raw, (n - start) % 3, target)?;
            }
            23 | 37 | 57 | 61 => shown(false, false)?,
            30 => shown(false, true)?,
            44 | 59 => shown(true, false)?,
            45 | 62 => key(raw, Key::S, ctrl),
            46 | 63 => self.child_values_cycle(ctx, raw, 44, file)?,
            47 | 50 => {}
            48 => self.child_values_cycle(ctx, raw, 46, file)?,
            49 => {
                shown(true, false)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            58 => key(raw, Key::Z, ctrl),
            60 => key(raw, Key::Y, ctrl),
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn tree_isolate_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "tree-isolate.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let check_state = |hidden: bool, active: bool| {
            let rows = &self.app.objects;
            check(
                rows.len() == 3
                    && rows[0].hidden == hidden
                    && !rows[1].hidden
                    && rows[2].hidden
                    && !rows[1].locked
                    && self.app.outliner_groups[1].component
                    && self.app.object_isolation.active() == active,
                "isolation preserves original hides and component",
            )
        };
        eprintln!("{file} {n}");
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => self.tree_move_cycle(ctx, raw, 1)?,
            3 => {
                self.child_values_cycle(ctx, raw, n, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            21..=23 => {
                let id = &self.app.objects[0].id;
                click(ctx, raw, n - 21, &format!("qa-tree-row-{id}"))?;
            }
            27 => {
                check_state(true, true)?;
                check(
                    self.app.hidden_selection == [self.app.objects[0].id.clone()],
                    "previous row is hidden",
                )?;
            }
            31 => {
                check_state(false, false)?;
                check(
                    self.app.selected == [self.app.objects[0].id.clone()],
                    "row button restores previous selection",
                )?;
            }
            4..=6 | 24..=26 | 28..=30 | 32..=34 | 42..=44 => {
                let i = if n >= 42 { n - 42 } else { n % 4 };
                let id = &self.app.objects[1].id;
                click(ctx, raw, i, &format!("qa-tree-isolate-{id}"))?;
            }
            7 | 11 | 35 => check_state(true, true)?,
            8 => key(raw, Key::Z, ctrl),
            9 | 20 => check_state(false, false)?,
            10 => key(raw, Key::Y, ctrl),
            12..=14 => click(ctx, raw, n - 12, "qa-tree-order")?,
            15 => {
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        std::path::PathBuf::from(dir).join("tree-isolate.png"),
                    )));
                }
            }
            16..=18 => click(ctx, raw, n - 16, "qa-tree-restore")?,
            19 => {}
            36 => key(raw, Key::S, ctrl),
            37 | 46 => self.child_values_cycle(ctx, raw, 44, file)?,
            38 | 41 => {}
            39 => self.child_values_cycle(ctx, raw, 46, file)?,
            40 => {
                check_state(true, false)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            45 => check_state(true, false)?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn tree_lock_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "tree-lock.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let locks = |expected: [bool; 3]| {
            let rows = &self.app.objects;
            check(
                rows.len() == 3
                    && rows.iter().map(|o| o.locked).eq(expected)
                    && rows[2].hidden
                    && self.app.outliner_groups[1].component
                    && rows[1].bounds == Some([[2., 0., 0.], [3., 1., 0.]]),
                "object locks, component, hidden sibling",
            )
        };
        eprintln!("{file} {n}");
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => self.tree_move_cycle(ctx, raw, 1)?,
            3 => {
                self.child_values_cycle(ctx, raw, n, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            4..=6 => self.pointer(
                raw,
                [0., 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(n - 4)],
            )?,
            7..=9 | 18..=20 | 31..=33 => {
                let i = if n < 10 {
                    n - 7
                } else if n < 21 {
                    n - 18
                } else {
                    n - 31
                };
                let id = &self.app.objects[usize::from(n >= 30)].id;
                click(ctx, raw, i, &format!("qa-tree-lock-{id}"))?;
            }
            10 => {
                locks([false; 3])?;
                check(
                    self.app
                        .part_selection
                        .as_ref()
                        .is_some_and(|p| p.counts() == [0, 1, 0]),
                    "lock cannot promote an edge",
                )?;
            }
            11..=13 => {
                let id = &self.app.objects[0].id;
                click(ctx, raw, n - 11, &format!("qa-tree-row-{id}"))?;
            }
            14 => key(raw, Key::ArrowDown, Modifiers::SHIFT),
            15..=17 => check(
                self.app.selected.len() == 2 && !self.app.local_selection(),
                "whole selection",
            )?,
            21 | 25 => locks([true, true, false])?,
            22 => key(raw, Key::Z, ctrl),
            23 => locks([false; 3])?,
            24 => key(raw, Key::Y, ctrl),
            26 | 35 => key(raw, Key::S, ctrl),
            27 | 36 => self.child_values_cycle(ctx, raw, 44, file)?,
            28 => {}
            29 => self.child_values_cycle(ctx, raw, 46, file)?,
            30 => {
                locks([true, true, false])?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            34 => locks([true, false, false])?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn tree_branch_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "tree-branch.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let parent = || {
            self.app
                .outliner_groups
                .iter()
                .find(|g| self.app.tree_order.branches.contains(&g.id))
                .map(|g| g.id.clone())
                .ok_or_else(|| "missing branch".to_owned())
        };
        let check_fold = |closed: bool| {
            check(
                self.app.tree_order.collapsed.contains(&parent()?) == closed,
                "folded group",
            )
        };
        let moved = |x: f32| {
            let items = &self.app.objects;
            check(
                items.len() == 2
                    && items
                        .iter()
                        .any(|o| o.bounds == Some([[x, 0., 0.], [1., 1., 0.]]))
                    && items
                        .iter()
                        .any(|o| o.bounds == Some([[2., 0., 0.], [3., 1., 0.]])),
                "scope and edge movement preserve component",
            )
        };
        eprintln!("{file} {n}");
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 | 4..=16 => self.tree_range_cycle(ctx, raw, n)?,
            3 => {
                self.child_values_cycle(ctx, raw, n, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            17..=19 | 30..=32 => click(
                ctx,
                raw,
                if n < 30 { n - 17 } else { n - 30 },
                &format!("qa-tree-branch-{}", parent()?),
            )?,
            20 => check_fold(true)?,
            21..=23 | 48..=50 => click(
                ctx,
                raw,
                if n < 48 { n - 21 } else { n - 48 },
                &format!("qa-tree-row-{}", parent()?),
            )?,
            24 | 51 => key(raw, Key::Enter, Modifiers::NONE),
            25 | 52 => {
                check_fold(false)?;
                check(self.app.edit_path.len() == 1, "editing group")?;
                moved(if n == 25 { 0. } else { 0.125 })?;
            }
            26..=28 => self.pointer(
                raw,
                [0., 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(n - 26)],
            )?,
            29 | 33 => {
                check_fold(n == 33)?;
                check(
                    self.app
                        .part_selection
                        .as_ref()
                        .is_some_and(|p| p.counts() == [0, 1, 0]),
                    "branch retains exact edge",
                )?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        std::path::PathBuf::from(dir).join(format!("tree-branch-{n}.png")),
                    )));
                }
            }
            34 => key(raw, Key::M, Modifiers::NONE),
            35 => raw.events.push(Event::Text("125mm,0,0".into())),
            36 => key(raw, Key::Enter, Modifiers::NONE),
            37 | 41 => moved(0.125)?,
            38 => key(raw, Key::Z, ctrl),
            39 => moved(0.)?,
            40 => key(raw, Key::Y, ctrl),
            42 | 53 => self.app.run(ctx, Action::LeaveGroup),
            43 => key(raw, Key::S, ctrl),
            44 | 54 => self.child_values_cycle(ctx, raw, 44, file)?,
            45 => {}
            46 => self.child_values_cycle(ctx, raw, 46, file)?,
            47 => {
                check_fold(false)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn tree_order_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        use crate::app::outliner_order::Mode;
        let file = "tree-order.fm";
        let ctrl = Modifiers::COMMAND | Modifiers::CTRL;
        let names = |renamed: bool| {
            let rows = &self.app.objects;
            let expected = if renamed {
                ["Pane02", "Pane01"]
            } else {
                ["Pane 10", "Pane 2"]
            };
            check(
                rows.len() == 2
                    && rows.iter().zip(expected).all(|(r, name)| r.name == name)
                    && rows[0].bounds == Some([[0., 0., 0.], [1., 1., 0.]])
                    && rows[1].bounds == Some([[2., 0., 0.], [3., 1., 0.]])
                    && self.app.outliner_groups[1].component,
                "numbering follows displayed rows, preserves instance and geometry",
            )
        };
        let capture = |name: &str| {
            if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                    std::path::PathBuf::from(dir).join(name),
                )));
            }
        };
        eprintln!("{file} {n}");
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","size":[1,1],"name":"Pane 10"},
                    {"op":"define_layer","name":"Glass"},
                    {"op":"activate_layer","name":"Glass"},
                    {"op":"rectangle","as":"p","origin":[2,0,0],"size":[1,1],"name":"Pane 2"},
                    {"op":"make_component","target":{"ref":"p"}}
                ]}),
            )?,
            3 => {
                self.child_values_cycle(ctx, raw, n, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            4 | 38 => key(raw, Key::S, ctrl),
            5..=7 | 16..=18 => click(
                ctx,
                raw,
                if n < 16 { n - 5 } else { n - 16 },
                "qa-tree-order",
            )?,
            8..=10 => click(ctx, raw, n - 8, "qa-tree-order-Layer")?,
            11 => {
                check(self.app.tree_order.mode == Mode::Layer, "layer order")?;
                capture("tree-order-layer.png");
            }
            12..=14 => click(ctx, raw, n - 12, "qa-tree-layer-Layer 0")?,
            15 => check(
                self.app.tree_order.folded.contains("Layer 0") && !self.app.dirty,
                "heading folds without editing the layer",
            )?,
            19..=21 => click(ctx, raw, n - 19, "qa-tree-order-Name")?,
            22..=24 => {
                check(
                    self.app.tree_order.mode == Mode::Name && !self.app.dirty,
                    "by name",
                )?;
                let id = &self.app.objects[1].id;
                click(ctx, raw, n - 22, &format!("qa-tree-row-{id}"))?;
            }
            25 => key(raw, Key::ArrowDown, Modifiers::SHIFT),
            26 => {
                check(
                    self.app.selected.len() == 2,
                    "Shift+Down selects lower displayed row",
                )?;
                key(raw, Key::F2, Modifiers::NONE);
            }
            27 | 28 => check(self.app.dialog.is_some(), "batch name preview")?,
            29 => capture("tree-order-preview.png"),
            30..=32 => click(ctx, raw, n - 30, "qa-rename-apply")?,
            33 | 37 => names(true)?,
            34 => key(raw, Key::Z, ctrl),
            35 => names(false)?,
            36 => key(raw, Key::Y, ctrl),
            39 | 43 => self.child_values_cycle(ctx, raw, 44, file)?,
            40 => {}
            41 => self.child_values_cycle(ctx, raw, 46, file)?,
            42 => {
                names(true)?;
                check(
                    self.app.tree_order.mode == Mode::Document
                        && self.app.tree_order.folded.is_empty(),
                    "sort remains in originating project",
                )?;
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn tree_filter_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "tree-filter.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let selected = |mixed: bool| {
            check(
                self.app.part_selection.as_ref().is_some_and(|p| {
                    p.counts() == [0, 1, 0]
                        && p.parts().filter(|row| row.closed()).count() == usize::from(mixed)
                }),
                "search leaves the selected edge intact",
            )
        };
        let capture = |name: &str| {
            if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                    std::path::PathBuf::from(dir).join(name),
                )));
            }
        };
        let moved = |x: f32| {
            let rows = &self.app.objects;
            check(
                rows.len() == 3
                    && rows[0].bounds == Some([[x, 0., 0.], [1., 1., 0.]])
                    && rows[1].bounds == Some([[2. + x, 0., 0.], [3. + x, 1., 0.]])
                    && rows[2].hidden,
                "filter respects mixed movement and hidden objects",
            )
        };
        eprintln!("{file} {n}");
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => self.tree_move_cycle(ctx, raw, 1)?,
            3 => {
                self.child_values_cycle(ctx, raw, n, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            4 | 30 => key(raw, Key::S, ctrl),
            5..=7 => self.pointer(
                raw,
                [0., 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(n - 5)],
            )?,
            8..=10 => click(ctx, raw, n - 8, "qa-tree-filter")?,
            11 => capture("tree-filter-menu.png"),
            12..=14 => click(ctx, raw, n - 12, "qa-tree-filter-Components")?,
            15 => {
                selected(false)?;
                check(
                    self.app.outliner_filter.kind == crate::app::outliner_filter::Kind::Components,
                    "component filter",
                )?;
                self.app.run(ctx, Action::FindObject);
            }
            16 => raw.events.push(Event::Text("Pa?el".into())),
            17 => {
                selected(false)?;
                let found = self.app.matching_groups(&self.app.search.to_lowercase());
                check(
                    self.app.search == "Pa?el"
                        && !self.app.dirty
                        && found.hits.len() == 1
                        && found.hits.contains(&self.app.objects[1].id),
                    "filtered list",
                )?;
            }
            18..=20 => {
                let id = &self.app.objects[1].id;
                click(ctx, raw, n - 18, &format!("qa-tree-row-{id}"))?;
                raw.modifiers = ctrl;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = ctrl;
                }
            }
            21 => {
                selected(true)?;
                capture("tree-filter-result.png");
            }
            22 => key(raw, Key::M, plain),
            23 => raw.events.push(Event::Text("125mm,0,0".into())),
            24 => key(raw, Key::Enter, plain),
            25 | 29 => moved(0.125)?,
            26 => key(raw, Key::Z, ctrl),
            27 => moved(0.)?,
            28 => key(raw, Key::Y, ctrl),
            31 | 35 => self.child_values_cycle(ctx, raw, 44, file)?,
            32 => {}
            33 => self.child_values_cycle(ctx, raw, 46, file)?,
            34 => {
                moved(0.125)?;
                check(
                    !self.app.outliner_filter.active(&self.app.search),
                    "filter stays in originating project",
                )?;
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn tree_range_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "tree-range.fm";
        let ctrl = Modifiers::COMMAND | Modifiers::CTRL;
        let shift = Modifiers::SHIFT;
        let plain = Modifiers::NONE;
        let selected = |visible: usize, hidden: usize| {
            check(
                self.app.selected.len() == visible && self.app.hidden_selection.len() == hidden,
                "tree navigation keeps the selected range",
            )
        };
        let grouped = || {
            let rows = &self.app.objects;
            check(
                rows.len() == 2
                    && rows.iter().any(|r| r.hidden && r.name == "Hidden")
                    && rows
                        .iter()
                        .any(|r| !r.hidden && r.bounds == Some([[0., 0., 0.], [3., 1., 0.]])),
                "only the two visible rows are grouped",
            )
        };
        eprintln!("{file} {n}");
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => self.tree_move_cycle(ctx, raw, 1)?,
            3 => {
                self.child_values_cycle(ctx, raw, n, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            4..=9 => {
                let id = &self.app.objects[if n < 7 { 0 } else { 2 }].id;
                click(ctx, raw, (n - 4) % 3, &format!("qa-tree-row-{id}"))?;
                if n >= 7 {
                    raw.modifiers = shift;
                    if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                        *modifiers = shift;
                    }
                }
            }
            10 => {
                selected(2, 1)?;
                check(
                    !self.app.enabled(Action::MakeGroup, ctx),
                    "hidden row prevents incomplete grouping",
                )?;
                key(raw, Key::ArrowUp, shift);
            }
            11 => {
                selected(2, 0)?;
                key(raw, Key::Home, plain);
            }
            12 => {
                selected(1, 0)?;
                key(raw, Key::PageDown, plain);
            }
            13 => {
                selected(0, 1)?;
                key(raw, Key::PageUp, plain);
            }
            14 => {
                selected(1, 0)?;
                key(raw, Key::ArrowDown, shift);
            }
            15 => {
                selected(2, 0)?;
                check(
                    self.app.enabled(Action::MakeGroup, ctx),
                    "two accessible siblings",
                )?;
                key(raw, Key::G, ctrl);
            }
            16 | 20 | 25 => grouped()?,
            17 => key(raw, Key::Z, ctrl),
            18 => check(
                self.app.objects.len() == 3 && self.app.objects[2].hidden,
                "undo tree group",
            )?,
            19 => key(raw, Key::Y, ctrl),
            21 => key(raw, Key::S, ctrl),
            22 | 26 => self.child_values_cycle(ctx, raw, 44, file)?,
            23 => {}
            24 => self.child_values_cycle(ctx, raw, 46, file)?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn tree_keys_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "tree-keys.fm";
        let ctrl = Modifiers::COMMAND | Modifiers::CTRL;
        let plain = Modifiers::NONE;
        let panel = |hidden: bool, name: &str| {
            let rows = &self.app.objects;
            check(
                rows.len() == 3
                    && !rows[0].hidden
                    && rows[1].hidden == hidden
                    && rows[1].name == name
                    && rows[2].hidden,
                "tree action changes only the panel",
            )
        };
        eprintln!("{file} {n}");
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => self.tree_move_cycle(ctx, raw, 1)?,
            3 => {
                self.child_values_cycle(ctx, raw, n, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            4..=6 | 13..=15 | 25..=27 => {
                let start = if n < 7 {
                    4
                } else if n < 16 {
                    13
                } else {
                    25
                };
                let id = &self.app.objects[1].id;
                click(ctx, raw, n - start, &format!("qa-tree-row-{id}"))?;
            }
            7 | 9 => key(raw, Key::Space, plain),
            8 => panel(true, "Panel")?,
            10 => panel(false, "Panel")?,
            11 => key(raw, Key::Enter, plain),
            12 => {
                check(
                    self.app.edit_path.len() == 1,
                    "Enter opens the focused instance",
                )?;
                key(raw, Key::Escape, plain);
            }
            16 => key(raw, Key::F2, plain),
            17 => {
                check(self.app.dialog.is_some(), "F2 names the focused row")?;
                raw.events.push(Event::Text("窗扇 02".into()));
            }
            18 => key(raw, Key::Enter, plain),
            19 | 23 | 29 | 34 => panel(false, "窗扇 02")?,
            20 => key(raw, Key::Z, ctrl),
            21 => panel(false, "Panel")?,
            22 => key(raw, Key::Y, ctrl),
            24 => key(raw, Key::Space, plain),
            28 => {
                check(self.app.outliner_row.is_some(), "row has keyboard focus")?;
                raw.events.extend([Event::WindowFocused(false), Event::WindowFocused(true)]);
                key(raw, Key::Space, plain);
            }
            30 => key(raw, Key::S, ctrl),
            31 | 40 => self.child_values_cycle(ctx, raw, 44, file)?,
            32 => {}
            33 => self.child_values_cycle(ctx, raw, 46, file)?,
            35..=37 => self.pointer(
                raw,
                [0., 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(n - 35)],
            )?,
            38 => key(raw, Key::Space, plain),
            39 => {
                panel(false, "窗扇 02")?;
                check(
                    !self.app.dirty
                        && self
                            .app
                            .part_selection
                            .as_ref()
                            .is_some_and(|p| p.counts() == [0, 1, 0]),
                    "Space is Select after a viewport pick",
                )?;
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn box_extend_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "box-extend.fm";
        let ctrl = Modifiers::COMMAND | Modifiers::CTRL;
        let plain = Modifiers::NONE;
        let selection = |extended: bool| {
            check(
                self.app.part_selection.as_ref().is_some_and(|p| {
                    p.counts() == if extended { [0, 5, 1] } else { [0, 1, 0] }
                        && p.parts().filter(|p| p.closed()).count() == usize::from(extended)
                }),
                "one edge plus the window contents",
            )
        };
        let copies = |count: usize| -> Result<(), String> {
            let bytes = self.app.native.as_ref().unwrap().save(
                self.app.session.as_deref().unwrap(),
                self.app.modeling.revision().unwrap(),
                None,
            )?;
            let doc: serde_json::Value =
                serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            let scene = &doc["scene"];
            let groups = scene["groups"].as_array().ok_or("no groups")?;
            let mut components = groups.iter().filter(|g| g["component"] == true);
            let proto = &components.next().ok_or("missing panel")?["proto"];
            let mut edges = 0;
            for g in groups {
                let i = g["proto"].as_u64().ok_or("missing definition")? as usize;
                edges += scene["protos"][i]["edges"]
                    .as_array()
                    .ok_or("missing edges")?
                    .len();
            }
            check(
                edges == 12 + count * 9
                    && components.clone().count() == count
                    && components.all(|g| g["proto"] == *proto)
                    && self
                        .app
                        .objects
                        .iter()
                        .any(|o| o.bounds == Some([[0., 0., 0.], [1., 1., 0.]])),
                "copy one edge, a full loose rectangle and an instance of the original component",
            )
        };
        eprintln!("{file} {n}");
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","size":[1,1]},
                    {"op":"rectangle","size":[1,1],"origin":[2,0,0]},
                    {"op":"rectangle","size":[1,1],"origin":[4,0,0],"as":"p"},
                    {"op":"make_component","target":{"ref":"p"}}
                ]}),
            )?,
            4..=6 => self.pointer(
                raw,
                [0., 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(n - 4)],
            )?,
            7..=18 => {
                let phase = (n - 7) % 4;
                let mods = match (n - 7) / 4 {
                    0 => ctrl,
                    1 => ctrl | Modifiers::SHIFT,
                    _ => Modifiers::SHIFT,
                };
                if phase == 0 {
                    selection(n == 11)?;
                }
                let [a, b] = [[1.9, -0.1, 0.], [5.1, 1.1, 0.]];
                let crossing = n >= 15;
                let at = if (phase < 2) != crossing { a } else { b };
                self.pointer(
                    raw,
                    at,
                    [None, Some(true), None, Some(false)][usize::from(phase)],
                )?;
                raw.modifiers = mods;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = mods;
                }
            }
            19 => {
                selection(true)?;
                key(raw, Key::M, plain);
            }
            20 => raw.modifiers = ctrl,
            21 => raw.modifiers = plain,
            22 => raw.events.push(Event::Text("0,2m,0".into())),
            23 | 25 => key(raw, Key::Enter, plain),
            24 => {
                copies(1)?;
                raw.events.push(Event::Text("2x".into()));
            }
            26 | 30 | 35 => copies(2)?,
            27 => key(raw, Key::Z, ctrl),
            28 => copies(1)?,
            29 => key(raw, Key::Y, ctrl),
            31 => key(raw, Key::S, ctrl),
            32 | 36 => self.child_values_cycle(ctx, raw, 44, file)?,
            33 => {}
            34 => self.child_values_cycle(ctx, raw, 46, file)?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn tree_visibility_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "tree-visibility.fm";
        let ctrl = Modifiers::COMMAND | Modifiers::CTRL;
        let button = |step| [None, Some(true), Some(false)][usize::from(step)];
        let verify = |hidden: bool| -> Result<(), String> {
            let rows = &self.app.objects;
            check(
                rows.len() == 3 && !rows[0].hidden && rows[1].hidden == hidden && rows[2].hidden,
                "keep the loose owner visible and preserve the unrelated hidden row",
            )?;
            let bytes = self.app.native.as_ref().unwrap().save(
                self.app.session.as_deref().unwrap(),
                self.app.modeling.revision().unwrap(),
                None,
            )?;
            let doc: serde_json::Value =
                serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            let mesh = &doc["scene"]["protos"][0];
            let edges = mesh["edges"].as_array().ok_or("missing edges")?;
            check(
                edges.len() == 4
                    && edges.iter().filter(|e| e["hidden"] == true).count() == usize::from(hidden)
                    && mesh["faces"][0]["hidden"] != true,
                "only the original loose edge changes",
            )
        };
        eprintln!("{file} {n}");
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => self.tree_move_cycle(ctx, raw, 1)?,
            3 => {
                self.child_values_cycle(ctx, raw, n, file)?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            4..=6 => self.pointer(raw, [0., 0.5, 0.], button(n - 4))?,
            7..=9 => {
                let id = &self.app.objects[1].id;
                click(ctx, raw, n - 7, &format!("qa-tree-row-{id}"))?;
                raw.modifiers = ctrl;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = ctrl;
                }
            }
            10..=12 => {
                check(
                    self.app.part_selection.as_ref().is_some_and(|p| {
                        p.counts() == [0, 1, 0] && p.parts().filter(|q| q.closed()).count() == 1
                    }),
                    "one edge and one component before hiding",
                )?;
                let id = &self.app.objects[0].id;
                click(ctx, raw, n - 10, &format!("qa-tree-eye-{id}"))?;
            }
            13 | 17 | 23 | 29 => verify(true)?,
            14 => key(raw, Key::Z, ctrl),
            15 => verify(false)?,
            16 => key(raw, Key::Y, ctrl),
            18 => key(raw, Key::S, ctrl),
            19 | 30 => self.child_values_cycle(ctx, raw, 44, file)?,
            20 | 22 => {}
            21 => self.child_values_cycle(ctx, raw, 46, file)?,
            24..=26 => {
                let id = &self.app.objects[1].id;
                click(ctx, raw, n - 24, &format!("qa-tree-eye-{id}"))?;
            }
            27 => {
                check(
                    !self.app.objects[1].hidden && self.app.objects[2].hidden,
                    "show just the component after reopening",
                )?;
                key(raw, Key::Z, ctrl);
            }
            28 => key(raw, Key::S, ctrl),
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn tree_move_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "tree-move.fm";
        let plain = Modifiers::NONE;
        let ctrl = Modifiers::COMMAND | Modifiers::CTRL;
        let button = |n| [None, Some(true), Some(false)][usize::from(n)];
        let edge = |mixed: bool| {
            check(
                self.app.part_selection.as_ref().is_some_and(|p| {
                    p.counts() == [0, 1, 0]
                        && p.parts().filter(|part| part.closed()).count() == usize::from(mixed)
                }),
                "keep only one original edge",
            )
        };
        let moved = |x: f32| {
            let rows = &self.app.objects;
            check(
                rows.len() == 3
                    && rows[0].bounds == Some([[x, 0., 0.], [1., 1., 0.]])
                    && rows[1].bounds == Some([[2. + x, 0., 0.], [3. + x, 1., 0.]])
                    && rows[2].hidden,
                "move only the picked edge and the component",
            )
        };
        eprintln!(
            "{file} {n} selected={} hidden={}",
            self.app.selected.len(),
            self.app.hidden_selection.len()
        );
        match n {
            0 | 2 => self.child_values_cycle(ctx, raw, n, file)?,
            3 => {
                self.child_values_cycle(ctx, raw, n, file)?;
                self.app.run(ctx, Action::ShowPanel(crate::app::Panel::Structure));
            }
            1 => self.app.replay_recipe(ctx, json!({"version":1,"action":"apply","unit":"m","steps":[
                {"op":"rectangle","size":[1,1],"name":"Edge"},
                {"op":"rectangle","as":"p","origin":[2,0,0],"size":[1,1],"name":"Panel"},
                {"op":"make_component","target":{"ref":"p"}},
                {"op":"rectangle","as":"b","origin":[4,0,0],"size":[1,1],"name":"Hidden"},
                {"op":"edit_objects","targets":[{"ref":"b"}],"edit":{"op":"set_hidden","hidden":true}}
            ]}))?,
            4..=6=>self.pointer(raw,[0.,0.5,0.],button(n-4))?,
            7..=15|32..=37=>{
                let i=if n<16{(n-7)%3}else{(n-32)%3};
                let target=if n>=35{2}else{1};
                if i==0 && n<16{edge(n==10)?;}
                let id=&self.app.objects[target].id;
                click(ctx,raw,i,&format!("qa-tree-row-{id}"))?;
                if !(32..=34).contains(&n) {
                    let mods = if (10..=12).contains(&n) { ctrl | Modifiers::SHIFT } else { ctrl };
                    raw.modifiers = mods;
                    if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                        *modifiers = mods;
                    }
                }
            }
            16=>{edge(true)?;key(raw,Key::M,plain);}
            17=>raw.events.push(Event::Text("125mm,0,0".into())),
            18=>key(raw,Key::Enter,plain),
            19|23|29=>moved(0.125)?,
            20=>key(raw,Key::Z,ctrl),
            21=>moved(0.)?,
            22=>key(raw,Key::Y,ctrl),
            24=>key(raw,Key::S,ctrl),
            25|45=>self.child_values_cycle(ctx,raw,44,file)?,
            26|28|31|44=>{},
            27=>self.child_values_cycle(ctx,raw,46,file)?,
            30=>key(raw,Key::Space,plain),
            38=>{
                check(self.app.selected.len()==1 && self.app.hidden_selection.len()==1,"visible and hidden row")?;
                key(raw,Key::M,plain);
            }
            39=>check(
                !self.app.can_apply_move_fields() && self.app.hidden_motion_hint().is_some(),
                "no partial move from fields",
            )?,
            40..=42=>self.pointer(raw,[2.5,0.5,0.],button(n-40))?,
            43=>{
                check(
                    !self.app.dirty && !self.app.can_undo && self.app.error.take().is_some(),
                    "refuse incomplete move",
                )?;
                moved(0.125)?;
                key(raw,Key::Escape,plain);
            }
            _=>unreachable!()
        }
        Ok(())
    }

    pub(super) fn front_wire_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "front-wire.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let baseline = self.path.with_file_name("front-wire-start.fm");
        let save = || {
            self.app.native.as_ref().unwrap().save(
                self.app.session.as_deref().unwrap(),
                self.app.modeling.revision().unwrap(),
                None,
            )
        };
        eprintln!("{file} {n}");
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","size":[4,2]},
                    {"op":"build_mesh","as":"rim","mesh":{
                        "points":[[0.5,1,1],[1.5,1,1]],"edges":[[0,1]],"faces":[]
                    }},
                    {"op":"make_component","target":{"ref":"rim"}},
                    {"op":"define_layer","name":"Fixed"},
                    {"op":"activate_layer","name":"Fixed"},
                    {"op":"instance","target":{"ref":"rim"},"origin":[2,0,0]},
                    {"op":"activate_layer","name":"Layer 0"},
                    {"op":"set_layer_state","name":"Fixed","locked":true}
                ]}),
            )?,
            4 => {
                let bytes = save()?;
                fs::File::create_new(&baseline)
                    .and_then(|mut f| f.write_all(&bytes))
                    .map_err(|e| e.to_string())?;
                key(raw, Key::M, plain);
            }
            5..=7 => self.pointer(raw, [3., 1., 1.], button(n - 5))?,
            8 => {
                check(
                    matches!(self.app.gesture, crate::app::Gesture::Idle)
                        && self.app.selected.is_empty(),
                    "locked wire shields background",
                )?;
                key(raw, Key::Escape, plain);
            }
            9 | 23 => key(raw, Key::M, plain),
            10..=12 => self.pointer(raw, [1., 1., 1.], button(n - 10))?,
            13 => {
                check(
                    matches!(self.app.gesture, crate::app::Gesture::Move { .. }),
                    "move the foreground instance",
                )?;
                raw.events.push(Event::Text("0,125mm,0".into()));
            }
            14 => key(raw, Key::Enter, plain),
            15 | 17 | 19 | 22 | 28 => {
                let mut expected: serde_json::Value =
                    serde_json::from_slice(&fs::read(&baseline).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                let actual: serde_json::Value =
                    serde_json::from_slice(&save()?).map_err(|e| e.to_string())?;
                let y = &mut expected["scene"]["groups"][1]["xform"][13];
                if n != 17 {
                    *y = json!(y.as_f64().ok_or("missing wire position")? + 0.125);
                }
                if n >= 22 {
                    // Ctrl+S adds the live camera and pane layout to the file.
                    let disk: serde_json::Value = serde_json::from_slice(
                        &fs::read(self.path.with_file_name(file)).map_err(|e| e.to_string())?,
                    ).map_err(|e| e.to_string())?;
                    for field in ["camera", "views"] {
                        check(disk["scene"][field].is_object(), "missing saved view")?;
                        expected["scene"][field] = disk["scene"][field].clone();
                    }
                    check(disk["scene"] == expected["scene"], "only the left wire moved")?;
                }
                check(
                    actual["scene"] == expected["scene"],
                    "preserve background and locked peer",
                )?;
                match n {
                    15 => key(raw, Key::Z, ctrl),
                    17 => key(raw, Key::Y, ctrl),
                    19 => key(raw, Key::S, ctrl),
                    22 => self.child_values_cycle(ctx, raw, 2, file)?,
                    _ => {}
                }
            }
            16 | 18 => {}
            20 | 29 => self.child_values_cycle(ctx, raw, 44, file)?,
            21 => self.child_values_cycle(ctx, raw, 46, file)?,
            24 => self.pointer(raw, [3., 1., 1.], None)?,
            25 => self.pointer(raw, [3., 1., 1.], Some(true))?,
            26 => self.pointer(raw, [3., 1.5, 1.], None)?,
            27 => self.pointer(raw, [3., 1.5, 1.], Some(false))?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn near_panel_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "near-panel.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let placement = |count: usize| {
            check(
                self.app.objects.len() == count + 2
                    && (1..=count).all(|i| {
                        let x = 4. * i as f32;
                        self.app
                            .objects
                            .iter()
                            .any(|o| o.bounds == Some([[x, 0., 0.], [x + 2., 2., 0.]]))
                    }),
                "array contains only loose panels",
            )
        };
        eprintln!("{file} {n}");
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"build_mesh","mesh":{
                        "points":[[0,0,0],[2,0,0],[3,0,0],[0,2,0],[2,2,0],[3,2,0]],
                        "edges":[[1,4]],"faces":[[[0,1,4,3]],[[1,2,5,4]]]
                    }},
                    {"op":"rectangle","origin":[0.5,0.5,1],"size":[1,1],"as":"panel"},
                    {"op":"make_component","target":{"ref":"panel"}}
                ]}),
            )?,
            4 | 15 => key(raw, Key::M, plain),
            5..=7 | 18..=20 => {
                let pos = self
                    .app
                    .viewport
                    .replay_position([1.5, 1., 1.])
                    .ok_or("panel rim")?
                    + egui::vec2(8., 0.);
                raw.events.push(Event::PointerMoved(pos));
                if let Some(pressed) = button(if n < 8 { n - 5 } else { n - 18 }) {
                    raw.events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: plain,
                    });
                }
            }
            8 | 21 => {
                check(
                    matches!(&self.app.gesture,crate::app::Gesture::MoveLinked{grip,..} if grip.kind=="face" && grip.anchor.display().position[2].abs()<1e-5),
                    "move only the frontmost loose face",
                )?;
                raw.events.push(Event::Text(
                    if n == 8 { "125mm,0,0" } else { "4m,0,0" }.into(),
                ));
            }
            9 | 22 | 24 => key(raw, Key::Enter, plain),
            10 | 12 => {
                let x = if n == 10 { 0.125 } else { 0. };
                check(
                    self.app
                        .objects
                        .iter()
                        .any(|o| o.bounds == Some([[x, 0., 0.], [3., 2., 0.]])),
                    "keep far edge stationary",
                )?;
            }
            11 | 26 => key(raw, Key::Z, ctrl),
            13 => key(raw, Key::Space, plain),
            14 => key(raw, Key::Escape, plain),
            16 => raw.modifiers = ctrl,
            17 => raw.modifiers = plain,
            23 => {
                placement(1)?;
                raw.events.push(Event::Text("3x".into()));
            }
            25 | 29 | 34 => placement(3)?,
            27 => placement(1)?,
            28 => key(raw, Key::Y, ctrl),
            30 => key(raw, Key::S, ctrl),
            31 | 35 => self.child_values_cycle(ctx, raw, 44, file)?,
            32 => {}
            33 => self.child_values_cycle(ctx, raw, 46, file)?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn earlier_rims_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "earlier-rims.fm";
        let before = self.path.with_file_name("earlier-rims-start.fm");
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let document = || {
            self.app.native.as_ref().unwrap().save(
                self.app.session.as_deref().unwrap(),
                self.app.modeling.revision().unwrap(),
                None,
            )
        };
        eprintln!("{file} {n} depth={}", self.app.edit_path.len());
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => self.curve_family_cycle(ctx, raw, 1, true)?,
            4..=6 => self.pointer(
                raw,
                [4.5, 0.5, 2.],
                [None, Some(true), Some(false)][usize::from(n - 4)],
            )?,
            7 => {
                check(self.app.selected.len() == 1, "one post selected")?;
                let bytes = document()?;
                fs::File::create_new(&before)
                    .and_then(|mut f| f.write_all(&bytes))
                    .map_err(|e| e.to_string())?;
                key(raw, Key::G, ctrl);
            }
            8 | 9 | 15..=18 | 24 => {
                let original: serde_json::Value =
                    serde_json::from_slice(&fs::read(&before).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                let now: serde_json::Value =
                    serde_json::from_slice(&document()?).map_err(|e| e.to_string())?;
                let old = &original["scene"];
                let s = &now["scene"];
                let rows = s["groups"].as_array().ok_or("missing model")?;
                check(
                    rows.len() == 5,
                    "keep both posts and the independent column",
                )?;
                let selected = if n == 8 {
                    &rows[2]["children"][0]
                } else {
                    &rows[2]
                };
                let profile = selected["proto"].as_u64().ok_or("missing post")? as usize;
                let kept = rows[4]["proto"]
                    .as_u64()
                    .ok_or("missing independent column")? as usize;
                check(
                    selected["uid"] == old["groups"][2]["uid"]
                        && rows[3]["proto"] == profile
                        && s["protos"][profile] == old["protos"][2]
                        && s["protos"][kept] == old["protos"][3],
                    "preserve post identities and both rim pairs",
                )?;
                for end in ["a", "b"] {
                    let anchor = &s["dimensions"][0]["anchors"][end];
                    check(
                        anchor["proto"] == kept && anchor["path"] == json!([rows[4]["uid"]]),
                        "dimensioned column unchanged",
                    )?;
                }
                let children = rows[1]["children"].as_array().ok_or("missing parent")?;
                let pasted = matches!(n, 16 | 18 | 24);
                check(
                    children.len() == 1 + usize::from(pasted)
                        && (!pasted || children[1]["proto"] == profile),
                    "linked post in earlier parent",
                )?;
                match n {
                    8 => key(raw, Key::G, ctrl | Modifiers::SHIFT),
                    9 => key(raw, Key::C, ctrl),
                    15 => key(raw, Key::V, ctrl | Modifiers::ALT),
                    16 => key(raw, Key::Z, ctrl),
                    17 => key(raw, Key::Y, ctrl),
                    18 => self.app.run(ctx, Action::LeaveGroup),
                    _ => {}
                }
            }
            10..=12 => self.pointer(
                raw,
                [2.5, 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(n - 10)],
            )?,
            13 => self.app.run(ctx, Action::EnterGroup),
            14 => check(
                self.app.edit_path.len() == 1 && self.app.can_paste_in_place(),
                "enter earlier group",
            )?,
            19 => key(raw, Key::S, ctrl),
            20 | 22 => {}
            21 | 55 => self.child_values_cycle(ctx, raw, 44, file)?,
            23 => self.child_values_cycle(ctx, raw, 46, file)?,
            25 | 26 => self.child_values_cycle(ctx, raw, n - 23, file)?,
            27..=31 | 33..=37 | 41..=43 => {
                let parent = n <= 31;
                let start = if parent {
                    27
                } else if n >= 41 {
                    41
                } else {
                    33
                };
                self.pointer(
                    raw,
                    if parent {
                        [2.5, 0.5, 0.]
                    } else {
                        [4.55, 0.55, 2.]
                    },
                    if n == start {
                        None
                    } else {
                        Some((n - start) % 2 == 1)
                    },
                )?;
                if n == 36 {
                    check(
                        self.app.editable_child_selection(1),
                        "pick coincident child",
                    )?;
                }
            }
            32 => check(self.app.edit_path.len() == 1, "entered parent")?,
            38 => {}
            50..=52 => self.pointer(
                raw,
                [4.55, 0.55, 2.],
                [None, Some(true), Some(false)][usize::from(n - 50)],
            )?,
            53 => {
                check(
                    self.app.editable_child_selection(1),
                    "select nested post again",
                )?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let path = std::path::PathBuf::from(dir).join("earlier-rims-child.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        path,
                    )));
                }
            }
            39 | 46 | 48 => {
                let mut expected: serde_json::Value = serde_json::from_slice(
                    &fs::read(self.path.with_file_name(file)).map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;
                let post = &mut expected["scene"]["groups"][1]["children"][1];
                if n == 39 {
                    check(
                        self.app.edit_path.len() == 2
                            && self.app.edit_instances == Some(3)
                            && self
                                .app
                                .python_console
                                .edit_ids
                                .last()
                                .is_some_and(|id| post["uid"] == *id),
                        "enter the pasted component",
                    )?;
                    key(raw, Key::Escape, Modifiers::NONE);
                } else {
                    if n == 46 {
                        post["xform"][13] =
                            json!(post["xform"][13].as_f64().ok_or("post Y")? + 0.5);
                    }
                    let actual: serde_json::Value =
                        serde_json::from_slice(&document()?).map_err(|e| e.to_string())?;
                    check(
                        actual["scene"] == expected["scene"],
                        "move only nested post and undo",
                    )?;
                    if n == 46 {
                        key(raw, Key::Z, ctrl);
                    }
                }
            }
            40 => key(raw, Key::M, Modifiers::NONE),
            44 => raw.events.push(Event::Text("0,500mm,0".into())),
            45 => key(raw, Key::Enter, Modifiers::NONE),
            49 | 54 => {}
            47 => key(raw, Key::Space, Modifiers::NONE),
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn owner_rims_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        name: &str,
    ) -> Result<(), String> {
        use crate::app::actions::Dialog;
        let file = &format!("{name}.fm");
        let before = self.path.with_file_name(format!("{name}-start.fm"));
        let nested = name != "owner-rims";
        let mixed = name == "mixed-rims";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let document = || {
            self.app.native.as_ref().unwrap().save(
                self.app.session.as_deref().unwrap(),
                self.app.modeling.revision().unwrap(),
                None,
            )
        };
        eprintln!("{file} {n} objects={}", self.app.objects.len());
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => {
                let mut steps = vec![
                    json!({"op":"cylinder","origin":[0.5,0.5,0],"radius":0.25,
                        "height":2,"segments":24,"as":"q"}),
                    json!({"op":"make_component","target":{"ref":"q"}}),
                    json!({"op":"cylinder","origin":[2.5,0.5,0],"radius":0.375,
                        "height":1,"segments":32,"as":"low"}),
                ];
                if nested {
                    steps.push(json!({"op":"place_assembly","name":"Porch","children":[
                        {"op":"instance","target":{"ref":"q"},"origin":[4.5,0.5,0]}
                    ]}));
                }
                if !nested || mixed {
                    let x = if mixed { 6.5 } else { 4.5 };
                    steps.push(json!({"op":"instance","target":{"ref":"q"},
                        "origin":[x,0.5,0],"as":"peer"}));
                }
                let target = if nested && !mixed { "low" } else { "peer" };
                steps.push(json!({"op":"add_dimension","target":{"ref":target},
                    "binding":{"kind":"span","axis":"z"},"offset":[0,0.125,0]}));
                self.app.replay_recipe(
                    ctx,
                    json!({
                        "version":1,"action":"apply","unit":"m","steps":steps
                    }),
                )?;
            }
            4..=6 => self.pointer(
                raw,
                [0.5, 0.5, 2.],
                [None, Some(true), Some(false)][usize::from(n - 4)],
            )?,
            7 => {
                check(self.app.selected.len() == 1, "one selected original")?;
                let bytes = document()?;
                fs::File::create_new(&before)
                    .and_then(|mut f| f.write_all(&bytes))
                    .map_err(|e| e.to_string())?;
                key(raw, Key::X, ctrl);
            }
            8 | 9 => check(
                matches!(self.app.dialog, Some(Dialog::Remove(_))),
                "review the first post",
            )?,
            10..=12 => click(ctx, raw, n - 10, "qa-review-deletion")?,
            13 | 15..=18 | 24 => {
                let original: serde_json::Value =
                    serde_json::from_slice(&fs::read(&before).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                let now: serde_json::Value =
                    serde_json::from_slice(&document()?).map_err(|e| e.to_string())?;
                let old = &original["scene"];
                let s = &now["scene"];
                let rows = s["groups"].as_array().ok_or("missing posts")?;
                let pasted = matches!(n, 16 | 18 | 24);
                check(
                    rows.len() == 2 + usize::from(mixed) + usize::from(pasted)
                        && rows[0]["uid"] == old["groups"][1]["uid"]
                        && rows[1]["uid"] == old["groups"][2]["uid"]
                        && (!mixed || rows[2]["uid"] == old["groups"][3]["uid"]),
                    "only first placement leaves",
                )?;
                let high = if nested {
                    &rows[1]["children"][0]
                } else {
                    &rows[1]
                };
                let slot = 1 + usize::from(nested);
                let dimension_slot = if nested && !mixed { 0 } else { slot };
                check(
                    high["proto"] == slot
                        && (!mixed || rows[2]["proto"] == slot)
                        && s["protos"][slot] == old["protos"][0]
                        && s["protos"][0] == old["protos"][1],
                    "keep both sets of rims in new order",
                )?;
                for end in ["a", "b"] {
                    let prev = &old["dimensions"][0]["anchors"][end];
                    let next = &s["dimensions"][0]["anchors"][end];
                    check(
                        next["proto"] == dimension_slot
                            && ["path", "edge", "end", "local"]
                                .iter()
                                .all(|&k| next[k] == prev[k]),
                        "height remains on surviving post",
                    )?;
                }
                if pasted {
                    check(
                        rows.last().unwrap()["proto"] == slot
                            && rows.last().unwrap()["xform"] == old["groups"][0]["xform"],
                        "original position and shared definition",
                    )?;
                }
                match n {
                    13 | 16 => key(raw, Key::Z, ctrl),
                    15 => key(raw, Key::V, ctrl | Modifiers::ALT),
                    17 => key(raw, Key::Y, ctrl),
                    18 => key(raw, Key::S, ctrl),
                    _ => {}
                }
            }
            14 => {
                check(
                    document()? == fs::read(&before).map_err(|e| e.to_string())?,
                    "undo restores both handles",
                )?;
                key(raw, Key::Y, ctrl);
            }
            19 | 21 | 23 => {}
            20 | 25 => self.child_values_cycle(ctx, raw, 44, file)?,
            22 => self.child_values_cycle(ctx, raw, 46, file)?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn loose_rims_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        use crate::app::actions::Dialog;
        let file = "loose-rims.fm";
        let before = self.path.with_file_name("loose-rims-start.fm");
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let document = || {
            self.app.native.as_ref().unwrap().save(
                self.app.session.as_deref().unwrap(),
                self.app.modeling.revision().unwrap(),
                None,
            )
        };
        eprintln!("{file} {n} depth={}", self.app.edit_path.len());
        match n {
            0..=5 => self.nested_review_cycle(ctx, raw, n, file)?,
            6 => key(raw, Key::Escape, Modifiers::NONE),
            // Add the cylinder *after* wrapping. Otherwise grouping can
            // already have pinned its IDs and conceal an ordinal shift.
            7 => {
                let steps = json!([
                    {"op":"cylinder","origin":[4.5,0.5,0],"radius":0.375,
                        "height":1,"segments":32,"as":"kept"},
                    {"op":"add_dimension","target":{"ref":"kept"},
                        "binding":{"kind":"span","axis":"z"},"offset":[0,0.125,0]}
                ]);
                self.app.replay_recipe(
                    ctx,
                    json!({
                        "version":1,"action":"apply","unit":"m","steps":steps
                    }),
                )?;
            }
            8 => self.child_values_cycle(ctx, raw, 3, file)?,
            9..=11 | 13..=21 => self.pointer(
                raw,
                [0.5, 0.5, 0.],
                [None, Some(true), Some(false)]
                    [usize::from(if n < 12 { n - 9 } else { (n - 13) % 3 })],
            )?,
            12 => self.app.run(ctx, Action::EnterGroup),
            22 => {
                check(
                    self.app.edit_path.len() == 1
                        && self
                            .app
                            .part_selection
                            .as_ref()
                            .is_some_and(|p| p.counts() == [0, 4, 1]),
                    "select just the connected panel",
                )?;
                let bytes = document()?;
                fs::File::create_new(&before)
                    .and_then(|mut f| f.write_all(&bytes))
                    .map_err(|e| e.to_string())?;
                key(raw, Key::Delete, Modifiers::NONE);
            }
            23 | 24 => check(
                matches!(self.app.dialog, Some(Dialog::Remove(_))),
                "review the panel",
            )?,
            25..=27 => click(ctx, raw, n - 25, "qa-review-deletion")?,
            28 | 30 | 37 => {
                let original: serde_json::Value =
                    serde_json::from_slice(&fs::read(&before).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                let now: serde_json::Value =
                    serde_json::from_slice(&document()?).map_err(|e| e.to_string())?;
                let old = &original["scene"];
                let s = &now["scene"];
                let members = s["groups"][0]["children"]
                    .as_array()
                    .ok_or("missing sibling")?;
                check(
                    members.len() == 1
                        && members[0]["uid"] == old["groups"][0]["children"][1]["uid"],
                    "remove only first panel",
                )?;
                check(
                    old["groups"][1]["proto"] == 3
                        && s["groups"][1]["proto"] == 2
                        && s["protos"][2] == old["protos"][3],
                    "preserve cylinder and both rims",
                )?;
                for end in ["a", "b"] {
                    let prev = &old["dimensions"][0]["anchors"][end];
                    let next = &s["dimensions"][0]["anchors"][end];
                    // FM recomputes each proof from the new prototype index.
                    // Reopening independently validates the new proof.
                    check(
                        next["proto"] == 2
                            && next["proof"].is_string()
                            && next["proof"] != prev["proof"]
                            && ["path", "edge", "end", "local"]
                                .iter()
                                .all(|&k| next[k] == prev[k])
                            && old["dimensions"][0][end] == s["dimensions"][0][end],
                        "preserve dimension attachment",
                    )?;
                }
                if n == 28 {
                    key(raw, Key::Z, ctrl)
                } else if n == 30 {
                    self.app.run(ctx, Action::LeaveGroup);
                }
            }
            29 => {
                check(
                    document()? == fs::read(&before).map_err(|e| e.to_string())?,
                    "undo restores original FM",
                )?;
                key(raw, Key::Y, ctrl);
            }
            31 => key(raw, Key::S, ctrl),
            32 | 34 | 36 => {}
            33 | 38 => self.child_values_cycle(ctx, raw, 44, file)?,
            35 => self.child_values_cycle(ctx, raw, 46, file)?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn curve_family_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        grouping: bool,
    ) -> Result<(), String> {
        use crate::app::actions::Dialog;
        let file = if grouping {
            "wrap-curves.fm"
        } else {
            "cut-curves.fm"
        };
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let before = self.path.with_file_name(if grouping {
            "wrap-curves-start.fm"
        } else {
            "cut-curves-start.fm"
        });
        let document = || -> Result<Vec<u8>, String> {
            self.app.native.as_ref().unwrap().save(
                self.app.session.as_deref().unwrap(),
                self.app.modeling.revision().unwrap(),
                None,
            )
        };
        if grouping && n >= 10 {
            let check_pair = |wrapped: bool| -> Result<(), String> {
                let original: serde_json::Value =
                    serde_json::from_slice(&fs::read(&before).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                let now: serde_json::Value =
                    serde_json::from_slice(&document()?).map_err(|e| e.to_string())?;
                let old = &original["scene"];
                let s = &now["scene"];
                let roots = s["groups"].as_array().ok_or("missing roots")?;
                check(
                    roots.len() == if wrapped { 4 } else { 5 },
                    "expected group depth",
                )?;
                let pair = if wrapped {
                    roots[2]["children"]
                        .as_array()
                        .ok_or("missing wrapper")?
                        .as_slice()
                } else {
                    &roots[2..4]
                };
                check(
                    pair.len() == 2
                        && pair[0]["component"] == true
                        && pair[0]["proto"] == pair[1]["proto"],
                    "two linked posts",
                )?;
                for (row, i) in [
                    (&pair[0], 2usize),
                    (&pair[1], 3usize),
                    (roots.last().unwrap(), 4usize),
                ] {
                    let prior = &old["groups"][i];
                    let a = prior["proto"].as_u64().ok_or("source prototype")?;
                    let b = row["proto"].as_u64().ok_or("current prototype")?;
                    check(
                        row["uid"] == prior["uid"]
                            && row["xform"] == prior["xform"]
                            && s["protos"][b as usize] == old["protos"][a as usize],
                        "same post, world pose and rim IDs",
                    )?;
                }
                let kept = roots.last().unwrap();
                for end in ["a", "b"] {
                    let a = &s["dimensions"][0]["anchors"][end];
                    check(
                        a["proto"] == kept["proto"] && a["path"] == json!([kept["uid"]]),
                        "height remains on unrelated column",
                    )?;
                }
                Ok(())
            };
            match n {
                10 => {
                    check(self.app.selected.len() == 2, "select both posts")?;
                    let data = document()?;
                    fs::File::create_new(&before)
                        .and_then(|mut f| f.write_all(&data))
                        .map_err(|e| e.to_string())?;
                    key(raw, Key::G, ctrl);
                }
                11 => {
                    check_pair(true)?;
                    key(raw, Key::Z, ctrl);
                }
                12 => {
                    check_pair(false)?;
                    key(raw, Key::Y, ctrl);
                }
                13 => {
                    check_pair(true)?;
                    key(raw, Key::S, ctrl);
                }
                14 => {}
                15 | 25 => self.child_values_cycle(ctx, raw, 44, file)?,
                16..=18 => self.child_values_cycle(ctx, raw, n + 30, file)?,
                19..=21 => self.pointer(raw, [4.5, 0.5, 2.], button(n - 19))?,
                22 => {
                    check_pair(true)?;
                    key(raw, Key::G, ctrl | Modifiers::SHIFT);
                }
                23 => {
                    check_pair(false)?;
                    key(raw, Key::Z, ctrl);
                }
                24 => check_pair(true)?,
                26 => check(
                    self.app.document_path.as_ref() == Some(&self.path)
                        && self.app.objects.is_empty(),
                    "close isolated wrapper",
                )?,
                _ => unreachable!(),
            }
            return Ok(());
        }
        let check_kept = |rebuilt: bool| -> Result<(), String> {
            let original: serde_json::Value =
                serde_json::from_slice(&fs::read(&before).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
            let now: serde_json::Value =
                serde_json::from_slice(&document()?).map_err(|e| e.to_string())?;
            let old = &original["scene"];
            let s = &now["scene"];
            let roots = s["groups"].as_array().ok_or("missing roots")?;
            check(
                roots.len() == 3 && roots[2]["uid"] == old["groups"][4]["uid"],
                "only the selected family removed",
            )?;
            let prototype = |s: &serde_json::Value,
                             row: &serde_json::Value|
             -> Result<serde_json::Value, String> {
                let p = row["proto"].as_u64().ok_or("missing post prototype")?;
                Ok(s["protos"][p as usize].clone())
            };
            check(
                prototype(old, &old["groups"][4])? == prototype(s, &roots[2])?,
                "surviving post and both rim IDs",
            )?;
            for end in ["a", "b"] {
                let anchor = &s["dimensions"][0]["anchors"][end];
                check(
                    anchor["proto"] == roots[2]["proto"]
                        && anchor["path"] == json!([roots[2]["uid"]])
                        && anchor["edge"] == old["dimensions"][0]["anchors"][end]["edge"],
                    "original post height binding",
                )?;
            }
            let rows = roots[1]["children"].as_array().ok_or("missing parent")?;
            check(
                rows.len() == if rebuilt { 3 } else { 1 },
                "members under the selected parent",
            )?;
            if rebuilt {
                let leaf = &rows[2]["children"][0];
                check(
                    leaf["component"] == true
                        && rows[1]["component"] == true
                        && leaf["proto"] == rows[1]["proto"]
                        && leaf["proto"] != roots[2]["proto"],
                    "recreated linked family",
                )?;
                let proto = prototype(s, leaf)?;
                let mut rims = std::collections::BTreeMap::new();
                for id in proto["edges"]
                    .as_array()
                    .ok_or("missing rims")?
                    .iter()
                    .filter_map(|e| e["curve"].as_u64())
                {
                    *rims.entry(id).or_insert(0) += 1;
                }
                check(
                    rims.into_values().collect::<Vec<_>>() == [24, 24],
                    "two intact circular rims",
                )?;
            }
            Ok(())
        };
        eprintln!("{file} {n} objects={}", self.app.objects.len());
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, file)?,
            1 => {
                let peer = json!({"op":"instance","target":{"ref":"q"},"origin":[6.5,0.5,0]});
                let extra = if grouping {
                    peer
                } else {
                    json!({"op":"place_assembly","name":"Balcony","children":[peer]})
                };
                self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","unit":"m","steps":[
                {"op":"rectangle","as":"p","size":[1,1]},
                {"op":"make_component","target":{"ref":"p"}},
                {"op":"place_assembly","name":"Room","children":[
                    {"op":"instance","target":{"ref":"p"},"origin":[2,0,0]}]},
                {"op":"cylinder","origin":[4.5,0.5,0],"radius":0.25,"height":2,"segments":24,"as":"q"},
                {"op":"make_component","target":{"ref":"q"}},
                extra,
                {"op":"cylinder","origin":[8.5,0.5,0],"radius":0.375,"height":1,"segments":32,"as":"kept"},
                {"op":"add_dimension","target":{"ref":"kept"},"binding":{"kind":"span","axis":"z"},"offset":[0,0.125,0]}
                ]}))?;
            }
            4..=6 => self.pointer(raw, [4.5, 0.5, 2.], button(n - 4))?,
            7..=9 => {
                self.pointer(raw, [6.5, 0.5, 2.], button(n - 7))?;
                raw.modifiers = ctrl;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = ctrl;
                }
            }
            10 => {
                check(
                    self.app.selected.len() == 2,
                    "one source and its containing peer group",
                )?;
                let data = document()?;
                fs::File::create_new(&before)
                    .and_then(|mut f| f.write_all(&data))
                    .map_err(|e| e.to_string())?;
                key(raw, Key::X, ctrl);
            }
            11 => {
                check(
                    matches!(self.app.dialog, Some(Dialog::Remove(_))),
                    "review cut before cancellation",
                )?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            12 => {
                check(
                    document()? == fs::read(&before).map_err(|e| e.to_string())?,
                    "cancel keeps all geometry",
                )?;
                key(raw, Key::X, ctrl);
            }
            13 | 14 => check(
                matches!(self.app.dialog, Some(Dialog::Remove(_))),
                "review open after second cut",
            )?,
            15..=17 => click(ctx, raw, n - 15, "qa-review-deletion")?,
            18 | 26 => {
                check(self.app.dialog.is_none(), "confirmed the current cut")?;
                check_kept(false)?;
                key(raw, if n == 18 { Key::Z } else { Key::Y }, ctrl);
            }
            19 => {
                check(
                    document()? == fs::read(&before).map_err(|e| e.to_string())?,
                    "one undo restores entire selection",
                )?;
                key(raw, Key::Y, ctrl);
            }
            20..=22 | 34..=36 => self.pointer(
                raw,
                [2.5, 0.5, 0.],
                button(n - if n < 23 { 20 } else { 34 }),
            )?,
            23 | 37 | 41 => self.app.run(ctx, Action::EnterGroup),
            24 => {
                check(
                    self.app.edit_path.len() == 1 && self.app.can_paste_in_place(),
                    "paste in the surviving group",
                )?;
                key(raw, Key::V, ctrl | Modifiers::ALT);
            }
            25 => {
                check_kept(true)?;
                key(raw, Key::Z, ctrl);
            }
            27 => {
                check_kept(true)?;
                self.app.run(ctx, Action::LeaveGroup);
            }
            28 => key(raw, Key::S, ctrl),
            29 => {}
            30 | 43 => self.child_values_cycle(ctx, raw, 44, file)?,
            31..=33 => self.child_values_cycle(ctx, raw, n + 15, file)?,
            38..=40 => self.pointer(raw, [4.5, 0.5, 2.], button(n - 38))?,
            42 => {
                check_kept(true)?;
                check(
                    self.app.edit_instances == Some(2),
                    "two linked posts after reopening",
                )?;
            }
            44 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "close the isolated cut project",
            )?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn transfer_twin_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let source = "transfer-original.fm";
        let file = "transfer-twin.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let linked = || {
            let g = &self.app.outliner_groups;
            check(
                g.len() == 7
                    && g[0].definition.is_some()
                    && g[0].definition == g[2].definition
                    && g[0].definition == g[3].definition
                    && g[5].definition.is_some()
                    && g[5].definition == g[6].definition
                    && g[5].definition != g[0].definition,
                "independent copy of the group and its shared family",
            )
        };
        eprintln!("{file} {n} objects={}", self.app.objects.len());
        match n {
            0..=6 => self.child_values_cycle(ctx, raw, n, source)?,
            7 | 24 => key(raw, Key::S, ctrl),
            8 => key(raw, Key::C, ctrl),
            9 => self.app.run(ctx, Action::EnterGroup),
            10 => {
                check(
                    self.app.edit_path.len() == 1 && !self.app.can_paste_in_place(),
                    "cannot paste inside the original group",
                )?;
                self.app.run(ctx, Action::LeaveGroup);
            }
            11 => {
                let data = fs::read(self.path.with_file_name(source)).map_err(|e| e.to_string())?;
                fs::File::create_new(self.path.with_file_name(file))
                    .and_then(|mut f| f.write_all(&data))
                    .map_err(|e| e.to_string())?;
                self.child_values_cycle(ctx, raw, 46, file)?;
            }
            12..=17 => self.child_values_cycle(ctx, raw, n + 35, file)?,
            18 => {
                check(
                    self.app.edit_path.len() == 1 && self.app.can_paste_in_place(),
                    "matching IDs in a separate document",
                )?;
                key(raw, Key::V, ctrl);
            }
            19 => {
                let hint = self.app.tool_hint(false);
                check(
                    hint.contains("Click to place") || hint.contains("单击放置"),
                    "paste guidance in group",
                )?;
                key(raw, Key::Escape, Modifiers::NONE);
            }
            20 => {
                check(
                    self.app.edit_path.len() == 1
                        && self.app.can_paste_in_place()
                        && !self.app.paste_pending
                        && !self.app.dirty,
                    "cancel placement without leaving the group",
                )?;
                key(raw, Key::V, ctrl | Modifiers::ALT);
            }
            21 => {
                linked()?;
                key(raw, Key::Z, ctrl);
            }
            22 => {
                check(
                    self.app.outliner_groups.len() == 4,
                    "undo into second document",
                )?;
                key(raw, Key::Y, ctrl);
            }
            23 => {
                linked()?;
                self.app.run(ctx, Action::LeaveGroup);
            }
            25 | 28 => {}
            26 | 31 => self.child_values_cycle(ctx, raw, 44, file)?,
            27 => {
                check(
                    self.app.document_path.as_ref() == Some(&self.path.with_file_name(source))
                        && self.app.outliner_groups.len() == 4,
                    "original family unchanged",
                )?;
                self.child_values_cycle(ctx, raw, 44, source)?;
            }
            29 => self.child_values_cycle(ctx, raw, 46, file)?,
            30 => linked()?,
            32 => check(
                self.app.document_path.as_ref() == Some(&self.path)
                    && self.app.current_clip().is_none(),
                "closed twin projects",
            )?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn transfer_child_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        curved: bool,
    ) -> Result<(), String> {
        let (source, file, z) = if curved {
            ("transfer-posts.fm", "transfer-curves.fm", 1.)
        } else {
            ("transfer-source.fm", "transfer-child.fm", 0.)
        };
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let linked = || {
            let groups = &self.app.outliner_groups;
            check(
                groups.len() == 4
                    && groups[2].definition.is_some()
                    && groups[2].definition == groups[3].definition,
                "local component pair in destination parent",
            )
        };
        eprintln!("{file} {n} objects={}", self.app.objects.len());
        match n {
            0 => self.child_values_cycle(ctx, raw, 0, source)?,
            1 if curved => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"cylinder","as":"leaf","origin":[0.5,0.5,0],"radius":0.3,"segments":24,"height":1},
                    {"op":"make_component","target":{"ref":"leaf"}},
                    {"op":"instance","target":{"ref":"leaf"},"origin":[2.5,0.5,0]}
                ]}),
            )?,
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","as":"leaf","size":[1,1]},
                    {"op":"make_component","target":{"ref":"leaf"}},
                    {"op":"instance","target":{"ref":"leaf"},"origin":[2,0,0]}
                ]}),
            )?,
            2 | 15 | 33 => key(raw, Key::S, ctrl),
            3 | 7 => key(raw, Key::A, ctrl),
            4 => key(raw, Key::C, ctrl),
            5 => self.child_values_cycle(ctx, raw, 0, file)?,
            6 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","origin":[4,0,0],"size":[1,1]}
                ]}),
            )?,
            8 => key(raw, Key::G, ctrl),
            9 => self.app.run(ctx, Action::EnterGroup),
            10 => {
                check(
                    self.app.edit_path.len() == 1 && self.app.can_paste_in_place(),
                    "paste into open parent",
                )?;
                key(raw, Key::V, ctrl | Modifiers::ALT);
            }
            11 => {
                linked()?;
                key(raw, Key::Z, ctrl);
            }
            12 => {
                check(self.app.objects.len() == 1, "undo destination only")?;
                key(raw, Key::Y, ctrl);
            }
            13 => {
                linked()?;
                self.app.run(ctx, Action::LeaveGroup);
            }
            16 | 34 if curved => {
                let bytes = fs::read(self.path.with_file_name(file)).map_err(|e| e.to_string())?;
                let data: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let s = &data["scene"];
                let rows = &s["groups"][0]["children"];
                let p = rows[1]["proto"].as_u64().ok_or("missing post definition")?;
                check(rows[2]["proto"] == p, "linked post handles")?;
                let edges = s["protos"][p as usize]["edges"].as_array().ok_or("missing edges")?;
                let mut rims = std::collections::BTreeMap::new();
                for id in edges.iter().filter_map(|e| e["curve"].as_u64()) {
                    *rims.entry(id).or_insert(0) += 1;
                }
                check(rims.into_values().collect::<Vec<_>>() == [24, 24], "two distinct post rims")?;
            }
            14 | 16 | 19 | 34 => {}
            17 | 35 => self.child_values_cycle(ctx, raw, 44, file)?,
            18 => {
                check(
                    self.app.document_path.as_ref() == Some(&self.path.with_file_name(source))
                        && self.app.objects.len() == 2
                        && !self.app.dirty,
                    "source unchanged",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            20..=22 => self.child_values_cycle(ctx, raw, n + 26, file)?,
            23..=25 => self.pointer(raw, [2.5, 0.5, z], button(n - 23))?,
            26 | 30 => self.app.run(ctx, Action::EnterGroup),
            27..=29 => self.pointer(raw, [0.5, 0.5, z], button(n - 27))?,
            31 => {
                linked()?;
                check(
                    self.app.edit_instances == Some(2),
                    "two shared instances after reopen",
                )?;
                self.app.run(ctx, Action::LeaveGroup);
            }
            32 => self.app.run(ctx, Action::LeaveGroup),
            36 | 37 => check(
                self.app.document_path.as_ref() == Some(&self.path)
                    && self.app.objects.is_empty()
                    && self.app.current_clip().is_none(),
                "closed transfer project",
            )?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn oblique_child_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "oblique-child.fm";
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let pick = |x: f32, y: f32, z: f32| {
            let (s, c) = 30_f32.to_radians().sin_cos();
            [c * x - s * y, s * x + c * y, z]
        };
        let check_pair = |z: f32| {
            let has = |x: f32, h: f32| {
                self.app.objects.iter().any(|o| {
                    o.bounds.is_some_and(|[a, b]| {
                        (a[0] - pick(x, 1., 0.)[0]).abs() < 1e-5
                            && (a[2] - h).abs() < 1e-5
                            && (b[2] - h).abs() < 1e-5
                    })
                })
            };
            check(
                self.app.edit_path.len() == 1 && has(2., z) && has(4., 0.),
                "rotated parent, stationary sibling",
            )
        };
        eprintln!("{file} {n} objects={}", self.app.objects.len());
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx,raw,n,file)?,
            1 => self.app.replay_recipe(ctx,json!({"version":1,"action":"apply","unit":"m","steps":[
                {"op":"rectangle","as":"panel","size":[1,1]},
                {"op":"make_component","target":{"ref":"panel"}},
                {"op":"place_assembly","as":"parent","name":"Room","children":[
                    {"op":"instance","target":{"ref":"panel"},"origin":[2,0,0]},
                    {"op":"instance","target":{"ref":"panel"},"origin":[4,0,0]}
                ]},
                {"op":"rotate","target":{"ref":"parent"},"axis":"z","pivot":[0,0,0],"degrees":30}
            ]}))?,
            4..=6 | 28..=30 => self.pointer(raw,pick(4.5,0.5,0.),button(n - if n < 7 {4} else {28}))?,
            7 | 31 => self.app.run(ctx,Action::EnterGroup),
            8..=10 => self.pointer(raw,pick(2.5,0.5,0.),button(n-8))?,
            11 => {
                check_pair(0.)?;
                key(raw,Key::M,plain);
            }
            12..=14 => self.pointer(raw,pick(2.,0.,0.),button(n-12))?,
            15 => raw.events.push(Event::Text("0,0,100mm".into())),
            16 | 18 => key(raw,Key::Enter,plain),
            17 => {
                check_pair(0.1)?;
                raw.events.push(Event::Text("250mm".into()));
            }
            19 | 20 | 21 => {
                check_pair(if n==20 {0.} else {0.25})?;
                key(raw,match n {19=>Key::Z,20=>Key::Y,_=>Key::S},ctrl);
            }
            22 | 23 => {}
            24 | 36 => self.child_values_cycle(ctx,raw,44,file)?,
            25..=27 => self.child_values_cycle(ctx,raw,n+21,file)?,
            32..=34 => self.pointer(raw,pick(2.5,0.5,0.25),button(n-32))?,
            35 => {
                check_pair(0.25)?;
                let groups = &self.app.outliner_groups;
                check(self.app.selected.len()==1 && groups.len()==4 && groups[0].definition.is_some()
                    && groups[0].definition==groups[2].definition && groups[0].definition==groups[3].definition, "reopened rotated parent links")
                    ?;
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn child_values_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        file: &str,
    ) -> Result<(), String> {
        let path = self.path.with_file_name(file);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let panel = |x: f32, y: f32| {
            self.app.objects.iter().any(|o| {
                o.bounds.is_some_and(|[a, b]| {
                    (a[0] - x).abs() < 1e-5
                        && (a[1] - y).abs() < 1e-5
                        && (b[0] - x - 1.).abs() < 1e-5
                        && (b[1] - y - 1.).abs() < 1e-5
                })
            })
        };
        eprintln!("{file} {n} objects={}", self.app.objects.len());
        match n {
            0 | 46 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: file.into(),
                        bytes: fs::read(&path).map_err(|e| e.to_string())?,
                        path: Some(path),
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","as":"a","size":[1,1]},
                    {"op":"make_component","target":{"ref":"a"}},
                    {"op":"place_assembly","name":"Room","children":[
                        {"op":"instance","target":{"ref":"a"},"origin":[2,0,0]},
                        {"op":"instance","target":{"ref":"a"},"origin":[4,0,0]}
                    ]}
                ]}),
            )?,
            2 | 47 => key(raw, Key::Num1, ctrl),
            3 | 48 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4..=6 | 49..=51 => {
                self.pointer(raw, [4.5, 0.5, 0.], button(n - if n < 7 { 4 } else { 49 }))?
            }
            7 | 52 => self.app.run(ctx, Action::EnterGroup),
            8..=10 => self.pointer(raw, [2.5, 0.5, 0.], button(n - 8))?,
            11 => {
                check(
                    self.app.edit_path.len() == 1 && self.app.selected.len() == 1,
                    "pick one child",
                )?;
                key(raw, Key::M, plain);
            }
            12..=14 => self.pointer(raw, [2., 0., 0.], button(n - 12))?,
            15 => raw.events.push(Event::Text("0,0.5m,0".into())),
            16 | 18 | 36 | 38 => key(raw, Key::Enter, plain),
            17 => {
                check(panel(2., 0.5), "initial placement")?;
                raw.events.push(Event::Text("1m".into()));
            }
            19 | 21 | 40 | 42 => {
                let (x, y) = match n {
                    21 => (2., 0.),
                    42 => (1., 1.),
                    _ => (2., 1.),
                };
                check(
                    panel(x, y) && panel(4., 0.) && self.app.edit_path.len() == 1,
                    "one changed child",
                )?;
                key(
                    raw,
                    match n {
                        19 => Key::Z,
                        21 | 40 => Key::Y,
                        _ => Key::S,
                    },
                    ctrl,
                );
            }
            20 | 41 | 43 | 45 => {}
            22 => key(raw, Key::Space, plain),
            23..=25 => self.pointer(raw, [2.5, 1.5, 0.], button(n - 23))?,
            26 => key(raw, Key::Q, plain),
            27 => key(raw, Key::ArrowUp, plain),
            28..=30 => self.pointer(raw, [2., 1., 0.], button(n - 28))?,
            31..=33 => self.pointer(raw, [3., 1., 0.], button(n - 31))?,
            34 => self.pointer(raw, [2., 2., 0.], None)?,
            35 => raw.events.push(Event::Text("45°".into())),
            37 => {
                check(self.app.last_motion().is_some(), "correct child angle")?;
                raw.events.push(Event::Text("90°".into()));
            }
            39 => {
                check(
                    panel(1., 1.) && panel(4., 0.),
                    "turn moved child around picked corner",
                )?;
                key(raw, Key::Z, ctrl);
            }
            44 | 58 => {
                check(!self.app.dirty, "saved placements")?;
                self.app.run(ctx, Action::CloseProject);
            }
            53..=55 => self.pointer(raw, [1.5, 1.5, 0.], button(n - 53))?,
            56 => {
                let groups = &self.app.outliner_groups;
                check(
                    panel(1., 1.)
                        && panel(4., 0.)
                        && self.app.selected.len() == 1
                        && groups.len() == 4
                        && groups[0].definition.is_some()
                        && groups[0].definition == groups[2].definition
                        && groups[0].definition == groups[3].definition,
                    "reopened child keeps its siblings and shared definition",
                )?;
                if let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let file = std::path::PathBuf::from(dir).join("child-values.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        file,
                    )));
                }
            }
            57 => {}
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn hinge_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        continuing: bool,
    ) -> Result<(), String> {
        let file = if continuing {
            "hinge-continue.fm"
        } else {
            "hinge.fm"
        };
        let path = self.path.with_file_name(file);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        eprintln!("{file} step {n}");
        let c = std::f32::consts::FRAC_1_SQRT_2;
        let mut center = [0.5, 0.5, 0.];
        let mut reference = [0.; 3];
        // Reuse the same selection, typed angle and file commands. In the
        // continuation case close the first document before picking the tilt.
        let check_tilt = continuing && n == 38;
        let n = if continuing {
            match n {
                0..=16 => n,
                17..=19 => n + 7,
                20 => {
                    let start = self.path.with_file_name("hinge-continue-start.fm");
                    let saved = fs::read(&path).map_err(|e| e.to_string())?;
                    fs::File::create_new(start)
                        .and_then(|mut f| f.write_all(&saved))
                        .map_err(|e| e.to_string())?;
                    27
                }
                21..=35 => {
                    center = [1. - c * 0.5, 0.5, c * 0.5];
                    reference = [1. - c, 0., c];
                    n - 19
                }
                38 => 17,
                36..=49 => n - 17,
                _ => unreachable!(),
            }
        } else {
            n
        };
        match n {
            0 | 27 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: file.into(),
                        bytes: fs::read(&path).map_err(|e| e.to_string())?,
                        path: Some(path),
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"build_mesh","mesh":{"points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0]],
                    "edges":[[1,4]],"faces":[[[0,1,4,3]],[[1,2,5,4]]]}}
                ]}),
            )?,
            2 => key(raw, Key::Num1, ctrl),
            3 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4..=6 => self.pointer(raw, center, button(n - 4))?,
            7 => {
                check(self.app.part_selection.as_ref().is_some_and(|p| p.counts() == [0, 0, 1]), "one face at hinge")?;
                key(raw, Key::Q, plain);
            }
            8 => key(raw, Key::ArrowLeft, plain),
            9..=11 => self.pointer(raw, [1., 0., 0.], button(n - 9))?,
            12..=14 => self.pointer(raw, reference, button(n - 12))?,
            15 => raw.events.push(Event::Text("45°".into())),
            16 | 18 => key(raw, Key::Enter, plain),
            17 | 19 | 21 | 23 | 30 => {
                let session = self.app.session.clone().ok_or("missing session")?;
                let scene = self.app.native.as_ref().unwrap().run(crate::native::Job::Refresh(session)).map_err(|e| format!("{e:?}"))?;
                let mesh = scene.mesh.ok_or("missing mesh")?;
                let vertical = |x: f32, z: f32| {
                    mesh.edges
                        .iter()
                        .filter(|e| e.points.iter().all(|p| (p[0] - x).abs() < 1e-5 && (p[2] - z).abs() < 1e-5) && (e.points[0][1] - e.points[1][1]).abs() == 1.)
                        .count()
                };
                check(
                    mesh.edges.len() == 7 && vertical(1., 0.) == 1 && vertical(2., 0.) == 1,
                    "one shared edge and unchanged neighbour",
                )?;
                if n == 17 {
                    check(vertical(1. - c, c) == 1, "45 degree fold")?;
                    if !check_tilt {
                        raw.events.push(Event::Text("90°".into()));
                    }
                } else if n == 21 {
                    check(vertical(0., 0.) == 1, "one undo to flat sheet")?;
                } else {
                    check(vertical(1., 1.) == 1, "90 degree fold")?;
                }
                if n == 23 {
                    self.app.run(ctx, Action::Isometric);
                    self.app.run(ctx, Action::FitModel);
                }
                if n == 30
                    && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
                {
                    let file = std::path::PathBuf::from(dir).join(file).with_extension("png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(file)));
                }
            }
            20 => key(raw, Key::Z, ctrl),
            22 => key(raw, Key::Y, ctrl),
            24 => key(raw, Key::S, ctrl),
            25 | 29 | 31 => {}
            26 | 32 => {
                check(!self.app.dirty, "saved hinge")?;
                self.app.run(ctx, Action::CloseProject);
            }
            28 => {
                self.app.run(ctx, Action::Isometric);
                self.app.run(ctx, Action::FitModel);
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn weld_values_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        suite: &str,
    ) -> Result<(), String> {
        let turn = suite == "weld-turn";
        let multi = suite == "weld-multi";
        let guide = suite == "guide-weld";
        let group = suite == "weld-group";
        let sources = if multi { 2 } else { 1 };
        let moving = sources + usize::from(group);
        let file = if group {
            "weld-group.fm"
        } else if guide {
            "guide-weld.fm"
        } else if multi {
            "weld-multi.fm"
        } else if turn {
            "weld-turn.fm"
        } else {
            "weld-values.fm"
        };
        let path = self.path.with_file_name(file);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let span = |x: f32| {
            let bounds = |a: f32, b: f32| {
                self.app
                    .objects
                    .iter()
                    .filter(|o| {
                        o.bounds.is_some_and(|[p, q]| {
                            (!group || p[1].abs() < 1e-5)
                                && (p[0] - a).abs() < 1e-5
                                && (q[0] - b).abs() < 1e-5
                        })
                    })
                    .count()
                    == sources
            };
            check(
                self.app.objects.len() == sources + moving
                    && bounds(0., x)
                    && bounds(2., 3.)
                    && (!group
                        || self.app.objects.iter().any(|o| {
                            o.bounds.is_some_and(|[a, b]| {
                                (a[1] - 3.).abs() < 1e-5
                                    && (a[0] - (x - 1.)).abs() < 1e-5
                                    && (b[0] - x).abs() < 1e-5
                            })
                        })),
                "original neighbour and revised edge",
            )
        };
        eprintln!("{file} {n} objects={}", self.app.objects.len());
        if turn && (4..=20).contains(&n) {
            match n {
                4..=6 => self.pointer(raw, [0.5, 0.5, 0.], button(n - 4))?,
                7 => {
                    check(
                        self.app
                            .part_selection
                            .as_ref()
                            .is_some_and(|p| p.counts() == [0, 0, 1]),
                        "one face",
                    )?;
                    key(raw, Key::Q, plain);
                }
                8 => key(raw, Key::ArrowUp, plain),
                9..=11 => self.pointer(raw, [1., 0., 0.], button(n - 9))?,
                12..=14 => self.pointer(raw, [0., 0., 0.], button(n - 12))?,
                15 => raw.events.push(Event::Text("-90°".into())),
                16 | 18 | 20 => key(raw, Key::Enter, plain),
                17 | 19 => {
                    check(
                        self.app.objects.len() == 1 && self.app.last_motion().is_some(),
                        "keep weld at edge or corner",
                    )?;
                    raw.events
                        .push(Event::Text(if n == 17 { "180°" } else { "270°" }.into()));
                }
                _ => unreachable!(),
            }
            return Ok(());
        }
        if group && (4..=10).contains(&n) {
            if n == 10 {
                key(raw, Key::G, ctrl);
            } else {
                self.pointer(raw, [0.5, 3.5, 0.], button((n - 4) % 3))?;
            }
            return Ok(());
        }
        let n = if group && n > 10 { n - 7 } else { n };
        if (multi || guide || group) && (7..=9).contains(&n) {
            let extra = if group {
                [0.5, 3.5, 0.]
            } else if guide {
                [0.25, 0.25, 0.]
            } else {
                [1., 2.5, 0.]
            };
            self.pointer(raw, extra, button(n - 7))?;
            raw.modifiers = ctrl;
            if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                *modifiers = ctrl;
            }
            return Ok(());
        }
        let n = if (multi || guide || group) && n >= 10 {
            n - 3
        } else {
            n
        };
        // All gestures share undo, redo, save, reopen and picking checks.
        let n = if turn && n >= 21 { n - 5 } else { n };
        match n {
            0 | 24 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: file.into(),
                        bytes: fs::read(&path).map_err(|e| e.to_string())?,
                        path: Some(path),
                    },
                );
            }
            1 => {
                let mut steps = vec![
                    json!({"op":"rectangle","size":[1,1]}),
                    json!({"op":"rectangle","origin":[2,0,0],"size":[1,1]}),
                ];
                if group {
                    steps.push(json!({"op":"rectangle","origin":[0,3,0],"size":[1,1]}));
                } else if multi {
                    steps.push(json!({"op":"rectangle","origin":[0,2,0],"size":[1,1]}));
                    steps.push(json!({"op":"rectangle","origin":[2,2,0],"size":[1,1]}));
                } else if guide {
                    steps.push(json!({"op":"add_guide","point":[0.25,0.25,0]}));
                    steps.push(json!({"op":"add_guide","point":[2.5,0.25,0]}));
                }
                self.app.replay_recipe(
                    ctx,
                    json!({"version":1,"action":"apply","unit":"m","steps":steps}),
                )?;
            }
            2 | 25 => key(raw, Key::Num1, ctrl),
            3 | 26 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4..=6 => self.pointer(raw, [1., 0.5, 0.], button(n - 4))?,
            7 => {
                check(
                    self.app
                        .part_selection
                        .as_ref()
                        .is_some_and(|p| p.counts() == [0, sources, 0])
                        && self.app.selected_guides.len() == usize::from(guide),
                    "one edge per moving mesh",
                )?;
                key(raw, Key::M, plain);
            }
            8 => key(raw, Key::ArrowRight, plain),
            9..=11 if multi || group => {
                let crate::app::Gesture::MoveLinked { grip, .. } = &self.app.gesture else {
                    return Err("missing multi-edge grip".into());
                };
                let mut target = grip.anchor.position.map(|v| v as f32);
                target[0] += 1.;
                self.pointer(raw, target, button(n - 9))?;
            }
            9..=11 => self.pointer(raw, [2., 0.5, 0.], button(n - 9))?,
            12 => {
                check(
                    self.app.objects.len() == moving
                        && self
                            .app
                            .last_motion()
                            .is_some_and(|(ids, _)| ids.len() == moving),
                    "weld at mouse placement",
                )?;
                raw.events.push(Event::Text("500mm".into()));
            }
            13 | 15 => key(raw, Key::Enter, plain),
            14 => {
                span(1.5)?;
                raw.events.push(Event::Text("250mm".into()));
            }
            16 | 20 | 27 if turn => {
                span(1.)?;
                check(
                    self.app.objects.iter().any(|o| {
                        o.bounds
                            .is_some_and(|[a, b]| (a[1] + 1.).abs() < 1e-5 && b[1].abs() < 1e-5)
                    }),
                    "turn around first pivot",
                )?;
            }
            16 | 20 | 27 => {
                span(1.25)?;
                if guide {
                    let rows = self.stored_guide_rows()?;
                    check(
                        rows.len() == 2
                            && rows[0]["point"] == json!([0.5, 0.25, 0.])
                            && rows[1]["point"] == json!([2.5, 0.25, 0.]),
                        "guide follows the corrected distance once",
                    )?;
                }
            }
            17 => key(raw, Key::Z, ctrl),
            18 => {
                span(1.)?;
                check(
                    self.app.objects.iter().all(|o| {
                        o.bounds.is_some_and(|[a, _]| {
                            a[1].abs() < 1e-5
                                || multi && (a[1] - 2.).abs() < 1e-5
                                || group && (a[1] - 3.).abs() < 1e-5
                        })
                    }),
                    "undo to both original panels",
                )?;
            }
            19 => key(raw, Key::Y, ctrl),
            21 => key(raw, Key::S, ctrl),
            22 => {}
            23 | 32 => {
                check(!self.app.dirty, "save corrected weld")?;
                self.app.run(ctx, Action::CloseProject);
            }
            28..=30 => self.pointer(raw, [2.5, 0.5, 0.], button(n - 28))?,
            31 => check(
                self.app
                    .part_selection
                    .as_ref()
                    .is_some_and(|p| p.counts() == [0, 0, 1]),
                "pick restored neighbour",
            )?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn motion_values_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        name: &str,
        n: u16,
    ) -> Result<(), String> {
        let coordinates = name == "motion-coordinates";
        let file = if coordinates { "motion-coordinates.fm" } else { "motion-values.fm" };
        let path = self.path.with_file_name(file);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let panel = |x: f32, y: f32| {
            self.app.objects.iter().any(|o| {
                o.bounds.is_some_and(|[a, b]| {
                    (a[0] - x).abs() < 1e-5
                        && (a[1] - y).abs() < 1e-5
                        && (b[0] - x - 1.).abs() < 1e-5
                        && (b[1] - y - 1.).abs() < 1e-5
                })
            })
        };
        let seam = |x: f32| -> Result<(), String> {
            let session = self.app.session.clone().ok_or("missing session")?;
            let scene = self
                .app
                .native
                .as_ref()
                .unwrap()
                .run(crate::native::Job::Refresh(session))
                .map_err(|e| format!("{e:?}"))?;
            let mesh = scene.mesh.ok_or("missing mesh")?;
            check(
                mesh.edges
                    .iter()
                    .filter(|e| {
                        e.points.iter().all(|p| (p[0] - x).abs() < 1e-5)
                            && (e.points[0][1] - e.points[1][1]).abs() == 1.
                    })
                    .count()
                    == 1,
                "one shared vertical edge at target",
            )
        };
        eprintln!("{name} {n} objects={}", self.app.objects.len());
        match n {
            0 | 48 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: file.into(),
                        bytes: fs::read(&path).map_err(|e| e.to_string())?,
                        path: Some(path),
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"build_mesh","mesh":{"points":[[-4,-3,0],[-4,5,0],[-1,0,0],[0,0,0],
                        [-1,1,0],[0,1,0]],"edges":[[0,1],[2,3],[4,5]],"faces":[]}},
                    {"op":"build_mesh","mesh":{"points":[[2,0,0],[3,0,0],[4,0,0],[2,1,0],[3,1,0],[4,1,0]],
                        "faces":[[[0,1,4,3]],[[1,2,5,4]]]}},
                    {"op":"rectangle","origin":[1,2,0],"size":[1,1]}
                ]}),
            )?,
            2 | 49 => key(raw, Key::Num1, ctrl),
            3 | 50 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4..=6 => self.pointer(raw,[3.,0.5,0.],button(n-4))?,
            7 | 54 => {
                check(self.app.part_selection.as_ref().is_some_and(|p|p.counts()==[0,1,0]),"single seam")?;
                if n==7 { key(raw,Key::M,plain); }
            }
            8 => key(raw,Key::ArrowRight,plain),
            9..=11 => self.pointer(raw,[3.4,0.5,0.],button(n-9))?,
            12 => {
                check(self.app.selected.is_empty() && self.app.array_seed.is_none() && self.app.last_motion().is_some(),"move without copying or selecting owner")?;
                raw.events.push(Event::Text(if coordinates { "<250mm,0,0>" } else { "250mm" }.into()));
            }
            13 | 15 | 39 => key(raw,Key::Enter,plain),
            14 => {
                seam(3.25)?;
                raw.events.push(Event::Text(if coordinates { "[3.5m;0.5m;0]" } else { "500mm" }.into()));
            }
            16 | 20 => seam(3.5)?,
            17 | 41 => key(raw, Key::Z, ctrl),
            18 => seam(3.)?,
            19 | 43 => key(raw, Key::Y, ctrl),
            21 => key(raw,Key::Space,plain),
            22 => {}
            23..=25 => self.pointer(raw,[1.5,2.5,0.],button(n-23))?,
            26 => {
                check(self.app.part_selection.as_ref().is_some_and(|p|p.counts()==[0,0,1]),"one panel")?;
                key(raw,Key::Q,plain);
            }
            27 => key(raw,Key::ArrowUp,plain),
            28..=30 => self.pointer(raw,[0.,0.,0.],button(n-28))?,
            31..=33 => self.pointer(raw,[2.,0.,0.],button(n-31))?,
            34 => {}
            35..=37 => self.pointer(raw,[0.,1.,0.],button(n-35))?,
            38 => {
                check(panel(-3.,1.),"quarter turn from the mouse")?;
                raw.events.push(Event::Text("180°".into()));
            }
            40 | 44 | 55 => {
                seam(3.5)?;
                check(self.app.objects.len()==3 && panel(-2.,-3.),"half turn around picked origin")?;
                if n==55 && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let file = std::path::PathBuf::from(dir).join(format!("{name}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(file)));
                }
            }
            42 => check(panel(1.,2.),"one undo to unrotated panel")?,
            45 => key(raw, Key::S, ctrl),
            46 | 56 => {}
            47 | 57 => {
                check(!self.app.dirty,"saved revised movement")?;
                self.app.run(ctx, Action::CloseProject);
            }
            51..=53 => self.pointer(raw,[3.5,0.5,0.],button(n-51))?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn copy_values_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let file = "copy-values.fm";
        let path = self.path.with_file_name(file);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i| [None, Some(true), Some(false)][usize::from(i)];
        let panel = |x: f32, y: f32| {
            self.app.objects.iter().any(|o| {
                o.bounds.is_some_and(|[a, b]| {
                    (a[0] - x).abs() < 1e-5
                        && (a[1] - y).abs() < 1e-5
                        && (b[0] - x - 1.).abs() < 1e-5
                        && (b[1] - y - 1.).abs() < 1e-5
                })
            })
        };
        eprintln!("copy-values {n} objects={}", self.app.objects.len());
        match n {
            0 | 63 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: file.into(),
                        bytes: fs::read(&path).map_err(|e| e.to_string())?,
                        path: Some(path),
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"build_mesh","mesh":{"points":[[-4,-3,0],[-4,5,0],[-1,0,0],[0,0,0],
                        [-1,1,0],[0,1,0]],"edges":[[0,1],[2,3],[4,5]],"faces":[]}},
                    {"op":"build_mesh","mesh":{"points":[[2,0,0],[3,0,0],[4,0,0],[2,1,0],[3,1,0],[4,1,0]],
                        "faces":[[[0,1,4,3]],[[1,2,5,4]]]}}
                ]}),
            )?,
            2 | 64 => key(raw, Key::Num1, ctrl),
            3 | 65 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4..=6 | 34..=36 | 66..=68 => {
                let (start, x) = if n < 7 { (4, 2.5) } else if n < 37 { (34, 2.5) } else { (66, -2.5) };
                self.pointer(raw, [x, if n < 66 { 0.5 } else { -0.5 }, 0.], button(n - start))?;
            }
            7 | 37 | 69 => {
                check(
                    self.app.part_selection.as_ref().is_some_and(|p| p.counts()==[0,0,1]),
                    "one picked face",
                )?;
                if n != 69 {
                    key(raw, if n == 7 { Key::M } else { Key::Q }, plain);
                }
            }
            8 | 45 => raw.modifiers = ctrl,
            9 => key(raw, Key::ArrowLeft, plain),
            10..=12 => self.pointer(raw, [2.5, 2., 0.], button(n - 10))?,
            13 | 18 => {
                check(self.app.objects.len()==3 && self.app.array_seed.is_some(), "first local copy")?;
                raw.events.push(Event::Text("2000mm".into()));
            }
            14 | 19 | 50 | 56 => key(raw, Key::Enter, plain),
            15 | 20 | 51 => {
                check(matches!(self.app.dialog, Some(crate::app::actions::Dialog::ReplaceArray(_))),
                    "review before changing a copy")?;
                if n == 15 {
                    key(raw, Key::Escape, plain);
                }
            }
            16 | 17 => check(self.app.dialog.is_none() && !panel(2., 2.), "cancel correction")?,
            21..=23 | 52..=54 => click(ctx, raw, n - if n < 24 { 21 } else { 52 }, "qa-replace-copies")?,
            24 => check(panel(2., 2.), "exact linear spacing")?,
            25 => {
                // Fast input includes a real X key event as well as the
                // printable character and Enter before the next repaint.
                key(raw, Key::Num2, plain);
                raw.events.push(Event::Text("2".into()));
                key(raw, Key::X, plain);
                raw.events.push(Event::Text("x".into()));
                key(raw, Key::Enter, plain);
            }
            26 => check(self.app.selected.len() == 2, "submit 2x without a second Enter")?,
            27 | 31 => {
                check(panel(2., 2.) && panel(2., 4.), "linear array with revised step")?;
                if n == 27 {
                    check(self.app.selected.len() == 2, "select first and appended linear copies")?;
                }
            }
            28 | 58 => key(raw, Key::Z, ctrl),
            29 => check(panel(2., 2.) && !panel(2., 4.), "undo only array extension")?,
            30 | 60 => key(raw, Key::Y, ctrl),
            32 => key(raw, Key::Space, plain),
            33 => {}
            38 => key(raw, Key::ArrowUp, plain),
            39..=41 => self.pointer(raw, [0., 0., 0.], button(n - 39))?,
            42..=44 => self.pointer(raw, [2., 0., 0.], button(n - 42))?,
            46..=48 => self.pointer(raw, [0., 1., 0.], button(n - 46))?,
            49 => {
                check(panel(-1., 2.), "mouse placed quarter turn")?;
                raw.events.push(Event::Text("180°".into()));
            }
            55 => {
                check(panel(-3., -1.) && !panel(-1., 2.), "revised half turn")?;
                raw.events.push(Event::Text("2/".into()));
            }
            57 | 61 | 70 => {
                check(self.app.objects.len()==6 && panel(2.,2.) && panel(2.,4.)
                    && panel(-3.,-1.) && panel(-1.,2.), "linear and angular copies")?;
                if n == 57 {
                    check(self.app.selected.len() == 2, "select both copies of the divided angle")?;
                }
                if n==61 {
                    key(raw, Key::S, ctrl);
                }
                if n==70 && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
                    let file = std::path::PathBuf::from(dir).join("copy-values.png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(file)));
                }
            }
            59 => check(panel(-3., -1.) && !panel(-1., 2.), "undo divided angle")?,
            62 | 72 => {
                check(!self.app.dirty, "saved copy corrections")?;
                self.app.run(ctx, Action::CloseProject);
            }
            71 => {}
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn scale_values_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        suite: &str,
    ) -> Result<(), String> {
        let guide = suite == "guide-scale";
        let shared = guide || suite == "scale-instance";
        let name = if guide {
            "guide-scale.fm"
        } else if shared {
            "scale-instance.fm"
        } else {
            "scale-values.fm"
        };
        let path = self.path.with_file_name(name);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("{name} {n}");
        // Ctrl-pick an external guide before both scale gestures.
        let mut n = n;
        if guide {
            for start in [7, 30] {
                if (start..start + 3).contains(&n) {
                    self.pointer(
                        raw,
                        [-0.5, 0.25, 0.],
                        [None, Some(true), Some(false)][usize::from(n - start)],
                    )?;
                    if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                        *modifiers = ctrl;
                    }
                    raw.modifiers = ctrl;
                    return Ok(());
                }
                if n >= start + 3 {
                    n -= 3;
                }
            }
            if matches!(n, 7 | 30) {
                check(
                    self.app.selected_guides.len() == 1 && self.app.selected.len() == 1,
                    "selected one guide and one instance",
                )?;
            }
            if matches!(n, 13 | 15 | 17 | 36 | 42 | 46) {
                let rows = self.stored_guide_rows()?;
                check(
                    rows.len() == 1 && rows[0]["point"] == json!([-0.5, 0.25, 0.]),
                    "scale keeps guide fixed",
                )?;
            }
        }
        match n {
            0 | 24 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: name.into(),
                        bytes: fs::read(&path).map_err(|e| e.to_string())?,
                        path: Some(path),
                    },
                );
            }
            1 => {
                let mut steps = vec![
                    json!({"op":"rectangle","as":"panel","size":[4,3]}),
                    json!({"op":"make_component","target":{"ref":"panel"}}),
                ];
                if shared {
                    steps.push(json!({"op":"instance","target":{"ref":"panel"},"origin":[-5,0,0]}));
                }
                if guide {
                    steps.push(json!({"op":"add_guide","point":[-0.5,0.25,0]}));
                }
                self.app.replay_recipe(
                    ctx,
                    json!({"version":1,"action":"apply","unit":"m","steps":steps}),
                )?;
            }
            2 | 25 => key(raw, Key::Num1, ctrl),
            3 | 26 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4..=6 | 27..=29 => {
                let j = if n < 7 { 4 } else { 27 };
                self.pointer(
                    raw,
                    [1., 1., 0.],
                    [None, Some(true), Some(false)][usize::from(n - j)],
                )?;
            }
            7 | 30 => key(raw, Key::S, Modifiers::NONE),
            8..=10 | 31..=33 => {
                let (j, p) = if n < 11 {
                    (8, [4., 1.5, 0.])
                } else {
                    (31, [2., 3., 0.])
                };
                self.pointer(raw, p, [None, Some(true), Some(false)][usize::from(n - j)])?;
            }
            11 | 34 => {
                check(
                    matches!(self.app.gesture, crate::app::Gesture::Scale { .. }),
                    "armed scale",
                )?;
                raw.events
                    .push(Event::Text(if n == 11 { "2m" } else { "3m;150cm" }.into()));
            }
            37 => raw.events.push(Event::Text("2;3".into())),
            40 => raw.events.push(Event::Text("3m;150cm".into())),
            12 | 35 | 38 | 41 => key(raw, Key::Enter, Modifiers::NONE),
            13 | 15 | 17 | 19 | 20 | 36 | 39 | 42 | 44 | 46 => {
                let expected = match n {
                    15 => None,
                    39 => Some([1., 3., 1.]),
                    36 | 42 | 46 => Some([0.75, 0.5, 1.]),
                    _ => Some([0.5, 1., 1.]),
                };
                check(
                    self.app.objects.len() == 1 + usize::from(shared)
                        && self.app.objects[0].scale == expected,
                    "absolute size and history",
                )?;
                if shared {
                    let peer = &self.app.objects[1];
                    check(
                        peer.scale.is_none() && peer.bounds == Some([[-5., 0., 0.], [-1., 3., 0.]]),
                        "keep the other instance fixed",
                    )?;
                }
                if matches!(n, 13 | 36)
                    && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
                {
                    let file = std::path::PathBuf::from(dir)
                        .join(format!("{}-{n}.png", name.trim_end_matches(".fm")));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        file,
                    )));
                }
            }
            14 | 43 => key(raw, Key::Z, ctrl),
            16 | 45 => key(raw, Key::Y, ctrl),
            18 | 47 => key(raw, Key::S, ctrl),
            21 => key(raw, Key::Space, Modifiers::NONE),
            22 => {}
            23 | 48 => {
                check(!self.app.dirty, "saved scale")?;
                self.app.run(ctx, Action::CloseProject);
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn line_continue_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let path = self.path.with_file_name("line-continue.fm");
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("line-continue {n}");
        match n {
            0 | 29 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "line-continue.fm".into(),
                        bytes: fs::read(&path).map_err(|e| e.to_string())?,
                        path: Some(path),
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","size":[2,2]},
                    {"op":"rectangle","size":[0.5,0.5],"origin":[-2.,0.,0.]},
                    {"op":"rectangle","size":[0.5,0.5],"origin":[3.,3.,0.]}
                ]}),
            )?,
            2 | 30 => key(raw, Key::Num1, ctrl),
            3 | 31 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4 | 32 => key(raw, Key::L, Modifiers::NONE),
            5..=10 | 12..=14 | 33..=38 => {
                let (j, p) = match n {
                    5..=10 => (5, [[-1., 1., 0.], [0., 1., 0.]]),
                    12..=14 => (12, [[2., 1., 0.]; 2]),
                    _ => (33, [[1., 3., 0.], [1., 2., 0.]]),
                };
                let i = usize::from(n - j);
                self.pointer(raw, p[i / 3], [None, Some(true), Some(false)][i % 3])?;
            }
            11 | 15 | 18 | 20 | 22 | 24 | 39 | 43 | 45 | 47 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let protos = file["scene"]["protos"].as_array().ok_or("protos")?;
                check(protos.len() == 3, "continue on original owner")?;
                let edges = protos[0]["edges"].as_array().ok_or("edges")?;
                let faces = protos[0]["faces"].as_array().ok_or("faces")?;
                let expected = match n {
                    11 | 20 => (6, 1),
                    39 | 45 => (10, 2),
                    43 | 47 => (14, 4),
                    _ => (8, 2),
                };
                check((edges.len(), faces.len()) == expected, "weld and divide")?;
                if matches!(n, 18 | 22 | 24 | 39 | 43 | 45 | 47) {
                    check(
                        edges
                            .iter()
                            .flat_map(|e| [&e["a"], &e["b"]])
                            .any(|p| p[0] == 2. && p[1] == 1.5),
                        "corrected endpoint persists",
                    )?;
                }
                if matches!(n, 15 | 43) {
                    check(
                        matches!(self.app.gesture, crate::app::Gesture::Idle),
                        "end chain on division",
                    )?;
                }
                if matches!(n, 18 | 43)
                    && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
                {
                    let file = std::path::PathBuf::from(dir).join(format!("line-continue-{n}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        file,
                    )));
                }
            }
            16 => raw.events.push(Event::Text("2m;500mm;0".into())),
            17 | 42 => key(raw, Key::Enter, Modifiers::NONE),
            19 | 44 => key(raw, Key::Z, ctrl),
            21 | 46 => key(raw, Key::Y, ctrl),
            23 | 48 => key(raw, Key::S, ctrl),
            25 => key(raw, Key::Space, Modifiers::NONE),
            26 | 27 => {}
            28 | 49 => {
                check(!self.app.dirty, "saved line continuation")?;
                self.app.run(ctx, Action::CloseProject);
            }
            40 => self.pointer(raw, [1., 0.5, 0.], None)?,
            41 => raw.events.push(Event::Text("0;-2m;0".into())),
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn family_division_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let path = self.path.with_file_name("family-division.fm");
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("family-division {n}");
        match n {
            0 | 33 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "family-division.fm".into(),
                        bytes: fs::read(&path).map_err(|e| e.to_string())?,
                        path: Some(path),
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","as":"panel","size":[2,2]},
                    {"op":"make_component","target":{"ref":"panel"}},
                    {"op":"instance","target":{"ref":"panel"},"origin":[3,0,0]},
                    {"op":"rectangle","size":[1,1],"origin":[6,0,0]}
                ]}),
            )?,
            2 | 34 => key(raw, Key::Num1, ctrl),
            3 | 35 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4..=9 | 36..=41 => {
                let p = if n < 10 {
                    [3.5, 0.5, 0.]
                } else {
                    [0.5, 0.5, 0.]
                };
                self.pointer(
                    raw,
                    p,
                    [None, Some(true), Some(false)]
                        [usize::from(if n < 10 { n - 4 } else { n - 36 }) % 3],
                )?;
            }
            10 | 42 => {
                check(
                    self.app.edit_instances == Some(2),
                    "open component with two instances",
                )?;
                key(raw, Key::L, Modifiers::NONE);
            }
            11..=16 | 43..=48 => {
                let (j, points) = if n < 17 {
                    (11, [[4., 0., 0.], [4., 2., 0.]])
                } else {
                    (43, [[0., 1., 0.], [2., 1., 0.]])
                };
                let i = usize::from(n - j);
                self.pointer(raw, points[i / 3], [None, Some(true), Some(false)][i % 3])?;
            }
            17 | 20 | 23 | 25 | 27 | 29 | 49 | 52 | 54 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let groups = file["scene"]["groups"].as_array().ok_or("groups")?;
                let protos = file["scene"]["protos"].as_array().ok_or("protos")?;
                check(
                    groups.len() == 3
                        && protos.len() == 2
                        && groups[0]["proto"] == groups[1]["proto"]
                        && groups[1]["proto"] != groups[2]["proto"],
                    "shared panel with independent neighbor",
                )?;
                let panel = &protos[groups[0]["proto"].as_u64().ok_or("panel")? as usize];
                let edges = panel["edges"].as_array().ok_or("edges")?;
                let faces = panel["faces"].as_array().ok_or("faces")?;
                let counts = match n {
                    25 => (4, 1),
                    49 | 52 => (12, 4),
                    _ => (7, 2),
                };
                check(
                    (edges.len(), faces.len()) == counts,
                    "division across shared faces",
                )?;
                if n != 25 {
                    let x = match n {
                        17 => 1.,
                        20 => 1.5,
                        _ => 0.75,
                    };
                    check(
                        edges
                            .iter()
                            .flat_map(|e| [&e["a"], &e["b"]])
                            .any(|p| p[0] == x && p[1] == 2.),
                        "revised upper endpoint",
                    )?;
                }
                if n == 52 {
                    check(
                        edges
                            .iter()
                            .flat_map(|e| [&e["a"], &e["b"]])
                            .any(|p| p[0] == 2. && p[1] == 1.5),
                        "edited peer after reopen",
                    )?;
                }
                if matches!(n, 23 | 52)
                    && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
                {
                    let file =
                        std::path::PathBuf::from(dir).join(format!("family-division-{n}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        file,
                    )));
                }
            }
            18 => raw.events.push(Event::Text("500mm;2m;0".into())),
            21 => raw.events.push(Event::Text("-250mm;2m;0".into())),
            50 => raw.events.push(Event::Text("2m;500mm;0".into())),
            19 | 22 | 51 => key(raw, Key::Enter, Modifiers::NONE),
            24 | 53 => key(raw, Key::Z, ctrl),
            26 => key(raw, Key::Y, ctrl),
            28 | 55 => key(raw, Key::S, ctrl),
            30 => key(raw, Key::Space, Modifiers::NONE),
            31 => {}
            32 | 56 => {
                check(!self.app.dirty, "saved family division")?;
                self.app.run(ctx, Action::CloseProject);
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn trace_soft_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let cylinder = n >= 23;
        let name = if cylinder {
            "trace-soft-cylinder.fm"
        } else {
            "trace-soft-sheet.fm"
        };
        let path = self.path.with_file_name(name);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let phase = if cylinder { n - 23 } else { n };
        eprintln!("trace-soft {n}");
        match phase {
            0 | 19 => {
                if phase == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: name.into(),
                        bytes: fs::read(&path).map_err(|e| e.to_string())?,
                        path: Some(path),
                    },
                );
            }
            1 => {
                let steps = if cylinder {
                    json!([
                        {"op":"radial_profile","as":"ring","radius":1.,"sides":24,"smooth":true},
                        {"op":"extrude","target":{"ref":"ring"},"height":1.}
                    ])
                } else {
                    json!([{"op":"build_mesh","mesh":{
                        "points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0],[0,2,0],[1,2,0],[2,2,0]],
                        "edges":[[1,4],[7,4],[4,5],[3,4]],"soft":[0,1,2],
                        "faces":[[[0,1,4,3]],[[1,2,5,4]],[[3,4,7,6]],[[4,5,8,7]]]
                    }}])
                };
                self.app.replay_recipe(
                    ctx,
                    json!({"version":1,"action":"apply","unit":"m","steps":steps}),
                )?;
            }
            2 => self.app.edit(
                ctx,
                json!({"op":"modeling_aids","aids":{"show_hidden_geometry":true}}),
            ),
            3 | 20 => {
                self.app.run(
                    ctx,
                    Action::Standard(if cylinder && phase == 3 {
                        crate::viewport::CubeFace::Right
                    } else {
                        crate::viewport::CubeFace::Top
                    }),
                );
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4 => key(raw, Key::L, Modifiers::NONE),
            5..=10 => {
                let points = if cylinder {
                    [[1., 0., 0.], [1., 0., 1.]]
                } else {
                    [[1., 2., 0.], [1., 0., 0.]]
                };
                let i = usize::from(phase - 5);
                self.pointer(raw, points[i / 3], [None, Some(true), Some(false)][i % 3])?;
            }
            11 | 13 | 15 | 21 | 28 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let protos = file["scene"]["protos"].as_array().ok_or("protos")?;
                check(protos.len() == 1, "one traced owner")?;
                let edges = protos[0]["edges"].as_array().ok_or("edges")?;
                let faces = protos[0]["faces"].as_array().ok_or("faces")?;
                let soft = edges.iter().filter(|e| e["soft"] == true).count();
                let undo = phase == 13;
                if cylinder {
                    check(
                        edges.len() == 72
                            && faces.len() == 26
                            && soft == if undo { 24 } else { 23 },
                        "one hard seam",
                    )?;
                    check(
                        edges.iter().filter(|e| e["curve"].is_number()).count() == 48,
                        "two circular rims",
                    )?;
                    if phase == 28 {
                        check(
                            edges[48]["b"][2] == 1.5 && edges[48]["soft"] != true,
                            "retained hard seam on pull",
                        )?;
                    }
                } else {
                    check(
                        edges.len() == 12
                            && faces.len() == 4
                            && soft == if undo { 3 } else { 1 }
                            && edges[2]["soft"] == true,
                        "two complete intervals",
                    )?;
                }
                if phase == 11
                    && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
                {
                    let file = std::path::PathBuf::from(dir)
                        .join(name)
                        .with_extension("png");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        file,
                    )));
                }
            }
            12 => key(raw, Key::Z, ctrl),
            14 => key(raw, Key::Y, ctrl),
            16 | 29 => key(raw, Key::S, ctrl),
            17 => check(!self.app.dirty, "trace save")?,
            18 | 30 => {
                check(!self.app.dirty, "trace close")?;
                self.app.run(ctx, Action::CloseProject);
            }
            22 if !cylinder => self.app.run(ctx, Action::CloseProject),
            22 => key(raw, Key::P, Modifiers::NONE),
            23..=25 => self.pointer(
                raw,
                [0.2, 0.2, 1.],
                [None, Some(true), Some(false)][usize::from(phase - 23)],
            )?,
            26 => raw.events.push(Event::Text("+0.5m".into())),
            27 => key(raw, Key::Enter, Modifiers::NONE),
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn division_values_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let path = self.path.with_file_name("division-values.fm");
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("division-values {n}");
        match n {
            0 | 35 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "division-values.fm".into(),
                        bytes: fs::read(&path).map_err(|e| e.to_string())?,
                        path: Some(path),
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","size":[2,2]}
                ]}),
            )?,
            2 | 36 => key(raw, Key::Num1, ctrl),
            3 | 37 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4 | 13 | 39 => key(raw, Key::L, Modifiers::NONE),
            5..=10 | 14..=19 | 40..=45 => {
                let (start, points) = match n {
                    5..=10 => (5, [[0., 1., 0.], [2., 1., 0.]]),
                    14..=19 => (14, [[1., 0., 0.], [1., 2., 0.]]),
                    _ => (40, [[0.5, 0., 0.], [0.5, 2., 0.]]),
                };
                let i = usize::from(n - start);
                self.pointer(raw, points[i / 3], [None, Some(true), Some(false)][i % 3])?;
            }
            11 | 20 | 23 | 26 | 29 | 31 | 38 | 46 | 48 => {
                if n == 23 {
                    check(
                        self.app.error.take().is_some()
                            && self.app.value_invalid
                            && self.app.value_text == "600mm",
                        "interior endpoint refused",
                    )?;
                }
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let protos = file["scene"]["protos"].as_array().ok_or("protos")?;
                check(protos.len() == 1, "single divided sheet")?;
                let edges = protos[0]["edges"].as_array().ok_or("edges")?;
                let faces = protos[0]["faces"].as_array().ok_or("faces")?;
                let counts = match n {
                    11 | 31 => (7, 2),
                    26 => (10, 3),
                    46 => (17, 6),
                    _ => (12, 4),
                };
                check((edges.len(), faces.len()) == counts, "division counts")?;
                if matches!(n, 29 | 38 | 46 | 48) {
                    let joint = edges
                        .iter()
                        .flat_map(|e| [&e["a"], &e["b"]])
                        .filter(|p| {
                            p[0].as_f64().is_some_and(|x| (x - 1.25).abs() < 1e-5)
                                && p[1].as_f64().is_some_and(|y| (y - 1.).abs() < 1e-5)
                        })
                        .count();
                    check(joint == 4, "one shared crossing")?;
                }
                if matches!(n, 26 | 29 | 46)
                    && let Some(dir) = std::env::var_os("FORMO_QA_SCREENSHOTS")
                {
                    let file =
                        std::path::PathBuf::from(dir).join(format!("division-values-{n}.png"));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        file,
                    )));
                }
            }
            12 => key(raw, Key::Space, Modifiers::NONE),
            21 => raw.events.push(Event::Text("600mm".into())),
            24 => raw.events.push(Event::Text("1m".into())),
            27 => raw.events.push(Event::Text("500mm;2m;0".into())),
            22 | 25 | 28 => key(raw, Key::Enter, Modifiers::NONE),
            30 | 47 => key(raw, Key::Z, ctrl),
            32 => key(raw, Key::Y, ctrl),
            33 => key(raw, Key::S, ctrl),
            34 | 49 => {
                check(!self.app.dirty, "saved division")?;
                self.app.run(ctx, Action::CloseProject);
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn joined_line_values_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let path = self.path.with_file_name("joined-line-values.fm");
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("joined-line-values {n}");
        match n {
            0 | 31 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "joined-line-values.fm".into(),
                        bytes: fs::read(&path).map_err(|e| e.to_string())?,
                        path: Some(path),
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","size":[1,1]},
                    {"op":"rectangle","size":[1,1],"origin":[3,0,0]}
                ]}),
            )?,
            2 => key(raw, Key::Num1, ctrl),
            3 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4 => key(raw, Key::L, Modifiers::NONE),
            5..=16 => {
                let i = usize::from(n - 5);
                self.pointer(
                    raw,
                    [[2., 0., 0.], [1., 0., 0.], [2., 1., 0.], [2., 0., 0.]][i / 3],
                    [None, Some(true), Some(false)][i % 3],
                )?;
            }
            17 | 20 | 23 | 26 | 28 | 32 => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let file: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let protos = file["scene"]["protos"].as_array().ok_or("protos")?;
                check(
                    protos.len() == 2
                        && protos[1]["edges"].as_array().is_some_and(|e| e.len() == 4),
                    "keep adjacent rectangle",
                )?;
                let edges = protos[0]["edges"].as_array().ok_or("edges")?;
                let faces = protos[0]["faces"].as_array().ok_or("faces")?;
                check(
                    edges.len() == if n == 26 { 6 } else { 7 }
                        && faces.len() == if n == 20 || n == 26 { 1 } else { 2 },
                    "joined line and faces",
                )?;
                if n == 20 {
                    check(
                        edges.iter().flat_map(|e| [&e["a"], &e["b"]]).any(|p| {
                            p[0].as_f64().is_some_and(|x| (x - 2.).abs() < 1e-5)
                                && p[1].as_f64().is_some_and(|y| (y - 0.4).abs() < 1e-5)
                        }),
                        "shortened closing edge",
                    )?;
                }
            }
            18 => raw.events.push(Event::Text("600mm".into())),
            21 => raw.events.push(Event::Text("1m".into())),
            19 | 22 => key(raw, Key::Enter, Modifiers::NONE),
            24 => key(raw, Key::Z, ctrl),
            25 => {}
            27 => key(raw, Key::Y, ctrl),
            29 => key(raw, Key::S, ctrl),
            30 | 33 => {
                check(!self.app.dirty, "saved loop")?;
                self.app.run(ctx, Action::CloseProject);
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn drawing_values_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name("drawing-values.fm");
        let button = |n: u16| [None, Some(true), Some(false)][usize::from(n)];
        eprintln!("drawing-values {n} dirty={}", self.app.dirty);
        match n {
            0 | 20 | 43 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "drawing-values.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"build_mesh","mesh":{
                        "points":[[-3,-2,0],[3,-2,0],[-3,2,0],[3,2,0]],
                        "edges":[[0,1],[2,3]],"faces":[]
                    }}
                ]}),
            )?,
            2 | 21 => key(raw, Key::Num1, ctrl),
            3 | 22 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4 => key(raw, Key::R, Modifiers::NONE),
            5..=7 => self.pointer(raw, [-2., -0.5, 0.], button(n - 5))?,
            8..=10 => self.pointer(raw, [-1., 0.5, 0.], button(n - 8))?,
            11 => {
                check(
                    self.app.value_label().is_some_and(|(_, v)| v == "1.00 m × 1.00 m"),
                    "mouse rectangle dimensions before a typed correction",
                )?;
                raw.events.push(Event::Text("1200mm;800mm".into()));
            }
            13 => raw.events.push(Event::Text("1500mm;1m".into())),
            12 | 14 | 31 | 33 | 36 | 38 => key(raw, Key::Enter, Modifiers::NONE),
            15 | 39 => key(raw, Key::Z, ctrl),
            16 => check(
                self.app.objects.len() == 1,
                "one undo removes revised rectangle",
            )?,
            17 | 40 => key(raw, Key::Y, ctrl),
            18 | 41 => key(raw, Key::S, ctrl),
            19 | 42 | 45 => {
                check(!self.app.dirty, "saved drawings")?;
                self.app.run(ctx, Action::CloseProject);
            }
            23 => key(raw, Key::L, Modifiers::NONE),
            24..=26 => self.pointer(raw, [0., 0., 0.], button(n - 24))?,
            27..=29 => self.pointer(raw, [1., 0., 0.], button(n - 27))?,
            30 => raw.events.push(Event::Text("1500mm".into())),
            32 => raw.events.push(Event::Text("1250mm".into())),
            34 => {
                check(
                    self.app.value_label().is_some_and(|(_, v)| v == "1.25 m"),
                    "revised segment length before starting the next one",
                )?;
                self.pointer(raw, [1.25, 1., 0.], None)?;
            }
            35 => raw.events.push(Event::Text("750mm".into())),
            37 => raw.events.push(Event::Text("500mm".into())),
            44 => {
                check(self.app.objects.len() == 3, "reopened drawings")?;
                let file: serde_json::Value =
                    serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                let s = &file["scene"];
                let protos = s["protos"].as_array().ok_or("missing drawings")?;
                for (i, count, width, height) in [(1, 4, 1.5, 1.), (2, 2, 1.25, 0.5)] {
                    let edges = protos[i]["edges"].as_array().ok_or("drawing edges")?;
                    check(edges.len() == count, "revised edge count")?;
                    for (axis, span) in [(0, width), (1, height)] {
                        let (lo, hi) = edges
                            .iter()
                            .flat_map(|e| [&e["a"], &e["b"]])
                            .filter_map(|p| p[axis].as_f64())
                            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                                (lo.min(v), hi.max(v))
                            });
                        check((hi - lo - span).abs() < 1e-5, "revised drawing span")?;
                    }
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn profile_values_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name("profile-values.fm");
        let button = |n: u16| [None, Some(true), Some(false)][usize::from(n)];
        eprintln!("profile-values {n} dirty={}", self.app.dirty);
        match n {
            0 | 41 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "profile-values.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"build_mesh","mesh":{
                        "points":[[-3,-2,0],[3,-2,0],[-3,2,0],[3,2,0]],
                        "edges":[[0,1],[2,3]],"faces":[]
                    }}
                ]}),
            )?,
            2 | 42 => key(raw, Key::Num1, ctrl),
            3 | 43 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4 => key(raw, Key::C, Modifiers::NONE),
            5 | 23 | 45 => raw.events.push(Event::Text("7s".into())),
            6 | 14 | 16 | 18 | 24 | 30 | 32 | 34 | 46 | 54 | 56 | 58 | 67 => {
                key(raw, Key::Enter, Modifiers::NONE)
            }
            7..=9 => self.pointer(raw, [-1.5, 0., 0.], button(n - 7))?,
            10..=12 => self.pointer(raw, [-0.5, 0.04, 0.], button(n - 10))?,
            13 | 55 | 66 => {
                if n == 13 {
                    check(
                        self.app.value_label().is_some_and(|(_, v)| v == "1.00 m"),
                        "mouse radius remains available before changing the segment count",
                    )?;
                }
                raw.events.push(Event::Text("12s".into()));
            }
            15 => raw.events.push(Event::Text("800mm".into())),
            17 | 31 | 57 => raw.events.push(Event::Text("10s".into())),
            19 | 35 | 59 => key(raw, Key::Z, ctrl),
            20 | 36 | 60 => check(
                self.app.objects.len()
                    == match n {
                        20 => 1,
                        36 => 2,
                        _ => 3,
                    },
                "one undo removes the revised shape",
            )?,
            21 | 37 | 61 => key(raw, Key::Y, ctrl),
            22 => self.app.run(ctx, Action::Tool(crate::app::Tool::Polygon)),
            25..=27 => self.pointer(raw, [1.5, 0., 0.], button(n - 25))?,
            28 => self.pointer(raw, [2.5, 0.04, 0.], None)?,
            29 => raw.events.push(Event::Text("500mm".into())),
            33 => raw.events.push(Event::Text("750mm".into())),
            38 | 62 => key(raw, Key::S, ctrl),
            39 | 63 => {
                check(!self.app.dirty, "save revised profiles")?;
                let file: serde_json::Value =
                    serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                let s = &file["scene"];
                let protos = s["protos"].as_array().ok_or("missing profiles")?;
                check(protos.len() == if n == 39 { 3 } else { 4 }, "profile count")?;
                for (i, r) in [(1, 0.8), (2, 0.75)] {
                    let info = &s["groups"][i]["ext"]["formo.radial.v1"];
                    let edges = protos[i]["edges"].as_array().ok_or("profile edges")?;
                    check(
                        edges.len() == 10
                            && info["sides"] == 10
                            && info["radius"]
                                .as_f64()
                                .is_some_and(|x| (x - r).abs() < 1e-7)
                            && edges[0]["a"][0]
                                .as_f64()
                                .is_some_and(|x| (x - r).abs() < 1e-6),
                        "keep radius, sides and direction",
                    )?;
                }
                if n == 63 {
                    let arc = protos[3]["edges"].as_array().ok_or("missing arc")?;
                    check(
                        arc.len() == 10
                            && arc[4]["b"][1]
                                .as_f64()
                                .is_some_and(|x| (x - 0.2).abs() < 1e-5),
                        "resample the same bulge",
                    )?;
                }
            }
            40 | 69 => self.app.run(ctx, Action::CloseProject),
            44 => key(raw, Key::A, Modifiers::NONE),
            47..=49 => self.pointer(raw, [-0.7, 1.35, 0.], button(n - 47))?,
            50..=52 => self.pointer(raw, [0.7, 1.39, 0.], button(n - 50))?,
            53 => raw.events.push(Event::Text("+200mm".into())),
            64 => key(raw, Key::C, Modifiers::NONE),
            65 => check(
                self.app.tool == crate::app::Tool::Circle,
                "switch tools after undo and redo",
            )?,
            68 => check(
                !self.app.dirty,
                "segment default does not revise another tool",
            )?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn shape_axes_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        use crate::app::Gesture;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name("shape-axes.fm");
        let button = |n: u16| [None, Some(true), Some(false)][usize::from(n)];
        eprintln!("shape-axes {n} dirty={}", self.app.dirty);
        match n {
            0 | 29 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "shape-axes.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"build_mesh","mesh":{
                        "points":[[-3,-2,0],[3,-2,0],[-3,2,0],[3,2,0]],
                        "edges":[[0,1],[2,3]],"faces":[]
                    }}
                ]}),
            )?,
            2 | 30 => key(raw, Key::Num1, ctrl),
            3 | 31 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4 => key(raw, Key::C, Modifiers::NONE),
            5 | 14 => raw.events.push(Event::Text("7s".into())),
            6 | 15 | 21 | 34 => key(raw, Key::Enter, Modifiers::NONE),
            7..=9 => self.pointer(raw, [-1.5, 0., 0.], button(n - 7))?,
            10..=12 => self.pointer(raw, [-0.5, 0.04, 0.], button(n - 10))?,
            13 => self.app.run(ctx, Action::Tool(crate::app::Tool::Polygon)),
            16..=18 => self.pointer(raw, [1.5, 0., 0.], button(n - 16))?,
            19 => self.pointer(raw, [2.5, 0.04, 0.], None)?,
            20 => raw.events.push(Event::Text("750mm".into())),
            22 | 44 => key(raw, Key::Space, Modifiers::NONE),
            23 | 45 => key(raw, Key::Z, ctrl),
            24 | 46 => check(
                self.app.objects.len() == if n == 24 { 2 } else { 3 },
                "undo one planar shape",
            )?,
            25 | 47 => key(raw, Key::Y, ctrl),
            26 | 48 => key(raw, Key::S, ctrl),
            27 | 49 => {
                check(!self.app.dirty, "save snapped shapes")?;
                let file: serde_json::Value =
                    serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                let s = &file["scene"];
                let protos = s["protos"].as_array().ok_or("missing profiles")?;
                check(protos.len() == if n == 27 { 3 } else { 4 }, "shape count")?;
                for (i, x) in [(1, -0.5), (2, 2.25)] {
                    let tr = &s["groups"][i]["xform"];
                    let edges = protos[i]["edges"].as_array().ok_or("profile edges")?;
                    let aligned = edges.iter().any(|e| {
                        let v = &e["a"];
                        (0..3).all(|j| {
                            let mut world = tr[12 + j].as_f64().unwrap();
                            for k in 0..3 {
                                world += tr[k * 4 + j].as_f64().unwrap() * v[k].as_f64().unwrap();
                            }
                            (world - [x, 0., 0.][j]).abs() < 1e-5
                        })
                    });
                    check(edges.len() == 7 && aligned, "7 segments aligned to X")?;
                }
                if n == 49 {
                    let arc = protos[3]["edges"].as_array().ok_or("arc edges")?;
                    let near = |v: &serde_json::Value, x: f64| {
                        v.as_f64().is_some_and(|v| (v - x).abs() < 1e-5)
                    };
                    check(
                        arc.len() == 8
                            && near(&arc[3]["b"][1], 0.04)
                            && near(&arc[7]["b"][0], 1.4)
                            && near(&arc[7]["b"][1], 0.),
                        "retain the 40 mm bulge and level 1.4 m chord after reopening",
                    )?;
                }
            }
            28 | 50 => self.app.run(ctx, Action::CloseProject),
            32 => key(raw, Key::A, Modifiers::NONE),
            33 => raw.events.push(Event::Text("8s".into())),
            35..=37 => self.pointer(raw, [-0.7, 1.35, 0.], button(n - 35))?,
            38..=40 => self.pointer(raw, [0.7, 1.39, 0.], button(n - 38))?,
            41..=43 => {
                if n == 41 {
                    check(
                        matches!(self.app.gesture,Gesture::Sketch{second:Some(p),..} if (p[1]-1.35).abs()<1e-5),
                        "horizontal chord",
                    )?;
                }
                self.pointer(raw, [0., 1.39, 0.], button(n - 41))?;
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn tape_axes_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        use crate::app::Gesture;
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name("tape-axes.fm");
        let button = |n: u16| [None, Some(true), Some(false)][usize::from(n)];
        eprintln!("tape-axes {n} dirty={}", self.app.dirty);
        match n {
            0 | 31 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "tape-axes.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"build_mesh","mesh":{
                        "points":[[-3,-2,1],[3,-2,1],[-3,2,0],[3,2,0],[1,0.08,0],[1.6,0.08,0]],
                        "edges":[[0,1],[2,3],[4,5]],"faces":[]
                    }}
                ]}),
            )?,
            2 => self
                .app
                .edit(ctx, json!({"op":"appearance_set","style":{"axes":true}})),
            3 | 32 => key(raw, Key::Num1, ctrl),
            4 | 33 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            5 | 34 => key(raw, Key::T, Modifiers::NONE),
            6..=8 => self.pointer(raw, [-2., 0., 0.], button(n - 6))?,
            9..=11 => self.pointer(raw, [2., 0.16, 0.], button(n - 9))?,
            12 => {
                check(
                    matches!(self.app.gesture,Gesture::Measure{end:Some(p),..} if p[1].abs()<1e-5 && (p[0]-2.).abs()<1e-5),
                    "measured horizontal 4 m",
                )?;
                raw.modifiers = Modifiers::CTRL;
            }
            13 | 37 | 58 => raw.modifiers = Modifiers::NONE,
            14..=16 => self.pointer(raw, [2., 0.015, 0.], button(n - 14))?,
            17 => {
                check(
                    matches!(self.app.gesture,Gesture::TapeGuide{start,..} if start[1]==0.),
                    "guide starts on visible X",
                )?;
                self.pointer(raw, [2., 0.7, 0.], None)?;
            }
            18 => {
                check(
                    self.app.value_label().is_some_and(|(_, v)| v == "0.70 m"),
                    "preview perpendicular guide distance before typed offset",
                )?;
                raw.events.push(Event::Text("350mm".into()));
            }
            19 | 42 => key(raw, Key::Enter, Modifiers::NONE),
            20..=22 => self.pointer(raw, [-0.015, 1., 0.], button(n - 20))?,
            23..=25 => self.pointer(raw, [-0.7, 1., 0.], button(n - 23))?,
            26 | 51 => key(raw, Key::Z, ctrl),
            27 | 52 => key(raw, Key::Y, ctrl),
            28 | 53 => key(raw, Key::S, ctrl),
            29 | 54 => {
                check(!self.app.dirty, "save axis guides")?;
                let file: serde_json::Value =
                    serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                let s = &file["scene"];
                let guides = s["guides"].as_array().ok_or("missing guides")?;
                let close = |x: &serde_json::Value, v: f64| {
                    x.as_f64().is_some_and(|x| (x - v).abs() < 1e-5)
                };
                check(guides.len() == if n == 29 { 2 } else { 3 }, "guide count")?;
                check(
                    guides[0]["direction"] == json!([1., 0., 0.])
                        && close(&guides[0]["point"][1], 0.35),
                    "parallel to X at 350 mm",
                )?;
                check(
                    guides[1]["direction"] == json!([0., 1., 0.])
                        && close(&guides[1]["point"][0], -0.7),
                    "parallel to Y at -700 mm",
                )?;
                if n == 54 {
                    check(
                        close(&guides[2]["origin"][1], 0.08)
                            && close(&guides[2]["point"][1], 0.38)
                            && close(&guides[2]["point"][0], 1.),
                        "guide point displaced 300 mm",
                    )?;
                    let line = &s["protos"][1]["edges"][0];
                    check(
                        close(&s["groups"][1]["xform"][13], 0.)
                            && close(&line["b"][1], -1.)
                            && close(&line["b"][0], 0.),
                        "start a 1m line on X after reopening",
                    )?;
                }
            }
            30 | 85 => self.app.run(ctx, Action::CloseProject),
            35 => self.pointer(raw, [1., 0.08, 0.], None)?,
            36 | 57 => raw.modifiers = Modifiers::CTRL,
            38..=39 => self.pointer(raw, [1., 0.08, 0.], button(n - 37))?,
            55 => key(raw, Key::T, Modifiers::NONE),
            56 => self.pointer(raw, [-0.7, 1., 0.], None)?,
            59 => {
                check(
                    matches!(self.app.gesture,Gesture::TapeGuide{start,..} if (start[0]+0.7).abs()<1e-5),
                    "hover over reopened guide starts preview",
                )?;
                self.pointer(raw, [-1., 1., 0.], None)?;
            }
            60 => key(raw, Key::Escape, Modifiers::NONE),
            61 => {
                check(
                    !self.app.dirty && matches!(self.app.gesture, Gesture::Idle),
                    "cancel leaves project clean",
                )?;
                key(raw, Key::H, Modifiers::SHIFT);
            }
            62..=64 => self.pointer(raw, [-2., 0., 0.], button(n - 62))?,
            65..=67 => self.pointer(raw, [2., 0.16, 0.], button(n - 65))?,
            68..=70 => self.pointer(raw, [-2., 1.5, 0.], button(n - 68))?,
            71 => check(
                self.app.tool_hint(false).contains("90.0°") && !self.app.dirty,
                "protractor reads 90 degrees without writing",
            )?,
            72 => key(raw, Key::Space, Modifiers::NONE),
            73 => key(raw, Key::T, Modifiers::NONE),
            74 => self.pointer(raw, [0., -2., 1.], None)?,
            75 => raw.modifiers = Modifiers::CTRL,
            76 => raw.modifiers = Modifiers::NONE,
            77 => {
                check(
                    matches!(self.app.gesture,Gesture::TapeGuide{start,..} if start[2]==1.),
                    "start on raised edge",
                )?;
                self.pointer(raw, [0.4, -1.5, 1.], None)?;
            }
            78 => raw.events.push(Event::Text("500mm".into())),
            79 => key(raw, Key::Enter, Modifiers::NONE),
            80 => key(raw, Key::Z, ctrl),
            81 => key(raw, Key::Y, ctrl),
            82 => key(raw, Key::Space, Modifiers::NONE),
            83 => key(raw, Key::S, ctrl),
            84 => {
                check(!self.app.dirty, "save raised guide")?;
                let file: serde_json::Value =
                    serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                let guides = file["scene"]["guides"]
                    .as_array()
                    .ok_or("missing raised guide")?;
                check(
                    guides.len() == 4
                        && guides[3]["direction"] == json!([1., 0., 0.])
                        && guides[3]["point"][2] == 1.
                        && guides[3]["point"][1]
                            .as_f64()
                            .is_some_and(|y| (y + 1.5).abs() < 1e-5),
                    "500mm parallel offset at original height",
                )?;
            }
            40 => self.pointer(raw, [1.02, 1., 0.], None)?,
            41 => raw.events.push(Event::Text("300mm".into())),
            43 => key(raw, Key::L, Modifiers::NONE),
            44..=46 => self.pointer(raw, [2.5, 0.015, 0.], button(n - 44))?,
            47..=49 => self.pointer(raw, [2.5, -1., 0.], button(n - 47))?,
            50 => key(raw, Key::Escape, Modifiers::NONE),
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn move_axes_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name("move-axes.fm");
        let button = |n: u16| [None, Some(true), Some(false)][usize::from(n)];
        eprintln!("move-axes {n} dirty={}", self.app.dirty);
        match n {
            0 | 23 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "move-axes.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"build_mesh","mesh":{
                        "points":[[-1,0,0],[1,0,0],[-5,-4,-2],[5,-4,-2],[-5,4,4],[5,4,4],[0.13,2,2],[1,2,2]],
                        "edges":[[0,1],[2,3],[4,5],[6,7]],"faces":[]
                    }}
                ]}),
            )?,
            2 | 24 => key(raw, Key::Num2, ctrl),
            3 | 25 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4 | 26 => key(raw, Key::Space, Modifiers::NONE),
            5..=7 => self.pointer(raw, [0.; 3], button(n - 5))?,
            8 | 27 => key(raw, Key::M, Modifiers::NONE),
            9 => raw.modifiers = Modifiers::CTRL,
            10 => raw.modifiers = Modifiers::NONE,
            11..=13 => self.pointer(raw, [0.17, 0., 0.8], button(n - 11))?,
            14 => raw.events.push(Event::Text("3x".into())),
            15 => key(raw, Key::Enter, Modifiers::NONE),
            16 | 32 => key(raw, Key::Z, ctrl),
            17 | 33 => key(raw, Key::Y, ctrl),
            18 | 34 => key(raw, Key::Space, Modifiers::NONE),
            19 | 35 => key(raw, Key::S, ctrl),
            20 | 36 => {
                check(!self.app.dirty, "save elevated wire array")?;
                let file: serde_json::Value =
                    serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                let scene = &file["scene"];
                let mut levels = Vec::new();
                for g in scene["groups"].as_array().ok_or("wire groups")? {
                    let index = g["proto"].as_u64().ok_or("wire definition")? as usize;
                    let m = &g["xform"];
                    for e in scene["protos"][index]["edges"].as_array().ok_or("wire edges")? {
                        let world = |p: &str, i: usize| {
                            e[p][i].as_f64().unwrap_or(f64::NAN) + m[12 + i].as_f64().unwrap_or(f64::NAN)
                        };
                        if (world("a", 0) + 1.).abs() < 1e-5 && (world("b", 0) - 1.).abs() < 1e-5 {
                            check(
                                world("a", 1) == 0. && world("b", 1) == 0. && world("a", 2) == world("b", 2),
                                "no sideways drift",
                            )?;
                            levels.push(world("a", 2));
                        }
                    }
                }
                levels.sort_by(f64::total_cmp);
                let expected = [if n == 20 { 0. } else { -0.75 }, 0.8, 1.6, 2.4];
                check(
                    levels.len() == 4 && levels.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-5),
                    &format!("expected elevated array, got {levels:?}"),
                )?;
            }
            21 | 37 => self.app.run(ctx, Action::CloseProject),
            22 => {}
            28 => self.pointer(raw, [0.; 3], None)?,
            29 => self.pointer(raw, [0.; 3], Some(true))?,
            30 => self.pointer(raw, [0.15, 0., -0.75], None)?,
            31 => self.pointer(raw, [0.15, 0., -0.75], Some(false))?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn line_align_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name("line-align.fm");
        let button = |n: u16| [None, Some(true), Some(false)][usize::from(n)];
        eprintln!("line-align {n} dirty={}", self.app.dirty);
        match n {
            0 | 28 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "line-align.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"build_mesh","mesh":{
                        "points":[[-4,0,1],[-2,0,1],[-2,0,3],[-4,0,3],[0,2,0],[4,2,0],[4,2,3],[0,2,3],[-1.5,2,0.6],[-0.5,2,0.6]],
                        "edges":[[8,9]],"faces":[[[0,1,2,3]],[[4,5,6,7]]]
                    }}
                ]}),
            )?,
            2 | 29 => key(raw, Key::Num2, ctrl),
            3 | 30 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4 => key(raw, Key::R, Modifiers::NONE),
            5..=16 => self.pointer(raw, [-2., 0., 1.], None)?,
            17..=19 => self.pointer(raw, [1., 2., 1.04], button(n - 17))?,
            20..=22 => self.pointer(raw, [2.5, 2., 2.4], button(n - 20))?,
            23 | 50 | 71 | 90 => key(raw, Key::Escape, Modifiers::NONE),
            24 | 91 => key(raw, Key::Z, ctrl),
            25 | 92 => key(raw, Key::Y, ctrl),
            26 | 93 => key(raw, Key::S, ctrl),
            27 | 94 => {
                check(!self.app.dirty, "save aligned rectangles and lines")?;
                let file: serde_json::Value = serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                let protos = &file["scene"]["protos"];
                let edges = protos[0]["edges"].as_array().ok_or("no mesh")?;
                let at = |p: &serde_json::Value, x: f64, z: f64| {
                    (p[0].as_f64().unwrap_or(f64::NAN) - x).abs() < 1e-5 && (p[2].as_f64().unwrap_or(f64::NAN) - z).abs() < 1e-5
                };
                check(
                    edges.iter().any(|e| at(&e["a"], 1., 1.) || at(&e["b"], 1., 1.)),
                    "window aligned from another wall",
                )?;
                if n == 94 {
                    check(
                        edges.iter().filter(|e| at(&e["a"], 0., 0.6) || at(&e["b"], 0., 0.6)).count() == 3,
                        "edge alignment splits the target once",
                    )?;
                    for (i, x, z) in [(1usize, -3., 0.25), (2, -3.5, 0.6)] {
                        let m = &file["scene"]["groups"][i]["xform"];
                        check(
                            (m[12].as_f64().ok_or("missing X")? - x).abs() < 1e-5 && (m[14].as_f64().ok_or("missing height")? - z).abs() < 1e-5,
                            "arrow leaves first point free, Shift holds reference height",
                        )?;
                    }
                }
                self.app.run(ctx, Action::CloseProject);
            }
            31 | 51 => key(raw, Key::L, Modifiers::NONE),
            72 => key(raw, Key::Escape, Modifiers::NONE),
            32..=43 | 52..=63 | 73..=84 => self.pointer(raw, [-0.5, 2., 0.6], None)?,
            44..=46 => self.pointer(raw, [0., 2., 0.64], button(n - 44))?,
            47..=49 => self.pointer(raw, [-0.5, 2., 0.2], button(n - 47))?,
            64 => key(raw, Key::ArrowRight, Modifiers::NONE),
            65..=67 => self.pointer(raw, [-3., 2., 0.25], button(n - 65))?,
            68..=70 => self.pointer(raw, [-2.5, 2., 0.15], button(n - 68))?,
            85 => self.pointer(raw, [-3.5, 2., 0.64], None)?,
            86 => {
                let pos = self.app.viewport.replay_position([-3.5, 2., 0.25]).ok_or("shift before anchor")?;
                raw.modifiers = Modifiers::SHIFT;
                raw.events.push(Event::PointerMoved(pos));
                for pressed in [true, false] {
                    raw.events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::SHIFT,
                    });
                }
            }
            87..=89 => {
                raw.modifiers = Modifiers::NONE;
                self.pointer(raw, [-3.5, 2., 0.15], button(n - 87))?;
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn line_points_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name("line-points.fm");
        let button = |n: u16| [None, Some(true), Some(false)][usize::from(n)];
        eprintln!("line-points {n} dirty={}", self.app.dirty);
        match n {
            0 | 16 => {
                if n == 0 {
                    fs::File::create_new(&path).and_then(|mut f| f.write_all(&Document::default().export_fm())).map_err(|e| e.to_string())?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "line-points.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"build_mesh","mesh":{
                        "points":[[-2,-1,0],[0,0,0],[2,0,0],[2,3,0],[-4,-3,0],[4,-3,0],[0.5,3,0],[1.5,3,0],[2.5,-2.5,1.75],[3.5,-2.5,0.75],[3.5,-1.5,0.25],[2.5,-1.5,1.25]],
                        "edges":[[0,1],[2,3],[4,5],[6,7]],"faces":[[[8,9,10,11]]]
                    }}
                ]}),
            )?,
            2 | 17 => key(raw, Key::Num1, ctrl),
            3 | 18 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4 | 19 => key(raw, Key::L, Modifiers::NONE),
            5..=7 => self.pointer(raw, [0.; 3], button(n - 5))?,
            8..=10 => self.pointer(raw, [2.03, 1.04, 0.], button(n - 8))?,
            11 | 50 | 59 => key(raw, Key::Escape, Modifiers::NONE),
            12 | 60 => key(raw, Key::Z, ctrl),
            13 | 61 => key(raw, Key::Y, ctrl),
            14 | 62 => key(raw, Key::S, ctrl),
            15 | 63 => {
                check(!self.app.dirty, "save reference points")?;
                let file: serde_json::Value = serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                let protos = &file["scene"]["protos"];
                let edges = protos[0]["edges"].as_array().ok_or("missing connected wire")?;
                let at = json!([2., 1., 0.]);
                check(edges.iter().filter(|e| e["a"] == at || e["b"] == at).count() == 3, "shared point at extension crossing")?;
                if n == 63 {
                    let start = file["scene"]["groups"][1]["xform"][13].as_f64().ok_or("missing start")?;
                    check((start - 1.).abs() < 1e-5, "first point aligned to the earlier crossing")?;
                    let normal = &protos[2]["edges"][0]["b"];
                    let [Some(dx), Some(dy), Some(dz)] = [0usize, 1, 2].map(|i| normal[i].as_f64()) else {
                        return Err("missing normal".into());
                    };
                    check(dx > 1.4 && (dx - dz).abs() < 1e-5 && (dx - 2. * dy).abs() < 1e-5, "normal to a sloping face")?;
                    let edge = &protos[1]["edges"][0];
                    let x = edge["b"][0].as_f64().ok_or("missing x")?;
                    let y = edge["b"][1].as_f64().ok_or("missing y")?;
                    check((x - 2.024).abs() < 1e-5 && (x - 2. * y).abs() < 1e-5, "held midpoint determines line direction")?;
                }
                self.app.run(ctx, Action::CloseProject);
            }
            20..=31 => self.pointer(raw, [2., 1., 0.], None)?,
            32..=34 => self.pointer(raw, [-3., 1.05, 0.], button(n - 32))?,
            35..=46 => self.pointer(raw, [1., 3., 0.], None)?,
            47..=49 => self.pointer(raw, [-1., 2.06, 0.], button(n - 47))?,
            51 => key(raw, Key::L, Modifiers::NONE),
            52..=54 => self.pointer(raw, [-1., -2., 0.], button(n - 52))?,
            55 => self.pointer(raw, [3., -2., 1.], None)?,
            56..=58 => self.pointer(raw, [0.5, -1.22, 0.], button(n - 56))?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn line_lock_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name("line-lock.fm");
        let button = |n: u16| [None, Some(true), Some(false)][usize::from(n)];
        eprintln!("line-lock {n} dirty={}", self.app.dirty);
        match n {
            0 | 23 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "line-lock.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"build_mesh","mesh":{
                        "points":[[-5,-4,0],[5,-4,0],[-5,4,0],[5,4,0],[-4,-1,0],[-2,1,0]],
                        "edges":[[0,1],[2,3],[4,5]],"faces":[]
                    }}
                ]}),
            )?,
            2 | 24 => {
                if n == 24 {
                    self.app.read_view_home(json!({"layout":"two"}));
                }
                key(raw, Key::Num1, ctrl);
            }
            3 | 25 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4 | 26 => key(raw, Key::L, Modifiers::NONE),
            5..=7 => self.pointer(raw, [0.; 3], button(n - 5))?,
            8 => self.pointer(raw, [-3., 0., 0.], None)?,
            9 | 13 => key(raw, Key::ArrowDown, Modifiers::NONE),
            10..=12 => self.pointer(raw, [2., 0.5, 0.], button(n - 10))?,
            14..=16 => self.pointer(raw, [3.25, 0.25, 0.], button(n - 14))?,
            17 | 18 | 33 => key(raw, Key::Escape, Modifiers::NONE),
            19 | 34 => key(raw, Key::Z, ctrl),
            20 | 35 => key(raw, Key::Y, ctrl),
            21 | 49 => key(raw, Key::S, ctrl),
            27 => raw.events.push(Event::PointerGone),
            28 => {
                // Enter and click a pane in one frame. Its paint order changes.
                self.pointer(raw, [0., -2., 0.], Some(true))?;
                self.pointer(raw, [0., -2., 0.], Some(false))?;
            }
            29 => check(
                self.app.has_multiple_views() && self.app.gesture.drawing_line(),
                "first click in reordered panes",
            )?,
            30 => self.pointer(raw, [2., -1.94, 0.], None)?,
            31 => {
                // Press and release in the same frame so Shift is still held
                // when the actual release coordinate is sampled.
                let pos = self
                    .app
                    .viewport
                    .replay_position([2., -1., 0.])
                    .ok_or("Shift line")?;
                raw.modifiers = Modifiers::SHIFT;
                raw.events.push(Event::PointerMoved(pos));
                for pressed in [true, false] {
                    raw.events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::SHIFT,
                    });
                }
            }
            32 => raw.modifiers = Modifiers::NONE,
            36 => key(raw, Key::L, Modifiers::NONE),
            37..=39 => self.pointer(raw, [0., 2.5, 0.], button(n - 37))?,
            40 => self.pointer(raw, [3., 2.56, 0.], None)?,
            41 => {
                raw.modifiers = Modifiers::SHIFT;
                self.pointer(raw, [3., 1.5, 0.], None)?;
            }
            42..=46 => {
                raw.modifiers = Modifiers::SHIFT;
                let part = ["2", "0", "0", "0", "mm"][usize::from(n - 42)];
                raw.events.push(Event::Text(part.into()));
            }
            47 => key(raw, Key::Enter, Modifiers::SHIFT),
            48 => key(raw, Key::Escape, Modifiers::NONE),
            22 | 50 => {
                check(!self.app.dirty, "save line locks")?;
                let file: serde_json::Value =
                    serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                let protos = &file["scene"]["protos"];
                let end =
                    |i: usize, j: usize| protos[1]["edges"][i]["b"][j].as_f64().unwrap_or(f64::NAN);
                check(
                    (end(0, 0) - 1.25).abs() < 1e-5 && (end(0, 1) - 1.25).abs() < 1e-5,
                    "parallel lock",
                )?;
                check(
                    (end(1, 0) - 2.75).abs() < 1e-5 && (end(1, 1) + 0.25).abs() < 1e-5,
                    "perpendicular lock",
                )?;
                if n == 50 {
                    let typed = &protos[3]["edges"][0];
                    check(
                        typed["a"][1] == typed["b"][1]
                            && (typed["b"][0].as_f64().unwrap_or(f64::NAN) - 2.).abs() < 1e-5,
                        "Shift while entering a length",
                    )?;
                    let edge = &protos[2]["edges"][0];
                    let y = file["scene"]["groups"][2]["xform"][13]
                        .as_f64()
                        .ok_or("missing line placement")?;
                    check(
                        file["scene"]["views"]["layout"] == "two"
                            && (y + 2.).abs() < 1e-6
                            && edge["a"][1] == edge["b"][1]
                            && (edge["b"][0].as_f64().unwrap_or(f64::NAN) - 2.).abs() < 1e-5,
                        "held inference after reopen",
                    )?;
                }
                self.app.run(ctx, Action::CloseProject);
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn line_inference_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        use crate::viewport::LineInference::{All, Off, Relative};
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name("line-inference.fm");
        let button = |n: u16| [None, Some(true), Some(false)][usize::from(n)];
        eprintln!("line-inference {n} dirty={}", self.app.dirty);
        match n {
            0 | 21 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "line-inference.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"build_mesh","mesh":{
                        "points":[[-5,-4,0],[5,-4,0],[-5,4,0],[5,4,0],[-4,-1,0],[-2,1,0]],
                        "edges":[[0,1],[2,3],[4,5]],"faces":[]
                    }}
                ]}),
            )?,
            2 | 22 => key(raw, Key::Num1, ctrl),
            3 | 23 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4 | 24 => key(raw, Key::L, Modifiers::NONE),
            5..=7 => self.pointer(raw, [0.; 3], button(n - 5))?,
            8..=10 => self.pointer(raw, [3., 0.09, 0.], button(n - 8))?,
            11 | 28 | 30 | 36 => raw.modifiers = Modifiers::ALT,
            12 | 29 | 31 | 37 => raw.modifiers = Modifiers::NONE,
            13..=15 => {
                check(
                    self.app.line_inference == Off,
                    "Alt disables linear inference",
                )?;
                self.pointer(raw, [3.08, 2.5, 0.], button(n - 13))?;
            }
            16 | 38 => {
                if n == 38 {
                    check(self.app.line_inference == All, "Alt restores axes")?;
                }
                key(raw, Key::Escape, Modifiers::NONE);
            }
            17 | 39 => key(raw, Key::Z, ctrl),
            18 | 40 => key(raw, Key::Y, ctrl),
            19 | 41 => key(raw, Key::S, ctrl),
            25..=27 => self.pointer(raw, [0.; 3], button(n - 25))?,
            32 => {
                check(
                    self.app.line_inference == Relative,
                    "Alt enables relative inference",
                )?;
                self.pointer(raw, [-3., 0., 0.], None)?;
            }
            33..=35 => self.pointer(raw, [2., -2.06, 0.], button(n - 33))?,
            20 | 42 => {
                check(!self.app.dirty, "save line inference")?;
                let file: serde_json::Value =
                    serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                let edges = file["scene"]["protos"][1]["edges"]
                    .as_array()
                    .ok_or("missing chain")?;
                let end = |i: usize, j: usize| {
                    edges
                        .get(i)
                        .and_then(|e| e["b"][j].as_f64())
                        .unwrap_or(f64::NAN)
                };
                check(
                    edges.len() == if n == 20 { 2 } else { 3 }
                        && end(0, 1) == 0.
                        && (end(0, 0) - 3.).abs() < 1e-5
                        && (end(1, 0) - 3.08).abs() < 1e-5
                        && (end(1, 1) - 2.5).abs() < 1e-5,
                    "aligned and free segments",
                )?;
                if n == 42 {
                    check(
                        (end(2, 0) - 2.03).abs() < 1e-5 && end(2, 0) == -end(2, 1),
                        "perpendicular after reopening",
                    )?;
                }

                self.app.run(ctx, Action::CloseProject);
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn crossing_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name("crossing.fm");
        let button = |n: u16| [None, Some(true), Some(false)][usize::from(n)];
        eprintln!("crossing {n} dirty={}", self.app.dirty);
        match n {
            0 | 18 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "crossing.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"build_mesh","mesh":{
                        "points":[[-1,1,0],[4,1,0],[1,-1,0],[1,5,0]],
                        "edges":[[0,1],[2,3]],"faces":[]
                    }},
                    {"op":"add_guide","point":[2.5,-4,0],"parallel_to":[[0,0,0],[0,1,0]]},
                    {"op":"add_guide","point":[7,2.5,0],"parallel_to":[[0,0,0],[1,0,0]]}
                ]}),
            )?,
            2 | 19 => key(raw, Key::Num1, ctrl),
            3 | 20 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4 | 21 => key(raw, Key::X, Modifiers::NONE),
            // Neither raw point lies on a line. Aim from opposite sides.
            5..=7 => self.pointer(raw, [1.012, 1.006, 0.], button(n - 5))?,
            8..=10 => self.pointer(raw, [2., 3., 0.], button(n - 8))?,
            11 | 28 => key(raw, Key::A, ctrl),
            12 | 29 => raw
                .events
                .push(Event::Text(if n == 12 { "Joint" } else { "East" }.into())),
            13 | 30 => key(raw, Key::Enter, ctrl),
            14 => key(raw, Key::Z, ctrl),
            15 => key(raw, Key::Y, ctrl),
            16 | 47 => key(raw, Key::S, ctrl),
            17 | 48 => {
                check(!self.app.dirty, "save crossing")?;
                let file: serde_json::Value =
                    serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                let rows = &file["scene"]["text_labels"];
                check(
                    rows[0]["text"] == "Joint" && rows[0]["anchor"] == json!([1., 1., 0.]),
                    "leader at crossing",
                )?;
                if n == 48 {
                    let d = &file["scene"]["dimensions"][1];
                    check(
                        d["a"] == json!([2.5, 2.5, 0.]) && d["b"] == json!([1., 2.5, 0.]),
                        "two guides and guide-edge crossing",
                    )?;
                    check(
                        rows[1]["text"] == "East" && rows[1]["offset"][1] == 0.,
                        "leader axis magnet",
                    )?;
                    check(
                        file["scene"]["dimensions"][0]["b"] == rows[0]["anchor"],
                        "fixed endpoint matches crossing",
                    )?;
                }
                self.app.run(ctx, Action::CloseProject);
            }
            22..=24 => self.pointer(raw, [0., 3.5, 0.], button(n - 22))?,
            25..=27 => self.pointer(raw, [3., 3.59, 0.], button(n - 25))?,
            31 => key(raw, Key::D, Modifiers::NONE),
            32 | 39 => {
                let pos = self
                    .app
                    .viewport
                    .replay_position(if n == 32 {
                        [3., 2., 0.]
                    } else {
                        [2.506, 2.512, 0.]
                    })
                    .ok_or("fixed point")?;
                raw.modifiers = Modifiers::ALT;
                raw.events.push(Event::PointerMoved(pos));
                for pressed in [true, false] {
                    raw.events.push(Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Modifiers::ALT,
                    });
                }
            }
            33..=35 => self.pointer(raw, [0.994, 0.988, 0.], button(n - 33))?,
            36..=38 => self.pointer(raw, [2., 3.4, 0.], button(n - 36))?,
            40..=42 => self.pointer(raw, [1.006, 2.512, 0.], button(n - 40))?,
            43..=45 => self.pointer(raw, [1.75, 3.7, 0.], button(n - 43))?,
            46 => key(raw, Key::Escape, Modifiers::NONE),
            49 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "crossing seed unchanged",
            )?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn dimension_pull_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name("dimension-pull.fm");
        let edge = [1., 0.75, 0.];
        let first = [2., 6., 0.];
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        let label = self.app.annotations.first_dimension_label();
        eprintln!(
            "dimension-pull {n} label={label:?} dirty={}",
            self.app.dirty
        );
        match n {
            0 | 25 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "dimension-pull.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"build_mesh","mesh":{"points":[[0,0,0],[4,3,0],[-5,-3,0],[9,-3,0],[-5,8,0],[9,8,0],[4,-1,1],[6,-2,1]],
                    "edges":[[0,1],[2,3],[4,5],[6,7]],"faces":[]}}
                ]}),
            )?,
            2 | 26 => key(raw, Key::Num1, ctrl),
            3 | 27 => {
                self.app.run(ctx, Action::Parallel);
                self.app.run(ctx, Action::FitModel);
            }
            4 | 28 => key(raw, Key::D, Modifiers::NONE),
            5..=7 => self.pointer(raw, edge, button(n - 5))?,
            8..=10 => self.pointer(raw, first, button(n - 8))?,
            11 => {
                check(label == Some("4.00 m"), "projected X label")?;
                key(raw, Key::Space, Modifiers::NONE);
            }
            12..=14 => self.pointer(raw, first, button(n - 12))?,
            15 => {
                check(self.app.annotations.selected_dimensions == [0], "pick projected dimension")?;
                key(raw, Key::M, Modifiers::NONE);
            }
            16..=17 => self.pointer(raw, first, button(n - 16))?,
            18..=19 => self.pointer(raw, [2., 6.5, 0.], if n == 18 { None } else { Some(false) })?,
            20 => key(raw, Key::Space, Modifiers::NONE),
            21 => key(raw, Key::Z, ctrl),
            22 => key(raw, Key::Y, ctrl),
            23 | 56 => key(raw, Key::S, ctrl),
            24 | 57 => {
                check(!self.app.dirty, "save projected dimension")?;
                let file: serde_json::Value = serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                let rows = &file["scene"]["dimensions"];
                check(
                    rows[0]["axis"] == "x" && rows[0]["offset"][1].as_f64().is_some_and(|y| (y - 6.5).abs() < 0.0001),
                    "slide measured line by 0.5 m",
                )?;
                if n == 57 {
                    check(rows[1]["axis"] == "y" && rows[2]["axis"] == "x", "arrow and Shift placement")?;
                    check(rows[3]["b"] == json!([4., -1., 0.]) && rows[3]["anchors"]["b"].is_null(), "frontal fixed point")?;
                    check(
                        rows[4]["b"][1] == 0. && rows[4]["b"][0].as_f64().is_some_and(|x| (x - 3.).abs() < 0.0001),
                        "fixed axis magnet",
                    )?;
                }
                self.app.run(ctx, Action::CloseProject);
            }
            29..=31 => self.pointer(raw, edge, button(n - 29))?,
            32 => key(raw, Key::ArrowRight, Modifiers::NONE),
            33..=35 => self.pointer(raw, [-2., 6., 0.], button(n - 33))?,
            36..=38 => self.pointer(raw, edge, button(n - 36))?,
            39 => self.pointer(raw, [2., 5., 0.], None)?,
            40 => {
                // One input frame holds Shift through the release.
                let pos = self.app.viewport.replay_position([5., 2., 0.]).ok_or("Shift point")?;
                raw.modifiers = Modifiers::SHIFT;
                raw.events.push(Event::PointerMoved(pos));
                for pressed in [true, false] {
                    raw.events.push(Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Modifiers::SHIFT,
                    });
                }
            }
            41 | 48 => {
                let pos = self.app.viewport.replay_position([0.; 3]).ok_or("fixed point")?;
                raw.modifiers = Modifiers::ALT;
                raw.events.push(Event::PointerMoved(pos));
                for pressed in [true, false] {
                    raw.events.push(Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Modifiers::ALT,
                    });
                }
            }
            42..=44 => self.pointer(raw, [4., -1., 1.], button(n - 42))?,
            45..=47 => self.pointer(raw, [2., -2.5, 0.], button(n - 45))?,
            49..=51 => self.pointer(raw, [3., 0.09, 0.], button(n - 49))?,
            52..=54 => self.pointer(raw, [1.5, 1., 0.], button(n - 52))?,
            55 => key(raw, Key::Escape, Modifiers::NONE),
            58 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "dimension pull seed unchanged",
            )?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn dimension_style_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name("dimension-style.fm");
        let label = self.app.annotations.first_dimension_label();
        eprintln!(
            "dimension-style {n} label={label:?} dirty={}",
            self.app.dirty
        );
        if (1..=14).contains(&n) || (17..=21).contains(&n) {
            check(
                self.app.units.length(1.) == "1.00 m",
                "dimension edit changed input units",
            )?;
        }
        match n {
            0 | 16 => {
                if n == 0 {
                    let source = include_bytes!("../../../examples/model/measured.fm");
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(source))
                        .map_err(|e| e.to_string())?;
                    self.dimension_panel = Some((self.app.panel, self.app.inspector_visible(ctx)));
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "dimension-style.fm".into(),
                        bytes,
                        path: Some(path),
                    },
                );
            }
            1 => {
                check(label == Some("2.00 m"), "original bound length")?;
                self.app
                    .run(ctx, Action::ShowPanel(crate::app::Panel::Annotations));
            }
            2..=4 => click(ctx, raw, n - 2, "qa-dim-length")?,
            5..=7 => click(ctx, raw, n - 5, "qa-dim-mm")?,
            8..=10 => {
                check(label == Some("2000.00 mm"), "change bound dimension to mm")?;
                click(ctx, raw, n - 8, "qa-dim-suffix")?;
            }
            11 => {
                check(label == Some("2000.00") && self.app.dirty, "hide suffix")?;
                key(raw, Key::Z, ctrl);
            }
            12 => {
                check(label == Some("2000.00 mm"), "undo suffix only")?;
                key(raw, Key::Y, ctrl);
            }
            13 => {
                check(label == Some("2000.00"), "redo suffix")?;
                key(raw, Key::S, ctrl);
            }
            14 => {
                check(!self.app.dirty, "save style")?;
                self.app.run(ctx, Action::CloseProject);
            }
            15 => check(
                self.app.document_path.as_ref() == Some(&self.path),
                "restore seed after style",
            )?,
            17..=19 => {
                check(
                    label == Some("2000.00") && !self.app.dirty,
                    "reopen hidden dimension suffix",
                )?;
                click(ctx, raw, n - 17, "qa-dim-suffix")?;
            }
            20 => {
                check(
                    label == Some("2000.00 mm") && self.app.dirty,
                    "edit after reopening",
                )?;
                key(raw, Key::S, ctrl);
            }
            21 => {
                check(!self.app.dirty, "save continued style edit")?;
                self.app.run(ctx, Action::CloseProject);
            }
            22 => {
                check(
                    self.app.document_path.as_ref() == Some(&self.path)
                        && self.app.objects.is_empty(),
                    "dimension seed unchanged",
                )?;
                let (panel, open) = self
                    .dimension_panel
                    .take()
                    .ok_or("missing original panel")?;
                self.app.run(ctx, Action::ShowPanel(panel));
                if !open {
                    self.app.run(ctx, Action::TogglePanel);
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn document_units_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name("units.fm");
        let length = self.app.units.length(1.);
        eprintln!(
            "document-units {n} length={length} modal={} dirty={}",
            self.app.units_modal(),
            self.app.dirty
        );
        match n {
            0 | 40 => {
                if n == 0 {
                    fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "units.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[{"op":"rectangle","size":[2,1]}]}),
            )?,
            2 => key(raw, Key::U, ctrl),
            3..=5 | 12..=14 | 29..=31 => click(ctx, raw, if n >= 29 { n - 29 } else { n % 3 }, "qa-units-length")?,
            6..=8 => click(ctx, raw, n - 6, "qa-units-mm")?,
            9..=11 | 26..=28 => click(ctx, raw, if n >= 26 { n - 26 } else { n - 9 }, "qa-units-defaults")?,
            15..=17 => click(ctx, raw, n - 15, "qa-units-cm")?,
            18..=20 | 35..=37 => click(ctx, raw, if n >= 35 { n - 35 } else { n - 18 }, "qa-units-apply")?,
            21 => {
                check(
                    !self.app.units_modal() && length == "1000.00 mm" && self.app.objects.len() == 1,
                    "apply document millimetres",
                )?;
                key(raw, Key::Z, ctrl);
            }
            22 => {
                check(length == "1.00 m" && self.app.objects.len() == 1, "undo units only")?;
                key(raw, Key::Y, ctrl);
            }
            23 => {
                check(length == "1000.00 mm", "redo document units")?;
                key(raw, Key::S, ctrl);
            }
            24 => {
                check(!self.app.dirty, "save units")?;
                self.app.run(ctx, Action::New);
            }
            25 => {
                check(
                    length == "100.00 cm" && !self.app.can_undo && !self.app.dirty,
                    "new document starts clean with centimetres",
                )?;
                key(raw, Key::U, ctrl);
            }
            32..=34 => click(ctx, raw, n - 32, "qa-units-m")?,
            38 => {
                check(
                    !self.app.units_modal() && length == "100.00 cm" && !self.app.can_undo && !self.app.dirty,
                    "defaults do not change current document",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            39 | 41 => {
                check(
                    length == "1000.00 mm"
                        && !self.app.dirty
                        && self.app.objects.len() == 1
                        && self.app.document_path.as_ref() == Some(&path),
                    "units after switching or reopening",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            42 => check(
                length == "1.00 m" && self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "seed units unchanged",
            )?,
            _ => unreachable!(),
        }
        Ok(())
    }

    pub(super) fn save_history_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name("history.fm");
        let old = path.with_extension("fm.bak");
        let first = path.with_extension("first.fm");
        let read = |p: &std::path::Path| fs::read(p).map_err(|e| e.to_string());
        let fresh = |p: &std::path::Path, bytes: &[u8]| {
            fs::File::create_new(p)
                .and_then(|mut f| f.write_all(bytes))
                .map_err(|e| e.to_string())
        };
        let settings = self.app.imports.save;
        eprintln!(
            "save-history {n} objects={} dirty={} limit={} backup={} recovery={}",
            self.app.objects.len(),
            self.app.dirty,
            settings.undo_steps,
            settings.backup_previous,
            settings.auto_recovery
        );
        match n {
            0 | 60 => {
                if n == 0 {
                    fresh(&path, &Document::default().export_fm())?;
                    fresh(&old, b"prior backup")?;
                }
                let bytes = read(&path)?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: "history.fm".into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            1 | 2 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","origin":[3*n,0,0],"size":[1,1]}
                ]}),
            )?,
            3..=27 | 32..=56 => {
                let restore = n >= 32;
                let step = if restore { n - 32 } else { n - 3 };
                if step > 0 {
                    check(
                        self.app.import_modal(),
                        "save preference dialog closed early",
                    )?;
                }
                match step {
                    0 => key(raw, Key::Comma, ctrl),
                    1..=3 => click(ctx, raw, step - 1, "qa-save-tab")?,
                    4..=12 => {
                        let toggle = if restore { 4 } else { 10 };
                        if (toggle..toggle + 3).contains(&step) {
                            click(ctx, raw, step - toggle, "qa-recovery")?;
                        } else {
                            let start = if restore { 7 } else { 4 };
                            number(
                                ctx,
                                raw,
                                step - start,
                                "qa-recovery-minutes",
                                if restore { "5" } else { "1" },
                            )?;
                        }
                    }
                    13..=15 => click(ctx, raw, step - 13, "qa-previous-file")?,
                    16..=21 => number(
                        ctx,
                        raw,
                        step - 16,
                        "qa-undo-depth",
                        if restore { "200" } else { "1" },
                    )?,
                    22..=24 => click(ctx, raw, step - 22, "qa-save-preferences")?,
                    _ => unreachable!(),
                }
            }
            28 => {
                check(
                    !self.app.import_modal()
                        && settings.undo_steps == 1
                        && settings.recovery_minutes == 1
                        && !settings.backup_previous
                        && !settings.auto_recovery
                        && self.app.dirty
                        && self.app.objects.len() == 2,
                    "save changed preferences",
                )?;
                key(raw, Key::Z, ctrl);
            }
            29 => {
                check(
                    !self.app.can_undo && self.app.can_redo && self.app.objects.len() == 1,
                    "retain just one undo step",
                )?;
                key(raw, Key::Y, ctrl);
            }
            30 => {
                check(
                    self.app.objects.len() == 2,
                    "redo after changing history depth",
                )?;
                key(raw, Key::S, ctrl);
            }
            31 => {
                check(
                    !self.app.dirty && read(&old)? == b"prior backup",
                    "preserve existing backup when disabled",
                )?;
                fresh(&first, &read(&path)?)?;
            }
            57 => {
                check(
                    !self.app.import_modal() && settings == Default::default() && !self.app.dirty,
                    "restore save defaults without changing the model",
                )?;
                self.app.replay_recipe(
                    ctx,
                    json!({"version":1,"action":"apply","unit":"m","steps":[
                        {"op":"rectangle","origin":[9,0,0],"size":[1,1]}
                    ]}),
                )?;
            }
            58 => key(raw, Key::S, ctrl),
            59 => {
                check(
                    !self.app.dirty && read(&old)? == read(&first)? && read(&path)? != read(&old)?,
                    "backup must contain the previous successful save",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            61 => {
                check(
                    self.app.objects.len() == 3 && !self.app.can_undo && !self.app.dirty,
                    "reopen with independent history",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            62 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "history seed unchanged",
            )?,
            _ => unreachable!(),
        }
        Ok(())
    }
}
