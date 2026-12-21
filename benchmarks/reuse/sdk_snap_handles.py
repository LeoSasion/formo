# SPDX-License-Identifier: GPL-3.0-or-later
"""Compare the same hit + graph identity task. Keep full wire costs and raw timings."""
import json
import os
from time import monotonic

from agent import encode, recipe, report, routes
from instances import digest
from samples import sample


def exercise(name, call, guest=False, report_child=None, refresh=None):
    start = call(recipe())["revision"]
    source = {"ref": "body"}
    created = call(recipe([
        {"op": "cylinder", "as": "body", "radius": 1000, "height": 2000, "segments": 768},
        {"op": "make_component", "target": source},
        *({"op": "instance", "target": source, "origin": [3000*i, 0, 0]} for i in range(1, 12)),
    ], "apply", start))
    ids = created["events"][0]["changes"]["created"]
    base = created["revision"]
    assert len(set(ids)) == len(ids) == 12
    slots = {uid: k for k, uid in enumerate(ids)}
    targets = [{"id": uid} for uid in ids]
    points = [[3000*(i % 12) + 1000, 0, (i // 12)*250] for i in range(96)]
    params = {"targets": targets, "points": points, "tolerance": .01}
    step = dict(params, op="snap_points")
    epoch = 0.

    def prepare():
        nonlocal epoch
        if refresh and monotonic() - epoch >= 1:
            refresh()
            epoch = monotonic()

    def trial(label, request, tool=None):
        def execute(_):
            reply = call(request, tool) if tool else call(request)
            # Normalize on the consumer side, inside the measured command.
            # The baseline already asks for both steps in one transaction.
            rows = reply["results"]
            hits = rows[0]["items"]
            if label == "mesh":
                handles = [i["handle"] for i in rows[1]["instances"]]
                hits = [dict(hit, target=slots[hit["id"]]) for hit in hits]
            else:
                handles = rows[0].get("targets", [])
            return reply, hits, handles

        def verify(row):
            reply, hits, handles = row
            assert reply["ok"] and reply["revision"] == base and not reply["events"]
            assert len(hits) == len(points)
            for i, hit in enumerate(hits):
                assert hit["id"] == ids[i % len(ids)] and hit["distance_m"] < 1e-12
                assert all(abs(m*1000-mm) < 1e-9 for m, mm in zip(hit["point"], points[i], strict=True))
                if handles:
                    assert hit["target"] == i % len(ids)
            symbols = ids
            if label != "plain":
                assert [h["path"] for h in handles] == [[uid] for uid in ids]
                assert len({h["stamp"] for h in handles}) == len({h["owner"] for h in handles}) == 1
                symbols = [*ids, handles[0]["owner"]]
            return {"hits": len(hits), "handles": len(handles), "digest": digest([hits, handles], symbols),
                    "result_bytes": len(encode(reply["results"]))}

        result = sample(f"{name}.{label}", execute, verify, prepare)
        assert "error" not in result
        return result["digest"]

    trial("plain", recipe([step], base=base))
    full = trial("mesh", recipe([step, {"op": "read_meshes", "targets": targets}], base=base))
    if os.environ.get("FORMO_SNAP_HANDLES") == "1":
        compact = trial("scoped", recipe([dict(step, with_handles=True)], base=base))
        assert full == compact
        if guest:
            plugin = trial("plugin", {"action": "query", "base": base,
                                      "arguments": dict(params, with_handles=True)}, "formo.inspect.snap")
            assert plugin == full
    assert call(recipe([], "undo", base))["events"][0]["changes"]["removed"] == ids
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    print(json.dumps({"segments": 768, "instances": 12, "edges": 27648, "probes": 96,
                      "handles": os.environ.get("FORMO_SNAP_HANDLES") == "1"}), flush=True)
    routes(exercise, extra_plugins=[os.environ["FORMO_INSPECTOR_WASM"]], heartbeat=True)
