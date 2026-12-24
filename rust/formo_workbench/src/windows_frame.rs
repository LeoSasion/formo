use std::cell::Cell;
use std::io;
use std::rc::Rc;

use eframe::egui::{self, Rect};
use eframe::wgpu::rwh::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT,
    HTTOP, HTTOPLEFT, HTTOPRIGHT, IsZoomed, SM_CXFRAME, SM_CXPADDEDBORDER, SM_CYFRAME,
    WM_KEYDOWN, WM_KILLFOCUS, WM_NCDESTROY, WM_NCHITTEST, WM_SYSKEYDOWN,
};

pub(crate) struct Caption {
    regions: Rc<Cell<DragRegions>>,
    hwnd: isize,
}

#[derive(Clone, Copy)]
struct DragRegions {
    rects: [Rect; 2],
    pixels_per_point: f32,
}

impl Caption {
    pub(crate) fn install(cc: &eframe::CreationContext<'_>) -> io::Result<Self> {
        #[cfg(test)]
        if cc.window_handle().is_err() {
            // eframe's headless test context has no system caption.
            return Ok(Self {
                regions: Rc::new(Cell::new(DragRegions {
                    rects: [Rect::NOTHING; 2],
                    pixels_per_point: 1.,
                })),
                hwnd: 0,
            });
        }
        let handle = cc.window_handle().map_err(io::Error::other)?;
        let RawWindowHandle::Win32(window) = handle.as_raw() else {
            return Err(io::Error::other("Expected a Win32 window"));
        };
        let regions = Rc::new(Cell::new(DragRegions {
            rects: [Rect::NOTHING; 2],
            pixels_per_point: 1.0,
        }));
        // The owning window thread passes one reference to the subclass until WM_NCDESTROY.
        let data = Rc::into_raw(Rc::clone(&regions));
        let installed = unsafe {
            SetWindowSubclass(
                window.hwnd.get() as HWND,
                Some(window_proc),
                0,
                data as usize,
            )
        };
        if installed == 0 {
            drop(unsafe { Rc::from_raw(data) });
            return Err(io::Error::other("Could not install the Windows title bar"));
        }
        Ok(Self { regions, hwnd: window.hwnd.get() })
    }

    pub(crate) fn set_drag_regions(&self, rects: [Rect; 2], pixels_per_point: f32) {
        self.regions.set(DragRegions {
            rects,
            pixels_per_point,
        });
    }

    pub(crate) fn hwnd(&self) -> isize {
        self.hwnd
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass: usize,
    data: usize,
) -> LRESULT {
    match message {
        WM_KEYDOWN | WM_SYSKEYDOWN if wparam == 0x12 => {
            if lparam & (1 << 30) == 0 {
                crate::ALT_PRESS.set(true);
            }
        }
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KILLFOCUS => crate::ALT_PRESS.set(false),
        _ => {}
    }
    match message {
        WM_KEYDOWN if wparam == 0x11 => { // VK_CONTROL, first press only
            if lparam & (1 << 30) == 0 {
                crate::note_control_press(true);
            }
        }
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KILLFOCUS => crate::note_control_press(false),
        _ => {}
    }
    let regions = data as *const Cell<DragRegions>;
    if message == WM_NCDESTROY
        && unsafe { RemoveWindowSubclass(window, Some(window_proc), subclass) } != 0
    {
        drop(unsafe { Rc::from_raw(regions) });
    }
    let hit = unsafe { DefSubclassProc(window, message, wparam, lparam) };
    if message != WM_NCHITTEST || hit != HTCLIENT as LRESULT {
        return hit;
    }

    // The packed screen coordinates are signed, including monitors left of the primary display.
    let mut point = POINT {
        x: i32::from(lparam as i16),
        y: i32::from((lparam >> 16) as i16),
    };
    if unsafe { IsZoomed(window) } == 0
        && let Some(edge) = resize_hit(window, point)
    {
        return edge as LRESULT;
    }
    if unsafe { ScreenToClient(window, &mut point) } != 0 {
        let regions = unsafe { (*regions).get() };
        let pos = egui::pos2(
            point.x as f32 / regions.pixels_per_point,
            point.y as f32 / regions.pixels_per_point,
        );
        if regions.rects.iter().any(|rect| rect.contains(pos)) {
            return HTCAPTION as LRESULT;
        }
    }
    hit
}

fn resize_hit(window: HWND, POINT { x, y }: POINT) -> Option<u32> {
    let mut bounds = RECT::default();
    if unsafe { GetWindowRect(window, &mut bounds) } == 0 {
        return None;
    }
    if x < bounds.left || x >= bounds.right || y < bounds.top || y >= bounds.bottom {
        return None;
    }

    // Winit keeps the native resize styles but gives the client the entire undecorated window.
    let (border_x, border_y) = unsafe {
        let dpi = GetDpiForWindow(window);
        let padding = GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
        (
            GetSystemMetricsForDpi(SM_CXFRAME, dpi) + padding,
            GetSystemMetricsForDpi(SM_CYFRAME, dpi) + padding,
        )
    };
    let left = x - bounds.left < border_x;
    let right = bounds.right - x <= border_x;
    let top = y - bounds.top < border_y;
    let bottom = bounds.bottom - y <= border_y;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(HTTOPLEFT),
        (_, true, true, _) => Some(HTTOPRIGHT),
        (true, _, _, true) => Some(HTBOTTOMLEFT),
        (_, true, _, true) => Some(HTBOTTOMRIGHT),
        (true, _, _, _) => Some(HTLEFT),
        (_, true, _, _) => Some(HTRIGHT),
        (_, _, true, _) => Some(HTTOP),
        (_, _, _, true) => Some(HTBOTTOM),
        _ => None,
    }
}
