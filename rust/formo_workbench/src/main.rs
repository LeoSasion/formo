#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    let endpoint =
        std::env::var("FORMO_WORKBENCH_URL").unwrap_or_else(|_| "http://127.0.0.1:8765".to_owned());
    let viewport = eframe::egui::ViewportBuilder::default()
        .with_inner_size([1500.0, 880.0])
        .with_min_inner_size([700.0, 500.0]);
    #[cfg(feature = "qa-benchmark")]
    let viewport = if std::env::var_os("FORMO_QA_COMPACT").is_some() {
        viewport.with_inner_size([700.0, 500.0])
    } else {
        viewport
    };
    #[cfg(windows)]
    let viewport = viewport.with_decorations(false);
    #[cfg(any(debug_assertions, feature = "qa-benchmark"))]
    let uncapped = std::env::var_os("FORMO_OUTLINE_BENCHMARK_UNCAPPED").is_some();
    let options = eframe::NativeOptions {
        viewport,
        centered: cfg!(windows),
        depth_buffer: 24,
        #[cfg(any(debug_assertions, feature = "qa-benchmark"))]
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
            present_mode: if uncapped {
                eframe::egui_wgpu::wgpu::PresentMode::AutoNoVsync
            } else {
                eframe::egui_wgpu::wgpu::PresentMode::AutoVsync
            },
            ..Default::default()
        },
        ..Default::default()
    };
    eframe::run_native(
        "FORMO · 方墨",
        #[cfg(windows)]
        formo_workbench::with_windows_graphics(options)?,
        #[cfg(not(windows))]
        options,
        Box::new(move |cc| Ok(Box::new(formo_workbench::Workbench::new(cc, endpoint)?))),
    )
}

#[cfg(target_arch = "wasm32")]
fn main() {}
