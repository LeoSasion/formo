// SPDX-License-Identifier: GPL-3.0-or-later
//! Continue editing the two welded copies after revising a linear array.
use super::{Context, Event, Key, Modifiers, RawInput, Replay, Value, check, egui, json, key};
use crate::app::Action;

// The shared input sequence uses the "-array" suffix to select its 3x -> 2x
// branch. Keep its project, context IDs and captures separate from that suite.
const STEM: &str = "array-task-array";
const FILE: &str = "array-task-array.fm";

fn divider(edge: &Value, y: f64) -> bool {
    let a = json!([0., y, 0.]);
    let b = json!([1., y, 0.]);
    (edge["a"] == a && edge["b"] == b) || (edge["a"] == b && edge["b"] == a)
}

fn check_shifted(before: &Value, after: &Value) -> Result<(), String> {
    let mut expected = before["protos"][0].clone();
    let edges = expected["edges"]
        .as_array_mut()
        .ok_or("missing grille edges")?;
    check(
        edges.len() == 14 && edges.iter().filter(|e| divider(e, 2.)).count() == 1,
        "the two copies share exactly one divider",
    )?;
    for edge in edges {
        for end in ["a", "b"] {
            if edge[end][1] == 2. {
                edge[end][1] = json!(2.125);
            }
        }
    }
    let faces = expected["faces"]
        .as_array_mut()
        .ok_or("missing grille faces")?;
    check(
        faces.len() == 4,
        "retain two original panels and two copies",
    )?;
    for (i, face) in faces.iter_mut().enumerate() {
        let mut changed = 0;
        for point in face["vertices"]
            .as_array_mut()
            .ok_or("missing panel ring")?
        {
            if point[1] == 2. {
                point[1] = json!(2.125);
                changed += 1;
            }
        }
        check(
            changed == if i < 2 { 0 } else { 2 },
            "only the two copies meet at the edited edge",
        )?;
    }
    check(
        after["groups"].as_array().is_some_and(|r| r.len() == 1)
            && ["uid", "xform", "proto"]
                .into_iter()
                .all(|key| before["groups"][0][key] == after["groups"][0][key])
            && after["protos"] == json!([expected])
            && ["dimensions", "text_labels", "guides", "layers"]
                .into_iter()
                .all(|key| after[key] == before[key]),
        "move one shared edge and both incident loops by 125 mm, preserving all other geometry and annotations",
    )
}

impl Replay {
    pub(super) fn array_task_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<bool, String> {
        // Pick the face, M + Ctrl, review and cancel 2x, then confirm it.
        // The existing checks cover selection, adjacency, history and reopen.
        // Stop just before the existing sequence closes its reopened file.
        if n <= 80 {
            self.annotation_move_cycle(ctx, raw, n, STEM)?;
            return Ok(true);
        }
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let id = egui::Id::new(STEM);
        let remember = |k: &str, scene: Value| ctx.data_mut(|d| d.insert_temp(id.with(k), scene));
        let recall = |k: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(k)))
                .ok_or_else(|| format!("missing {k} at {n}"))
        };
        let shot = match n {
            84 => Some("divider"),
            88 => Some("shifted"),
            89 => Some("shift-undo"),
            99 => Some("reopened"),
            _ => None,
        };
        if let Some(label) = shot
            && Self::before_shortcut(ctx, id.with(n), || {
                let path = self.path.with_file_name(format!("{STEM}-{label}.png"));
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
            })
        {
            return Ok(false);
        }
        if !matches!(n, 93 | 94 | 100) {
            check(
                self.app.document_path.as_ref() == Some(&self.path.with_file_name(FILE)),
                "continue only in the reopened grille project",
            )?;
        }
        eprintln!(
            "{FILE} n={n} rows={:?} dirty={}",
            self.app.part_selection.as_ref().map(|p| p.counts()),
            self.app.dirty
        );
        match n {
            81..=83 | 96..=98 => {
                if n == 81 {
                    remember("original", self.stored_view_scene()?);
                }
                let (start, y) = if n < 96 { (81, 2.) } else { (96, 2.125) };
                self.pointer(
                    raw,
                    [0.5, y, 0.],
                    [None, Some(true), Some(false)][usize::from(n - start)],
                )?;
            }
            84 | 99 => {
                let scene = self.stored_view_scene()?;
                let y = if n == 84 { 2. } else { 2.125 };
                check(
                    !self.app.dirty
                        && self.app.selected_guides.is_empty()
                        && self.app.part_selection.as_ref().is_some_and(|p| {
                            p.partial()
                                && p.matches(&self.app.selected)
                                && p.counts() == [0, 1, 0]
                                && p.edges.len() == 1
                                && scene["groups"][0]["uid"] == p.id
                                && divider(&scene["protos"][0]["edges"][p.edges[0]], y)
                        }),
                    "pick only the divider between the two copies",
                )?;
                if n == 84 {
                    key(raw, Key::M, plain);
                } else {
                    check(
                        scene == recall("shifted")?,
                        "reselect the shifted edge without changing the file",
                    )?;
                    self.app.run(ctx, Action::CloseProject);
                }
            }
            85 => raw.events.push(Event::Text("0,125mm,0".into())),
            86 => key(raw, Key::Enter, plain),
            87 => key(raw, Key::Space, plain),
            88 => {
                let scene = self.stored_view_scene()?;
                check_shifted(&recall("original")?, &scene)?;
                check(
                    self.app.dirty && self.app.can_undo,
                    "one local edit after reopening",
                )?;
                remember("shifted", scene);
                key(raw, Key::Z, ctrl);
            }
            89 => {
                check(
                    !self.app.dirty
                        && self.app.can_redo
                        && self.stored_view_scene()? == recall("original")?,
                    "one undo restores the reopened layout",
                )?;
                key(raw, Key::Y, ctrl);
            }
            90 => {
                check(
                    self.app.dirty && self.stored_view_scene()? == recall("shifted")?,
                    "redo the same divider move",
                )?;
                key(raw, Key::S, ctrl);
            }
            91 => {}
            92 | 95 => {
                check(
                    !self.app.dirty && self.stored_view_scene()? == recall("shifted")?,
                    "save and reopen the revised grille with its neighbors",
                )?;
                if n == 92 {
                    self.app.run(ctx, Action::CloseProject);
                }
            }
            93 | 100 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to the untouched seed project",
            )?,
            94 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            _ => unreachable!(),
        }
        Ok(true)
    }
}
