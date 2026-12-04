"""Read process GPU node runtime and local video memory on a selected DXGI adapter."""
import ctypes as C
from ctypes import wintypes as W
import os
import time
from uuid import UUID

from win_tree import kernel


class Luid(C.Structure):
    _fields_ = [("low", W.DWORD), ("high", W.LONG)]

    def __str__(self):
        return f"{self.high & 0xffffffff:08X}_{self.low:08X}"


class AdapterDesc(C.Structure):
    _fields_ = [
        ("name", W.WCHAR * 128), ("vendor", W.UINT), ("device", W.UINT),
        ("subsystem", W.UINT), ("revision", W.UINT), ("dedicated", C.c_size_t),
        ("dedicated_system", C.c_size_t), ("shared", C.c_size_t), ("luid", Luid),
        ("flags", W.UINT),
    ]


def dxgi_adapters():
    pointer = C.c_void_p

    def method(obj, slot, *args):
        vtable = C.cast(obj, C.POINTER(C.POINTER(pointer)))[0]
        return C.WINFUNCTYPE(W.LONG, pointer, *args)(vtable[slot])

    factory = pointer()
    factory_iid = UUID("770aae78-f26f-4dba-a829-253c83d1b387").bytes_le
    C.WinDLL("dxgi").CreateDXGIFactory1(factory_iid, C.byref(factory))
    adapters = []
    if factory:
        try:
            index = 0
            while True:
                adapter = pointer()
                if method(factory, 12, W.UINT, C.POINTER(pointer))(factory, index, C.byref(adapter)):
                    break
                try:
                    desc = AdapterDesc()
                    if not method(adapter, 10, C.POINTER(AdapterDesc))(adapter, C.byref(desc)):
                        adapters.append(desc)
                finally:
                    method(adapter, 2)(adapter)
                index += 1
        finally:
            method(factory, 2)(factory)
    return adapters


class OpenAdapter(C.Structure):
    _fields_ = [("luid", Luid), ("handle", W.UINT)]


class VideoMemoryInfo(C.Structure):
    _fields_ = [
        ("process", W.HANDLE), ("adapter", W.UINT), ("group", W.UINT),
        ("budget", C.c_uint64), ("usage", C.c_uint64), ("reservation", C.c_uint64),
        ("available", C.c_uint64), ("physical_index", W.UINT),
    ]


class Statistics(C.Structure):
    # x64 WDK D3DKMT_QUERYSTATISTICS. Its 776-byte result union includes unrelated
    # segment, paging and adapter records. We only read AdapterInformation.NodeCount
    # (second ULONG) and ProcessNodeInformation.RunningTime (first LARGE_INTEGER).
    _fields_ = [("kind", W.UINT), ("luid", Luid), ("process", W.HANDLE),
                ("result", C.c_uint64 * 97), ("node", W.UINT)]


class GpuUsage:
    def __init__(self, requested=None):
        self.adapter = None
        self.previous = {}
        self.last_time = None
        self.handle = W.UINT()
        self.node_count = 0
        self.local_bytes_by_pid = {}
        self.node_pids = []
        if C.sizeof(C.c_void_p) != 8:
            return
        adapters = [a for a in dxgi_adapters() if not a.flags & 2]
        requested = requested or os.getenv("FORMO_TRACE_GPU_LUID")
        if requested:
            adapters = [a for a in adapters if str(a.luid) == requested.upper()]
            if len(adapters) != 1:
                raise ValueError(f"Unknown hardware adapter LUID {requested}")
        if len(adapters) != 1:
            return
        self.driver = C.WinDLL("gdi32")
        desc = adapters[0]
        opened = OpenAdapter(desc.luid)
        if self.driver.D3DKMTOpenAdapterFromLuid(C.byref(opened)):
            return
        self.handle = W.UINT(opened.handle)
        self.adapter = desc
        info = Statistics(kind=0, luid=desc.luid)  # D3DKMT_QUERYSTATISTICS_ADAPTER
        if not self.driver.D3DKMTQueryStatistics(C.byref(info)):
            self.node_count = C.cast(info.result, C.POINTER(W.UINT))[1]

    def sample(self, pids):
        if self.adapter is None:
            return None, None
        readings = {}
        self.local_bytes_by_pid = {}
        self.node_pids = []
        complete_memory = True
        complete_nodes = True
        for pid in pids:
            handle = kernel.OpenProcess(0x0400, False, pid)  # PROCESS_QUERY_INFORMATION
            if not handle:
                complete_memory = False
                complete_nodes = False
                continue
            try:
                info = VideoMemoryInfo(handle, self.handle.value, 0)  # local segment group
                if self.driver.D3DKMTQueryVideoMemoryInfo(C.byref(info)):
                    complete_memory = False
                else:
                    self.local_bytes_by_pid[pid] = info.usage
                unavailable = 0
                for node in range(self.node_count):
                    # D3DKMT_QUERYSTATISTICS_PROCESS_NODE
                    query = Statistics(kind=6, luid=self.adapter.luid, process=handle, node=node)
                    status = self.driver.D3DKMTQueryStatistics(C.byref(query)) & 0xFFFFFFFF
                    if status == 0:
                        readings[pid, node] = query.result[0]
                    elif status == 0xC000000D:  # STATUS_INVALID_PARAMETER
                        unavailable += 1
                    else:
                        complete_nodes = False
                if self.node_count and unavailable == 0:
                    self.node_pids.append(pid)
                elif unavailable != self.node_count or self.local_bytes_by_pid.get(pid) != 0:
                    # Processes with no GPU context return INVALID_PARAMETER on
                    # every node and have zero local bytes. A partial node set,
                    # missing memory query or resident unqueryable PID is ambiguous.
                    complete_nodes = False
            finally:
                kernel.CloseHandle(handle)
        now = time.perf_counter()
        percent = None
        if (self.last_time is not None and complete_nodes and readings
                and readings.keys() == self.previous.keys()):
            # Deltas per PID avoid counting work that preceded the sample.
            elapsed_ticks = (now - self.last_time) * 10_000_000
            per_node = [0] * self.node_count
            for key, value in readings.items():
                per_node[key[1]] += value - self.previous[key]
            if min(per_node) >= 0 and elapsed_ticks > 0:
                percent = round(100 * max(per_node) / elapsed_ticks, 5)
        self.previous, self.last_time = readings, now
        memory = sum(self.local_bytes_by_pid.values()) if complete_memory and self.adapter.dedicated else None
        return percent, memory

    def close(self):
        if self.handle.value:
            self.driver.D3DKMTCloseAdapter(C.byref(self.handle))
            self.handle = W.UINT()


if __name__ == "__main__":
    for adapter in dxgi_adapters():
        print(str(adapter.luid), adapter.name, f"dedicated={adapter.dedicated} B")
