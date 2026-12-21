# SPDX-License-Identifier: GPL-3.0-or-later
"""First original face + validated occurrence, using one query per batch of world rays."""

from contextlib import nullcontext
import json
import os

from agent import ENV, encode, pipe, recipe, report, server
from instances import digest
from samples import sample


def setup(case):
    if case == "columns":
        shape = {"op": "cylinder", "as": "source", "radius": 1000, "height": 2000, "segments": 768}
        offsets = [[i * 3000, 0, 0] for i in range(12)]
        probes = [[i * 3000 + 125, 125, 3000] for _ in range(8) for i in range(12)]
    else:
        shape = {"op": "box", "as": "source", "size": [2000, 1000, 250]}
        n = 64 if case == "floors" else 1
        offsets = [[0, 0, i * 1000] for i in range(n)]
        probes = [
            [100 + 80 * (i % 16), 80 + 90 * (i // 16), n * 1000] for i in range(n * 2 if n > 1 else 1)
        ]
    source = {"ref": "source"}
    steps = [
        shape,
        {"op": "make_component", "target": source},
        *({"op": "instance", "target": source, "origin": xyz} for xyz in offsets[1:]),
    ]
    return steps, offsets, [{"origin": p, "direction": [0, 0, -1]} for p in probes]


def exercise(case, bound, scoped):
    role = "bound" if bound else "native"
    name = f"{case}.{role}"
    steps, offsets, rays = setup(case)
    with server(heartbeat=True) if bound else nullcontext((None, None, None, lambda: None)) as bridge:
        _, backend, env, refresh = bridge
        with pipe(True, env, extra_plugins=[ENV["FORMO_INSPECTOR_WASM"]]) as (call, proc):
            made = call(recipe(steps, "apply", call(recipe())["revision"]))
            assert made["ok"], made.get("error")
            ids = made["events"][0]["changes"]["created"]
            assert len(set(ids)) == len(ids) == len(offsets)
            base = made["revision"]
            targets = [{"id": uid} for uid in reversed(ids)]
            params = {"targets": targets, "rays": rays, "with_handles": True}
            # Only the original face nearest to each origin is wanted. Check
            # the full stack count separately, outside timed first-hit reads.
            stacked = dict(params, op="trace_rays", limit=1)
            proof = call(recipe([stacked], base=base))
            assert proof["ok"] and proof["revision"] == base
            graph = proof["results"][0]
            handles = graph["targets"]
            assert [h["path"] for h in handles] == [[uid] for uid in reversed(ids)]
            assert len({h["owner"] for h in handles}) == len({h["stamp"] for h in handles}) == 1
            assert all(r["total"] == (128 if case == "floors" else 2) for r in graph["items"])

            def first(r):
                hit = r["hits"][0]
                return dict(hit, id=handles[hit["target"]]["path"][-1])

            expected = [first(r) for r in graph["items"]]
            for i, hit in enumerate(expected):
                assert hit["id"] == (ids[i % len(ids)] if case == "columns" else ids[-1])
                assert (
                    hit["front"] and abs(hit["distance_m"] - (1.0 if case == "columns" else 0.75)) < 1e-9
                )
            key = digest([expected, handles], [*ids, handles[0]["owner"]])
            options = params if scoped else dict(params, limit=1)
            step = dict(options, op="cast_rays" if scoped else "trace_rays")
            model = recipe([step], base=base)
            guest = {"action": "query", "base": base, "arguments": options}
            tool = "formo.inspect.rays" if scoped else "formo.inspect.trace"
            for route, command in [("model", lambda: call(model)), ("plugin", lambda: call(guest, tool))]:

                def run(_, command=command):
                    result = command()
                    row = result["results"][0]
                    # Include consumer conversion to the same first-hit shape.
                    if scoped:
                        hits = row["items"]
                    else:
                        hits = [
                            dict(s["hits"][0], id=row["targets"][s["hits"][0]["target"]]["path"][-1])
                            for s in row["items"]
                        ]
                    return result, row["targets"], hits

                sizes = set()

                def verify(actual, sizes=sizes):
                    result, refs, hits = actual
                    assert result["ok"] and not result["events"] and result["revision"] == base
                    assert hits == expected and refs == handles
                    sizes.add(len(encode(result["results"])))
                    return {"digest": key, "rays": len(hits), "placements": len(refs)}

                tag = f"{name}.{route}"
                assert "error" not in sample(tag, run, verify, refresh)
                assert len(sizes) == 1
                print(json.dumps({"output": tag, "bytes": sizes.pop()}), flush=True)
            report(proc, "mcp", name)
            if backend:
                report(backend, "server", name)


if __name__ == "__main__":
    scoped = os.environ["FORMO_FIRST_HANDLE"] == "1"
    print(json.dumps({"with_handles": True, "op": "cast_rays" if scoped else "trace_rays"}), flush=True)
    for case in ["single", "columns", "floors"]:
        for bound in [False, True]:
            exercise(case, bound, scoped)
