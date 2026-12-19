# SPDX-License-Identifier: GPL-3.0-or-later
"""Check component placement across five public entry points. Use a fresh session per route."""
from __future__ import annotations

from hashlib import sha256

from agent import encode_sorted, recipe, report, routes
from samples import sample

N = 128
TOOL = "formo.example.place_instances"


def digest(rows, ids):
    # Only per-document IDs vary. Do not normalize placement, count, type,
    # definition links or any other result data.
    mapping = {uid: f"#{i}" for i, uid in enumerate(ids)}
    assert len(mapping) == len(ids)

    def replace(value):
        if isinstance(value, dict):
            return {k: replace(v) for k, v in value.items()}
        if isinstance(value, (list, tuple)):
            return [replace(v) for v in value]
        return mapping.get(value, value)

    return sha256(encode_sorted(replace(rows))).hexdigest()


def columns():
    steps = [
        {"op": "cylinder", "radius": 200, "height": 3000, "segments": 768,
         "as": "base", "name": "Column"},
        {"op": "make_component", "target": {"ref": "base"}},
    ]
    for i in range(1, N):
        steps.append({"op": "instance", "target": {"ref": "base"},
                      "origin": [i % 16 * 4000, i // 16 * 4000, 0]})
    return steps


def exercise(name, call, guest=False, report_child=None):
    status = call(recipe())
    assert status["ok"]
    rev = status["revision"]
    groups = columns()

    def undo(r, redo=False):
        nonlocal rev
        assert r["ok"] and len(r["events"]) == 1 and rev != r["revision"]
        changes = r["events"][0]["changes"]
        u = call(recipe(action="undo", base=r["revision"]))
        assert u["ok"] and u["events"][0]["changes"]["removed"] == changes["created"]
        if redo:
            back = call(recipe(action="redo", base=u["revision"]))
            assert back["ok"] and back["events"][0]["changes"] == changes
            u = call(recipe(action="undo", base=back["revision"]))
            assert u["ok"]
        rev = u["revision"]

    def validate(r):
        ids = r["events"][0]["changes"]["created"]
        assert len(set(ids)) == len(ids) == N
        items = [x["object"] for x in r["results"][1:]]
        assert all(item["prototype_id"] == ids[0] for item in items)
        assert [item["id"] for item in items] == ids
        undo(r, redo=True)
        assert call(recipe([{"op": "list"}]))["results"][0]["total"] == 0
        return {"count": N, "definitions": 1, "digest": digest(r["results"], ids)}

    def invoke(case, run, check):
        result = sample(f"{name}.{case}", run, check, lambda: rev)
        assert "error" not in result
        return result

    invoke("create", lambda base: call(recipe(groups, "apply", base)), validate)
    fixture = call(recipe(groups, "apply", rev))
    assert fixture["ok"]
    rev = fixture["revision"]
    ids = fixture["events"][0]["changes"]["created"]
    target = {"id": ids[-1]}
    find = {"op": "find_objects", "filter": {"instances_of": target}, "limit": 1, "offset": N - 1}
    read = [find, {"op": "measure", "target": target}, {"op": "inspect", "target": target},
            {"op": "inspect", "target": {"id": ids[0]}}]

    def inspect(r):
        assert r["ok"] and r["revision"] == rev and not r["events"]
        family, measure, last, root = r["results"]
        assert family["total"] == N and family["items"][0]["id"] == ids[-1]
        assert family["items"][0]["prototype_id"] == ids[0]
        assert measure["geometry"]["faces"] == 770
        assert last["topology"] == root["topology"] and last["topology"]["watertight"]
        return {"count": N, "digest": digest(r["results"], ids)}

    initial = invoke("inspect", lambda base: call(recipe(read, base=base)), inspect)
    move = {"op": "translate", "target": target, "delta": [0, 0, 3000]}

    def local(r):
        assert r["events"][0]["changes"]["updated"] == ids[-1:]
        assert r["results"][1]["geometry"]["bounds"][0][2] == 3
        undo(r)
        return {"moved": 1, "digest": digest(r["results"], ids)}

    invoke("move", lambda base: call(recipe([move, read[1]], "apply", base)), local)
    origins = [[i * 4000, 0, 9000] for i in range(32)]
    new = [{"op": "instance", "target": target, "origin": p} for p in origins]
    invalid = [*new, move, {"op": "instance", "target": {"ref": "absent"}, "origin": [0, 0, 0]}]

    def rollback(r):
        assert not r["ok"] and not r["events"] and r["revision"] == rev
        assert r["error"]["code"] == "unknown_ref" and r["error"]["step"] == 33
        assert inspect(call(recipe(read))) == initial
        return {"intact": True, "step": 33}

    invoke("abort", lambda base: call(recipe(invalid, "apply", base)), rollback)

    def placed(r):
        new_ids = r["events"][0]["changes"]["created"]
        assert len(new_ids) == 32
        assert all(o["object"]["prototype_id"] == ids[0] for o in r["results"])
        undo(r, redo=True)
        return {"added": 32, "digest": digest(r["results"], ids + new_ids)}

    reference = invoke("place", lambda base: call(recipe(new, "apply", base)), placed)
    if guest:
        args = {"source_id": ids[-1], "origins_mm": origins}
        other = invoke("guest", lambda base: call(
            {"action": "apply", "base": base, "arguments": args}, TOOL), placed)
        assert other == reference
    assert inspect(call(recipe(read))) == initial
    assert call(recipe(action="undo", base=rev))["ok"]
    assert call(recipe([{"op": "list"}]))["results"][0]["total"] == 0
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise)
