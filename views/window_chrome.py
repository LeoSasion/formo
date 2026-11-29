"""Put the FORMO toolbar in the Windows caption area while keeping its frame."""
from ctypes import POINTER, Structure, WinDLL, c_int, c_ssize_t, c_short, sizeof
from ctypes.wintypes import BOOL, DWORD, HWND, LPARAM, MSG, POINT, RECT, UINT, WPARAM

from PySide6.QtCore import QPoint, Qt
from PySide6.QtWidgets import QAbstractButton


_WM_NCCALCSIZE = 0x0083
_WM_NCHITTEST = 0x0084
_HTCLIENT, _HTCAPTION = 1, 2
_RESIZE_HITS = {(-1, 0): 10, (1, 0): 11,
                (0, -1): 12, (-1, -1): 13, (1, -1): 14,
                (0, 1): 15, (-1, 1): 16, (1, 1): 17}


class _MonitorInfo(Structure):
    _fields_ = [("size", DWORD), ("monitor", RECT), ("work", RECT), ("flags", DWORD)]


_user32 = WinDLL("user32", use_last_error=True)


def _winapi(name, result, *arguments):
    fn = getattr(_user32, name)
    fn.argtypes, fn.restype = arguments, result
    return fn


_default = _winapi("DefWindowProcW", c_ssize_t, HWND, UINT, WPARAM, LPARAM)
_window_rect = _winapi("GetWindowRect", BOOL, HWND, POINTER(RECT))
_screen_to_client = _winapi("ScreenToClient", BOOL, HWND, POINTER(POINT))
_refresh_frame = _winapi("SetWindowPos", BOOL, HWND, HWND, c_int, c_int, c_int, c_int, UINT)
_maximized = _winapi("IsZoomed", BOOL, HWND)
_monitor_at = _winapi("MonitorFromRect", HWND, POINTER(RECT), DWORD)
_monitor_info = _winapi("GetMonitorInfoW", BOOL, HWND, POINTER(_MonitorInfo))
_dpi = _winapi("GetDpiForWindow", UINT, HWND)
_metric = _winapi("GetSystemMetricsForDpi", c_int, c_int, UINT)


class WindowsTitleBar:
    def __init__(self, window):
        self.window = window

    def refresh(self):
        if self.window.testAttribute(Qt.WA_WState_Created):
            # FRAMECHANGED | NOACTIVATE | NOZORDER | NOMOVE | NOSIZE
            _refresh_frame(int(self.window.winId()), None, 0, 0, 0, 0, 0x37)

    def native_event(self, message):
        if self.window.isFullScreen():
            return None
        msg = MSG.from_address(int(message))
        if msg.message == _WM_NCCALCSIZE and msg.wParam:
            # Keep the native side and bottom borders and extend the client
            # area through the caption. Maximized borders can sit off-screen.
            rect = RECT.from_address(msg.lParam)
            top = rect.top
            if _maximized(msg.hWnd):
                info = _MonitorInfo(size=sizeof(_MonitorInfo))
                if _monitor_info(_monitor_at(rect, 2), info):
                    top = max(top, info.work.top)
            _default(msg.hWnd, msg.message, msg.wParam, msg.lParam)
            rect.top = top
            return True, 0
        if msg.message == _WM_NCHITTEST:
            return True, self._hit_test(msg)
        return None

    def _hit_test(self, msg):
        point = POINT(c_short(msg.lParam & 0xffff).value,
                      c_short((msg.lParam >> 16) & 0xffff).value)
        if not _maximized(msg.hWnd):
            rect = RECT()
            if _window_rect(msg.hWnd, rect):
                dpi = _dpi(msg.hWnd)
                padding = _metric(92, dpi)  # SM_CXPADDEDBORDER
                dx, dy = _metric(32, dpi) + padding, _metric(33, dpi) + padding
                horizontal = -1 if point.x < rect.left + dx else 1 if point.x >= rect.right - dx else 0
                vertical = -1 if point.y < rect.top + dy else 1 if point.y >= rect.bottom - dy else 0
                border = _RESIZE_HITS.get((horizontal, vertical))
                if border is not None:
                    return border
        workspace = getattr(self.window, "foldline", None)
        if workspace is None:
            return _HTCLIENT
        toolbar = workspace.header
        if not toolbar.isVisible() or not _screen_to_client(msg.hWnd, point):
            return _HTCLIENT
        scale = self.window.devicePixelRatioF()
        local = toolbar.mapFrom(self.window, QPoint(int(point.x / scale), int(point.y / scale)))
        if toolbar.rect().contains(local):
            child = toolbar.childAt(local)
            while child is not None and child is not toolbar:
                if isinstance(child, QAbstractButton):
                    return _HTCLIENT
                child = child.parentWidget()
            return _HTCAPTION
        return _HTCLIENT
