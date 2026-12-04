use super::*;
use egui::{Event as Input, Pos2};
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    time::Duration,
};

const WARMUP: usize = 16;
const SAMPLES: usize = 120;
const LOADED_HOLD_MS: f64 = 1800.;

thread_local! {
    static CAPTURE: Cell<bool> = const { Cell::new(false) };
    static POINTER: Cell<Option<f64>> = const { Cell::new(None) };
    static UPLOAD: Cell<u64> = const { Cell::new(0) };
    static OBSERVATIONS: RefCell<Observations> = RefCell::default();
}

#[derive(Default)]
struct Observations {
    first_geometry_paint: Option<f64>,
    cold_geometry_upload: u64,
    prepare_cpu: Vec<f64>,
    report_paint_cpu: Vec<f64>,
    pointer_to_paint: Vec<f64>,
    exact_face_queries: Vec<f64>,
    exact_face_hits: usize,
    construction: Vec<f64>,
    prepare_cache_hits: usize,
    shared_face_prepares: usize,
    prepare_geometry_upload: u64,
}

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

pub(crate) fn upload(bytes: usize) {
    UPLOAD.set(UPLOAD.get() + bytes as u64);
}

pub(crate) fn upload_total() -> u64 {
    UPLOAD.get()
}

pub(crate) fn observe_prepare(
    ms: f64, cache_hit: bool, bytes: u64, loaded: bool, shared_faces: bool,
) {
    if !loaded {
        return;
    }
    OBSERVATIONS.with_borrow_mut(|data| {
        if data.first_geometry_paint.is_none() {
            data.cold_geometry_upload += bytes;
        }
        if CAPTURE.get() {
            data.prepare_cpu.push(ms);
            data.prepare_cache_hits += usize::from(cache_hit);
            data.shared_face_prepares += usize::from(shared_faces);
            data.prepare_geometry_upload += bytes;
        }
    });
}

pub(crate) fn observe_paint_begin() {
    OBSERVATIONS.with_borrow_mut(|data| {
        data.first_geometry_paint.get_or_insert_with(now);
        if CAPTURE.get()
            && let Some(input) = POINTER.take()
        {
            data.pointer_to_paint.push(now() - input);
        }
    });
}

pub(crate) fn observe_paint_cpu(start: f64) {
    if CAPTURE.get() {
        OBSERVATIONS.with_borrow_mut(|data| data.report_paint_cpu.push(now() - start));
    }
}

pub(crate) fn pick_start() -> Option<f64> {
    CAPTURE.get().then(now)
}

pub(crate) fn pick_finish(start: Option<f64>, hit: bool) {
    if let Some(start) = start {
        OBSERVATIONS.with_borrow_mut(|data| {
            data.exact_face_queries.push(now() - start);
            data.exact_face_hits += usize::from(hit);
        });
    }
}

pub(crate) struct ConstructionScope(Option<f64>);

impl ConstructionScope {
    pub(crate) fn start() -> Self {
        Self(pick_start())
    }
}

impl Drop for ConstructionScope {
    fn drop(&mut self) {
        if let Some(start) = self.0 {
            OBSERVATIONS.with_borrow_mut(|data| data.construction.push(now() - start));
        }
    }
}

fn percentiles(values: &[f64]) -> Value {
    if values.is_empty() {
        return Value::Null;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let value = |q: f64| sorted[((sorted.len() as f64 * q).ceil() as usize) - 1];
    json!({"n": sorted.len(), "p50": value(0.50), "p95": value(0.95), "max": sorted[sorted.len() - 1]})
}

#[derive(Default)]
pub(super) struct Trace {
    adapter: Value,
    started: f64,
    session_ready: Option<f64>,
    loaded_at: Option<f64>,
    previous_input_frame: Option<f64>,
    steps: usize,
    pub(super) active: bool,
    done: bool,
    pub(super) cmds: Vec<String>,
    frame_intervals: Vec<f64>,
    cpu_frames: Vec<f64>,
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
            started: now(),
            ..Default::default()
        }
    }
}

fn mark(tag: &str, result: Option<&Value>) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        println!("FORMO_TRACE_PHASE {tag}");
        if let Some(value) = result {
            println!("FORMO_TRACE_RESULT {value}");
        }
    }
    #[cfg(target_arch = "wasm32")]
    if let Some(canvas) = web_sys::window()
        .unwrap()
        .document()
        .unwrap()
        .get_element_by_id("formo")
    {
        let _ = canvas.set_attribute("data-trace-phase", tag);
        if let Some(value) = result {
            let _ = canvas.set_attribute("data-transform-trace", &value.to_string());
        }
    }
}

impl Workbench {
    pub(super) fn trace_input(&mut self, _: &Context, raw: &mut egui::RawInput) {
        if !self.trace.active || self.trace.steps >= WARMUP + SAMPLES {
            CAPTURE.set(false);
            return;
        }
        let rect = self.viewport.scene_scale_rect();
        if !rect.is_positive() {
            return;
        }
        raw.focused = true;
        // Coprime strides through a bounded lattice keep the inputs repeatable
        // and away from the pane controls. Both clients exercise normal hover.
        let i = self.trace.steps;
        let x = 0.19 + 0.62 * ((37 * i + 11) % 97) as f32 / 96.;
        let y = 0.21 + 0.60 * ((53 * i + 19) % 89) as f32 / 88.;
        let pointer = Pos2::new(
            rect.left() + x * rect.width(),
            rect.top() + y * rect.height(),
        );
        raw.events.push(Input::PointerMoved(pointer));
        let capture = i >= WARMUP;
        CAPTURE.set(capture);
        POINTER.set(capture.then(now));
    }

    pub(super) fn trace_tick(&mut self, ctx: &Context, previous_cpu: Option<f32>) {
        if self.trace.done {
            return;
        }
        if let Some(error) = self
            .error
            .as_ref()
            .filter(|_| self.session.is_none() && !self.busy)
        {
            self.trace.done = true;
            mark(
                "failed",
                Some(&json!({"error": error, "adapter": self.trace.adapter})),
            );
            #[cfg(not(target_arch = "wasm32"))]
            self.finish_close(ctx);
            return;
        }
        if self.session.is_none() || self.busy {
            return;
        }
        let current = now();
        if self.trace.session_ready.is_none() {
            self.trace.session_ready = Some(current);
            self.inspector_open = Some(false);
            self.viewport.fit();
            ctx.request_repaint();
            return;
        }
        if self.trace.loaded_at.is_none() {
            if OBSERVATIONS.with_borrow(|data| data.first_geometry_paint.is_none()) {
                ctx.request_repaint();
                return;
            }
            self.trace.loaded_at = Some(current);
            mark("loaded_idle", None);
        }
        let wait = LOADED_HOLD_MS - (current - self.trace.loaded_at.expect("loaded time"));
        if wait > 0. {
            ctx.request_repaint_after(Duration::from_secs_f64(wait / 1000.));
            return;
        }
        if !self.trace.active {
            self.trace.active = true;
            self.set_tool(Tool::Move);
            mark("hover", None);
            ctx.request_repaint();
            return;
        }
        if self.trace.steps > WARMUP {
            if let Some(prior) = self.trace.previous_input_frame {
                self.trace.frame_intervals.push(current - prior);
            }
            if let Some(cpu) = previous_cpu {
                self.trace.cpu_frames.push(f64::from(cpu) * 1000.);
            }
        }
        self.trace.previous_input_frame = Some(current);
        if self.trace.steps == WARMUP + SAMPLES {
            self.trace.done = true;
            let result = OBSERVATIONS.with_borrow(|d| json!({
                "adapter": self.trace.adapter,
                "error": self.error,
                "commands": self.trace.cmds,
                "objects": self.objects.len(),
                "geometry": self.viewport.scene_scale_geometry(),
                "session_ready_ms_from_app": self.trace.session_ready.map(|t| t - self.trace.started),
                "first_geometry_paint_ms_from_app": d.first_geometry_paint.map(|t| t - self.trace.started),
                "first_geometry_paint_clock_ms": d.first_geometry_paint,
                "first_geometry_drawbuffer_bytes": d.cold_geometry_upload,
                "hover": {
                    "pointer_inputs": SAMPLES,
                    "eframe_cpu_ms": percentiles(&self.trace.cpu_frames),
                    "frame_interval_ms": percentiles(&self.trace.frame_intervals),
                    "prepare_cpu_ms": percentiles(&d.prepare_cpu),
                    "paint_callback_cpu_ms": percentiles(&d.report_paint_cpu),
                    "input_to_paint_callback_ms": percentiles(&d.pointer_to_paint),
                    "constructor_ms": percentiles(&d.construction),
                    "face_query_ms": percentiles(&d.exact_face_queries),
                    "face_hits": d.exact_face_hits,
                    "geometry_prepare_checks": d.prepare_cpu.len(),
                    "same_snapshot_prepare_hits": d.prepare_cache_hits,
                    "shared_face_prepares": d.shared_face_prepares,
                    "drawbuffer_upload_bytes": d.prepare_geometry_upload,
                    "raw": {
                        "eframe_cpu_ms": self.trace.cpu_frames,
                        "frame_interval_ms": self.trace.frame_intervals,
                        "prepare_cpu_ms": d.prepare_cpu,
                        "paint_callback_cpu_ms": d.report_paint_cpu,
                        "input_to_paint_callback_ms": d.pointer_to_paint,
                        "constructor_ms": d.construction,
                        "face_query_ms": d.exact_face_queries,
                    }
                }
            }));
            mark("finished", Some(&result));
            #[cfg(not(target_arch = "wasm32"))]
            self.finish_close(ctx);
        } else {
            self.trace.steps += 1;
            ctx.request_repaint();
        }
    }
}
