"""Sample a Windows benchmark process tree (CPU is percent of one logical core).

Requires a dedicated desktop/browser process. Pass its PID, or --name to wait for
a newly launched client. --markers is the trace log containing FORMO_TRACE_PHASE.
GPU is the busiest WDDM node on the selected hardware adapter. VRAM is the
process tree's local segment usage on a device with dedicated memory.
"""
import argparse
import csv
from datetime import datetime, timezone
import json
import os
from pathlib import Path
from win_tree import processes, CpuUsage
from win_gpu import GpuUsage, dxgi_adapters
import re
import time


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--pid", type=int)
    p.add_argument("--name")
    scope = p.add_mutually_exclusive_group()
    scope.add_argument("--gpu-pids-file", type=Path, help="JSON array of Chromium GPU PIDs reported by CDP")
    scope.add_argument("--gpu-root-only", action="store_true", help="Measure GPU resources of the desktop renderer PID")
    p.add_argument("--markers", type=Path, required=True)
    p.add_argument("--output", type=Path, required=True)
    args = p.parse_args()
    if not args.pid and not args.name:
        p.error("provide --pid or --name")
    gpu = GpuUsage()
    checks = []
    if gpu.adapter and os.getenv("FORMO_TRACE_GPU_CHECK_LUIDS") == "1":
        checks = [GpuUsage(str(a.luid)) for a in dxgi_adapters()
                  if not a.flags & 2 and str(a.luid) != str(gpu.adapter.luid)]
    deadline = time.monotonic() + 180
    started = False
    process_usage = CpuUsage()
    with args.output.open("w", newline="", encoding="utf-8") as out:
        rows = csv.writer(out)
        rows.writerow(["utc", "phase", "root_pid", "processes", "cpu_pct_one_core",
                       "working_set_bytes", "gpu_busiest_engine_pct", "dedicated_vram_bytes",
                       "gpu_luid", "gpu_name", "gpu_vendor_id", "gpu_device_id", "gpu_nodes",
                       "gpu_local_bytes_by_pid", "gpu_node_pids", "other_luids_pct_bytes", "gpu_scope"])
        while time.monotonic() < deadline:
            time.sleep(0.48)
            table = processes()
            if not args.pid:
                roots = {pid for pid, (name, _) in table.items()
                         if name.split(".")[0] == args.name.lower()}
                args.pid = next((pid for pid in roots if table[pid][1] not in roots), None)
            if not args.pid or args.pid not in table:
                if started:
                    break
                continue
            started = True
            pids = {args.pid}
            while True:
                children = {pid for pid, (_, parent) in table.items() if parent in pids}
                if children <= pids:
                    break
                pids |= children
            cpu, ws = process_usage.sample(pids)
            gpu_pids = {args.pid} if args.gpu_root_only else pids
            if args.gpu_pids_file:
                try:
                    gpu_pids = pids.intersection(json.loads(args.gpu_pids_file.read_text()))
                except (FileNotFoundError, json.JSONDecodeError):
                    gpu_pids = set()
            gpu_pct, vram = gpu.sample(gpu_pids) if gpu_pids else (None, None)
            others = {str(probe.adapter.luid): probe.sample(gpu_pids) for probe in checks if probe.adapter and gpu_pids}
            content = args.markers.read_text(errors="replace") if args.markers.exists() else ""
            markers = re.findall(r"FORMO_TRACE_PHASE[ =:]+([^\s]+)", content)
            rows.writerow([datetime.now(timezone.utc).isoformat(), markers[-1] if markers else "",
                           args.pid, len(pids), round(cpu, 4),
                           ws, gpu_pct, vram, str(gpu.adapter.luid) if gpu.adapter else None,
                           gpu.adapter.name if gpu.adapter else None, gpu.adapter.vendor if gpu.adapter else None,
                           gpu.adapter.device if gpu.adapter else None, gpu.node_count,
                           json.dumps(gpu.local_bytes_by_pid if gpu_pids else {}),
                           json.dumps(sorted(gpu.node_pids) if gpu_pids else []),
                           json.dumps(others), "cdp_gpu_process" if args.gpu_pids_file
                           else "native_renderer_pid" if args.gpu_root_only else "process_tree"])
            out.flush()
    gpu.close()
    for probe in checks:
        probe.close()


if __name__ == "__main__":
    main()
