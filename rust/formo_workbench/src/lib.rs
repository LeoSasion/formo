mod api;
mod chrome;
#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(target_arch = "wasm32")]
mod web_fonts;
#[cfg(windows)]
mod ndof_input;
mod sketch;
mod viewport;
#[cfg(windows)]
mod windows_frame;
#[cfg(windows)]
mod windows_gpu;
#[cfg(windows)]
pub use windows_gpu::with_windows_graphics;

pub use app::Workbench;
#[cfg(all(not(target_arch = "wasm32"), feature = "qa-benchmark", feature = "standalone"))]
pub use app::desktop_replay::run as run_desktop_replay;
mod app;

// egui only reports the final state of modifier keys in a frame. Preserve a
// Control or Alt press that may be released before egui next samples the keyboard.
thread_local! {
    pub(crate) static ALT_PRESS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(crate) static CONTROL_PRESS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(windows, target_arch = "wasm32"))]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen)]
pub fn note_control_press(pressed: bool) {
    CONTROL_PRESS.set(pressed);
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    static WEB_RUNNER: std::cell::RefCell<Option<eframe::WebRunner>> = const { std::cell::RefCell::new(None) };
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = window, js_name = formoGraphicsLost)]
    fn graphics_lost(generation: u32, reason: &str);
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn stop_workbench() {
    WEB_RUNNER.with(|runner| {
        if let Some(runner) = runner.take() {
            runner.destroy();
        }
    });
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub async fn start_workbench(
    canvas: web_sys::HtmlCanvasElement,
    webgl: bool,
    generation: u32,
    session: Option<String>,
    save_point: Option<String>,
) -> Result<(), wasm_bindgen::JsValue> {
    use eframe::egui_wgpu::WgpuSetupCreateNew;
    use std::sync::{Arc, Mutex};

    let (modeling, initial_session, start) = api::InitialSession::prepare(session);
    let pending_session = Arc::new(Mutex::new(Some(start)));
    let start = Arc::clone(&pending_session);
    let mut setup = WgpuSetupCreateNew::default();
    setup.instance_descriptor.backends = if webgl {
        wgpu::Backends::GL
    } else {
        wgpu::Backends::BROWSER_WEBGPU
    };
    let default_descriptor = setup.device_descriptor;
    // eframe calls this after choosing an adapter and before awaiting device creation.
    // Starting here also avoids creating a session on browsers without a usable adapter.
    setup.device_descriptor = Arc::new(move |adapter| {
        if let Some(start) = start.lock().expect("startup lock poisoned").take() {
            start();
        }
        let mut descriptor = default_descriptor(adapter);
        if webgl {
            descriptor.required_limits =
                wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
        }
        descriptor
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
    let startup_device = Arc::new(Mutex::new(None));
    let capture_device = Arc::clone(&startup_device);
    let mut result = runner
        .start(
            canvas.clone(),
            options,
            Box::new(move |cc| {
                let render = cc.wgpu_render_state.as_ref().ok_or("No graphics device")?;
                // Pipeline validation errors must reach the browser's startup recovery.
                render
                    .device
                    .push_error_scope(wgpu::ErrorFilter::Validation);
                if !webgl {
                    render.device.set_device_lost_callback(move |reason, message| {
                        if reason != wgpu::DeviceLostReason::Destroyed {
                            graphics_lost(generation, &message);
                        }
                    });
                }
                *capture_device.lock().expect("startup lock poisoned") =
                    Some(render.device.clone());
                Ok(Box::new(Workbench::new_web(cc, modeling, initial_session, save_point)?))
            }),
        )
        .await;
    let device = startup_device.lock().expect("startup lock poisoned").take();
    if let Some(device) = device
        && let Some(error) = device.pop_error_scope().await
        && result.is_ok()
    {
        result = Err(wasm_bindgen::JsValue::from_str(&error.to_string()));
    }
    if result.is_ok() {
        // eframe updates raw modifiers on keydown, but only schedules a frame
        // for mapped keys. Refresh stationary tool badges before the next click.
        result = runner.add_event_listener(
            &canvas,
            "keydown",
            |event: web_sys::KeyboardEvent, app| {
                if !event.repeat() && matches!(event.key().as_str(), "Control" | "Shift" | "Alt") {
                    app.egui_ctx().request_repaint();
                }
            },
        );
    }
    if let Err(reason) = &result {
        runner.destroy();
        // Retrying is safe only before the adapter callback dispatched a
        // document request. Keep device/pipeline failures on normal recovery.
        if !webgl && pending_session.lock().expect("startup lock poisoned").is_some() {
            let error = js_sys::Error::new(
                &reason.as_string().unwrap_or_else(|| format!("{reason:?}")),
            );
            error.set_name("WebGPUAdapterUnavailable");
            return Err(error.into());
        }
    } else {
        WEB_RUNNER.with(|active| active.replace(Some(runner)));
    }
    result
}
