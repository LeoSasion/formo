# SPDX-License-Identifier: GPL-3.0-or-later
"""Read stable children of the saved 5,000-column workbench model in world space."""
from hashlib import sha256
import json
from math import isclose
import os
from pathlib import Path
from time import monotonic

from agent import encode, encode_sorted, recipe, report, routes
from hierarchy import model
from samples import sample


def oracle(path):
    from core.group import iter_placements
    from scripts.formo_workbench import Document

    doc = Document(path)
    try:
        root, = doc.scene.groups
        level = root.children[-1]
        assert len(root.children) == 50 and len(level.children) == 100
        world = dict(iter_placements(root))
        ids = [{"root_id": root.uid, "path": [level.uid, node.uid]} for node in level.children]
        boxes = {}
        for node in level.children:
            vertices = [world[node].map(v.position).toTuple() for v in node.mesh.vertices]
            assert len(vertices) == 8 and len(node.mesh.edges) == 12 and len(node.mesh.faces) == 6
            boxes[node.uid] = [[f(row) for row in zip(*vertices)] for f in (min, max)]
        bounds = [[f(coords) for coords in zip(*(b[j] for b in boxes.values()))]
                  for j, f in enumerate((min, max))]
        tip = level.children[-1]
        frame = world[tip].data()

        def place(v):
            xyz = v.position.toTuple()
            return [frame[i+12] + sum(frame[i+4*j] * xyz[j] for j in range(3)) for i in range(3)]

        ends = [(place(e.v0), place(e.v1)) for e in tip.mesh.edges]
        bad = {"root_id": root.uid, "path": [root.children[0].uid, tip.uid]}
        return root.uid, root.name, level.uid, ids, boxes, bounds, ends, bad
    finally:
        doc.close()


def run(path):
    model(path)
    uid, original, level, ids, boxes, bounds, ends, wrong = oracle(path)
    data = path.read_bytes()
    print(json.dumps({"file_bytes": len(data), "sha256": sha256(data).hexdigest(),
                      "members": sha256(encode_sorted(ids)).hexdigest()}), flush=True)
    single = ids[-1]
    floor = {"root_id": uid, "path": [level]}

    def solids(n):
        return ([{"op": op, "target": t} for t in ids[-n:] for op in ("measure", "inspect")],
                n, "solids", {"ids": ids[-n:], "include_bounds": True})

    cases = {"leaf": solids(1), "batch": solids(32),
             "floor": ([{"op": "measure", "target": floor}], 100, None, None),
             "totals": ([{"op": "summarize_objects", "targets": ids}], 100, "totals", {"targets": ids}),
             "edge": ([{"op": "list_edges", "target": single, "limit": 12}], 12, "edges",
                      {"id": uid, "path": single["path"], "limit": 12})}

    def check(value, n):
        h = 3.200000047683716
        assert isclose(value["area_m2"], n * (0.25 + 1.5*h), rel_tol=1e-10)
        assert isclose(value["volume_m3"], n * 0.125*h, rel_tol=1e-10)

    def geometry(b, n=1):
        return {"vertices": 8*n, "edges": 12*n, "faces": 6*n, "bounds": b}

    def exercise(name, call, guest=False, report_child=None, refresh=None):
        rev = call(recipe())["revision"]
        tick = 0.

        def begin():
            nonlocal tick
            if refresh and monotonic() - tick > 1:
                refresh()
                tick = monotonic()
            return rev

        for label, (steps, n, op, args) in cases.items():
            def verify(reply):
                assert reply["ok"], (name, label, reply.get("error"))
                assert reply["revision"] == rev and not reply["events"]
                rows = json.loads(encode(reply["results"]))
                if op == "solids":
                    assert len(rows) == 2*n
                    for a, b, target in zip(rows[::2], rows[1::2], ids[-n:], strict=True):
                        key = target["path"][-1]
                        assert a["id"] == b["id"] == key and a["geometry"] == geometry(boxes[key])
                        assert b["topology"]["watertight"]
                        check(b["topology"], 1)
                elif op == "edges":
                    row, = rows
                    assert row["total"] == 12 and row["id"] == single["path"][-1]
                    assert [(e["start"], e["end"]) for e in row["items"]] == ends
                else:
                    row, = rows
                    assert row["geometry"] == geometry(bounds, 100)
                    if op == "totals":
                        assert row["sources"] == 1 and row["placements"] == row["solids"] == n
                        check(row, n)
                    else:
                        assert row["id"] == level
                return {"count": n, "digest": sha256(encode_sorted(rows)).hexdigest()}

            direct = sample(name + "." + label, lambda base: call(recipe(steps, base=base)), verify, begin)
            assert "digest" in direct
            if guest and op:
                plugin = sample(name + ".plugin-" + label,
                                lambda base: call({"action": "query", "arguments": args, "base": base},
                                                  "formo.inspect." + op), verify, begin)
                assert direct == plugin

        def failed(reply):
            assert not reply["ok"] and not reply["events"] and not reply["results"] and reply["revision"] == rev
            error = reply["error"]
            assert (error["code"], error["step"]) == ("not_found", 2)
            obj = call(recipe([{"op": "get", "target": {"id": uid}}], base=rev))["results"][0]["object"]
            assert obj["name"] == original
            return {"count": 0, "digest": sha256(encode_sorted(error)).hexdigest()}

        edits = [{"op": "rename", "target": {"id": uid}, "name": "Pending"},
                 {"op": "inspect", "target": single}, {"op": "measure", "target": wrong}]
        result = sample(name + ".abort", lambda base: call(recipe(edits, "apply", base)), failed, begin)
        assert "digest" in result
        if report_child:
            report(report_child, "native", name)

    routes(exercise, heartbeat=True, document=path, extra_plugins=(os.environ["FORMO_INSPECTOR_WASM"],))


if __name__ == "__main__":
    run(Path(os.environ["FORMO_HIERARCHY_FILE"]))
