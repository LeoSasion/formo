//! Exercise component ACKs through the Workbench event queue.
use super::*;

#[derive(Default)]
pub(super) struct Trace {
    adapter: Value,
    pub(super) active: bool,
    pub(super) cmds: Vec<String>,
    near: String,
    states: Vec<Value>,
    acks: Vec<Value>,
    done: bool,
}

impl Trace {
    pub(super) fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let gpu = cc.wgpu_render_state.as_ref().unwrap().adapter.get_info();
        Self {
            adapter: json!({"name":gpu.name,"backend":format!("{:?}",gpu.backend)}),
            ..Self::default()
        }
    }

    pub(super) fn ack(&mut self, snapshot: &Snapshot) {
        self.acks.push(json!({
            "placement_only":snapshot.placement_only,
            "splices":snapshot.group_splices.is_some(),
            "returned_primitives":snapshot.mesh.as_ref().map(|g| [g.triangles.len(),g.edges.len()]),
            "targets":snapshot.objects.as_ref().map(|objs| objs.iter().map(|o| &o.id).collect::<Vec<_>>()),
        }));
    }
}

impl Workbench {
    pub(super) fn trace_tick(&mut self, ctx: &Context, _: Option<f32>) {
        if self.trace.done || self.session.is_none() || self.busy {
            return;
        }
        let benches = self
            .objects
            .iter()
            .filter(|o| o.name == "Bench")
            .collect::<Vec<_>>();
        let step = self.trace.cmds.len();
        if step == 1 && benches.len() == 1 {
            self.trace.near.clone_from(&benches[0].id);
        }
        self.trace.states.push(json!({
            "step":step, "error":self.error,
            "benches":benches.iter().map(|o| json!({"id":o.id,"bounds":o.bounds})).collect::<Vec<_>>(),
            "can_undo":self.can_undo,"can_redo":self.can_redo,
        }));
        let id = &self.trace.near;
        let next = match step {
            0 => Some(
                json!({"op":"component_place","source":"builtin","id":"banco","point":[2,-4,0]}),
            ),
            1 => Some(
                json!({"op":"component_place","source":"builtin","id":"banco","point":[5,-4,1]}),
            ),
            2 => Some(json!({"op":"move","ids":[id],"delta":[1,2,0.5]})),
            3 => Some(
                json!({"op":"rotate","ids":[id],"center":[0,0,0],"axis":[0,0,1],"angle_deg":90}),
            ),
            4 => Some(json!({"op":"scale","ids":[id],"center":[0,0,0],"factor":[-1,1,1]})),
            5 => Some(json!({"op":"undo"})),
            6 => Some(json!({"op":"redo"})),
            _ => None,
        };
        if let Some(command) = next
            && self.error.is_none()
        {
            self.trace.active = true;
            self.edit(ctx, command);
            return;
        }
        let data = json!({"adapter":self.trace.adapter, "commands":self.trace.cmds,
            "near":self.trace.near,"states":self.trace.states,"acks":self.trace.acks,"error":self.error});
        self.finish_trace(ctx, data);
    }

    fn finish_trace(&mut self, ctx: &Context, data: Value) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            println!("FORMO_TRACE_RESULT {data}");
            self.finish_close(ctx);
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(canvas) = web_sys::window()
            .unwrap()
            .document()
            .unwrap()
            .get_element_by_id("formo")
        {
            let _ = ctx;
            let _ = canvas.set_attribute("data-transform-trace", &data.to_string());
        }
        self.trace.done = true;
    }
}
