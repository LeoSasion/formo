# SPDX-License-Identifier: GPL-3.0-or-later
"""Split a definition across the same clients and check live sharing, edits and history."""
from __future__ import annotations

from agent import recipe, report, routes
from instances import columns, digest, N, TOOL
from samples import sample


def exercise(name, call, guest=False, report_child=None):
    rev = call(recipe())["revision"]
    fixture = call(recipe(columns(), "apply", rev))
    assert fixture["ok"] and len(fixture["events"]) == 1
    rev = fixture["revision"]
    ids = fixture["events"][0]["changes"]["created"]
    first, last = ({"id": ids[i]} for i in (0, -1))
    query = [{"op": "find_objects", "filter": {"instances_of": src}, "limit": 2}
             for src in (first, last)]
    query += [{"op": "get", "target": last}, {"op": "measure", "target": first}]
    original = call(recipe(query))["results"]
    assert original[0] == original[1] and original[0]["total"] == N

    def bench(case, fn, check):
        metrics = sample(name + "." + case, fn, check, lambda: rev)
        assert "digest" in metrics
        return metrics

    def restore(reply):
        nonlocal rev
        changes = reply["events"][0]["changes"]
        undo = call(recipe(action="undo", base=reply["revision"]))
        assert undo["ok"] and call(recipe(query))["results"] == original
        redo = call(recipe(action="redo", base=undo["revision"]))
        assert redo["ok"] and redo["events"][0]["changes"] == changes
        undo = call(recipe(action="undo", base=redo["revision"]))
        assert undo["ok"] and call(recipe(query))["results"] == original
        rev = undo["revision"]

    for label, target in (("first", first), ("sibling", last)):
        steps = [{"op": "make_unique", "target": target}, *query]

        def verify(reply):
            assert reply["ok"] and len(reply["events"]) == 1
            changes = reply["events"][0]["changes"]
            assert not changes["created"] and not changes["removed"]
            assert sorted(changes["updated"]) == sorted(ids if label == "first" else [ids[-1]])
            result = reply["results"]
            assert result[1:] == call(recipe(query))["results"]
            assert [r["total"] for r in result[1:3]] == ([1, N - 1] if label == "first" else [N - 1, 1])
            assert result[3]["object"]["prototype_id"] == ids[1 if label == "first" else -1]
            assert result[4]["geometry"]["faces"] == 770
            restore(reply)
            return {"updated": len(changes["updated"]), "digest": digest(result, ids)}

        bench(label, lambda base: call(recipe(steps, "apply", base)), verify)

    invalid = [{"op": "make_unique", "target": first},
               {"op": "make_unique", "target": last},
               {"op": "get", "target": {"ref": "missing"}}]

    def abort(reply):
        assert not reply["ok"] and not reply["events"] and not reply["results"] and reply["revision"] == rev
        assert reply["error"]["code"] == "unknown_ref" and reply["error"]["step"] == 2
        assert call(recipe(query))["results"] == original
        return {"intact": True, "digest": digest(original, ids)}

    bench("abort", lambda base: call(recipe(invalid, "apply", base)), abort)
    origins = [[i*4000, 0, 6000] for i in range(8)]
    steps = []
    for i, origin in enumerate(origins):
        alias = f"copy{i}"
        steps += [{"op": "instance", "as": alias, "target": last, "origin": origin},
                  {"op": "make_unique", "target": {"ref": alias}}]

    def placed(reply):
        assert reply["ok"] and len(reply["events"]) == 1 and call(recipe(query))["results"] == original
        new = reply["events"][0]["changes"]["created"]
        assert len(new) == 8
        expected = reply["results"][1::2]
        readback = call(recipe([{"op": "get", "target": {"id": uid}} for uid in new]))
        assert readback["results"] == expected
        assert [o["object"]["prototype_id"] for o in expected] == new
        restore(reply)
        return {"definitions": 8, "digest": digest(reply["results"], ids + new)}

    direct = bench("place", lambda base: call(recipe(steps, "apply", base)), placed)
    if guest:
        arguments = {"source_id": ids[-1], "origins_mm": origins, "independent": True}
        via_guest = bench("guest", lambda base: call(
            {"action": "apply", "base": base, "arguments": arguments}, TOOL), placed)
        assert via_guest == direct
    assert call(recipe(action="undo", base=rev))["ok"]
    assert call(recipe([{"op": "list"}]))["results"][0]["total"] == 0
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise)
