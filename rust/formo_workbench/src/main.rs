#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    let endpoint =
        std::env::var("FORMO_WORKBENCH_URL").unwrap_or_else(|_| "http://127.0.0.1:8765".to_owned());
    let viewport = eframe::egui::ViewportBuilder::default()
        .with_inner_size([1500.0, 880.0])
        .with_min_inner_size([700.0, 500.0]);
    #[cfg(windows)]
    let viewport = viewport.with_decorations(false);
    let options = eframe::NativeOptions {
        viewport,
        centered: cfg!(windows),
        depth_buffer: 24,
        ..Default::default()
    };
    eframe::run_native(
        "FORMO · 方墨",
        options,
        Box::new(move |cc| Ok(Box::new(formo_workbench::Workbench::new(cc, endpoint)?))),
    )
}

#[cfg(target_arch = "wasm32")]
fn main() {}
