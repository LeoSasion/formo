// SPDX-License-Identifier: GPL-3.0-or-later
//! Leave a loose sheet beside two wrappers. Release A(2,4), B(6) and sheet 8, then move only A.
use super::{Context, Event, Key, Modifiers, RawInput, Replay, Value, check, egui, json, key};
use crate::app::{Action, Gesture};

impl Replay {
    pub(super) fn mixed_nested_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<bool, String> {
        const FILE: &str = "mixed-nested.fm";
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let remember = |name: &str, v: Value| ctx.data_mut(|d| d.insert_temp(id.with(name), v));
        let recall = |name: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(name)))
                .ok_or_else(|| format!("missing {name} at {n}"))
        };
        let shot = match n {
            25 => Some("mixed"),
            26 => Some("released"),
            27 => Some("undo"),
            37 => Some("picked"),
            44 => Some("moved"),
            52 => Some("reopened"),
            _ => None,
        };
        if let Some(label) = shot
            && Self::before_shortcut(ctx, id.with(n), || {
                let path = self
                    .path
                    .with_file_name(format!("mixed-nested-{label}.png"));
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
            })
        {
            return Ok(false);
        }

        // Slot IDs are recorded before each wrapper is built. Check every direct parent
        // and each sheet's world edges independently of the outliner display order.
        let verify = |nested: bool, dy: f32| -> Result<Value, String> {
            let keys = recall("sheets")?;
            let a = recall("a")?;
            let b = recall("b")?;
            let outer = recall("outer")?;
            let right = recall("right")?;
            let rows = &self.app.outliner_groups;
            let parent = |uid: &Value, owner: Option<&Value>| {
                rows.iter().any(|r| {
                    !r.component
                        && *uid == r.id
                        && r.parent.as_deref() == owner.and_then(Value::as_str)
                })
            };
            check(
                self.app.edit_path.is_empty()
                    && rows.len() == if nested { 9 } else { 7 }
                    && parent(&keys[0], None)
                    && parent(&keys[1], Some(&a))
                    && parent(&keys[2], Some(&a))
                    && parent(&keys[3], Some(&b))
                    && parent(&keys[4], nested.then_some(&right))
                    && parent(&a, nested.then_some(&outer))
                    && parent(&b, nested.then_some(&outer))
                    && (!nested || (parent(&outer, None) && parent(&right, None))),
                "preserve both subgroups, their members and both independent sheets",
            )?;
            let session = self.app.session.clone().ok_or("missing session")?;
            let mesh = self
                .app
                .native
                .as_ref()
                .ok_or("missing host")?
                .run(crate::native::Job::Refresh(session))
                .map_err(|e| format!("{e:?}"))?
                .mesh
                .ok_or("missing display mesh")?;
            check(mesh.edges.len() == 20, "five intact sheets")?;
            for (x, y) in [(0., 0.), (2., dy), (4., dy), (6., 0.), (8., 0.)] {
                let rim = [
                    [x, y, 0.],
                    [x + 1., y, 0.],
                    [x + 1., y + 1., 0.],
                    [x, y + 1., 0.],
                    [x, y, 0.],
                ];
                for pair in rim.windows(2) {
                    check(
                        mesh.edges
                            .iter()
                            .any(|e| e.points.contains(&pair[0]) && e.points.contains(&pair[1])),
                        &format!("missing edge {pair:?} at {n}"),
                    )?;
                }
            }
            if matches!(n, 25..=28) {
                let wanted = if nested {
                    [&outer, &right, &keys[0]]
                } else {
                    [&a, &b, &keys[4]]
                };
                check(
                    self.app.selected.len() == 3
                        && wanted
                            .iter()
                            .all(|uid| self.app.selected.iter().any(|s| **uid == *s)),
                    "exact wrapper and companion selection, or only the three released members",
                )?;
            }
            self.stored_view_scene()
        };
        eprintln!(
            "{FILE} {n} selected={:?} rows={} tool={:?} gesture={} input={:?}",
            self.app.selected,
            self.app.outliner_groups.len(),
            self.app.tool,
            match self.app.gesture {
                Gesture::Idle => "idle",
                Gesture::Move { .. } => "move",
                Gesture::Rotate { .. } => "rotate",
                Gesture::MoveLinked { .. } => "linked",
                _ => "other",
            },
            self.app.value_text
        );
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, FILE)?,
            1 => {
                let steps = (0..5)
                    .map(|i| json!({"op":"rectangle","origin":[2*i,0,0],"size":[1,1]}))
                    .collect::<Vec<_>>();
                self.app.replay_recipe(
                    ctx,
                    json!({"version":1,"action":"apply","unit":"m","steps":steps}),
                )?;
            }
            4..=23 => {
                let i = usize::from((n - 4) / 5);
                let (lo, hi, count, name) = [
                    (2., 5., 2, "a"),
                    (6., 7., 1, "b"),
                    (2., 7., 2, "outer"),
                    (8., 9., 1, "right"),
                ][i];
                if n == 4 {
                    let mut sheets = Vec::new();
                    for x in [0., 2., 4., 6., 8.] {
                        let sheet = self
                            .app
                            .objects
                            .iter()
                            .find(|o| o.bounds.is_some_and(|[p, _]| p[0] == x))
                            .ok_or("missing sheet")?;
                        sheets.push(&sheet.id);
                    }
                    remember("sheets", json!(sheets));
                }
                if matches!(n, 9 | 14 | 19) {
                    let [selected] = self.app.selected.as_slice() else {
                        return Err("expected one new wrapper".into());
                    };
                    remember(["a", "b", "outer"][i - 1], json!(selected));
                }
                match (n - 4) % 5 {
                    k @ (0 | 1) => {
                        self.pointer(raw, [lo - 0.125, -0.125, 0.], (k == 1).then_some(true))?
                    }
                    k @ (2 | 3) => {
                        self.pointer(raw, [hi + 0.125, 1.125, 0.], (k == 3).then_some(false))?
                    }
                    _ => {
                        check(
                            self.app.selected.len() == count
                                && self.app.enabled(Action::MakeGroup, ctx),
                            &format!("window for {name}"),
                        )?;
                        key(raw, Key::G, ctrl);
                    }
                }
            }
            24 => {
                let [right] = self.app.selected.as_slice() else {
                    return Err("expected the right wrapper".into());
                };
                remember("right", json!(right));
                key(raw, Key::A, ctrl);
            }
            25 => {
                remember("original", verify(true, 0.)?);
                remember("pick", json!(self.app.selected));
                check(
                    self.app.enabled(Action::Explode, ctx),
                    "release two ordinary outer wrappers",
                )?;
                key(raw, Key::G, ctrl | Modifiers::SHIFT);
            }
            26 => {
                remember("flat", verify(false, 0.)?);
                key(raw, Key::Z, ctrl);
            }
            27 => {
                check(
                    verify(true, 0.)? == recall("original")?
                        && json!(self.app.selected) == recall("pick")?
                        && self.app.can_redo,
                    "restore mixed selection and wrappers in one undo",
                )?;
                key(raw, Key::Y, ctrl);
            }
            28 | 46 => {
                let moved = n == 46;
                check(
                    verify(false, if moved { 0.125 } else { 0. })?
                        == recall(if moved { "moved" } else { "flat" })?,
                    "exact redo",
                )?;
                key(raw, Key::S, ctrl);
            }
            29 | 47 => {}
            30 | 48 | 53 => {
                check(
                    !self.app.dirty
                        && self.stored_view_scene()?
                            == recall(if n == 30 { "flat" } else { "moved" })?,
                    "close only the saved model",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            31 | 49 | 54 => check(
                self.app.objects.is_empty() && self.app.document_path.as_ref() == Some(&self.path),
                "back to seed",
            )?,
            32 | 50 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            33 | 51 => {
                let moved = n == 51;
                check(
                    verify(false, if moved { 0.125 } else { 0. })?
                        == recall(if moved { "moved" } else { "flat" })?,
                    "reopen exact hierarchy and geometry",
                )?;
            }
            34..=36 | 38..=40 => {
                if n == 38 {
                    remember("base", json!(matches!(self.app.gesture, Gesture::Idle)));
                }
                if n < 37 || recall("base")? == true {
                    let i = usize::from(if n < 37 { n - 34 } else { n - 38 });
                    // The wide subgroup has a red turn grip at (2.6, 0.5).
                    // Its screen radius can include the first sheet's center.
                    let point = if n < 37 {
                        [2.5, 0.5, 0.]
                    } else {
                        [2.25, 0.25, 0.]
                    };
                    self.pointer(raw, point, [None, Some(true), Some(false)][i])?;
                }
            }
            37 => {
                check(
                    self.app.selected.len() == 1
                        && recall("a")? == self.app.selected[0]
                        && !self.app.local_selection(),
                    "one click selects the original subgroup A",
                )?;
                key(raw, Key::M, plain);
            }
            41 => {
                check(
                    matches!(self.app.gesture, Gesture::Move { .. }),
                    "ordinary base point starts a group move, not a turn",
                )?;
                raw.events.push(Event::Text("0,125mm,0".into()));
            }
            42 => {
                check(
                    self.app.value_text == "0,125mm,0",
                    "full displacement input",
                )?;
                key(raw, Key::Enter, plain);
            }
            43 => key(raw, Key::Space, plain),
            44 => {
                remember("moved", verify(false, 0.125)?);
                key(raw, Key::Z, ctrl);
            }
            45 => {
                check(verify(false, 0.)? == recall("flat")?, "undo just A's move")?;
                key(raw, Key::Y, ctrl);
            }
            52 => {}
            _ => unreachable!(),
        }
        Ok(true)
    }
}
