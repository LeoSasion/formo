// SPDX-License-Identifier: GPL-3.0-or-later
//! Re-pick within one owner before a transform. Never retarget a live grip or array.
use super::{
    Context, Event, Gesture, Key, Modifiers, PointerButton, RawInput, Replay, Tool, Value, check,
    egui, json, key,
};
use crate::app::Action;

fn mesh<'a>(scene: &'a Value, row: &Value) -> Result<&'a Value, String> {
    let index = row["proto"].as_u64().ok_or("missing definition")? as usize;
    scene["protos"]
        .get(index)
        .ok_or_else(|| "invalid definition".into())
}

fn grouped(before: &Value, after: &Value, selected: &[String]) -> Result<(), String> {
    let rows = after["groups"].as_array().ok_or("missing groups")?;
    let shell = rows
        .iter()
        .find(|g| g["children"].is_array())
        .ok_or("missing new group")?;
    let inside = mesh(after, &shell["children"][0])?;
    let original = &before["protos"][0];
    let loose = mesh(after, &rows[0])?;
    check(
        rows.len() == 4
            && selected.len() == 1
            && shell["uid"] == selected[0]
            && shell["component"] == false
            && shell["children"].as_array().is_some_and(|v| v.len() == 1)
            && inside["faces"] == json!([original["faces"][1]])
            && inside["edges"].as_array().is_some_and(|e| e.len() == 4)
            && rows[0]["uid"] == before["groups"][0]["uid"]
            && loose["faces"] == json!([original["faces"][0]])
            && loose["edges"]
                .as_array()
                .is_some_and(|e| e.len() == 8 && (0..8).all(|i| e.contains(&original["edges"][i])))
            && after["guides"] == before["guides"],
        "group the right face alone and leave every edge, the left face, wire and guides outside",
    )?;
    for i in [1, 2] {
        let prior = &before["groups"][i];
        let copy = rows
            .iter()
            .find(|g| g["uid"] == prior["uid"])
            .ok_or("missing array member")?;
        check(
            copy["xform"] == prior["xform"] && mesh(after, copy)? == mesh(before, prior)?,
            "grouping leaves the two copies in place",
        )?;
    }
    Ok(())
}

impl Replay {
    pub(super) fn transform_context_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "transform-context.fm";
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        let remember = |label: &str, scene: Value| {
            ctx.data_mut(|d| d.insert_temp(id.with(label), scene));
        };
        let recall = |label: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(label)))
                .ok_or_else(|| format!("missing {label} at {n}"))
        };
        let capture = |label: &str| {
            let path = self
                .path
                .with_file_name(format!("transform-context-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let picked = |face: usize, divider: bool| {
            let source = recall("source")?;
            check(
                self.app.selected_guides.is_empty()
                    && self.app.part_selection.as_ref().is_some_and(|p| {
                        p.matches(&self.app.selected)
                            && p.partial()
                            && p.others.is_empty()
                            && source["groups"][0]["uid"] == p.id
                            && p.faces == [face]
                            && p.counts() == [0, usize::from(divider), 1]
                            && (!divider || p.edges == [0])
                    }),
                &format!("expected face {face}, divider={divider}"),
            )
        };
        let popup = |open: bool| {
            check(
                egui::Popup::is_any_open(ctx) == open,
                "right-click opens the menu and Esc closes it",
            )
        };
        let copies = |count: usize| {
            let source = recall("source")?;
            let scene = self.stored_view_scene()?;
            let rows = scene["groups"].as_array().ok_or("missing array")?;
            check(
                rows.len() == count + 1
                    && self.app.selected.len() == count
                    && rows[0] == source["groups"][0]
                    && scene["protos"][0] == source["protos"][0]
                    && scene["guides"] == source["guides"],
                "preserve the original sheet, divider, wire and guides",
            )?;
            for g in &rows[1..] {
                let m = mesh(&scene, g)?;
                check(
                    self.app.selected.iter().any(|id| g["uid"] == *id)
                        && m["edges"].as_array().is_some_and(|e| e.len() == 4)
                        && m["faces"].as_array().is_some_and(|f| f.len() == 1),
                    "only the copies of the right face are selected",
                )?;
            }
            for i in 1..=count {
                let y = 2. * i as f32;
                check(
                    self.app
                        .objects
                        .iter()
                        .any(|o| o.bounds == Some([[1., y, 0.], [2., y + 1., 0.]])),
                    "copy only the right panel at the two metre interval",
                )?;
            }
            Ok::<_, String>(scene)
        };
        eprintln!(
            "{FILE} {n} tool={:?} parts={:?} array={}",
            self.app.tool,
            self.app.part_selection.as_ref().map(|p| p.counts()),
            self.app.array_seed.is_some()
        );
        match n {
            // Independent divided sheet with a loose wire and two guides.
            0..=3 => self.mixed_preview_cycle(ctx, raw, n, FILE)?,
            4 => {
                check(
                    self.app.selected.is_empty() && !self.app.dirty,
                    "start M without a pick",
                )?;
                remember("source", self.stored_view_scene()?);
                key(raw, Key::M, plain);
            }
            5..=7 | 10..=12 | 19..=21 | 29..=31 | 48..=50 | 53..=55 => {
                let start = match n {
                    5..=7 => 5,
                    10..=12 => 10,
                    19..=21 => 19,
                    29..=31 => 29,
                    48..=50 => 48,
                    _ => 53,
                };
                let x = if matches!(start, 10 | 53) { 1.5 } else { 0.5 };
                self.pointer(raw, [x, 0.5, 0.], button(n - start))?;
                if let Some(Event::PointerButton { button, .. }) = raw.events.last_mut() {
                    *button = PointerButton::Secondary;
                }
            }
            8..=9 | 13..=14 | 51..=52 | 56..=57 => {
                let open = matches!(n, 8 | 13 | 51 | 56);
                let rotating = n >= 51;
                popup(open)?;
                picked(
                    usize::from(matches!(n, 13 | 14 | 56 | 57)),
                    matches!(n, 51 | 52),
                )?;
                check(
                    self.app.tool == if rotating { Tool::Rotate } else { Tool::Move }
                        && matches!(self.app.gesture, Gesture::Idle)
                        && self.stored_view_scene()?
                            == recall(if rotating { "array" } else { "source" })?,
                    "right-click and Esc only affect the selection and menu, with no transform base",
                )?;
                if open {
                    match n {
                        13 => capture("move"),
                        51 => capture("retained"),
                        56 => capture("rotate"),
                        _ => {}
                    }
                    key(raw, Key::Escape, plain);
                }
            }
            15..=17 => self.pointer(raw, [2., 0., 0.], button(n - 15))?,
            18 | 22..=24 | 26 => {
                picked(1, false)?;
                // A live grip can suppress the menu. Do not send Escape to
                // the tool itself when there is no popup to dismiss.
                if n != 22 {
                    popup(false)?;
                }
                check(
                    self.app.tool == Tool::Move
                        && matches!(&self.app.gesture, Gesture::MoveLinked { grip, .. }
                            if grip.anchor.position == [2.,0.,0.])
                        && !self.app.dirty
                        && self.stored_view_scene()? == recall("source")?,
                    "first left click binds the right face at the picked corner and the live grip survives right-click",
                )?;
                match n {
                    22 if egui::Popup::is_any_open(ctx) => key(raw, Key::Escape, plain),
                    24 => raw.modifiers = Modifiers::CTRL,
                    26 => {
                        check(self.app.alternate_mode, "Ctrl arms a local copy")?;
                        raw.events.push(Event::Text("0,2m,0".into()));
                    }
                    _ => {}
                }
            }
            25 | 65 => {}
            27 | 35 => key(raw, Key::Enter, plain),
            28 | 32..=33 => {
                if n != 32 {
                    popup(false)?;
                }
                check(
                    self.app.array_seed.is_some() && self.app.tool == Tool::Move,
                    "preserve the active array seed",
                )?;
                let scene = copies(1)?;
                if n == 28 {
                    remember("single", scene);
                } else {
                    check(
                        scene == recall("single")?,
                        "the array still targets the first copy",
                    )?;
                    if n == 32 {
                        capture("seed");
                        if egui::Popup::is_any_open(ctx) {
                            key(raw, Key::Escape, plain);
                        }
                    }
                }
            }
            34 => raw.events.push(Event::Text("2x".into())),
            36 => remember("array", copies(2)?),
            37 => key(raw, Key::Space, plain),
            38 | 60 => key(raw, Key::Z, ctrl),
            39 | 62 => {
                if n == 39 {
                    check(
                        self.stored_view_scene()? == recall("single")?,
                        "one undo removes only the repeat",
                    )?;
                }
                key(raw, Key::Y, ctrl);
            }
            40 => {
                check(
                    self.stored_view_scene()? == recall("array")?,
                    "redo restores both copies",
                )?;
                key(raw, Key::T, ctrl);
            }
            41..=46 => {
                self.pointer(
                    raw,
                    [if n < 44 { 0.5 } else { 1. }, 0.5, 0.],
                    button((n - 41) % 3),
                )?;
                if n >= 44 {
                    raw.modifiers = ctrl;
                    if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                        *modifiers = ctrl;
                    }
                }
            }
            47 => {
                picked(0, true)?;
                key(raw, Key::Q, plain);
            }
            58 => {
                check(
                    self.app.enabled(Action::MakeGroup, ctx),
                    "Ctrl+G enabled for the re-picked face",
                )?;
                key(raw, Key::G, ctrl);
            }
            59 | 63 => {
                let scene = self.stored_view_scene()?;
                grouped(&recall("array")?, &scene, &self.app.selected)?;
                if n == 59 {
                    remember("group", scene);
                } else {
                    check(
                        scene == recall("group")?,
                        "redo groups exactly the same face",
                    )?;
                    self.app.run(ctx, Action::FitModel);
                }
            }
            61 => {
                picked(1, false)?;
                check(
                    self.stored_view_scene()? == recall("array")?,
                    "one undo restores the right face pick and array",
                )?;
            }
            64 => {
                let saved = self.stored_view_scene()?;
                let mut expected = recall("group")?;
                for field in ["camera", "views"] {
                    expected[field] = saved[field].clone();
                }
                check(saved == expected, "framing changes only the view")?;
                remember("saved", saved);
                capture("group");
                key(raw, Key::S, ctrl);
            }
            66 | 70 => {
                check(
                    !self.app.dirty && self.stored_view_scene()? == recall("saved")?,
                    "close the clean saved project",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            67 | 71 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to the untouched seed",
            )?,
            68 => self.mixed_preview_cycle(ctx, raw, 38, FILE)?,
            69 => {
                check(
                    !self.app.dirty && self.stored_view_scene()? == recall("saved")?,
                    "reopen the right-face group, both copies, the original neighbors and camera",
                )?;
                capture("reopened");
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}
