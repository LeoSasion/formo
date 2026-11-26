"""Final process exit after the caller has finished saving and flushing."""
from __future__ import annotations

import os
import sys
from typing import NoReturn


def exit_process(status: int) -> NoReturn:
    if sys.platform == "win32":
        _terminate_windows_process(status)
    os._exit(status)


def _terminate_windows_process(status: int) -> None:
    """Skip DLL detach callbacks, which can crash while Shiboken releases Qt wrappers."""
    import ctypes

    try:
        kernel32 = ctypes.WinDLL("kernel32")
        kernel32.GetCurrentProcess.argtypes = []
        kernel32.GetCurrentProcess.restype = ctypes.c_void_p
        kernel32.TerminateProcess.argtypes = [ctypes.c_void_p, ctypes.c_uint]
        kernel32.TerminateProcess.restype = ctypes.c_int
        kernel32.TerminateProcess(
            kernel32.GetCurrentProcess(), status & 0xFFFFFFFF)
    except (OSError, AttributeError, ValueError):
        pass
