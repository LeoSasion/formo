# SPDX-License-Identifier: GPL-3.0-or-later
"""Check properties at a single hit on a shared strip. No timing subtraction."""
import os
from time import monotonic

from agent import encode, recipe, report, routes
from instances import digest
from samples import sample
from sdk_attributes import setup


def exercise(name, call, guest=False, report_child=None, refresh=None):
    steps, table = setup(512, 1537)
    made = call(recipe(steps, "apply", call(recipe())["revision"]))
    assert made["ok"], made.get("error")
    ids = made["events"][0]["changes"]["created"]
    assert len(ids) == 64
    base = made["revision"]
    target = {"id": ids[32]}
    hit = {"op": "trace_rays", "targets": [target], "with_handles": True,
           "rays": [{"origin": [25650, 32100, 1000], "direction": [0, 0, -1]}]}
    found, = call(recipe([hit], base=base))["results"]
    handle, = found["targets"]
    surface, = found["items"][0]["hits"]
    assert handle["path"] == [ids[32]] and surface["face"] == 256
    args = {"target": target, "expected": handle, "elements": [{"kind": "face", "index": 256}]}
    full = recipe([dict(args, op="adjacency"),
                   {"op": "read_meshes", "targets": [target], "with_attributes": True}], base=base)
    scoped = dict(args, with_attributes=True)
    small = recipe([dict(scoped, op="adjacency")], base=base)
    plugin = {"action": "query", "base": base, "arguments": scoped}
    tick = 0.

    def begin():
        nonlocal tick
        if refresh and monotonic() - tick > 1:
            refresh()
            tick = monotonic()

    def trial(label):
        def run(_):
            if label == "plugin":
                reply = call(plugin, "formo.inspect.adjacency")
            else:
                reply = call(full if label == "full" else small)
            item = reply["results"][0]
            if label == "full":
                # Materialize precisely the same answer, including the seed.
                values = reply["results"][1]["attributes"][0]
                neighborhood, = item["items"]
                edge_ids = set(neighborhood["edges"])
                face_ids = set(neighborhood["faces"]) | {surface["face"]}
                item = dict(item, attributes={
                    "edges": [v for v in values["edges"] if v["edge"] in edge_ids],
                    "faces": [v for v in values["faces"] if v["face"] in face_ids]})
            return reply, item

        def verify(result):
            reply, item = result
            assert reply["ok"] and reply["revision"] == base and not reply["events"]
            assert item["handle"] == handle
            row, = item["items"]
            assert row["faces"] == [255, 257] and len(row["edges"]) == 4
            assert item["attributes"]["faces"] == table["faces"][255:258]
            assert item["attributes"]["edges"] == [table["edges"][i] for i in row["edges"]]
            return {"digest": digest(item, [ids[32], handle["owner"]]),
                    "result_bytes": len(encode(reply["results"]))}

        result = sample(f"{name}.{label}", run, verify, begin)
        assert "error" not in result
        return result["digest"]

    cases = ["full", "scoped"]
    if os.environ.get("FORMO_REVERSE") == "1":
        cases.reverse()
    results = [trial(k) for k in cases]
    if guest:
        results.append(trial("plugin"))
    assert len(set(results)) == 1
    assert call(recipe([], "undo", base))["events"][0]["changes"]["removed"] == ids
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, extra_plugins=[os.environ["FORMO_INSPECTOR_WASM"]], heartbeat=True)
