"""Split cold Web confirmations on the page's monotonic clock; report per launch."""
import argparse
import collections
import json
import math
from pathlib import Path
from statistics import median


def quantiles(values):
    values = sorted(values)
    return {"n": len(values), "p50": median(values), "p95": values[math.ceil(.95 * len(values)) - 1],
            "mean": sum(values) / len(values)}


def overlap(events, start, end):
    # Union, because a browser task or an instrumented API can contain another.
    walked = start
    result = 0.
    for event in sorted(events):
        lo, hi = max(walked, event[0]), min(end, event[1])
        if hi > lo:
            result += hi - lo
            walked = hi
    return result


def split_launch(path):
    source = json.loads(path.read_bytes())
    page = source["first_paint"]
    stages = source["result"]["timings"]
    edition = source["edition"]
    def stage(name, sample):
        found = [r for r in stages if r["stage"] == name and r["sample"] == sample]
        assert len(found) == 1, (name, sample, len(found))
        return found[0]
    def intervals(rows):
        return [(r["start"], r["end"]) for r in rows]

    loaded = next(r for r in stages if r["stage"] == "loaded_paint")
    prepare = next(r for r in stages if r["stage"] == "loaded_prepare")
    queue = next(g for g in page["gpu"] if g["name"] == "submit" and g["start"] >= loaded["start"])
    requests = {r["sample"]: r for r in page["requests"]}
    frames = sorted(page["frames"], key=lambda r: r["start"])
    fetches = [r for r in source["wire"] if r["route"].endswith("/command")]
    out = []
    for i in (1, 2):
        total = stage("submit_to_ui_ready", i)
        rust_response = stage("transport", i)
        decode = stage("snapshot_decode", i)
        deliver = stage("deliver", i)
        receive = stage("ui_receive_apply", i)
        req = requests[i]
        net = req["resource"]
        assert fetches[i-1]["response_bytes"] == net["bytes"]
        assert abs(total["end"] - total["start"] - total["ms"]) < .001
        # The rAF invoking Workbench::received owns both UI start and UI end.
        consuming = [f for f in frames if f["start"] <= receive["start"] and f["end"] >= receive["end"]]
        assert len(consuming) == 1, (path, i, receive, consuming)
        frame = consuming[0]
        marks = [
            ("submit", total["start"]),
            ("submit_to_js_fetch", req["called"]),
            ("fetch_to_network_request", net["request_start"]),
            ("request_to_first_byte", net["response_start"]),
            ("response_transfer", net["response_end"]),
            ("response_end_to_rust_callback", rust_response["end"]),
            ("callback_to_decode", decode["start"]),
            ("rust_decode", decode["end"]),
            ("decode_to_delivery", deliver["end"]),
            ("delivery_to_consuming_raf", frame["start"]),
            ("raf_to_ui_receive", receive["start"]),
            ("ui_receive_apply", receive["end"]),
            ("applied_to_ready", total["end"]),
        ]
        blocks = {}
        prev = marks[0][1]
        for key, time in marks[1:]:
            # Chrome rounds JS timestamps. A network edge may land one tick behind
            # its corresponding API edge. Preserve raw stamps and their signed error.
            assert time + .21 >= prev, (path, i, key, time, prev)
            blocks[key] = time - prev
            prev = time
        assert abs(sum(blocks.values()) - total["ms"]) < .001
        timing_sets = {
            "raf_callback": intervals(frames),
            "app_update": intervals(r for r in stages if r["stage"] == "app_update"),
            "loaded_prepare": intervals(r for r in stages if r["stage"] == "loaded_prepare"),
            "loaded_paint": intervals(r for r in stages if r["stage"] == "loaded_paint"),
            "browser_long_task": [(e["startTime"], e["startTime"] + e["duration"]) for e in page["tasks"]],
        }
        for g in page["gpu"]:
            timing_sets.setdefault("gpu_api_" + g["name"], []).append((g["start"], g["end"]))
        annotations = {}
        for (_, start), (key, end) in zip(marks, marks[1:]):
            annotations[key] = {name: n for name, seq in timing_sets.items() if (n := overlap(seq, start, end)) > 0}
        # A callback may have been requested before delivery. Expose all callbacks
        # in the interval; the time from requestAnimationFrame to invocation is wall
        # time and cannot distinguish GPU scheduling, vsync or compositor work.
        after_delivery = [f for f in frames if deliver["end"] <= f["start"] < frame["start"]]
        out.append({
            "sample": i, "total": total["ms"], "blocks": blocks, "subset_ms": annotations,
            "intervening_raf_callbacks": len(after_delivery),
            "consuming_frame_requested": frame["requested"],
            "consuming_frame_start": frame["start"],
            "delivered": deliver["end"],
            "submit": total["start"], "ready": total["end"],
            "headers_available": req["headers_available"], "body_available": req.get("body_available"),
            "first_loaded_prepare": prepare["start"],
            "first_loaded_paint": loaded["start"], "first_loaded_paint_end": loaded["end"],
            "server_timing_ms": fetches[i-1].get("server_timing_ms"),
        })
    milestones = {"navigation_to_first_move":out[0]["submit"], "navigation_to_first_paint":loaded["start"],
                  "navigation_to_first_model_queue_submit":queue["end"], "navigation_to_first_ready":out[0]["ready"],
                  "navigation_to_second_ready":out[1]["ready"], "first_paint_to_first_ready":out[0]["ready"]-loaded["start"],
                  "first_submit_to_second_ready":out[1]["ready"]-out[0]["submit"], "first_prepare_ms":prepare["ms"]}
    def in_prepare(event):
        return prepare["start"] <= event["start"] and event["end"] <= prepare["end"]
    draws = [{"bytes":e["bytes"],"duration_ms":e["ms"]} for e in stages if e["stage"] == "draw_buffer_init" and in_prepare(e)]
    calls = collections.defaultdict(lambda:{"n":0,"ms":0.})
    for call in page["gpu"]:
        if in_prepare(call):
            calls[call["name"]]["n"] += 1
            calls[call["name"]]["ms"] += call["end"] - call["start"]
    return {"edition": edition, "cycle": source["cycle"], "file": path.name, "first_two": out,
            "milestones":milestones, "first_prepare_api":dict(calls), "first_draw_buffer_init":draws,
            "first_mapped_uploads":[e for e in source.get("mapped_uploads", []) if in_prepare(e)]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    launches = [split_launch(p) for p in sorted(args.directory.glob("[0-9]*-web.json"))]
    if not launches:
        parser.error("No attributed Web trials")
    buckets = collections.defaultdict(lambda: collections.defaultdict(list))
    for launch in launches:
        for row in launch["first_two"]:
            group = buckets[f"{launch['edition']}/{row['sample']}"]
            for k, value in {**row["blocks"], "total":row["total"], "navigation_to_ready":row["ready"],
                             "navigation_to_first_loaded_paint":row["first_loaded_paint"]}.items():
                group[k].append(value)
    stats = {k: {stage: quantiles(vals) for stage, vals in g.items()} for k, g in buckets.items()}
    nested = {}
    for group in stats:
        edition, sample = group.split("/")
        rows = [r for launch in launches if launch["edition"] == edition
                for r in launch["first_two"] if r["sample"] == int(sample)]
        segments = {}
        for part in rows[0]["blocks"]:
            names = set().union(*(r["subset_ms"][part] for r in rows))
            segments[part] = {n:quantiles([r["subset_ms"][part].get(n, 0.) for r in rows]) for n in sorted(names)}
        if all(r["server_timing_ms"] for r in rows):
            segments["server_within_http"] = {key:quantiles([r["server_timing_ms"][key] for r in rows])
                                              for key in rows[0]["server_timing_ms"]}
        nested[group] = segments
    milestones = {edition:{k:quantiles([r["milestones"][k] for r in launches if r["edition"] == edition])
                           for k in launches[0]["milestones"]} for edition in sorted({r["edition"] for r in launches})}
    args.output.write_text(json.dumps({"summary":stats, "nested_overlaps":nested, "milestones":milestones,
                                       "launches":launches}, indent=2) + "\n", encoding="utf8")
    for group, row in stats.items():
        print(group, "total p50/p95", round(row["total"]["p50"], 2), round(row["total"]["p95"], 2),
              "delivery to consuming RAF", round(row["delivery_to_consuming_raf"]["p50"], 2),
              round(row["delivery_to_consuming_raf"]["p95"], 2))


if __name__ == "__main__":
    main()
