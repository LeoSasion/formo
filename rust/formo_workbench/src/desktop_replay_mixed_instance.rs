// SPDX-License-Identifier: GPL-3.0-or-later
//! Release one or both members of a component family from ordinary groups.
use super::mixed_families::Left;
use super::{Context, Event, Key, Modifiers, RawInput, Replay, Value, check, egui, json, key};
use crate::app::Action;

impl Replay {
    pub(super) fn mixed_instance_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        left: Left,
    ) -> Result<bool, String> {
        let both = left == Left::Instance;
        let (file, name, count, right_x) = if both {
            ("explode-families.fm", "mixed-families", 2, 2.5)
        } else {
            ("mixed-instance.fm", "mixed-instance", 3, 4.5)
        };
        let id = egui::Id::new(file);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let plain = Modifiers::NONE;
        let remember = |label: &str, data: Value| {
            ctx.data_mut(|d| d.insert_temp(id.with(label), data));
        };
        let recall = |label: &str| {
            ctx.data(|d| d.get_temp::<Value>(id.with(label)))
                .ok_or_else(|| format!("missing {label} at {n}"))
        };
        let capture = |label: &str| {
            let path = self.path.with_file_name(format!("{name}-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };

        let panels = |dy: f32| -> Result<(), String> {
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
            check(mesh.edges.len() == 4 * count, "all sheets complete")?;
            for i in 0..count {
                let (x, y) = (2. * i as f32, if i + 1 == count { dy } else { 0. });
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
            Ok(())
        };
        let wrapped = || -> Result<Value, String> {
            panels(0.)?;
            let rows = &self.app.outliner_groups;
            let ids = &self.app.selected;
            let leaf = recall("leaf")?;
            let family = rows.iter().filter(|r| r.component).collect::<Vec<_>>();
            check(
                ids.len() == 2
                    && self.app.component_targets().is_empty()
                    && self.app.edit_path.is_empty()
                    && ids.iter().all(|id| {
                        rows.iter()
                            .any(|r| &r.id == id && r.parent.is_none() && !r.component)
                            && rows
                                .iter()
                                .filter(|r| r.parent.as_ref() == Some(id))
                                .count()
                                == 1
                    })
                    && family.len() == 2
                    && family[0].definition.is_some()
                    && family[0].definition == family[1].definition
                    && family.iter().any(|r| {
                        leaf == r.id && r.parent.as_ref().is_some_and(|id| ids.contains(id))
                    })
                    && self.app.enabled(Action::Explode, ctx),
                "only two ordinary wrappers selected, one child each",
            )?;
            if both {
                let peer = recall("peer")?;
                check(
                    peer != leaf
                        && family.iter().any(|r| {
                            peer == r.id && r.parent.as_ref().is_some_and(|id| ids.contains(id))
                        }),
                    "other instance wrapped separately",
                )?;
                return Ok(json!({"peer":peer,"child":peer,"scene":self.stored_view_scene()?}));
            }
            let peer = family
                .iter()
                .find(|r| r.parent.is_none())
                .ok_or("missing outside peer")?;
            let child = rows
                .iter()
                .find(|r| r.parent.is_some() && !r.component)
                .ok_or("missing sheet member")?;
            Ok(json!({"peer":peer.id,"child":child.id,"scene":self.stored_view_scene()?}))
        };
        let flat = |dy: f32, selected: bool| -> Result<Value, String> {
            panels(dy)?;
            let expected = recall("grouped")?;
            let leaf = recall("leaf")?;
            let scene = self.stored_view_scene()?;
            let roots = scene["groups"].as_array().ok_or("missing root rows")?;
            let peer = roots
                .iter()
                .find(|row| row["uid"] == expected["peer"])
                .ok_or("lost peer")?;
            let instance = roots
                .iter()
                .find(|row| row["uid"] == leaf)
                .ok_or("lost instance")?;
            let family = self
                .app
                .outliner_groups
                .iter()
                .filter(|r| r.component)
                .collect::<Vec<_>>();
            check(
                roots.len() == count
                    && peer["component"] == true
                    && instance["component"] == true
                    && peer["proto"].is_u64()
                    && peer["proto"] == instance["proto"]
                    && self.app.outliner_groups.iter().all(|r| r.parent.is_none())
                    && family.len() == 2
                    && family[0].definition.is_some()
                    && family[0].definition == family[1].definition,
                "both original component IDs still share the same definition",
            )?;
            if selected {
                let components = self.app.component_targets();
                check(
                    self.app.selected.len() == 2
                        && components.len() == if both { 2 } else { 1 }
                        && components.iter().any(|id| leaf == *id)
                        && self.app.selected.iter().any(|id| expected["child"] == *id),
                    "select the two released members only",
                )?;
            }
            Ok(scene)
        };
        let shot = match n {
            16 => Some("wrappers"),
            17 => Some("released"),
            18 => Some("undo"),
            37 => Some("moved"),
            _ => None,
        };
        if let Some(label) = shot
            && Self::before_shortcut(ctx, id.with(n), || capture(label))
        {
            return Ok(false);
        }
        eprintln!(
            "{file} {n} selected={:?} components={:?}",
            self.app.selected,
            self.app.component_targets()
        );
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, file)?,
            1 | 4..=8 => self.wrap_left(ctx, raw, n, left, id)?,
            9..=11 | 27..=29 => self.pointer(
                raw,
                [right_x, 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(if n < 12 { n - 9 } else { n - 27 })],
            )?,
            12 => {
                let components = self.app.component_targets();
                check(
                    self.app.selected.len() == 1
                        && components.len() == 1
                        && self.app.enabled(Action::MakeGroup, ctx),
                    "wrap just the right instance",
                )?;
                remember("leaf", json!(components[0]));
                key(raw, Key::G, ctrl);
            }
            // Right wrapper selected by Ctrl+G, add the left wrapper in reverse order.
            13..=15 => {
                if n == 13 {
                    check(
                        self.app.selected.len() == 1 && self.app.component_targets().is_empty(),
                        "the new wrapper is ordinary",
                    )?;
                }
                self.pointer(
                    raw,
                    [0.5, 0.5, 0.],
                    [None, Some(true), Some(false)][usize::from(n - 13)],
                )?;
                raw.modifiers = ctrl;
                if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                    *modifiers = ctrl;
                }
            }
            16 => {
                remember("grouped", wrapped()?);
                key(raw, Key::G, ctrl | Modifiers::SHIFT);
            }
            17 => {
                remember("flat", flat(0., true)?);
                key(raw, Key::Z, ctrl);
            }
            18 => {
                check(
                    self.app.can_redo && wrapped()? == recall("grouped")?,
                    "undo restores the same wrappers and children",
                )?;
                key(raw, Key::Y, ctrl);
            }
            19 => {
                check(
                    flat(0., true)? == recall("flat")?,
                    "redo releases both members",
                )?;
                key(raw, Key::S, ctrl);
            }
            20 | 40 => {}
            21 | 41 | 45 => {
                let moved = n != 21;
                check(
                    !self.app.dirty
                        && flat(if moved { 0.125 } else { 0. }, false)?
                            == recall(if moved { "moved" } else { "flat" })?,
                    "only close a saved model with both linked components",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            22 | 42 | 46 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to seed",
            )?,
            23 | 43 => self.child_values_cycle(ctx, raw, 46, file)?,
            24 => {
                check(
                    flat(0., false)? == recall("flat")?,
                    "reopen the linked instance",
                )?;
                capture("reopened");
            }
            25 => key(raw, Key::Space, plain),
            26 => key(raw, Key::Escape, plain),
            30 => {
                let components = self.app.component_targets();
                check(
                    self.app.selected.len() == 1
                        && components.len() == 1
                        && recall("leaf")? == components[0],
                    "select only the released instance after reopening",
                )?;
                key(raw, Key::M, plain);
            }
            31..=33 => {
                if n == 31 {
                    remember(
                        "base",
                        json!(matches!(self.app.gesture, crate::app::Gesture::Idle)),
                    );
                }
                if recall("base")? == true {
                    self.pointer(
                        raw,
                        [right_x, 0.5, 0.],
                        [None, Some(true), Some(false)][usize::from(n - 31)],
                    )?;
                }
            }
            34 => raw.events.push(Event::Text("0,125mm,0".into())),
            35 => key(raw, Key::Enter, plain),
            36 => key(raw, Key::Space, plain),
            37 => {
                remember("moved", flat(0.125, false)?);
                key(raw, Key::Z, ctrl);
            }
            38 => {
                check(
                    flat(0., false)? == recall("flat")?,
                    "undo only the instance move",
                )?;
                key(raw, Key::Y, ctrl);
            }
            39 => {
                check(
                    flat(0.125, false)? == recall("moved")?,
                    "redo only the instance move",
                )?;
                key(raw, Key::S, ctrl);
            }
            44 => {
                check(
                    flat(0.125, false)? == recall("moved")?,
                    "reopen the moved instance with stationary peer",
                )?;
                capture("linked");
            }
            _ => unreachable!(),
        }
        Ok(true)
    }
}
