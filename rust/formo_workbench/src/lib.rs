mod api;
mod chrome;
mod viewport;
#[cfg(target_arch = "wasm32")]
mod web_cursor;
#[cfg(windows)]
mod windows_frame;

pub use app::Workbench;
mod app;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub async fn start_workbench(
    canvas: web_sys::HtmlCanvasElement,
) -> Result<(), wasm_bindgen::JsValue> {
    use eframe::egui_wgpu::WgpuSetupCreateNew;
    use std::sync::{Arc, Mutex};

    let (modeling, initial_session, start) = api::InitialSession::prepare();
    let start = Mutex::new(Some(start));
    let mut setup = WgpuSetupCreateNew::default();
    let default_descriptor = setup.device_descriptor;
    // eframe calls this after choosing an adapter and before awaiting device creation.
    // Starting here also avoids creating a session on browsers without a usable adapter.
    setup.device_descriptor = Arc::new(move |adapter| {
        if let Some(start) = start.lock().expect("startup lock poisoned").take() {
            start();
        }
        default_descriptor(adapter)
    });
    let options = eframe::WebOptions {
        depth_buffer: 24,
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
            wgpu_setup: setup.into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let runner = eframe::WebRunner::new();
    let result = runner
        .start(
            canvas,
            options,
            Box::new(move |cc| Ok(Box::new(Workbench::new_web(cc, modeling, initial_session)?))),
        )
        .await;
    if result.is_err() {
        runner.destroy();
    }
    result
}
