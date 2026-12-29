// SPDX-License-Identifier: GPL-3.0-or-later
//! The left group can hold a loose sheet or the other shared instance.
use super::{Context, Key, Modifiers, RawInput, Replay, check, egui, json, key};
use crate::app::Action;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Left {
    Sheet,
    Instance,
}

impl Replay {
    pub(super) fn wrap_left(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
        left: Left,
        id: egui::Id,
    ) -> Result<(), String> {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        match n {
            1 if left == Left::Instance => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","as":"panel","size":[1,1]},
                    {"op":"make_component","target":{"ref":"panel"}},
                    {"op":"instance","target":{"ref":"panel"},"origin":[2,0,0]}
                ]}),
            )?,
            1 => self.app.replay_recipe(
                ctx,
                json!({"version":1,"action":"apply","unit":"m","steps":[
                    {"op":"rectangle","size":[1,1]},
                    {"op":"rectangle","as":"panel","origin":[2,0,0],"size":[1,1]},
                    {"op":"make_component","target":{"ref":"panel"}},
                    {"op":"instance","target":{"ref":"panel"},"origin":[4,0,0]}
                ]}),
            )?,
            4..=6 if left == Left::Instance => self.pointer(
                raw,
                [0.5, 0.5, 0.],
                [None, Some(true), Some(false)][usize::from(n - 4)],
            )?,
            7 if left == Left::Instance => {
                let components = self.app.component_targets();
                check(
                    self.app.selected.len() == 1
                        && components.len() == 1
                        && self.app.enabled(Action::MakeGroup, ctx),
                    "wrap the left instance",
                )?;
                ctx.data_mut(|d| d.insert_temp(id.with("peer"), json!(components[0])));
                key(raw, Key::G, ctrl);
            }
            8 if left == Left::Instance => check(
                self.app.selected.len() == 1 && self.app.component_targets().is_empty(),
                "left instance now belongs to an ordinary group",
            )?,
            4 | 5 => self.pointer(raw, [-0.125, -0.125, 0.], (n == 5).then_some(true))?,
            6 | 7 => self.pointer(raw, [1.125, 1.125, 0.], (n == 7).then_some(false))?,
            8 => {
                check(
                    self.app.selected.len() == 1 && self.app.enabled(Action::MakeGroup, ctx),
                    "wrap only the left panel",
                )?;
                key(raw, Key::G, ctrl);
            }
            _ => unreachable!(),
        }
        Ok(())
    }
}
