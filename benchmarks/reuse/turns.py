# SPDX-License-Identifier: GPL-3.0-or-later
"""Cross-entry rotation, shared placement, geometric queries and transaction costs."""
from __future__ import annotations

import json
from pathlib import Path

from agent import recipe, routes, report
from instances import digest, TOOL
from samples import sample


def exercise(name, call, guest=False, report_child=None):
    steps = json.loads((Path(__file__).resolve().parents[2] / "examples/model/corner-walls.json").read_text("utf8"))["steps"]
    listing = recipe([{"op": "list"}])
    empty = call(listing)
    rev = empty["revision"]
    assert empty["ok"] and empty["results"][0]["total"] == 0

    def measure(case, run, check):
        values = sample(f"{name}.{case}", run, check, lambda: rev)
        assert "error" not in values
        return values

    def restore(r, initial):
        nonlocal rev
        assert r["ok"] and len(r["events"]) == 1 and r["revision"] != rev
        u = call(recipe(action="undo", base=r["revision"]))
        assert u["ok"] and call(listing)["results"] == initial
        back = call(recipe(action="redo", base=u["revision"]))
        assert back["ok"] and back["events"][0]["changes"] == r["events"][0]["changes"]
        u = call(recipe(action="undo", base=back["revision"]))
        assert u["ok"] and call(listing)["results"] == initial
        rev = u["revision"]

    def check(r):
        items = r["results"]
        ids = [v["id"] for v in items[-1]["items"]]
        assert len(set(ids)) == len(ids) == 3
        assert [v.get("rotation_z", 0) for v in items[-1]["items"]] == [0, 90, 90]
        assert all(v["prototype_id"] == ids[0] for v in items[-1]["items"])
        assert abs(items[7]["gap_m"] - 2.3) < 1e-6 and abs(items[8]["area_m2"] - .8) < 1e-6
        assert items[6]["items"][0]["area_m2"] == 12
        return {"digest": digest(items, ids), "objects": 3}

    preview = call(recipe(steps, "preview", rev))
    assert preview["ok"] and not preview["events"] and preview["revision"] == rev
    expected = check(preview)

    def created(r):
        assert check(r) == expected
        restore(r, empty["results"])
        return expected

    measure("create", lambda base: call(recipe(steps, "apply", base)), created)
    fixture = call(recipe(steps, "apply", rev))
    rev = fixture["revision"]
    ids = fixture["events"][0]["changes"]["created"]
    first, turned, other = ({"id": key} for key in ids)
    state = call(listing)["results"]
    inverse = [{"op": "rotate_z", "target": turned, "degrees": -90, "pivot": [4000, 200]},
               {"op": "measure", "target": turned}, {"op": "get", "target": other}]

    def moved(r):
        assert r["events"][0]["changes"]["updated"] == [ids[1]]
        assert "rotation_z" not in r["results"][0]["object"]
        assert r["results"][2]["object"]["rotation_z"] == 90
        restore(r, state)
        return {"digest": digest(r["results"], ids)}

    measure("turn", lambda base: call(recipe(inverse, "apply", base)), moved)
    invalid = inverse + [{"op": "rotate_z", "target": first, "degrees": 25}]

    def abort(r):
        assert r["revision"] == rev and not r["events"] and not r["results"]
        assert r["error"]["code"] == "rotation" and r["error"]["step"] == 3
        assert call(listing)["results"] == state
        return {"intact": True, "step": 3}

    measure("abort", lambda base: call(recipe(invalid, "apply", base)), abort)
    reads = [{"op": "inspect", "target": obj} for obj in (turned, first, other)]
    reads += [{"op": "select_faces", "target": obj, "by": "max_x"} for obj in (first, turned, other)]

    def inspected(r):
        assert r["ok"] and not r["events"] and r["revision"] == rev
        assert all(item["topology"]["watertight"] for item in r["results"][:3])
        return {"digest": digest(r["results"], ids)}

    measure("inspect", lambda base: call(recipe(reads, base=base)), inspected)
    origins = [[9000 + 4000 * i, 0, 0] for i in range(32)]
    children = [{"op": "instance", "target": other, "origin": point} for point in origins]

    def placed(r):
        siblings = r["events"][0]["changes"]["created"]
        assert len(siblings) == 32
        for item, sibling in zip(r["results"], siblings, strict=True):
            obj = item["object"]
            assert obj["rotation_z"] == 90 and obj["id"] == sibling and obj["prototype_id"] == ids[0]
        restore(r, state)
        return {"digest": digest(r["results"], ids + siblings)}

    direct = measure("place", lambda base: call(recipe(children, "apply", base)), placed)
    if guest:
        args = {"source_id": ids[-1], "origins_mm": origins}
        via_guest = measure("guest", lambda base: call(
            {"action": "apply", "base": base, "arguments": args}, TOOL), placed)
        assert via_guest == direct
    assert call(recipe(action="undo", base=rev))["ok"]
    assert call(listing)["results"] == empty["results"]
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise)
