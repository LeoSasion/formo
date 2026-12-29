// SPDX-License-Identifier: GPL-3.0-or-later
//! Open the sole closed object in a mixed selection, never an arbitrary sibling.
use super::{
    Context, Event, Key, Modifiers, PointerButton, RawInput, Replay, Value, check, egui, json, key,
    preferences::click,
};
use crate::app::Action;

impl Replay {
    pub(super) fn enter_mixed_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "enter-mixed.fm";
        const ITEM: &str = "qa-context-enter";
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let capture = |name: &str| {
            let path = self.path.with_file_name(format!("enter-mixed-{name}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let history = || {
            json!([
                self.app.modeling.revision(),
                self.app.can_undo,
                self.app.can_redo,
                self.app.dirty
            ])
        };
        let saved = || {
            ctx.data(|d| d.get_temp::<Value>(id))
                .ok_or_else(|| "missing original mixed model".to_string())
        };
        let unchanged = |original: &Value| {
            let scene = self.stored_view_scene()?;
            check(
                scene["groups"] == original["groups"]
                    && scene["protos"] == original["protos"]
                    && (n == 48 || history() == original["history"]),
                "entering or leaving a group must not edit the document or its history",
            )
        };
        let mixed = |group: bool, component: bool, edge: bool| {
            let original = saved()?;
            let ids = &original["ids"];
            let parts = self.app.part_selection.as_ref().ok_or("lost loose pick")?;
            let (whole, loose) = parts.split_owners();
            check(
                self.app.edit_path.is_empty()
                    && self.app.python_console.edit_ids.is_empty()
                    && parts.matches(&self.app.selected)
                    && parts.counts() == if edge { [0, 1, 0] } else { [0, 0, 1] }
                    && loose.len() == 1
                    && loose.keys().any(|s| ids[2] == s.as_str())
                    && whole.len() == usize::from(group) + usize::from(component)
                    && whole.iter().any(|s| ids[1] == s.as_str()) == group
                    && whole.iter().any(|s| ids[3] == s.as_str()) == component
                    && self.app.enabled(Action::EnterGroup, ctx) == (group != component),
                "loose geometry and the exact closed targets control entry",
            )?;
            unchanged(&original)
        };
        eprintln!(
            "{FILE} {n} depth={} instances={:?}",
            self.app.edit_path.len(),
            self.app.edit_instances
        );
        match n {
            0 | 2 | 3 => self.child_values_cycle(ctx, raw, n, FILE)?,
            1 => self.app.replay_recipe(
                ctx,
                json!({
                    "version":1,"action":"apply","unit":"m","steps":[
                        {"op":"rectangle","as":"a","name":"Panel","size":[1,1]},
                        {"op":"make_component","target":{"ref":"a"}},
                        {"op":"place_assembly","name":"Room","children":[
                            {"op":"instance","target":{"ref":"a"},"origin":[2,0,0]}
                        ]},
                        {"op":"rectangle","size":[1,1],"origin":[4,0,0]},
                        {"op":"rectangle","as":"b","name":"Door","size":[1,1],"origin":[6,0,0]},
                        {"op":"make_component","target":{"ref":"b"}}
                    ]
                }),
            )?,
            4 => key(raw, Key::S, ctrl),
            5 => {}
            6 => {
                check(
                    !self.app.dirty && self.app.objects.len() == 4,
                    "save the fixture",
                )?;
                let scene = self.stored_view_scene()?;
                let ids = self.app.objects.iter().map(|o| &o.id).collect::<Vec<_>>();
                let original = json!({
                    "ids":ids,"history":history(),"groups":scene["groups"],"protos":scene["protos"]
                });
                ctx.data_mut(|d| d.insert_temp(id, original));
            }
            7..=12 | 17..=22 | 24..=26 | 34..=42 => {
                let (start, x, add) = match n {
                    7..=9 => (7, 4., false),
                    10..=12 => (10, 2.5, true),
                    17..=19 => (17, 6.5, false),
                    20..=22 => (20, 4.5, true),
                    24..=26 => (24, 4.5, false),
                    34..=36 => (34, 4.5, false),
                    37..=39 => (37, 2.5, true),
                    _ => (40, 6.5, true),
                };
                let button = [None, Some(true), Some(false)][usize::from(n - start)];
                self.pointer(raw, [x, 0.5, 0.], button)?;
                if add {
                    raw.modifiers = ctrl;
                }
                if let Some(Event::PointerButton {
                    button, modifiers, ..
                }) = raw.events.last_mut()
                {
                    if add {
                        *modifiers = ctrl;
                    } else if start == 24 {
                        *button = PointerButton::Secondary;
                    }
                }
            }
            13 | 43 => {
                mixed(true, n == 43, n == 13)?;
                key(raw, Key::Enter, ctrl);
            }
            14 | 31 => {
                let original = saved()?;
                let component = n == 31;
                let path = &self.app.python_console.edit_ids;
                check(
                    self.app.edit_path.len() == 1
                        && path.len() == 1
                        && original["ids"][if component { 3 } else { 1 }] == path[0]
                        && self.app.edit_instances == component.then_some(1)
                        && self.app.selected.is_empty()
                        && self.app.part_selection.is_none(),
                    "enter only the requested group or component without the loose pick",
                )?;
                unchanged(&original)?;
                capture(if component { "component" } else { "group" });
            }
            15 | 32 => key(raw, Key::Escape, Modifiers::NONE),
            16 | 33 => {
                let original = saved()?;
                check(
                    self.app.edit_path.is_empty()
                        && self.app.python_console.edit_ids.is_empty()
                        && self.app.edit_instances.is_none()
                        && self.app.part_selection.is_none()
                        && !self
                            .app
                            .selected
                            .iter()
                            .any(|s| original["ids"][2] == s.as_str()),
                    "Escape returns to root without the loose geometry",
                )?;
                unchanged(&original)?;
            }
            23 => {
                mixed(false, true, false)?;
                ctx.data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new(ITEM)));
            }
            27 => {
                mixed(false, true, false)?;
                capture("menu");
            }
            28..=30 => click(ctx, raw, n - 28, ITEM)?,
            44 => {
                mixed(true, true, false)?;
                capture("blocked");
            }
            45 => self.app.run(ctx, Action::CloseProject),
            46 | 49 => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "return to the seed project",
            )?,
            47 => self.child_values_cycle(ctx, raw, 46, FILE)?,
            48 => {
                unchanged(&saved()?)?;
                check(
                    !self.app.dirty && self.app.edit_path.is_empty(),
                    "reopen at root",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}
