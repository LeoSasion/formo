"""Read Windows process commit and resident-page attribution without touching its pages."""
from collections import defaultdict
import ctypes as C
from ctypes import wintypes as W
from pathlib import PureWindowsPath
import time

import numpy as np
from win_tree import MemoryCounters, kernel, psapi


class MemoryCountersEx(MemoryCounters):
    _fields_ = [("private_bytes", C.c_size_t)]


class Region(C.Structure):
    _fields_ = [("base", C.c_void_p), ("allocation", C.c_void_p), ("allocation_protect", W.DWORD),
                ("partition", W.WORD), ("size", C.c_size_t), ("state", W.DWORD),
                ("protect", W.DWORD), ("kind", W.DWORD)]


kernel.VirtualQueryEx.argtypes = [W.HANDLE, C.c_void_p, C.POINTER(Region), C.c_size_t]
kernel.VirtualQueryEx.restype = C.c_size_t
psapi.QueryWorkingSet.argtypes = [W.HANDLE, C.c_void_p, W.DWORD]
psapi.GetMappedFileNameW.argtypes = [W.HANDLE, C.c_void_p, W.LPWSTR, W.DWORD]
KINDS = ("other", "private", "mapped", "image")
TYPE_INDEX = {0x20000: 1, 0x40000: 2, 0x1000000: 3}


def snapshot(pid):
    start = time.perf_counter()
    handle = kernel.OpenProcess(0x0410, False, pid)
    if not handle:
        return {"pid": pid, "open_error": C.get_last_error()}
    try:
        return _snapshot(pid, handle, start)
    finally:
        kernel.CloseHandle(handle)


def _snapshot(pid, handle, start):
    counters = MemoryCountersEx()
    counters.size = C.sizeof(counters)
    out = {"pid": pid}
    if not psapi.GetProcessMemoryInfo(handle, C.byref(counters), counters.size):
        out["memory_error"] = C.get_last_error()
        return out
    out.update(working_set=counters.working, private_bytes=counters.private_bytes)
    page_size = 4096  # x86_64 Windows pages
    capacity = counters.working // page_size + 8192
    for _ in range(4):
        buf = (C.c_size_t * (1 + capacity))()
        if psapi.QueryWorkingSet(handle, buf, C.sizeof(buf)):
            break
        capacity = max(capacity * 2, buf[0] + 4096)
    else:
        out["resident_error"] = C.get_last_error()
        return out
    blocks = np.ctypeslib.as_array(buf)[1:1 + buf[0]]
    page_addresses = (blocks >> 12) << 12
    shared_flag = ((blocks >> 8) & 1).astype(bool)
    shared_count = (blocks >> 5) & 7
    # QueryWorkingSet reports a capped WS share count. A count of 1 is
    # shareable but currently resident in a single process.
    actively_shared = shared_flag & (shared_count > 1)
    starts, ends, types, allocation_ids = [], [], [], []
    committed, reserved = [0] * 4, [0] * 4
    address = 0
    region = Region()
    while kernel.VirtualQueryEx(handle, address, C.byref(region), C.sizeof(region)):
        end = (region.base or 0) + region.size
        if end <= address:
            out["vq_incomplete"] = True
            break
        kind = TYPE_INDEX.get(region.kind, 0)
        if region.state == 0x1000:
            starts.append(region.base or 0)
            ends.append(end)
            types.append(kind)
            allocation_ids.append(region.allocation or 0)
            committed[kind] += region.size
        elif region.state == 0x2000:
            reserved[kind] += region.size
        address = end
    if not starts:
        out["vq_error"] = C.get_last_error()
        return out
    out["committed_va"] = dict(zip(KINDS, committed))
    out["reserved_va"] = dict(zip(KINDS, reserved))
    indices = np.searchsorted(np.asarray(starts, dtype=np.uint64), page_addresses, side="right") - 1
    matched = (indices >= 0) & (page_addresses < np.asarray(ends, dtype=np.uint64)[indices])
    page_kinds = np.asarray(types, dtype=np.intp)[indices]
    page_kinds[~matched] = 0
    out["resident_bytes"] = {}
    for label, mask in [("all", slice(None)), ("shareable", shared_flag),
                        ("shared_now", actively_shared), ("unshareable", ~shared_flag)]:
        counts = np.bincount(page_kinds[mask], minlength=4)
        out["resident_bytes"][label] = {name: int(pages) * page_size for name, pages in zip(KINDS, counts)}
    out["unmatched_pages"] = int(np.count_nonzero(~matched))
    image_pages = matched & (page_kinds >= 2)
    aids = np.asarray(allocation_ids, dtype=np.uint64)[indices[image_pages]]
    unique, reps = np.unique(aids, return_counts=True)
    names = defaultdict(int)
    for i in np.argsort(-reps)[:24]:
        text = C.create_unicode_buffer(2048)
        n = psapi.GetMappedFileNameW(handle, int(unique[i]), text, len(text))
        if n:
            names[PureWindowsPath(text.value).name] += int(reps[i]) * page_size
    out["top_named_image_mapped_resident"] = dict(sorted(names.items(), key=lambda p: -p[1])[:12])
    out["probe_ms"] = round((time.perf_counter() - start) * 1000, 2)
    return out
