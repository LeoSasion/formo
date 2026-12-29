// SPDX-License-Identifier: GPL-3.0-or-later
//! Release two adjacent top-level groups together and leave an unrelated wire alone.
use super::{
    Context, Event, Key, Modifiers, PointerButton, RawInput, Replay, Value, check, egui, json, key,
    preferences::click,
};
use crate::app::Action;

impl Replay {
    pub(super) fn explode_many_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "explode-many.fm";
        const ITEM: &str = "qa-context-explode";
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
            let path = self
                .path
                .with_file_name(format!("explode-many-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let wrappers = || -> Result<Value, String> {
            let selected = &self.app.selected;
            check(
                self.app.edit_path.is_empty()
                    && selected.len() == 2
                    && selected.iter().all(|id| {
                        self.app
                            .outliner_groups
                            .iter()
                            .any(|row| row.id == *id && !row.component && row.parent.is_none())
                            && self
                                .app
                                .outliner_groups
                                .iter()
                                .filter(|row| row.parent.as_ref() == Some(id))
                                .count()
                                == 1
                    })
                    && self.app.enabled(Action::Explode, ctx),
                "two top-level groups with one member each",
            )?;
            Ok(json!([selected, self.stored_view_scene()?]))
        };
        let edges = || -> Result<Vec<[[f32; 3]; 2]>, String> {
            let session = self.app.session.clone().ok_or("missing session")?;
            let drawing = self
                .app
                .native
                .as_ref()
                .ok_or("missing host")?
                .run(crate::native::Job::Refresh(session))
                .map_err(|e| format!("{e:?}"))?;
            let mesh = drawing.mesh.ok_or("missing display mesh")?;
            Ok(mesh.edges.iter().map(|e| e.points).collect())
        };
        let welded = || -> Result<Value, String> {
            let mut rims = edges()?;
            let vertical = |x: f32| {
                rims.iter()
                    .filter(|[a, b]| {
                        a[0] == x
                            && b[0] == x
                            && (a[1] - b[1]).abs() == 1.
                            && a[2] == 0.
                            && b[2] == 0.
                    })
                    .count()
            };
            check(
                rims.len() == 8
                    && [0., 1., 2., 2.5].into_iter().all(|x| vertical(x) == 1)
                    && self.app.edit_path.is_empty()
                    && self.app.outliner_groups.iter().all(|r| r.parent.is_none())
                    && !self.app.enabled(Action::Explode, ctx),
                "one shared seam, both end edges and the detached wire",
            )?;
            if n == 28 {
                // Moving the result exposes a widened selection even if the
                // stationary wire now shares a mesh with the released panels.
                for p in rims.iter_mut().flatten() {
                    if p[0] <= 2. {
                        p[0] += 0.125;
                    }
                }
                remember("translated", json!(rims));
            }
            let scene = self.stored_view_scene()?;
            let definitions = scene["protos"].as_array().ok_or("missing prototypes")?;
            check(
                definitions
                    .iter()
                    .filter_map(|m| m["faces"].as_array())
                    .map(Vec::len)
                    .sum::<usize>()
                    == 2,
                "keep both faces when welding their common edge",
            )?;
            Ok(scene)
        };
        eprintln!(
            "{FILE} {n} selected={:?} parts={:?}",
            self.app.selected,
            self.app.part_selection.as_ref().map(|p| p.counts())
        );
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, FILE)?,
            1 => {
                let mesh = json!({
                    "points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0],[2.5,0,0],[2.5,1,0]],
                    "edges":[[1,4],[6,7]],"faces":[[[0,1,4,3]],[[1,2,5,4]]]
                });
                let request = json!({
                    "version":1,"action":"apply","unit":"m",
                    "steps":[{"op":"build_mesh","mesh":mesh}]
                });
                self.app.replay_recipe(ctx, request)?;
            }
            // A left-to-right window selects one complete panel without
            // depending on double-click timing or crossing its neighbor.
            4..=13 => {
                let x = if n < 9 { 0. } else { 1. };
                let step = (n - 4) % 5;
                match step {
                    0 | 1 => {
                        self.pointer(raw, [x - 0.125, -0.125, 0.], (step == 1).then_some(true))?
                    }
                    2 | 3 => {
                        self.pointer(raw, [x + 1.125, 1.125, 0.], (step == 3).then_some(false))?
                    }
                    _ => {
                        check(
                            self.app.selected.len() == 1
                                && self
                                    .app
                                    .part_selection
                                    .as_ref()
                                    .is_some_and(|p| p.counts() == [0, 4, 1])
                                && self.app.enabled(Action::MakeGroup, ctx),
                            "window a face and four edges without the wire",
                        )?;
                        key(raw, Key::G, ctrl);
                    }
                }
            }
            14..=19 | 21..=23 => {
                let (start, x) = if n < 17 {
                    (14, 0.5)
                } else if n < 20 {
                    (17, 1.5)
                } else {
                    (21, 0.5)
                };
                self.pointer(raw, [x, 0.5, 0.], button(n - start))?;
                if start == 17 {
                    raw.modifiers = ctrl;
                }
                if let Some(Event::PointerButton {
                    button, modifiers, ..
                }) = raw.events.last_mut()
                {
                    if start == 17 {
                        *modifiers = ctrl;
                    } else if start == 21 {
                        *button = PointerButton::Secondary;
                    }
                }
            }
            20 => {
                remember("before", wrappers()?);
                ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new(ITEM)));
            }
            24 | 30 => {
                check(
                    wrappers()? == recall("before")?,
                    "right click and undo retain both groups in order",
                )?;
                capture(if n == 24 { "menu" } else { "undo" });
            }
            25..=27 => click(ctx, raw, n - 25, ITEM)?,
            28 | 32 => {
                let scene = welded()?;
                check(self.app.selected.len() == 1, "one welded result selected")?;
                if n == 28 {
                    remember("flat", scene);
                    remember("result", json!(self.app.selected));
                    capture("welded");
                } else {
                    check(
                        scene == recall("flat")? && json!(self.app.selected) == recall("result")?,
                        "redo both releases together",
                    )?;
                }
            }
            29 | 38 => key(raw, Key::Z, ctrl),
            31 => key(raw, Key::Y, ctrl),
            33 => key(raw, Key::M, Modifiers::NONE),
            34 => raw.events.push(Event::Text("125mm,0,0".into())),
            35 => key(raw, Key::Enter, Modifiers::NONE),
            36 => key(raw, Key::Space, Modifiers::NONE),
            37 => {
                check(
                    json!(edges()?) == recall("translated")?,
                    "move both panels but leave the external wire fixed",
                )?;
                capture("move");
            }
            39 | 45 => {
                check(
                    welded()? == recall("flat")?,
                    "recover the exact welded geometry and history",
                )?;
                if n == 45 {
                    capture("reopened");
                }
            }
            40 => key(raw, Key::S, ctrl),
            41 => {}
            42 | 50 => {
                check(
                    !self.app.dirty && self.stored_view_scene()? == recall("flat")?,
                    "close the verified saved model",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            43 | 51 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to seed",
            )?,
            44 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            46..=48 => self.pointer(raw, [1., 0.5, 0.], button(n - 46))?,
            49 => check(
                self.app
                    .part_selection
                    .as_ref()
                    .is_some_and(|p| p.matches(&self.app.selected) && p.counts() == [0, 1, 0]),
                "pick the shared edge after reopening",
            )?,
            _ => unreachable!(),
        }
        Ok(())
    }
}
