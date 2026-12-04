
"""Enumerate a Windows process tree and sample its working set and CPU time."""
import ctypes as C
from ctypes import wintypes as W
import time


kernel = C.WinDLL("kernel32", use_last_error=True)
psapi = C.WinDLL("psapi", use_last_error=True)


class ProcessEntry(C.Structure):
    _fields_ = [
        ("size", W.DWORD), ("usage", W.DWORD), ("pid", W.DWORD), ("heap", C.c_size_t),
        ("module", W.DWORD), ("threads", W.DWORD), ("parent", W.DWORD),
        ("priority", W.LONG), ("flags", W.DWORD), ("name", W.WCHAR * 260),
    ]


class MemoryCounters(C.Structure):
    _fields_ = [("size", W.DWORD), ("faults", W.DWORD)] + [
        (name, C.c_size_t) for name in (
            "peak_working", "working", "peak_paged", "paged", "peak_nonpaged",
            "nonpaged", "page_file", "peak_page_file",
        )
    ]


kernel.CreateToolhelp32Snapshot.argtypes = [W.DWORD, W.DWORD]
kernel.CreateToolhelp32Snapshot.restype = W.HANDLE
kernel.Process32FirstW.argtypes = kernel.Process32NextW.argtypes = [W.HANDLE, C.POINTER(ProcessEntry)]
kernel.CloseHandle.argtypes = [W.HANDLE]
kernel.OpenProcess.argtypes = [W.DWORD, W.BOOL, W.DWORD]
kernel.OpenProcess.restype = W.HANDLE
kernel.GetProcessTimes.argtypes = [W.HANDLE] + [C.POINTER(W.FILETIME)] * 4
psapi.GetProcessMemoryInfo.argtypes = [W.HANDLE, C.POINTER(MemoryCounters), W.DWORD]


def processes():
    snapshot = kernel.CreateToolhelp32Snapshot(2, 0)
    entry = ProcessEntry()
    entry.size = C.sizeof(entry)
    result = {}
    try:
        found = kernel.Process32FirstW(snapshot, C.byref(entry))
        while found:
            result[entry.pid] = entry.name.lower(), entry.parent
            found = kernel.Process32NextW(snapshot, C.byref(entry))
    finally:
        kernel.CloseHandle(snapshot)
    return result


class CpuUsage:
    def __init__(self):
        self.previous = {}

    def sample(self, ids):
        cpu = working_set = 0
        now = time.perf_counter()
        for pid in ids:
            handle = kernel.OpenProcess(0x0410, False, pid)
            if not handle:
                continue
            try:
                times = [W.FILETIME() for _ in range(4)]
                if kernel.GetProcessTimes(handle, *map(C.byref, times)):
                    seconds = sum((t.dwHighDateTime << 32) | t.dwLowDateTime for t in times[2:]) / 10_000_000
                    prior_time, prior_seconds = self.previous.get(pid, (now, seconds))
                    if now > prior_time:
                        cpu += (seconds - prior_seconds) / (now - prior_time) * 100
                    self.previous[pid] = now, seconds
                memory = MemoryCounters()
                memory.size = C.sizeof(memory)
                if psapi.GetProcessMemoryInfo(handle, C.byref(memory), memory.size):
                    working_set += memory.working
            finally:
                kernel.CloseHandle(handle)
        return cpu, working_set
