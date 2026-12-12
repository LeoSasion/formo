//! Win32 foreground Raw Input transport for SpaceMouse HID reports.
use std::{
    cell::RefCell,
    collections::HashMap,
    mem::size_of,
    ptr::null_mut,
    rc::Rc,
    time::{Duration, Instant},
};

use eframe::{
    egui::Context,
    wgpu::rwh::{HasWindowHandle, RawWindowHandle},
};
use windows_sys::Win32::{
    Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Input::{
            GetRawInputData, GetRawInputDeviceInfoW, GetRawInputDeviceList, HRAWINPUT,
            RAWINPUTDEVICE, RAWINPUTDEVICELIST, RAWINPUTHEADER, RID_DEVICE_INFO, RID_INPUT,
            RIDEV_DEVNOTIFY, RIDEV_REMOVE, RIDI_DEVICEINFO, RIM_TYPEHID, RegisterRawInputDevices,
        },
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GIDC_ARRIVAL, GIDC_REMOVAL, RIM_INPUT, WM_ACTIVATEAPP, WM_INPUT,
            WM_INPUT_DEVICE_CHANGE, WM_KILLFOCUS, WM_NCDESTROY,
        },
    },
};

const PAGE: u16 = 1;
const USAGE: u16 = 8;

pub(crate) type Axes = [i16; 6];

pub(crate) fn normalized([x, y, z, rx, ry, rz]: Axes) -> [f32; 6] {
    [
        f32::from(x),
        -f32::from(z),
        f32::from(y),
        -f32::from(rx),
        -f32::from(rz),
        f32::from(ry),
    ]
    .map(|value| (value / 350.0).clamp(-1.0, 1.0))
}

#[derive(Default)]
struct Device {
    axes: Axes,
    buttons: u32,
    last_motion: Option<Instant>,
}

enum Report {
    Motion,
    Buttons { pressed: u32, released: u32 },
}

impl Device {
    fn report(&mut self, report: &[u8]) -> Option<Report> {
        let (&id, body) = report.split_first()?;
        let range = match (id, body.len()) {
            (1, 12..) => 0..6,
            (1, 6..) => 0..3,
            (2, 6..) => 3..6,
            (3, _) => {
                let mut bytes = [0; 4];
                let len = body.len().min(bytes.len());
                bytes[..len].copy_from_slice(&body[..len]);
                let current = u32::from_le_bytes(bytes);
                let before = std::mem::replace(&mut self.buttons, current);
                return Some(Report::Buttons {
                    pressed: current & !before,
                    released: before & !current,
                });
            }
            _ => return None,
        };
        for (index, pair) in range.zip(body.chunks_exact(2)) {
            self.axes[index] = i16::from_le_bytes([pair[0], pair[1]]);
        }
        Some(Report::Motion)
    }

    fn sample(&mut self, now: Instant) -> Input {
        let dt = self.last_motion.map_or(1.0 / 60.0, |last| {
            now.saturating_duration_since(last)
                .min(Duration::from_millis(100))
                .as_secs_f32()
        });
        self.last_motion = self.axes.iter().any(|value| *value != 0).then_some(now);
        Input::Motion(self.axes, dt)
    }
}

pub(crate) enum Input {
    Motion(Axes, f32),
    Buttons { pressed: u32, released: u32 },
}

#[derive(Clone, Copy)]
pub(crate) enum Status {
    Unavailable,
    Waiting,
    Detected,
    Receiving,
}

#[derive(Default)]
struct State {
    devices: HashMap<usize, Device>,
    sample: Option<(usize, Axes)>,
    pending: Vec<Input>,
}

impl State {
    fn clear(&mut self) {
        for device in self.devices.values_mut() {
            *device = Device::default();
        }
        self.sample = None;
        self.pending.clear();
    }

    fn reports(&mut self, handle: usize, reports: &[u8], stride: usize, now: Instant) -> bool {
        // Windows may hand over translation and rotation in the same message.
        // Integrate the completed reading once, with one elapsed time.
        let device = self.devices.entry(handle).or_default();
        let mut moved = false;
        let original = self.pending.len();
        for report in reports.chunks_exact(stride) {
            match device.report(report) {
                Some(Report::Motion) => moved = true,
                Some(Report::Buttons { pressed, released }) if pressed != 0 || released != 0 => {
                    self.pending.push(Input::Buttons { pressed, released });
                }
                _ => {}
            }
        }
        if moved {
            self.sample = Some((handle, device.axes));
            self.pending.push(device.sample(now));
        }
        moved || self.pending.len() != original
    }
}

struct WindowInput {
    ctx: Context,
    state: RefCell<State>,
    packet: RefCell<Vec<usize>>,
}

#[derive(Default)]
pub(crate) struct RawInput(Option<Rc<WindowInput>>);

impl RawInput {
    pub(crate) fn install(cc: &eframe::CreationContext<'_>) -> Self {
        let Ok(handle) = cc.window_handle() else {
            return Self::default();
        };
        let RawWindowHandle::Win32(window) = handle.as_raw() else {
            return Self::default();
        };
        let hwnd = window.hwnd.get() as HWND;
        let input = Rc::new(WindowInput {
            ctx: cc.egui_ctx.clone(),
            state: RefCell::new(State {
                devices: devices(),
                ..State::default()
            }),
            packet: RefCell::new(Vec::new()),
        });
        let data = Rc::into_raw(Rc::clone(&input));
        unsafe {
            if SetWindowSubclass(hwnd, Some(window_proc), 0, data as usize) == 0 {
                drop(Rc::from_raw(data));
                return Self::default();
            }
            if !register(hwnd, RIDEV_DEVNOTIFY) {
                RemoveWindowSubclass(hwnd, Some(window_proc), 0);
                drop(Rc::from_raw(data));
                return Self::default();
            }
        }
        Self(Some(input))
    }

    pub(crate) fn reading(&self) -> (Status, Option<Axes>) {
        let Some(input) = &self.0 else {
            return (Status::Unavailable, None);
        };
        let state = input.state.borrow();
        if let Some((_, axes)) = state.sample {
            (Status::Receiving, Some(axes))
        } else if state.devices.is_empty() {
            (Status::Waiting, None)
        } else {
            (Status::Detected, None)
        }
    }

    pub(crate) fn drain(&self, mut accept: impl FnMut(&Input)) {
        if let Some(input) = &self.0 {
            for packet in input.state.borrow_mut().pending.drain(..) {
                accept(&packet);
            }
        }
    }
}

fn register(target: HWND, flags: u32) -> bool {
    let device = RAWINPUTDEVICE {
        usUsagePage: PAGE,
        usUsage: USAGE,
        dwFlags: flags,
        hwndTarget: target,
    };
    unsafe { RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) != 0 }
}

fn devices() -> HashMap<usize, Device> {
    let mut count = 0;
    let len = size_of::<RAWINPUTDEVICELIST>() as u32;
    unsafe {
        if GetRawInputDeviceList(null_mut(), &mut count, len) != 0 || count == 0 {
            return HashMap::new();
        }
        let mut devices = vec![RAWINPUTDEVICELIST::default(); count as usize];
        let count = GetRawInputDeviceList(devices.as_mut_ptr(), &mut count, len);
        if count == u32::MAX {
            return HashMap::new();
        }
        devices
            .into_iter()
            .take(count as usize)
            .filter(|device| device.dwType == RIM_TYPEHID && is_controller(device.hDevice))
            .map(|device| (device.hDevice as usize, Device::default()))
            .collect()
    }
}

fn is_controller(handle: HANDLE) -> bool {
    let mut bytes = size_of::<RID_DEVICE_INFO>() as u32;
    let mut info = RID_DEVICE_INFO {
        cbSize: bytes,
        ..Default::default()
    };
    unsafe {
        GetRawInputDeviceInfoW(
            handle,
            RIDI_DEVICEINFO,
            (&mut info as *mut RID_DEVICE_INFO).cast(),
            &mut bytes,
        ) != u32::MAX
            && info.dwType == RIM_TYPEHID
            && info.Anonymous.hid.usUsagePage == PAGE
            && info.Anonymous.hid.usUsage == USAGE
    }
}

impl WindowInput {
    fn input(&self, handle: HRAWINPUT) -> bool {
        const HEADER: usize = size_of::<RAWINPUTHEADER>();
        let mut len = 0;
        // A machine-word buffer meets RAWINPUTHEADER and Raw Input's alignment.
        let mut packet = self.packet.borrow_mut();
        let bytes = unsafe {
            if GetRawInputData(handle, RID_INPUT, null_mut(), &mut len, HEADER as u32) != 0
                || !(HEADER + 8..=1024 * 1024).contains(&(len as usize))
            {
                return false;
            }
            let expected = len;
            packet.resize((expected as usize).div_ceil(size_of::<usize>()), 0);
            let read = GetRawInputData(
                handle,
                RID_INPUT,
                packet.as_mut_ptr().cast(),
                &mut len,
                HEADER as u32,
            );
            if read != expected {
                return false;
            }
            std::slice::from_raw_parts(packet.as_ptr().cast::<u8>(), read as usize)
        };
        let header = unsafe { &*packet.as_ptr().cast::<RAWINPUTHEADER>() };
        if header.dwType != RIM_TYPEHID || header.dwSize as usize != bytes.len() {
            return false;
        }
        let stride = u32::from_le_bytes(bytes[HEADER..HEADER + 4].try_into().unwrap()) as usize;
        let count = u32::from_le_bytes(bytes[HEADER + 4..HEADER + 8].try_into().unwrap()) as usize;
        let body = &bytes[HEADER + 8..];
        if stride == 0 || count == 0 || count > body.len() / stride {
            return false;
        }
        self.state.borrow_mut().reports(
            header.hDevice as usize,
            &body[..count * stride],
            stride,
            Instant::now(),
        )
    }
}

#[cfg(test)]
pub(crate) fn sample_reports(bytes: &[u8], stride: usize) -> Vec<Input> {
    let mut state = State::default();
    state.reports(1, bytes, stride, Instant::now());
    state.pending
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass: usize,
    data: usize,
) -> LRESULT {
    let pointer = data as *const WindowInput;
    let input = unsafe { &*pointer };
    let changed = match message {
        WM_INPUT if wparam & 0xff == RIM_INPUT as usize => input.input(lparam as HRAWINPUT),
        WM_INPUT_DEVICE_CHANGE => {
            let mut state = input.state.borrow_mut();
            let handle = lparam as usize;
            if wparam == GIDC_ARRIVAL as usize && is_controller(lparam as HANDLE) {
                state.devices.entry(handle).or_default();
            } else if wparam == GIDC_REMOVAL as usize && state.devices.remove(&handle).is_some() {
                state.clear();
            }
            true
        }
        WM_KILLFOCUS => {
            input.state.borrow_mut().clear();
            true
        }
        WM_ACTIVATEAPP if wparam == 0 => {
            input.state.borrow_mut().clear();
            true
        }
        _ => false,
    };
    if changed {
        input.ctx.request_repaint();
    }
    if message == WM_NCDESTROY
        && unsafe { RemoveWindowSubclass(window, Some(window_proc), subclass) } != 0
    {
        register(null_mut(), RIDEV_REMOVE);
        drop(unsafe { Rc::from_raw(pointer) });
    }
    // DefWindowProc still owns the foreground WM_INPUT cleanup.
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_and_combined_readings_and_button_edges() {
        let mut state = State::default();
        let now = Instant::now();
        let split = [1, 0, 0, 0, 0, 151, 255, 2, 0, 0, 70, 0, 0, 0];
        assert!(state.reports(5, &split, 7, now));
        let Some(Input::Motion(axes, dt)) = state.pending.pop() else {
            panic!("missing HID sample")
        };
        assert_eq!(axes, [0, 0, -105, 0, 70, 0]);
        assert_eq!(normalized(axes), [0., 0.3, 0., 0., 0., 0.2]);
        assert_eq!(dt, 1. / 60.);
        let combined = [1, 0, 0, 0, 0, 151, 255, 0, 0, 70, 0, 0, 0];
        state.reports(5, &combined, 13, now + Duration::from_secs(1));
        assert!(
            matches!(state.pending.pop(), Some(Input::Motion(raw, dt)) if raw == axes && dt == 0.1)
        );
        state.reports(5, &[3, 1, 3, 3, 3, 2, 3, 0], 2, now);
        assert!(matches!(
            &state.pending[..],
            [
                Input::Buttons {
                    pressed: 1,
                    released: 0
                },
                Input::Buttons {
                    pressed: 2,
                    released: 0
                },
                Input::Buttons {
                    pressed: 0,
                    released: 1
                },
                Input::Buttons {
                    pressed: 0,
                    released: 2
                },
            ]
        ));
        state.clear();
        assert!(state.pending.is_empty() && state.sample.is_none());
        assert_eq!(state.devices[&5].axes, [0; 6]);
    }
}
