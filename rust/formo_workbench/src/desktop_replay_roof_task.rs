// SPDX-License-Identifier: GPL-3.0-or-later
//! Build a two-pitch roof entirely with ordinary workbench gestures.
use super::{
    Context, Event, Gesture, Key, Modifiers, RawInput, Replay, Tool, Value, check, egui, json, key,
    preferences::click,
};
use crate::app::{Action, actions::Dialog};
use crate::viewport::ModelAxis;
use glam::DVec3;

const FILE: &str = "roof-task.fm";
const REVIEW: &str = "qa-review-deletion";

impl Replay {
    pub(super) fn roof_task_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<bool, String> {
        let id = egui::Id::new(FILE);
        let path = self.path.with_file_name(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let button = |i: u16| [None, Some(true), Some(false)][usize::from(i)];
        let remember = |label: &str, value: Value| {
            ctx.data_mut(|d| d.insert_temp(id.with(label), value));
        };
        let recall = |label: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(label)))
                .ok_or_else(|| format!("missing roof {label} at {n}"))
        };
        let seed = || {
            check(
                self.app.document_path.as_ref() == Some(&self.path)
                    && self.app.objects.is_empty()
                    && !self.app.dirty,
                "leave the empty seed untouched",
            )
        };
        if !matches!(n, 0 | 78 | 79 | 82) {
            check(
                self.app.document_path.as_ref() == Some(&path) && self.app.edit_path.is_empty(),
                "operate only on this new roof file at root level",
            )?;
        }
        let model = || -> Result<Value, String> {
            let scene = self.stored_view_scene()?;
            let [owner] = self.app.objects.as_slice() else {
                return Err("the folded sheet must remain a single object".into());
            };
            check(
                scene["groups"]
                    .as_array()
                    .is_some_and(|g| g.len() == 1 && g[0]["uid"] == owner.id)
                    && scene["protos"].as_array().is_some_and(|p| p.len() == 1),
                "one sheet with one mesh definition",
            )?;
            Ok(json!({"owner":scene["groups"][0], "mesh":scene["protos"][0]}))
        };
        // Resolve original edge rows in world coordinates. The sloped panel
        // may reorder loops, so neither the ridge nor the extra line has a
        // predetermined row number.
        let inspect = |edges: usize, faces: usize, height: f64| -> Result<Value, String> {
            let saved = model()?;
            let mesh = &saved["mesh"];
            let uid = saved["owner"]["uid"].as_str().ok_or("missing roof UID")?;
            let src = self
                .app
                .viewport
                .copy_source(uid)
                .ok_or("missing roof geometry")?;
            check(
                saved["owner"]["uid"] == recall("sheet")?["owner"]["uid"]
                    && mesh["edges"].as_array().is_some_and(|a| a.len() == edges)
                    && mesh["faces"].as_array().is_some_and(|a| a.len() == faces),
                &format!(
                    "roof step {n}: expected {edges} edges, {faces} faces on the original sheet"
                ),
            )?;
            let near = |p: [f64; 3], q: [f64; 3]| DVec3::from(p).distance(DVec3::from(q)) < 0.00005;
            let across = |y, z| {
                (0..edges)
                    .filter(|&i| {
                        src.edge(i).is_some_and(|ends| {
                            [0., 8.]
                                .iter()
                                .all(|&x| ends.iter().any(|&p| near(p, [x, y, z])))
                        })
                    })
                    .collect::<Vec<_>>()
            };
            let ridge = across(3., height);
            check(
                ridge.len() == 1
                    && src.faces_at_edges(&ridge, true).len() == 2
                    && across(0., 0.).len() == 1
                    && across(6., 0.).len() == 1,
                "one shared ridge with two incident faces and both original eaves",
            )?;
            if faces >= 7 {
                // The south plane is 2z - y = 0. Its new cap must be
                // exactly 250 mm above it along the unit normal.
                let caps = (0..faces)
                    .filter(|&i| {
                        src.face_corners(i).count() == 4
                            && src.face_corners(i).all(|[_, y, z]| {
                                ((2. * z - y) / 5_f64.sqrt() - 0.25).abs() < 0.00005
                            })
                    })
                    .count();
                check(caps == 1, "a single 250 mm raised panel on the south pitch")?;
                let extra = across(4.5, 0.75);
                if faces == 8 {
                    check(
                        extra.len() == 1 && src.faces_at_edges(&extra, true).len() == 2,
                        "a single extra line between two north panels",
                    )?;
                    remember("extra", json!(extra[0]));
                } else {
                    check(extra.is_empty(), "no north construction seam remains")?;
                }
            }
            Ok(saved)
        };
        let review = || -> Result<(), String> {
            let p = self
                .app
                .part_selection
                .as_ref()
                .ok_or("no roof seam in review")?;
            let split = recall("split")?;
            check(
                matches!(self.app.dialog, Some(Dialog::Remove(_)))
                    && self.app.pending_cut.is_none()
                    && p.matches(&self.app.selected)
                    && p.others.is_empty()
                    && p.partial()
                    && p.counts() == [0, 1, 0]
                    && split["owner"]["uid"] == p.id
                    && json!(p.edges[0]) == recall("extra")?
                    && self.app.selected_guides.is_empty()
                    && json!(self.app.modeling.revision()) == recall("review-revision")?
                    && model()? == split,
                "review only the extra coplanar seam in this exact roof revision",
            )
        };
        let shot = match n {
            32 => Some("ridge"),
            47 => Some("panel"),
            64 => Some("review"),
            80 => Some("reopened"),
            _ => None,
        };
        if let Some(label) = shot
            && Self::before_shortcut(ctx, id.with(n), || {
                let file = path.with_file_name(format!("roof-task-{label}.png"));
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(file)));
            })
        {
            return Ok(false);
        }
        eprintln!(
            "{FILE} n={n} tool={:?} pick={:?} review={} revision={:?}",
            self.app.tool,
            self.app.part_selection.as_ref().map(|p| p.counts()),
            matches!(self.app.dialog, Some(Dialog::Remove(_))),
            self.app.modeling.revision()
        );
        match n {
            0 | 79 => {
                seed()?;
                self.child_values_cycle(ctx, raw, if n == 0 { 0 } else { 46 }, FILE)?;
            }
            1 => key(raw, Key::Num1, ctrl),
            2 => self.app.run(ctx, Action::Parallel),
            3 => key(raw, Key::R, plain),
            4..=6 => self.pointer(raw, [0.; 3], button(n - 4))?,
            7 => self.pointer(raw, [0.8, 0.6, 0.], None)?,
            8 => raw.events.push(Event::Text("8000mm × 6000mm".into())),
            9 | 28 | 44 => {
                check(
                    !self.app.value_text.is_empty(),
                    "missing typed roof dimension",
                )?;
                key(raw, Key::Enter, plain);
            }
            10 | 20 | 56 => key(raw, Key::Space, plain),
            11 => key(raw, Key::Z, Modifiers::SHIFT),
            12 => {
                let sheet = model()?;
                check(
                    sheet["mesh"]["faces"]
                        .as_array()
                        .is_some_and(|f| f.len() == 1),
                    "R makes one flat sheet",
                )?;
                remember("sheet", sheet);
                key(raw, Key::L, plain);
            }
            13..=15 => self.pointer(raw, [0., 3., 0.], button(n - 13))?,
            16..=18 => self.pointer(raw, [8., 3., 0.], button(n - 16))?,
            19 | 55 => key(raw, Key::Escape, plain),
            21 => remember("flat", inspect(7, 2, 0.)?),
            22..=24 => self.pointer(raw, [4., 3., 0.], button(n - 22))?,
            25 => {
                check(
                    self.app
                        .part_selection
                        .as_ref()
                        .is_some_and(|p| p.counts() == [0, 1, 0]),
                    "pick the shared edge, not an endpoint",
                )?;
                key(raw, Key::M, plain);
            }
            26 => {
                check(
                    matches!(&self.app.gesture, Gesture::MoveLinked { grip, .. } if grip.kind=="edge"),
                    "M is bound to the original line",
                )?;
                key(raw, Key::ArrowUp, plain);
            }
            27 => {
                check(
                    self.app.viewport.axis_lock == Some(ModelAxis::Z),
                    "blue axis lock",
                )?;
                raw.events.push(Event::Text("1500mm".into()));
            }
            29 => {
                remember("folded", inspect(7, 2, 1.5)?);
                key(raw, Key::Z, ctrl);
            }
            30 | 46 | 58 => {
                let name = match n {
                    30 => "flat",
                    46 => "inset",
                    _ => "panel",
                };
                check(
                    model()? == recall(name)?,
                    "one undo restores the preceding roof",
                )?;
                key(raw, Key::Y, ctrl);
            }
            31 | 47 => {
                check(
                    model()? == recall(if n == 31 { "folded" } else { "panel" })?,
                    "exact roof redo",
                )?;
                key(raw, Key::Space, plain);
            }
            32 => key(raw, Key::R, plain),
            33..=35 => self.pointer(raw, [2., 0.8, 0.4], button(n - 33))?,
            36..=38 => {
                if n == 36 {
                    check(
                        matches!(self.app.gesture, Gesture::Drawing(_, Some(_))),
                        "anchor R to the south slope",
                    )?;
                }
                self.pointer(raw, [5., 2.2, 1.1], button(n - 36))?;
            }
            39 => {
                remember("inset", inspect(11, 3, 1.5)?);
                key(raw, Key::P, plain);
            }
            40..=42 => self.pointer(raw, [3.5, 1.5, 0.75], button(n - 40))?,
            43 => {
                check(
                    matches!(
                        self.app.gesture,
                        Gesture::Extrude {
                            region: Some(_),
                            ..
                        }
                    ),
                    "P picks the inner roof face",
                )?;
                raw.events.push(Event::Text("+250mm".into()));
            }
            45 => {
                remember("panel", inspect(19, 7, 1.5)?);
                key(raw, Key::Z, ctrl);
            }
            48 => key(raw, Key::L, plain),
            49..=51 => self.pointer(raw, [0., 4.5, 0.75], button(n - 49))?,
            52..=54 => self.pointer(raw, [8., 4.5, 0.75], button(n - 52))?,
            57 => {
                remember("split", inspect(22, 8, 1.5)?);
                key(raw, Key::Z, ctrl);
            }
            59 | 66 => {
                check(
                    model()? == recall("split")? && self.app.dialog.is_none(),
                    "ready to erase only the extra seam",
                )?;
                if n == 59 {
                    remember("review-revision", json!(self.app.modeling.revision()));
                } else {
                    check(
                        json!(self.app.modeling.revision()) == recall("review-revision")?,
                        "Esc leaves the extra seam intact",
                    )?;
                }
                ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new(REVIEW)));
                key(raw, Key::E, plain);
            }
            60..=62 | 67..=69 => {
                check(self.app.tool == Tool::Erase, "activate E")?;
                self.pointer(
                    raw,
                    [3., 4.5, 0.75],
                    button(if n < 63 { n - 60 } else { n - 67 }),
                )?;
            }
            63..=65 | 70..=74 => {
                review()?;
                match n {
                    65 => key(raw, Key::Escape, plain),
                    72..=74 => click(ctx, raw, n - 72, REVIEW)?,
                    _ => {}
                }
            }
            75 => {
                let result = inspect(21, 7, 1.5)?;
                check(
                    self.app.dialog.is_none() && self.app.dirty,
                    "accept the reviewed seam only",
                )?;
                let panel = recall("panel")?;
                let before = panel["mesh"]["faces"]
                    .as_array()
                    .ok_or("missing panel faces")?;
                let after = result["mesh"]["faces"]
                    .as_array()
                    .ok_or("missing finished faces")?;
                check(
                    before.iter().filter(|f| after.contains(f)).count() == 6,
                    "preserve the six south faces and both north boundary splits",
                )?;
                remember("done", result);
            }
            76 => key(raw, Key::S, ctrl),
            77 | 81 => {
                check(
                    !self.app.dirty && model()? == recall("done")?,
                    "same finished roof on disk",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            78 | 82 => seed()?,
            80 => check(
                !self.app.can_undo && inspect(21, 7, 1.5)? == recall("done")?,
                "reopen the finished roof and original ridge",
            )?,
            _ => unreachable!(),
        }
        Ok(true)
    }
}
