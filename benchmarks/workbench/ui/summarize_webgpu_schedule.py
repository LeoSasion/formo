"""Correlate optional Chromium traces with the Rust delivery -> rAF timestamps."""
import argparse
import gzip
import json
from pathlib import Path

from summarize_first_paint import overlap, split_launch


def scheduling(path, traces):
    raw = json.loads(path.read_bytes())["first_paint"]
    with gzip.open(traces / raw["cdp_file"], "rt", encoding="utf8") as stream:
        events = json.load(stream)["traceEvents"]
    names = {e["pid"]:e["args"]["name"] for e in events if e["name"] == "process_name"}
    threads = {(e["pid"],e["tid"]):e["args"]["name"] for e in events if e["name"] == "thread_name"}
    marks = []
    renderer_pid = None
    for i in (1, 2):
        chrome = next(e for e in events if e["name"] == f"formo_fetch_{i}")
        if renderer_pid is None:
            renderer_pid = chrome["pid"]
        assert renderer_pid == chrome["pid"]
        browser = next(r for r in raw["requests"] if r["sample"] == i)
        marks.append(chrome["ts"] / 1000 - browser["called"])
    assert abs(marks[1] - marks[0]) < 0.5, (path, marks)
    origin = marks[0]
    parts = split_launch(path)["first_two"]
    for p in parts:
        lo, hi = p["delivered"], p["consuming_frame_start"]
        gpu, main, busy = [], [], []
        cpu = {"gpu_service":[0.,0.], "renderer_main":[0.,0.]}
        def cpu_bounds(kind, interval, span, e):
            if "tdur" in e:
                # Thread CPU time is reported for the entire trace event. Bound
                # the fraction inside the window when the event crosses an edge.
                # Process thread ticks and wall ticks have independent rounding.
                total = min(span, max(0., e["tdur"] / 1000))
                cpu[kind][0] += max(0., total - (span-interval))
                cpu[kind][1] += min(interval,total)
            else:
                cpu[kind][1] += interval
        for e in events:
            if "dur" not in e:
                continue
            start, end = e["ts"]/1000 - origin, (e["ts"] + e["dur"])/1000 - origin
            if start >= hi or end <= lo:
                continue
            thread = threads.get((e["pid"], e["tid"]))
            covered = min(end,hi) - max(start,lo)
            if names.get(e["pid"]) == "GPU Process" and thread == "CrGpuMain" and e["name"] == "WebGPU":
                gpu.append((start, end))
                busy.append({"start":start, "end":end, "thread_cpu_ms":e.get("tdur", 0)/1000})
                cpu_bounds("gpu_service", covered, end-start, e)
            if e["pid"] == renderer_pid and thread == "CrRendererMain" and e["name"] == "ThreadControllerImpl::RunTask":
                main.append((start, end))
                cpu_bounds("renderer_main", covered, end-start, e)
        p["scheduling"] = {
            "marker_error_ms": marks[1] - marks[0],
            "gap_ms": hi-lo,
            "gpu_service_webgpu_overlap_ms": overlap(gpu,lo,hi),
            "renderer_main_task_overlap_ms": overlap(main,lo,hi),
            "thread_cpu_bounds_ms": cpu,
            "whole_gpu_service_events": busy,
            "queue_submissions": [e for e in raw["gpu"] if e["name"] == "submit" and lo-130 < e["end"] <= hi],
        }
    return [{"file":path.name,"cdp_file":raw["cdp_file"],"sample":p["sample"],**p["scheduling"]} for p in parts]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runs",type=Path)
    parser.add_argument("traces",type=Path)
    parser.add_argument("output",type=Path)
    a=parser.parse_args()
    rows = [row for path in sorted(a.runs.glob("[0-9]*-web.json")) for row in scheduling(path,a.traces)]
    assert rows
    a.output.write_text(json.dumps(rows,indent=2)+"\n",encoding="utf8")
    for row in rows:
        print(row["file"],row["sample"],*[round(row[k],2) for k in ("gap_ms","gpu_service_webgpu_overlap_ms","renderer_main_task_overlap_ms")])
