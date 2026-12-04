//! Opt-in debug measurement through the live canvas and WGPU callbacks.
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use eframe::egui::{Context, Id};
use serde::Serialize;

use super::{MAIN, ViewLayout, Workbench};
use crate::viewport::HomeCamera;

const WARMUP: usize = 16;
const SAMPLES: usize = 90;
#[cfg(target_arch = "wasm32")]
const PHASES: [(ViewLayout, bool); 4] = [
    (ViewLayout::Single, false),
    (ViewLayout::Two, false),
    (ViewLayout::TwoStacked, false),
    (ViewLayout::TwoStacked, true),
];
#[cfg(not(target_arch = "wasm32"))]
const PHASES: [(ViewLayout, bool); 8] = [
    (ViewLayout::Single, false),
    (ViewLayout::Two, false),
    (ViewLayout::TwoStacked, false),
    (ViewLayout::TwoWide, false),
    (ViewLayout::Three, false),
    (ViewLayout::ThreeMirror, false),
    (ViewLayout::Four, false),
    (ViewLayout::Four, true),
];

#[derive(Serialize)]
struct Timing {
    layout: ViewLayout,
    expanded: bool,
    samples: usize,
    frame_ms_p50: f64,
    frame_ms_p95: f64,
    cpu_ms_p50: Option<f64>,
    cpu_ms_p95: Option<f64>,
    painted_min: usize,
    painted_max: usize,
}

pub(super) struct Benchmark {
    start_pose: HomeCamera,
    frame: usize,
    previous_time: f64,
    counter: Arc<AtomicUsize>,
    intervals: Vec<f64>,
    cpu: Vec<f64>,
    drawn: Vec<usize>,
    results: Vec<Timing>,
}

fn percentile(samples: &mut [f64], p: f64) -> Option<f64> {
    if samples.is_empty() {
        return None;
    }
    samples.sort_unstable_by(f64::total_cmp);
    Some(samples[((samples.len() as f64 * p).ceil() as usize).saturating_sub(1)])
}

fn requested(ctx: &Context) -> bool {
    let key = Id::new("formo_view_benchmark_started");
    if ctx.data(|data| data.get_temp::<bool>(key).unwrap_or(false)) {
        return false;
    }
    #[cfg(not(target_arch = "wasm32"))]
    let enabled = std::env::var_os("FORMO_VIEW_BENCHMARK").is_some();
    #[cfg(target_arch = "wasm32")]
    let enabled = web_sys::window()
        .and_then(|window| window.location().search().ok())
        .is_some_and(|query| {
            query
                .trim_start_matches('?')
                .split('&')
                .any(|option| option == "benchmark_views=1")
        });
    if enabled {
        ctx.data_mut(|data| data.insert_temp(key, true));
    }
    enabled
}

impl Workbench {
    pub(in crate::app) fn tick_view_benchmark(&mut self, ctx: &Context, cpu: Option<f32>) {
        if self.view_grid.benchmark.is_none()
            && self.session.is_some()
            && !self.busy
            && requested(ctx)
        {
            self.activate_pane(MAIN);
            self.viewport.fit();
            self.view_grid.benchmark = Some(Benchmark {
                start_pose: self.viewport.camera_pose(),
                frame: 0,
                previous_time: 0.,
                counter: Arc::new(AtomicUsize::new(0)),
                intervals: Vec::with_capacity(SAMPLES),
                cpu: Vec::with_capacity(SAMPLES),
                drawn: Vec::with_capacity(SAMPLES),
                results: Vec::new(),
            });
        }
        let Some(mut bench) = self.view_grid.benchmark.take() else {
            return;
        };
        let now = ctx.input(|input| input.time);
        let painted = bench.counter.swap(0, Ordering::Relaxed);
        if bench.frame > WARMUP && now > bench.previous_time {
            bench.intervals.push((now - bench.previous_time) * 1000.);
            if let Some(cpu) = cpu {
                bench.cpu.push(f64::from(cpu) * 1000.);
            }
            bench.drawn.push(painted);
        }
        if bench.intervals.len() == SAMPLES {
            let (layout, expanded) = PHASES[bench.results.len()];
            bench.results.push(Timing {
                layout,
                expanded,
                samples: SAMPLES,
                frame_ms_p50: percentile(&mut bench.intervals, 0.50).unwrap(),
                frame_ms_p95: percentile(&mut bench.intervals, 0.95).unwrap(),
                cpu_ms_p50: percentile(&mut bench.cpu, 0.50),
                cpu_ms_p95: percentile(&mut bench.cpu, 0.95),
                painted_min: *bench.drawn.iter().min().unwrap(),
                painted_max: *bench.drawn.iter().max().unwrap(),
            });
            bench.frame = 0;
            bench.intervals.clear();
            bench.cpu.clear();
            bench.drawn.clear();
        }
        let Some(&(layout, expanded)) = PHASES.get(bench.results.len()) else {
            let text = serde_json::to_string_pretty(&bench.results).expect("benchmark samples");
            #[cfg(not(target_arch = "wasm32"))]
            {
                println!("{text}");
                self.finish_close(ctx);
            }
            #[cfg(target_arch = "wasm32")]
            if let Some(canvas) = web_sys::window()
                .and_then(|window| window.document())
                .and_then(|document| document.get_element_by_id("formo"))
            {
                let _ = canvas.set_attribute("data-view-benchmark", &text);
            }
            self.viewport.paint_count = None;
            for pane in self.view_grid.hidden.iter_mut().flatten() {
                pane.paint_count = None;
            }
            return;
        };
        if bench.frame == 0 {
            self.set_view_layout(layout, false);
            self.view_grid.expanded = expanded.then_some(MAIN);
            self.viewport.paint_count = Some(Arc::clone(&bench.counter));
            for pane in self.view_grid.hidden.iter_mut().flatten() {
                pane.paint_count = Some(Arc::clone(&bench.counter));
            }
        }
        let mut pose = bench.start_pose;
        let phase = std::f32::consts::TAU * bench.frame as f32 / (WARMUP + SAMPLES) as f32;
        pose.orbit_for_benchmark(phase);
        self.viewport.apply_pose(&pose);
        bench.frame += 1;
        bench.previous_time = now;
        self.view_grid.benchmark = Some(bench);
        ctx.request_repaint();
    }
}
