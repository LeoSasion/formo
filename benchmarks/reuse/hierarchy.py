# SPDX-License-Identifier: GPL-3.0-or-later
"""Page an actual saved tower. Check every field against the workbench tree."""
from hashlib import sha256
import json
import os
from pathlib import Path
from time import monotonic

from agent import ROOT, encode, encode_sorted, recipe, report, routes
from samples import sample

EXAMPLE = ROOT / "examples/model/assembly.fm"
TOOL = "formo.inspect.children"


def model(path):
    from PySide6.QtGui import QMatrix4x4
    from core.group import Group
    from formats import igz
    from scripts.formo_workbench import Document

    if path.exists():
        return
    doc = Document(EXAMPLE)
    try:
        root, = doc.scene.groups
        first = root.children[0]
        painted = first.children[1]
        floors = []
        for k in range(1, 51):
            parts = []
            for j in range(100):
                col = Group(mesh=painted.mesh, name=f"柱 {j+1}", uid=f"03{k:02x}{j+1:012x}")
                col.component = True
                col.layer = "结构"
                col.xform = QMatrix4x4()
                col.xform.translate(4 * (j % 10), 6 * (j // 10), 0)
                if j % 3 == 0:
                    col.material = painted.material.copy()
                if j % 7 == 0:
                    col.xform.rotate(90, 1, 0, 0)
                col.hidden, col.locked = j % 17 == 0, j % 19 == 0
                parts.append(col)
            level = Group(mesh=first.mesh, name=f"层 {k}", uid=f"02{k:014x}")
            level.adopt(parts)
            level.xform.translate(0, 0, 3.5 * (k - 1))
            if k % 2 == 0:
                level.xform.scale(1, -1, 1)
            floors.append(level)
        root.adopt(floors)
        igz.save_scene(doc.scene, path)
    finally:
        doc.close()


def pose(matrix):
    m = matrix.data()
    return {"frame": [[int(m[i + 4 * j]) for j in range(3)] for i in range(3)],
            "origin": list(m[12:15])}


def oracle(path):
    from core.group import iter_placements
    from scripts.formo_workbench import Document

    doc = Document(path)
    try:
        root, = doc.scene.groups
        floors = root.children
        assert len(floors) == 50 and all(len(f.children) == 100 for f in floors)
        worlds = dict(iter_placements(root))
        assert len(worlds) == 5051 and len({g.mesh for g in worlds}) == 3
        assert len({g.uid for g in worlds}) == len(worlds)

        def reference(branch, offset=0, limit=100):
            parent = branch[-1] if branch else root
            items = [
                {"id": c.uid, "name": c.name, "child_count": len(c.children),
                 "component": c.is_component(), "material": (c.material or {}).get("mat"),
                 "layer": c.layer, "hidden": c.hidden, "locked": c.locked,
                 "local": pose(c.xform), "world": pose(worlds[c])}
                for c in parent.children[offset:offset + limit]
            ]
            query = {"op": "list_children", "target": {"id": root.uid},
                     "path": [g.uid for g in branch], "offset": offset, "limit": limit}
            answer = {"kind": "children", "root_id": root.uid, "parent_id": parent.uid,
                      "items": items, "offset": offset, "total": len(parent.children)}
            return query, answer

        last = floors[-1]
        cases = {"tower": [reference([])], "single": [reference([last], 99, 1)],
                 "level": [reference([last])], "report": [reference([f]) for f in floors[-10:]],
                 "leaf": [reference([last, last.children[-1]])]}
        wrong, _ = reference([last, floors[0].children[-1]])
        return root.uid, root.name, cases, wrong
    finally:
        doc.close()


def run(path):
    model(path)
    data = path.read_bytes()
    print(json.dumps({"file_bytes": len(data), "sha256": sha256(data).hexdigest()}), flush=True)
    uid, original, cases, wrong = oracle(path)

    def exercise(name, call, guest=False, report_child=None, refresh=None):
        tick = 0.
        rev = call(recipe())["revision"]

        def begin():
            nonlocal tick
            if refresh and monotonic() - tick > 1:
                refresh()
                tick = monotonic()
            return rev

        for label, pages in cases.items():
            steps, answer = zip(*pages)
            count = sum(len(item["items"]) for item in answer)

            def verify(reply):
                assert reply["ok"], reply.get("error")
                assert reply["revision"] == rev and not reply["events"]
                results = json.loads(encode(reply["results"]))
                assert results == list(answer), (label, name)
                return {"count": count, "digest": sha256(encode_sorted(results)).hexdigest()}

            direct = sample(name + "." + label, lambda base: call(recipe(steps, base=base)), verify, begin)
            assert "digest" in direct
            if guest and len(steps) == 1:
                args = {"id": uid, **{k: steps[0][k] for k in ("path", "offset", "limit")}}
                plugin = sample(name + ".plugin-" + label,
                                lambda base: call({"action": "query", "arguments": args, "base": base}, TOOL),
                                verify, begin)
                assert direct == plugin

        def failed(reply):
            assert not reply["ok"] and not reply["results"] and not reply["events"]
            assert reply["revision"] == rev
            error = reply["error"]
            assert (error["code"], error["step"]) == ("not_found", 1)
            obj = call(recipe([{"op": "get", "target": {"id": uid}}], base=rev))["results"][0]["object"]
            assert obj["name"] == original
            return {"count": 0, "digest": sha256(encode_sorted(error)).hexdigest()}

        rename = {"op": "rename", "target": {"id": uid}, "name": "Pending"}
        value = sample(name + ".abort", lambda base: call(recipe([rename, wrong], "apply", base)), failed, begin)
        assert "digest" in value
        if report_child:
            report(report_child, "native", name)

    routes(exercise, heartbeat=True, document=path, extra_plugins=(os.environ["FORMO_INSPECTOR_WASM"],))


if __name__ == "__main__":
    run(Path(os.environ["FORMO_HIERARCHY_FILE"]))
