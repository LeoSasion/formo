//! Opt-in debug measurement through the live canvas and WGPU callbacks.
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use eframe::egui::{Context, Id};
use eframe::egui_wgpu::RenderState;
use serde::Serialize;

use super::{MAIN, ViewLayout, Workbench};
use crate::viewport::{HomeCamera, SelectionOutline};

const WARMUP: usize = 16;
const SAMPLES: usize = 90;
const OUTLINE_WARMUP: usize = 30;
const OUTLINE_SAMPLES: usize = 180;
const OUTLINE_GROUPS: [&str; 3] = ["Walls", "Glazing", "Canopy"];
const OUTLINE_PHASES: [SelectionOutline; 8] = {
    use SelectionOutline::{ThroughGeometry as A, VisibleContours as B};
    [A, B, B, A, B, A, A, B]
};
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
    #[serde(skip_serializing_if = "Option::is_none")]
    outline: Option<OutlineSamples>,
}

#[derive(Serialize)]
struct OutlineSamples {
    mode: SelectionOutline,
    mean_fps: f64,
    canvas_pixels: [u32; 2],
    frame_ms: Vec<f64>,
    app_cpu_ms: Vec<f64>,
    painted_panes: Vec<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Plan {
    Layouts,
    Outlines,
    #[cfg(target_arch = "wasm32")]
    ShortOutlines,
}

impl Plan {
    fn phase(self, index: usize) -> Option<(ViewLayout, bool, Option<SelectionOutline>)> {
        match self {
            Self::Layouts => PHASES
                .get(index)
                .map(|&(layout, expanded)| (layout, expanded, None)),
            _ => OUTLINE_PHASES
                .get(index)
                .map(|&mode| (ViewLayout::Single, false, Some(mode))),
        }
    }

    fn counts(self) -> (usize, usize) {
        match self {
            Self::Layouts => (WARMUP, SAMPLES),
            Self::Outlines => (OUTLINE_WARMUP, OUTLINE_SAMPLES),
            #[cfg(target_arch = "wasm32")]
            Self::ShortOutlines => (12, 40),
        }
    }
}

pub(super) struct Benchmark {
    plan: Plan,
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

fn requested(ctx: &Context) -> Option<Plan> {
    let key = Id::new("formo_view_benchmark_started");
    if ctx.data(|data| data.get_temp::<bool>(key).unwrap_or(false)) {
        return None;
    }
    #[cfg(not(target_arch = "wasm32"))]
    let plan = if std::env::var_os("FORMO_OUTLINE_BENCHMARK").is_some() {
        Some(Plan::Outlines)
    } else {
        std::env::var_os("FORMO_VIEW_BENCHMARK").map(|_| Plan::Layouts)
    };
    #[cfg(target_arch = "wasm32")]
    let plan = web_sys::window()
        .and_then(|window| window.location().search().ok())
        .and_then(|query| {
            let options = query.trim_start_matches('?').split('&');
            if options
                .clone()
                .any(|option| option == "benchmark_outlines=short")
            {
                Some(Plan::ShortOutlines)
            } else if options
                .clone()
                .any(|option| option == "benchmark_outlines=1")
            {
                Some(Plan::Outlines)
            } else {
                options
                    .into_iter()
                    .any(|option| option == "benchmark_views=1")
                    .then_some(Plan::Layouts)
            }
        });
    if plan.is_some() {
        ctx.data_mut(|data| data.insert_temp(key, true));
    }
    plan
}

impl Workbench {
    pub(super) fn benchmark_outline(&self) -> Option<SelectionOutline> {
        let bench = self.view_grid.benchmark.as_ref()?;
        bench.plan.phase(bench.results.len())?.2
    }

    pub(in crate::app) fn tick_view_benchmark(
        &mut self,
        ctx: &Context,
        cpu: Option<f32>,
        render: Option<&RenderState>,
    ) {
        #[cfg(all(feature = "qa-benchmark", not(target_arch = "wasm32")))]
        handle_desktop_capture(ctx);
        if self.view_grid.benchmark.is_none()
            && self.session.is_some()
            && !self.busy
            && let Some(plan) = requested(ctx)
        {
            self.activate_pane(MAIN);
            let start_pose = if plan != Plan::Layouts {
                let Some(ids) = OUTLINE_GROUPS
                    .into_iter()
                    .map(|name| {
                        self.objects
                            .iter()
                            .find(|obj| obj.name == name && obj.editable && obj.kind == "group")
                            .map(|obj| obj.id.clone())
                    })
                    .collect::<Option<Vec<_>>>()
                else {
                    Self::report_benchmark(
                        ctx,
                        "data-outline-benchmark",
                        r#"{"error":"Expected editable Walls, Glazing and Canopy"}"#,
                    );
                    return;
                };
                self.set_tool(super::super::Tool::Select);
                self.selected = ids;
                self.set_view_layout(ViewLayout::Single, false);
                self.inspector_open = Some(true);
                self.views
                    .iter()
                    .find(|view| view.name == "Perspective")
                    .and_then(|view| view.camera)
                    .unwrap_or_else(|| self.viewport.camera_pose())
            } else {
                self.viewport.fit();
                self.viewport.camera_pose()
            };
            let (_, samples) = plan.counts();
            self.view_grid.benchmark = Some(Benchmark {
                plan,
                start_pose,
                frame: 0,
                previous_time: 0.,
                counter: Arc::new(AtomicUsize::new(0)),
                intervals: Vec::with_capacity(samples),
                cpu: Vec::with_capacity(samples),
                drawn: Vec::with_capacity(samples),
                results: Vec::new(),
            });
        }
        let Some(mut bench) = self.view_grid.benchmark.take() else {
            return;
        };
        let (warmup, samples) = bench.plan.counts();
        let now = ctx.input(|input| input.time);
        let painted = bench.counter.swap(0, Ordering::Relaxed);
        if bench.frame > warmup && now > bench.previous_time {
            bench.intervals.push((now - bench.previous_time) * 1000.);
            if let Some(cpu) = cpu {
                bench.cpu.push(f64::from(cpu) * 1000.);
            }
            bench.drawn.push(painted);
        }
        if bench.intervals.len() == samples {
            let (layout, expanded, mode) = bench.plan.phase(bench.results.len()).unwrap();
            let outline = mode.map(|mode| OutlineSamples {
                mode,
                mean_fps: 1000. * samples as f64 / bench.intervals.iter().sum::<f64>(),
                canvas_pixels: self.viewport.benchmark_size(ctx.pixels_per_point()),
                frame_ms: bench.intervals.clone(),
                app_cpu_ms: bench.cpu.clone(),
                painted_panes: bench.drawn.clone(),
            });
            bench.results.push(Timing {
                layout,
                expanded,
                samples,
                frame_ms_p50: percentile(&mut bench.intervals, 0.50).unwrap(),
                frame_ms_p95: percentile(&mut bench.intervals, 0.95).unwrap(),
                cpu_ms_p50: percentile(&mut bench.cpu, 0.50),
                cpu_ms_p95: percentile(&mut bench.cpu, 0.95),
                painted_min: *bench.drawn.iter().min().unwrap(),
                painted_max: *bench.drawn.iter().max().unwrap(),
                outline,
            });
            bench.frame = 0;
            bench.intervals.clear();
            bench.cpu.clear();
            bench.drawn.clear();
        }
        let Some((layout, expanded, _)) = bench.plan.phase(bench.results.len()) else {
            if bench.plan != Plan::Layouts {
                let adapter = render.map(|render| render.adapter.get_info());
                let output = serde_json::json!({
                    "document": self.document_name,
                    "groups": OUTLINE_GROUPS,
                    "camera": bench.start_pose,
                    "adapter": adapter.map(|a| serde_json::json!({
                        "name": a.name, "backend": format!("{:?}", a.backend),
                        "device_type": format!("{:?}", a.device_type), "driver": a.driver,
                    })),
                    "pixels_per_point": ctx.pixels_per_point(),
                    "warmup_per_round": warmup,
                    "rounds": bench.results,
                });
                Self::report_benchmark(ctx, "data-outline-benchmark", &output.to_string());
                self.viewport.apply_pose(&bench.start_pose);
            } else {
                let output =
                    serde_json::to_string_pretty(&bench.results).expect("benchmark samples");
                Self::report_benchmark(ctx, "data-view-benchmark", &output);
            }
            #[cfg(not(target_arch = "wasm32"))]
            self.finish_close(ctx);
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
        let phase = std::f32::consts::TAU * bench.frame as f32 / (warmup + samples) as f32;
        pose.orbit_for_benchmark(phase);
        self.viewport.apply_pose(&pose);
        #[cfg(all(feature = "qa-benchmark", not(target_arch = "wasm32")))]
        if bench.plan == Plan::Outlines && bench.results.len() < 2 && bench.frame == warmup {
            let name = if bench.results.is_empty() {
                "through"
            } else {
                "visible"
            };
            request_desktop_capture(ctx, format!("windows-live-{name}.png"));
        }
        bench.frame += 1;
        bench.previous_time = now;
        self.view_grid.benchmark = Some(bench);
        ctx.request_repaint();
    }

    fn report_benchmark(_ctx: &Context, _key: &str, data: &str) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            println!("{data}");
            if let Some(path) = std::env::var_os("FORMO_BENCHMARK_OUTPUT")
                && let Err(error) = std::fs::write(path, data)
            {
                eprintln!("Could not write benchmark data: {error}");
            }
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(canvas) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("formo"))
        {
            let _ = canvas.set_attribute(_key, data);
        }
    }
}

#[cfg(all(feature = "qa-benchmark", not(target_arch = "wasm32")))]
fn request_desktop_capture(ctx: &Context, name: String) {
    use eframe::egui::{UserData, ViewportCommand};
    if let Some(directory) = std::env::var_os("FORMO_QA_SCREENSHOTS") {
        let path = std::path::PathBuf::from(directory).join(name);
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(UserData::new(path)));
    }
}

#[cfg(all(feature = "qa-benchmark", not(target_arch = "wasm32")))]
fn handle_desktop_capture(ctx: &Context) {
    use crate::viewport::CaptureFrame;
    use eframe::egui::{Event, Key, Modifiers};
    if std::env::var_os("FORMO_QA_SCREENSHOTS").is_none() {
        return;
    }
    if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::F8)) {
        request_desktop_capture(ctx, format!("windows-ui-{}.png", ctx.cumulative_frame_nr()));
    }
    for (path, image) in ctx.input(|input| {
        input
            .events
            .iter()
            .filter_map(|event| {
                let Event::Screenshot {
                    user_data, image, ..
                } = event
                else {
                    return None;
                };
                let path = user_data
                    .data
                    .as_ref()?
                    .downcast_ref::<std::path::PathBuf>()?;
                Some((path.clone(), Arc::clone(image)))
            })
            .collect::<Vec<_>>()
    }) {
        let frame = CaptureFrame {
            size: [image.size[0] as u32, image.size[1] as u32],
            rgba: image
                .pixels
                .iter()
                .flat_map(|pixel| pixel.to_srgba_unmultiplied())
                .collect(),
        };
        if let Err(error) = frame
            .png()
            .and_then(|bytes| std::fs::write(path, bytes).map_err(|error| error.to_string()))
        {
            eprintln!("Could not write QA screenshot: {error}");
        }
    }
}
