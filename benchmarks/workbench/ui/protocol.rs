//! Optional diagnostic for the real request encoder, Snapshot deserializer, and UI apply.
use super::*;
use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicUsize, Ordering},
};
use std::thread::ThreadId;

static UI_THREAD: OnceLock<ThreadId> = OnceLock::new();
static CURRENT: AtomicUsize = AtomicUsize::new(0);
static TIMINGS: Mutex<Vec<serde_json::Value>> = Mutex::new(Vec::new());
const GROUP_CASES: bool = false;
const FIRST_SINGLE_RELEASE: bool = false;
// GROUP_RELEASE_MODULE

pub(crate) fn now() -> f64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        static START: OnceLock<std::time::Instant> = OnceLock::new();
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
pub(crate) fn record(stage: &'static str, started: f64, bytes: Option<usize>) {
    let elapsed = now() - started;
    let thread = std::thread::current().id();
    TIMINGS.lock().unwrap().push(json!({
        "sample": CURRENT.load(Ordering::Relaxed), "stage":stage, "bytes":bytes,
        "ms":elapsed, "ui_thread": Some(&thread) == UI_THREAD.get(),
    }));
}
pub(crate) fn encode(command: &Value) -> Vec<u8> {
    let started = now();
    let bytes = command.to_string().into_bytes();
    record("request_encode", started, Some(bytes.len()));
    bytes
}
pub(crate) fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, serde_json::Error> {
    let started = now();
    let snapshot = serde_json::from_slice(bytes);
    record("snapshot_decode", started, Some(bytes.len()));
    snapshot
}
pub(crate) struct Scope(&'static str, f64);
impl Scope {
    pub(crate) fn start(stage: &'static str) -> Self {
        Self(stage, now())
    }
}
impl Drop for Scope {
    fn drop(&mut self) {
        record(self.0, self.1, None);
    }
}

#[derive(Default)]
pub(super) struct Trace {
    adapter: Value,
    pub(super) active: bool,
    pub(super) cmds: Vec<String>,
    sent: usize,
    submitted_at: Option<f64>,
    target_counts: Vec<usize>,
    done: bool,
    // GROUP_RELEASE_STATE
}
impl Trace {
    pub(super) fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let _ = UI_THREAD.set(std::thread::current().id());
        let adapter = cc
            .wgpu_render_state
            .as_ref()
            .expect("wgpu viewport")
            .adapter
            .get_info();
        Self {
            adapter: json!({"name":adapter.name,"backend":format!("{:?}",adapter.backend),
                "vendor":adapter.vendor,"device":adapter.device}),
            ..Default::default()
        }
    }
}
impl Workbench {
    pub(super) fn trace_tick(&mut self, ctx: &Context, _: Option<f32>) {
        if self.trace.done || self.session.is_none() || self.busy {
            return;
        }
        if let Some(start) = self.trace.submitted_at.take() {
            record("submit_to_ui_ready", start, None);
        }
        // GROUP_RELEASE_TICK
        let limit = if FIRST_SINGLE_RELEASE { 8 } else { 16 };
        if self.trace.sent < limit && self.error.is_none() {
            let Some(target) = self
                .objects
                .iter()
                .find(|o| o.editable && o.name == "Canopy")
            else {
                panic!("protocol trace expects Courtyard Pavilion's Canopy");
            };
            let mut ids = vec![target.id.clone()];
            if GROUP_CASES {
                let groups: Vec<_> = self.objects.iter()
                    .filter(|o| o.editable && o.kind == "group")
                    .map(|o| o.id.clone()).collect();
                match groups.len() {
                    4 => ids = groups.into_iter().take(3).collect(),
                    68 if self.trace.sent >= 8 => ids = groups,
                    68 => {}
                    count => panic!("unexpected fixture with {count} editable groups"),
                }
                self.trace.target_counts.push(ids.len());
                self.trace.submitted_at = Some(now());
            }
            let dx = if self.trace.sent % 2 == 0 {
                0.125
            } else {
                -0.125
            };
            self.trace.active = true;
            self.trace.sent += 1;
            CURRENT.store(self.trace.sent, Ordering::Relaxed);
            self.edit(
                ctx,
                json!({"op":"move","ids":ids,"delta":[dx,0.,0.],"copy":false}),
            );
            return;
        }
        let rows = std::mem::take(&mut *TIMINGS.lock().unwrap());
        let data = json!({"adapter":self.trace.adapter,"timings":rows,"commands":self.trace.cmds,
            "target_counts":self.trace.target_counts,"error":self.error});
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
        self.trace.done = true;
    }
}
