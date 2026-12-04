use super::*;
use egui::{Event as Input, PointerButton, Pos2};
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    time::Duration,
};

pub(crate) fn now() -> f64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_secs_f64()
            * 1000.
    }
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window().unwrap().performance().unwrap().now()
    }
}
thread_local! {
    static INPUT: Cell<Option<f64>> = const { Cell::new(None) };
    static PAINT: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
    static GPUTIME: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
    static CHANGED: Cell<usize> = const { Cell::new(0) };
    static FRAMES: Cell<usize> = const { Cell::new(0) };
}
pub(crate) fn prepare(ms: f64, changed: bool) {
    GPUTIME.with_borrow_mut(|v| v.push(ms));
    if changed {
        CHANGED.set(CHANGED.get() + 1);
    }
}
pub(crate) fn paint() {
    FRAMES.set(FRAMES.get() + 1);
    if let Some(ts) = INPUT.take() {
        PAINT.with_borrow_mut(|v| v.push(now() - ts));
    }
}
fn stats(v: &mut [f64]) -> Value {
    v.sort_by(f64::total_cmp);
    if v.is_empty() {
        return Value::Null;
    }
    let p = |q: f64| v[((v.len() as f64 * q).ceil() as usize).saturating_sub(1)];
    json!({"n":v.len(),"p50":p(0.5),"p95":p(0.95),"max":v[v.len()-1]})
}
fn gpu() -> Value {
    let mut prepare = GPUTIME.with_borrow_mut(std::mem::take);
    let mut input = PAINT.with_borrow_mut(std::mem::take);
    json!({"prepare_cpu_ms":stats(&mut prepare), "input_to_paint_callback_ms":stats(&mut input), "paint_calls":FRAMES.replace(0), "geometry_cache_misses": CHANGED.replace(0)})
}
#[derive(Default)]
pub(super) struct Trace {
    adapter: Value,
    phase: u32,
    since: f64,
    last: f64,
    steps: u32,
    target: Pos2,
    started: Option<f64>,
    load_ms: f64,
    result: Vec<Value>,
    pub(super) cmds: Vec<String>,
    intervals: Vec<f64>,
    cpu: Vec<f64>,
    pub(super) active: bool,
    commit_ms: f64,
}
impl Trace {
    pub(super) fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let info = cc
            .wgpu_render_state
            .as_ref()
            .expect("wgpu viewport")
            .adapter
            .get_info();
        Self {
            adapter: json!({
                "name": info.name, "backend": format!("{:?}", info.backend),
                "device_type": format!("{:?}", info.device_type),
                "vendor": info.vendor, "device": info.device, "driver": info.driver,
            }),
            ..Default::default()
        }
    }
}
fn mark(tag: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    println!("FORMO_TRACE_PHASE {tag}");
    #[cfg(target_arch = "wasm32")]
    if let Some(canvas) = web_sys::window()
        .unwrap()
        .document()
        .unwrap()
        .get_element_by_id("formo")
    {
        let _ = canvas.set_attribute("data-trace-phase", tag);
    }
}
impl Workbench {
    pub(super) fn trace_input(&mut self, _: &Context, raw: &mut egui::RawInput) {
        if !self.trace.active {
            return;
        }
        raw.focused = true;
        let (start, end) = (self.trace.target, self.trace.target + egui::vec2(82., 21.));
        let button = |pos, pressed| Input::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        match self.trace.phase {
            9 => raw.events.push(Input::PointerMoved(start)),
            10 => raw.events.push(button(start, true)),
            11 => raw.events.push(button(start, false)),
            13 => {
                let pos = start.lerp(end, self.trace.steps as f32 / 100.);
                raw.events.push(Input::PointerMoved(pos));
                INPUT.set(Some(now()));
            }
            14 => raw.events.push(button(end, true)),
            15 => raw.events.push(button(end, false)),
            _ => {}
        }
    }
    fn trace_idle(&mut self, ctx: &Context, kind: &str) -> bool {
        let elapsed = now() - self.trace.since;
        if elapsed < 4500. {
            ctx.request_repaint_after(Duration::from_secs_f64((4500. - elapsed) / 1000.));
            return false;
        }
        let g = gpu();
        let cpu = stats(&mut self.trace.cpu);
        let intervals = stats(&mut self.trace.intervals);
        self.trace
            .result
            .push(json!({"idle":kind,"wall_ms":elapsed,"updates":self.trace.steps,"gpu":g,"eframe_cpu_ms":cpu,"frame_interval_ms":intervals}));
        true
    }
    fn trace_start_idle(&mut self, ctx: &Context, kind: &str) {
        let _ = gpu();
        mark(kind);
        self.trace.since = now();
        self.trace.last = self.trace.since;
        self.trace.cpu.clear();
        self.trace.intervals.clear();
        self.trace.steps = 0;
        ctx.request_repaint_after(Duration::from_millis(4500));
    }
    pub(super) fn trace_tick(&mut self, ctx: &Context, cpu: Option<f32>) {
        if self.trace.phase == 99 {
            return;
        }
        let t = now();
        if self.trace.started.is_none() {
            self.trace.started = Some(t);
        }
        if self.session.is_none() || self.busy {
            return;
        }
        if matches!(self.trace.phase, 2 | 4 | 6 | 17) {
            self.trace.intervals.push(t - self.trace.last);
            self.trace.last = t;
            if let Some(value) = cpu {
                self.trace.cpu.push(f64::from(value) * 1000.0);
            }
        }
        match self.trace.phase {
            0 => {
                self.trace.active = true;
                self.trace.load_ms = t - self.trace.started.unwrap();
                self.inspector_open = Some(false);
                self.command(ctx, json!({"op":"new"}), Update::Replaced);
            }
            1 => {
                self.trace_start_idle(ctx, "blank_idle");
            }
            2 => {
                self.trace.steps += 1;
                if !self.trace_idle(ctx, "blank_idle") {
                    return;
                }
                self.trace.since = t;
                self.command(ctx, json!({"op":"demo"}), Update::Replaced);
            }
            3 => {
                let elapsed = t - self.trace.since;
                self.trace
                    .result
                    .push(json!({"demo_commit_to_apply_ms":elapsed}));
                self.trace_start_idle(ctx, "loaded_idle");
            }
            4 => {
                self.trace.steps += 1;
                if !self.trace_idle(ctx, "loaded_idle") {
                    return;
                }
                self.inspector_open = Some(true);
            }
            5 => {
                self.trace_start_idle(ctx, "panel_idle");
            }
            6 => {
                self.trace.steps += 1;
                if !self.trace_idle(ctx, "panel_idle") {
                    return;
                }
            }
            7 => {
                self.viewport.fit();
                self.set_tool(Tool::Move);
                let object = self
                    .objects
                    .iter()
                    .find(|o| o.name == "Canopy" && o.editable && !o.hidden)
                    .or_else(|| self.objects.iter().find(|o| o.editable && !o.hidden))
                    .unwrap();
                self.selected = vec![object.id.clone()];
                self.trace.result.push(json!({"model_object":object.name,"selection":self.selected,"object_count":self.objects.len()}));
            }
            8 => {
                self.trace.target = self.viewport.trace_center();
                mark("move");
            }
            9..=11 => {}
            12 => {
                if !matches!(self.gesture, Gesture::Move { .. }) {
                    panic!(
                        "failed to arm normal move via pointer at {:?}",
                        self.trace.target
                    )
                }
                self.trace.steps = 1;
                self.trace.intervals.clear();
                self.trace.cpu.clear();
                self.trace.cmds.clear();
                let _ = gpu();
                self.trace.last = t;
            }
            13 => {
                self.trace.intervals.push(t - self.trace.last);
                self.trace.last = t;
                if let Some(cpu) = cpu {
                    self.trace.cpu.push(f64::from(cpu) * 1000.);
                }
                if self.trace.steps < 100 {
                    self.trace.steps += 1;
                    ctx.request_repaint();
                    return;
                }
            }
            14 => {
                self.trace.result.push(json!({"transform_100":gpu(),"frame_interval_ms":stats(&mut self.trace.intervals),"eframe_cpu_ms":stats(&mut self.trace.cpu),"commands_before_release":self.trace.cmds}));
            }
            15 => {
                self.trace.since = t;
            }
            16 => {
                self.trace.commit_ms = t - self.trace.since;
                self.trace.result.push(json!({"release_to_apply_ms":self.trace.commit_ms,"submitted_commands":self.trace.cmds,"error":self.error,"dirty":self.dirty}));
                self.trace_start_idle(ctx, "post_commit_idle");
            }
            17 => {
                self.trace.steps += 1;
                if !self.trace_idle(ctx, "post_commit_idle") {
                    return;
                }
                let data = json!({"adapter":self.trace.adapter,"start_to_session_ms":self.trace.load_ms,"results":self.trace.result});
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
                    let _ = canvas.set_attribute("data-transform-trace", &data.to_string());
                }
                self.trace.phase = 99;
                return;
            }
            _ => return,
        }
        self.trace.phase += 1;
        if !matches!(self.trace.phase, 2 | 4 | 6 | 17) {
            ctx.request_repaint();
        }
    }
}
