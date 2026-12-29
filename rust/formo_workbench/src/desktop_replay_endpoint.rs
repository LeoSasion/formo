// SPDX-License-Identifier: GPL-3.0-or-later
//! A divider and its explicitly picked endpoint describe a single copyable edge.
use super::{
    Context, Event, Gesture, Key, Modifiers, RawInput, Replay, Value, check, egui, json, key,
};
use crate::app::Action;

impl Replay {
    pub(super) fn endpoint_copy_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "selection-copy-endpoint.fm";
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        let capture = |label: &str| {
            let path = self
                .path
                .with_file_name(format!("selection-copy-endpoint-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let remember = |name: &str, scene: Value| {
            ctx.data_mut(|d| d.insert_temp(id.with(name), scene));
        };
        let recall = |name: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(name)))
                .ok_or_else(|| format!("missing {name} at {n}"))
        };
        let picked = |vertex: bool| {
            let p = self
                .app
                .part_selection
                .as_ref()
                .ok_or("missing divider selection")?;
            let scene = self.stored_view_scene()?;
            check(
                p.partial()
                    && p.others.is_empty()
                    && p.matches(&self.app.selected)
                    && p.counts() == [usize::from(vertex), 1, 0]
                    && scene["groups"][0]["uid"] == p.id
                    && (!vertex || p.vertices[0].1.to_array() == [1., 0., 0.]),
                "one selected edge and only the explicitly added lower endpoint",
            )?;
            let row = &scene["protos"][0]["edges"][p.edges[0]];
            let lower = json!([1., 0., 0.]);
            let upper = json!([1., 1., 0.]);
            check(
                (row["a"] == lower && row["b"] == upper)
                    || (row["a"] == upper && row["b"] == lower),
                "the picked edge is the divider shared by the two faces",
            )
        };
        let copies = |count: usize, turned: bool| {
            let before = recall("source")?;
            let scene = self.stored_view_scene()?;
            let groups = scene["groups"].as_array().ok_or("missing placements")?;
            let total = 1 + count + usize::from(turned);
            check(
                self.app.objects.len() == total
                    && groups.len() == total
                    && scene["groups"][0] == before["groups"][0]
                    && scene["protos"][0] == before["protos"][0]
                    && scene["guides"] == before["guides"],
                "preserve both adjoining faces, shared divider, disconnected wire and guides",
            )?;
            for g in &groups[1..] {
                let index = g["proto"].as_u64().ok_or("missing copied definition")? as usize;
                let mesh = &scene["protos"][index];
                check(
                    mesh["edges"].as_array().is_some_and(|e| e.len() == 1)
                        && mesh["faces"].as_array().is_some_and(Vec::is_empty),
                    "each placement contains exactly one loose edge",
                )?;
            }
            let at = |expected: [[f32; 3]; 2]| {
                self.app.objects.iter().any(|o| {
                    o.bounds.is_some_and(|b| {
                        b.iter()
                            .flatten()
                            .zip(expected.iter().flatten())
                            .all(|(a, b)| (a - b).abs() < 1e-5)
                    })
                })
            };
            for i in 1..=count {
                let x = 1. - 2. * i as f32;
                check(
                    at([[x, 0., 0.], [x, 1., 0.]]),
                    "copied divider at its array offset",
                )?;
            }
            if turned {
                check(
                    at([[0., 2., 0.], [1., 2., 0.]]),
                    "quarter turn after reopening",
                )?;
            }
            Ok::<_, String>(scene)
        };
        eprintln!(
            "{FILE} {n} selection={:?} copy={} objects={}",
            self.app.part_selection.as_ref().map(|p| p.counts()),
            self.app.alternate_mode,
            self.app.objects.len()
        );
        match n {
            0..=3 => self.mixed_preview_cycle(ctx, raw, n, FILE)?,
            4..=6 | 35..=37 => {
                self.pointer(
                    raw,
                    [1., 0.5, 0.],
                    button(if n < 7 { n - 4 } else { n - 35 }),
                )?;
            }
            7..=9 | 38..=40 => {
                if matches!(n, 7 | 38) {
                    picked(false)?;
                }
                self.pointer(
                    raw,
                    [1., 0., 0.],
                    button(if n < 10 { n - 7 } else { n - 38 }),
                )?;
                raw.modifiers = ctrl;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = ctrl;
                }
            }
            10 => {
                picked(true)?;
                remember("source", self.stored_view_scene()?);
                capture("selection");
                key(raw, Key::M, plain);
            }
            // Drag between existing corners for an exact -2 m step. Tap Ctrl
            // only after the base is locked, then release it before mouse-up.
            11..=12 => self.pointer(raw, [2., 0., 0.], button(n - 11))?,
            13 | 15 => self.pointer(raw, [0., 0., 0.], None)?,
            14 => {
                check(
                    matches!(&self.app.gesture, Gesture::MoveLinked { grip, .. }
                        if grip.anchor.position == [2., 0., 0.])
                        && !self.app.alternate_mode,
                    "drag from the far panel corner before enabling copy",
                )?;
                raw.modifiers = Modifiers::CTRL;
            }
            16 => {
                check(
                    self.app.alternate_mode
                        && !self.app.dirty
                        && self.stored_view_scene()? == recall("source")?,
                    "Ctrl toggles a preview without editing either adjacent face",
                )?;
                self.pointer(raw, [0., 0., 0.], Some(false))?;
            }
            17 | 20 => {
                let count = if n == 17 { 1 } else { 3 };
                let scene = copies(count, false)?;
                check(
                    self.app.selected.len() == count
                        && !self.app.selected.contains(&self.app.objects[0].id),
                    "select the copies without selecting the original",
                )?;
                remember(if count == 1 { "single" } else { "array" }, scene);
            }
            18 => raw.events.push(Event::Text("3x".into())),
            19 | 51 => key(raw, Key::Enter, plain),
            21 | 34 | 53 => key(raw, Key::Space, plain),
            22 | 54 => key(raw, Key::Z, ctrl),
            23..=26 => {
                let name = ["single", "source", "single", "array"][usize::from(n - 23)];
                check(
                    self.stored_view_scene()? == recall(name)?,
                    "one history step per edit",
                )?;
                match n {
                    23 => key(raw, Key::Z, ctrl),
                    24 | 25 => key(raw, Key::Y, ctrl),
                    _ => self.app.run(ctx, Action::FitModel),
                }
            }
            27 => {
                let fitted = copies(3, false)?;
                let mut expected = recall("array")?;
                // The fit at step 26 changes the view, never the model. Keep
                // this new view in all subsequent save and reopen comparisons.
                for field in ["camera", "views"] {
                    expected[field] = fitted[field].clone();
                }
                check(
                    fitted == expected && fitted["camera"]["target"] == json!([-1.5, 0.5, 0.]),
                    "only the view changed when framing the array",
                )?;
                remember("fitted", fitted);
                capture("array");
                key(raw, Key::S, ctrl);
            }
            28 => {}
            29 | 55 => {
                check(!self.app.dirty, "saved array must be clean before closing")?;
                check(
                    copies(3, false)? == recall("fitted")?,
                    "saved array and fitted camera before closing",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            30 | 56 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to the empty seed",
            )?,
            31..=33 => self.mixed_preview_cycle(ctx, raw, n + 7, FILE)?,
            41 => {
                picked(true)?;
                check(
                    copies(3, false)? == recall("fitted")?,
                    "reopen the unchanged array",
                )?;
                key(raw, Key::Q, plain);
            }
            42 => key(raw, Key::ArrowUp, plain),
            43..=48 => self.pointer(
                raw,
                [if n < 46 { 0. } else { 1. }, 1., 0.],
                button((n - 43) % 3),
            )?,
            49 => raw.modifiers = Modifiers::CTRL,
            50 => {
                check(
                    self.app.alternate_mode,
                    "enable rotate copy after the reference ray",
                )?;
                raw.events.push(Event::Text("90°".into()));
            }
            52 => {
                copies(3, true)?;
                capture("turn");
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}
