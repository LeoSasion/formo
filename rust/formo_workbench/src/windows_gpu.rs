//! On some Windows hosts DXGI lists the GPU while D3D12CreateDevice temporarily
//! fails. wgpu then exposes only WARP, which otherwise wins for the whole run.
use eframe::egui_wgpu::{WgpuSetup, WgpuSetupCreateNew, WgpuSetupExisting};
use std::time::{Duration, Instant};
use windows::Win32::Graphics::{
    Direct3D::D3D_FEATURE_LEVEL_11_0,
    Direct3D12::{D3D12CreateDevice, ID3D12Device},
    Dxgi::{
        CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ERROR_NOT_FOUND,
        DXGI_ERROR_UNSUPPORTED, IDXGIFactory1,
    },
};

pub fn with_windows_graphics(
    mut options: eframe::NativeOptions,
) -> eframe::Result<eframe::NativeOptions> {
    let setup = &mut options.wgpu_options.wgpu_setup;
    if let WgpuSetup::CreateNew(config) = setup
        && config.native_adapter_selector.is_none()
        && config
            .instance_descriptor
            .backends
            .contains(wgpu::Backends::DX12)
    {
        // Keep the device that actually opened. A second request can fail even
        // when the first one succeeded. The surface must use the same instance.
        *setup = open(config, None)
            .map_err(|message| eframe::Error::AppCreation(message.into()))?
            .into();
    }
    Ok(options)
}

// wgpu creates D3D12 devices while enumerating, including a WARP device.
// After a failed hardware start, retry only the physical adapters. A successful
// ID3D12Device is retained until wgpu has opened the same per-adapter device.
fn probe_hardware(required: Option<&str>) -> Result<Option<ID3D12Device>, windows::core::Error> {
    // SAFETY: the factory and adapters are owned COM references and the
    // initialized output slot remains valid through D3D12CreateDevice.
    unsafe {
        let factory = CreateDXGIFactory1::<IDXGIFactory1>()?;
        let mut failure = None;
        for i in 0.. {
            let adapter = match factory.EnumAdapters1(i) {
                Ok(adapter) => adapter,
                Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                Err(e) => return Err(e),
            };
            let desc = adapter.GetDesc1()?;
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0
                || required.is_some_and(|name| {
                    String::from_utf16_lossy(&desc.Description).trim_end_matches('\0') != name
                })
            {
                continue;
            }
            let mut device = None;
            match D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device) {
                Ok(()) => return Ok(device),
                Err(e) if e.code() == DXGI_ERROR_UNSUPPORTED => continue,
                Err(e) => failure = Some(e),
            }
        }
        // No matching hardware or no DX12 support. Do not delay software-only hosts.
        failure.map_or(Ok(None), Err)
    }
}

fn retry_hardware<D, T, E>(
    mut probe: impl FnMut() -> Result<Option<D>, E>,
    mut open: impl FnMut() -> Result<T, E>,
    mut wait: impl FnMut(Duration),
) -> Result<Option<T>, E> {
    let start = Instant::now();
    // Long sleeps used to exhaust the budget after just eight probes. Keep
    // retrying the complete hand-off, including transient wgpu open failures.
    let mut delay = Duration::from_millis(40);
    let mut attempts_left = 32;
    loop {
        attempts_left -= 1;
        let error = match probe() {
            Ok(None) => return Ok(None),
            Ok(Some(_device)) => match open() {
                Ok(opened) => return Ok(Some(opened)),
                Err(e) => e,
            },
            Err(e) => e,
        };
        if attempts_left == 0 || start.elapsed() + delay >= Duration::from_secs(8) {
            return Err(error);
        }
        wait(delay);
        if start.elapsed() >= Duration::from_secs(8) {
            return Err(error);
        }
        delay = (delay * 2).min(Duration::from_millis(180));
    }
}

pub(crate) fn open(
    config: &WgpuSetupCreateNew,
    required: Option<&str>,
) -> Result<WgpuSetupExisting, String> {
    let instance = wgpu::Instance::new(&config.instance_descriptor);
    let create = |adapter: wgpu::Adapter| {
        let descriptor = (config.device_descriptor)(&adapter);
        let (device, queue) = pollster::block_on(adapter.request_device(&descriptor))
            .map_err(|error| format!("{}: {error}", adapter.get_info().name))?;
        Ok::<_, String>(WgpuSetupExisting {
            instance: instance.clone(),
            adapter,
            device,
            queue,
        })
    };
    let hardware = || {
        let mut candidates = instance.enumerate_adapters(wgpu::Backends::DX12);
        candidates.sort_by_key(|adapter| {
            match (config.power_preference, adapter.get_info().device_type) {
                (wgpu::PowerPreference::LowPower, wgpu::DeviceType::IntegratedGpu)
                | (wgpu::PowerPreference::HighPerformance, wgpu::DeviceType::DiscreteGpu) => 0,
                _ => 1,
            }
        });
        let mut error = String::from("no matching DX12 hardware adapter");
        for adapter in candidates {
            let info = adapter.get_info();
            if info.device_type == wgpu::DeviceType::Cpu
                || required.is_some_and(|name| name != info.name)
            {
                continue;
            }
            match create(adapter) {
                Ok(opened) => return Ok(opened),
                Err(message) => error = message,
            }
        }
        Err(error)
    };
    let mut error = match hardware() {
        Ok(opened) => return Ok(opened),
        Err(message) => message,
    };
    let mut attempts = 1;
    match retry_hardware(
        || {
            attempts += 1;
            probe_hardware(required).map_err(|e| e.to_string())
        },
        hardware,
        std::thread::sleep,
    ) {
        Ok(Some(opened)) => {
            eprintln!(
                "FORMO DX12 recovered on attempt {attempts}: {}",
                opened.adapter.get_info().name
            );
            return Ok(opened);
        }
        Ok(None) => {}
        Err(driver) => error = format!("{error}: {driver}"),
    }
    if let Some(name) = required {
        return Err(format!(
            "DX12 hardware '{name}' unavailable after {attempts} attempts: {error}"
        ));
    }
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        force_fallback_adapter: true,
        ..Default::default()
    }))
    .map_err(|fallback| format!("{error}. Software renderer: {fallback}"))?;
    eprintln!("FORMO DX12 using {}: {error}", adapter.get_info().name);
    create(adapter)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn available_or_unsupported_never_waits() {
        for result in [Some(1), None] {
            assert_eq!(
                retry_hardware(|| Ok::<_, ()>(result), || Ok(1), |_| panic!()),
                Ok(result)
            );
        }
    }

    #[test]
    fn transient_device_failure_recovers_and_stops() {
        let mut sequence = [Err(1), Err(2), Ok(Some(7))].into_iter();
        let mut waits = 0;
        let result = retry_hardware(|| sequence.next().unwrap(), || Ok(7), |_| waits += 1);
        assert_eq!((result, waits), (Ok(Some(7)), 2));
    }

    #[test]
    fn persistent_failure_has_a_finite_retry_budget() {
        let mut delays = Vec::new();
        let result = retry_hardware::<(), (), _>(|| Err(42), || panic!(), |d| delays.push(d));
        assert_eq!(result, Err(42));
        assert_eq!(delays.len(), 31);
        assert!(delays.into_iter().sum::<Duration>() < Duration::from_secs(6));
    }

    #[test]
    fn late_probe_and_failed_wgpu_handoff_retry_until_device_opens() {
        let mut probes = 0;
        let mut opens = [Err("not ready"), Ok(7)].into_iter();
        let result = retry_hardware(
            || {
                probes += 1;
                if probes <= 9 {
                    Err("driver")
                } else {
                    Ok(Some(()))
                }
            },
            || opens.next().unwrap(),
            |_| {},
        );
        assert_eq!((result, probes), (Ok(Some(7)), 11));
    }
}
