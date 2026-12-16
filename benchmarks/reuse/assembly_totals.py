# SPDX-License-Identifier: GPL-3.0-or-later
"""Use a complete saved tower and compare a floor with 100 explicit paths."""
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
        assert len(root.children) == 50
        floor = root.children[-1]
        ids = [{"root_id": root.uid, "path": [floor.uid, child.uid]} for child in floor.children]
        assert len(ids) == 100
        worlds = dict(iter_placements(root))
        columns = [g for g in worlds if not g.children]
        assert len(columns) == 5000 and len({g.mesh for g in columns}) == 1

        def box(nodes):
            pts = [worlds[g].map(v.position).toTuple() for g in nodes for v in g.mesh.vertices]
            assert len(pts) == 8 * len(nodes)
            return [[f(axis) for axis in zip(*pts)] for f in (min, max)]

        full, one = box(columns), box(floor.children)
        return root.uid, root.name, ids, full, one
    finally:
        doc.close()


def run(path):
    model(path)
    uid, title, ids, tower_box, floor_box = oracle(path)
    data = path.read_bytes()
    print(json.dumps({"file_bytes": len(data), "sha256": sha256(data).hexdigest(),
                      "members": sha256(encode_sorted(ids)).hexdigest()}), flush=True)
    root = {"id": uid}
    floor = {"root_id": uid, "path": ids[0]["path"][:1]}

    def tree(target):
        return {"op": "summarize_assembly", "target": target}

    cases = {
        "explicit": ({"op": "summarize_objects", "targets": ids}, {"targets": ids}, 100, floor_box),
        "floor": (tree(floor), {"assembly": floor}, 100, floor_box),
        "tower": (tree(root), {"assembly": root}, 5000, tower_box),
    }

    def exercise(name, call, guest=False, report_child=None, refresh=None):
        rev = call(recipe())["revision"]
        tick = 0.

        def begin():
            nonlocal tick
            if refresh and monotonic() - tick > 1:
                refresh()
                tick = monotonic()
            return rev

        for label, (step, args, n, bounds) in cases.items():
            def verify(reply):
                assert reply["ok"], (name, label, reply.get("error"))
                assert reply["revision"] == rev and not reply["events"]
                rows = json.loads(encode(reply["results"]))
                row, = rows
                assert row["kind"] == "summary" and row["placements"] == row["solids"] == n and row["sources"] == 1
                assert row["geometry"] == {"vertices": 8*n, "edges": 12*n, "faces": 6*n, "bounds": bounds}
                h = 3.200000047683716
                assert isclose(row["area_m2"], n * (0.25 + 1.5*h), rel_tol=1e-10)
                assert isclose(row["volume_m3"], n * 0.125*h, rel_tol=1e-10)
                return {"count": n, "digest": sha256(encode_sorted(rows)).hexdigest()}

            direct = sample(name + "." + label, lambda base: call(recipe([step], base=base)), verify, begin)
            assert "digest" in direct
            if label == "explicit":
                explicit = direct
            if label == "floor":
                assert direct == explicit
            if guest:
                plugin = sample(name + ".plugin-" + label,
                                lambda base: call({"action": "query", "arguments": args, "base": base},
                                                  "formo.inspect.totals"), verify, begin)
                assert direct == plugin

        def failed(reply):
            assert not reply["ok"] and not reply["events"] and not reply["results"] and reply["revision"] == rev
            error = reply["error"]
            assert (error["code"], error["step"]) == ("limit", 2), error
            item = call(recipe([{"op": "get", "target": root}], base=rev))["results"][0]["object"]
            assert item["name"] == title
            return {"count": 0, "digest": sha256(encode_sorted(error)).hexdigest()}

        steps = [{"op": "rename", "target": root, "name": "Pending"}, tree(root), tree(root)]
        abort = sample(name + ".abort", lambda base: call(recipe(steps, "apply", base)), failed, begin)
        assert "digest" in abort
        if report_child:
            report(report_child, "native", name)

    routes(exercise, heartbeat=True, document=path, extra_plugins=(os.environ["FORMO_INSPECTOR_WASM"],))


if __name__ == "__main__":
    run(Path(os.environ["FORMO_HIERARCHY_FILE"]))
