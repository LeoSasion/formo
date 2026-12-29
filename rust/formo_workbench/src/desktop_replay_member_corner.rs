// SPDX-License-Identifier: GPL-3.0-or-later
//! A covered corner must survive undo of one reviewed member removal.
use super::{
    Context, Event, Key, Modifiers, RawInput, Replay, Value, check, egui, json, key,
    preferences::click,
};
use crate::app::{Action, actions::Dialog};

fn sibling(scene: &Value, removed: &Value) -> Result<Value, String> {
    let roots = scene["groups"].as_array().ok_or("missing group")?;
    let rows = scene["groups"][0]["children"]
        .as_array()
        .ok_or("missing members")?;
    check(
        roots.len() == 1 && rows.iter().filter(|r| r["uid"] != *removed).count() == 1,
        "one parent and one unaffected sibling",
    )?;
    let mut row = rows
        .iter()
        .find(|r| r["uid"] != *removed)
        .ok_or("missing sibling")?
        .clone();
    // Resolve the prototype before comparing; saving can renumber mesh slots.
    let slot = row["proto"].as_u64().ok_or("missing sibling prototype")? as usize;
    let mesh = &scene["protos"][slot];
    check(
        mesh["faces"].as_array().is_some_and(|f| f.len() == 1)
            && mesh["edges"].as_array().is_some_and(|e| e.len() == 4),
        "complete surviving rectangle",
    )?;
    row["proto"] = mesh.clone();
    Ok(json!([roots[0]["uid"], roots[0]["xform"], row]))
}

impl Replay {
    pub(super) fn member_corner_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "member-corner.fm";
        const REVIEW: &str = "qa-review-deletion";
        const GROUP: &str = "qa-review-mixed-group";
        const NESTED: &str = "qa-review-nested-group";
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let capture = |label: &str| {
            let path = self
                .path
                .with_file_name(format!("member-corner-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let remember =
            |name: &str, value: Value| ctx.data_mut(|d| d.insert_temp(id.with(name), value));
        let recall = |name: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(name)))
                .ok_or_else(|| format!("missing {name} at {n}"))
        };
        let pick = || -> Result<Value, String> {
            let p = self
                .app
                .part_selection
                .as_ref()
                .ok_or("missing member selection")?;
            check(
                self.app.edit_path.len() == 1
                    && self.app.selected.len() == 1
                    && p.matches(&self.app.selected)
                    && !p.closed()
                    && p.counts() == [1, 4, 1]
                    && p.vertices[0].1.to_array() == [1., 1., 0.]
                    && self
                        .app
                        .outliner_groups
                        .iter()
                        .filter(|r| r.depth == 1)
                        .count()
                        == 2,
                "left panel, its rim and its upper right corner in a two-member group",
            )?;
            Ok(json!([p.id, p.split_owners(), p.grip.anchor.position]))
        };
        let history = || {
            json!([
                self.app.modeling.revision(),
                self.app.can_undo,
                self.app.can_redo,
                self.app.dirty
            ])
        };
        let unchanged = || {
            check(
                pick()? == recall("pick")?
                    && self.stored_view_scene()? == recall("before")?
                    && history() == recall("history")?,
                "review and cancellation preserve selection, anchor, scene and history",
            )
        };
        let remaining = || -> Result<Value, String> {
            let scene = self.stored_view_scene()?;
            let removed = &recall("pick")?[0];
            check(
                scene["groups"][0]["children"]
                    .as_array()
                    .is_some_and(|c| c.len() == 1)
                    && sibling(&scene, removed)? == recall("sibling")?
                    && self
                        .app
                        .outliner_groups
                        .iter()
                        .all(|row| *removed != row.id),
                "leave the original parent, sibling, and its exact mesh and placement",
            )?;
            Ok(scene)
        };
        eprintln!(
            "{FILE} {n} depth={} selected={:?} pick={:?}",
            self.app.edit_path.len(),
            self.app.selected,
            self.app
                .part_selection
                .as_ref()
                .map(|p| (p.counts(), p.grip.anchor.position))
        );
        match n {
            0..=5 => self.nested_review_cycle(ctx, raw, n, FILE)?,
            // Enter on the right so the next double click at the left is independent.
            6..=15 => {
                let i = (n - 6) % 5;
                if n == 11 {
                    check(
                        self.app.edit_path.len() == 1 && self.app.objects.len() == 2,
                        "double click opens the ordinary parent",
                    )?;
                }
                self.pointer(
                    raw,
                    [if n < 11 { 2.5 } else { 0.5 }, 0.5, 0.],
                    (i != 0).then_some(i % 2 == 1),
                )?;
            }
            16..=18 => {
                if n == 16 {
                    check(
                        self.app
                            .part_selection
                            .as_ref()
                            .is_some_and(|p| p.counts() == [0, 4, 1]),
                        "select the entire left panel",
                    )?;
                }
                self.pointer(
                    raw,
                    [1., 1., 0.],
                    [None, Some(true), Some(false)][usize::from(n - 16)],
                )?;
                raw.modifiers = ctrl;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = ctrl;
                }
            }
            19 | 24 => {
                if n == 19 {
                    let original = pick()?;
                    let scene = self.stored_view_scene()?;
                    check(
                        scene["groups"][0]["children"]
                            .as_array()
                            .is_some_and(|rows| {
                                rows.len() == 2 && rows.iter().any(|r| r["uid"] == original[0])
                            }),
                        "the hit identifies exactly one child",
                    )?;
                    remember("sibling", sibling(&scene, &original[0])?);
                    remember("before", scene);
                    remember("history", history());
                    remember("pick", original);
                }
                unchanged()?;
                check(
                    self.app.dialog.is_none() && self.app.enabled(Action::Delete, ctx),
                    "one removable member",
                )?;
                ctx.data_mut(|d| {
                    for name in [REVIEW, GROUP, NESTED] {
                        d.remove::<egui::Pos2>(egui::Id::new(name));
                    }
                });
                key(raw, Key::Delete, plain);
            }
            20..=22 | 25..=29 => {
                unchanged()?;
                check(
                    matches!(self.app.dialog, Some(Dialog::Remove(_))),
                    "member removal review",
                )?;
                if matches!(n, 21 | 22 | 26..=29) {
                    check(
                        ctx.data(|d| {
                            d.get_temp::<egui::Pos2>(egui::Id::new(REVIEW)).is_some()
                                && [GROUP, NESTED].iter().all(|key| {
                                    d.get_temp::<egui::Pos2>(egui::Id::new(*key)).is_none()
                                })
                        }),
                        "require the member action and refuse a group review",
                    )?;
                }
                match n {
                    21 => capture("review"),
                    22 => key(raw, Key::Escape, plain),
                    27..=29 => click(ctx, raw, n - 27, REVIEW)?,
                    _ => {}
                }
            }
            23 => {
                unchanged()?;
                check(self.app.dialog.is_none(), "cancel the first review")?;
                capture("cancel");
            }
            30 | 34 => {
                let scene = remaining()?;
                check(
                    self.app.dialog.is_none()
                        && self.app.edit_path.len() == 1
                        && self.app.selected.is_empty()
                        && self.app.part_selection.is_none(),
                    "member removal clears picks and keeps the parent open",
                )?;
                if n == 30 {
                    remember("after", scene);
                    capture("remaining");
                } else {
                    check(scene == recall("after")?, "redo the same member removal")?;
                }
            }
            31 => key(raw, Key::Z, ctrl),
            32 => {
                check(
                    self.app.can_redo
                        && self.stored_view_scene()? == recall("before")?
                        && pick()? == recall("pick")?,
                    "one undo restores the exact face, edges, explicit point and grip anchor",
                )?;
                capture("undo");
            }
            33 => key(raw, Key::Y, ctrl),
            35 => self.app.run(ctx, Action::LeaveGroup),
            36 => {
                check(
                    self.app.edit_path.is_empty() && self.app.dirty,
                    "save from root",
                )?;
                remember("saved", remaining()?);
                key(raw, Key::S, ctrl);
            }
            37 => {}
            38 | 42 => {
                check(
                    !self.app.dirty && remaining()? == recall("saved")?,
                    "save and reopen the verified surviving member",
                )?;
                if n == 42 {
                    capture("reopened");
                }
            }
            39 | 43 => self.app.run(ctx, Action::CloseProject),
            40 | 44 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to empty seed",
            )?,
            41 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            _ => unreachable!(),
        }
        Ok(())
    }
}
