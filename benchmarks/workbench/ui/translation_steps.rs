// Included only in the diagnostic copy of the instance client.
impl Workbench {
    fn check_translation_state(&mut self, ctx: &Context, groups: &[String]) {
        let step = self.trace.cmds.len();
        let mut selected = self.selected.clone();
        selected.sort();
        self.trace.states.push(json!({
            "geometry": self.viewport.translation_state(),
            "objects": self.objects.iter().map(|o| json!([o.id, o.bounds, o.editable])).collect::<Vec<_>>(),
            "selected": selected, "can_undo": self.can_undo, "can_redo": self.can_redo,
            "dirty": self.dirty,
        }));
        let next = match step {
            0 | 3 => Some(json!({"op":"move","ids":groups,"delta":[0.125,0,0]})),
            1 | 6 | 9 => Some(json!({"op":"undo"})),
            2 | 7 | 10 => Some(json!({"op":"redo"})),
            4 => Some(json!({"op":"move","ids":[groups[0]],"delta":[0,0.25,0]})),
            5 => Some(json!({"op":"move","ids":groups,"delta":[-0.125,0,0]})),
            8 => Some(json!({"op":"move","ids":groups,"delta":[0.037,-0.011,0.023]})),
            // Same displacement produced by the 82 × 21 px real pointer trajectory.
            11 => Some(json!({"op":"move","ids":groups,"delta":[1.6686601638793945,-0.6874141693115234,0]})),
            12 => Some(json!({"op":"move","ids":groups,"delta":[-1.6686601638793945,0.6874141693115234,0]})),
            _ => None,
        };
        if let Some(command) = next && self.error.is_none() {
            self.trace.active = true;
            self.edit(ctx, command);
        } else {
            self.finish_trace(ctx, json!({
                "adapter": self.trace.adapter, "commands":self.trace.cmds,
                "states":self.trace.states,"error":self.error,
            }));
        }
    }
}
