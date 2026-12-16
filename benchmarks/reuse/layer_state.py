# SPDX-License-Identifier: GPL-3.0-or-later
"""Lock or hide layers in a 5,001-placement model, including mid-recipe permissions."""
import os
from time import monotonic

from agent import recipe, report, routes
from instances import digest
from placements import GRID
from samples import sample

TOOL = "formo.levels.lock_layers"
TABLE = {"op": "layers", "limit": 64}


def layer(name, **state):
    return {"op": "set_layer_state", "name": name, **state}


def exercise(name, call, guest=False, report_child=None, refresh=None):
    tick = 0.
    rev = call(recipe())["revision"]

    def begin():
        nonlocal tick
        if refresh and monotonic() - tick > 1:
            refresh()
            tick = monotonic()
        return rev

    def accept(result):
        nonlocal rev
        assert result["ok"] and result["revision"] != rev, result.get("error")
        rev = result["revision"]
        event, = result["events"]
        return event["changes"]

    def write(steps=(), action="apply"):
        return accept(call(recipe(steps, action, begin())))

    names = [f"Level {i:02d}" for i in range(64)]
    active = names[0]
    source, = write([{"op": "cylinder", "name": "Column", "as": "part", "radius": 200,
                      "height": 2800, "segments": 768}, {"op": "make_component", "target": {"ref": "part"}},
                     *({"op": "define_layer", "name": n} for n in names),
                     {"op": "activate_layer", "name": active}])["created"]
    grid = write([{"op": "place_instances", "target": {"id": source}, "grid": GRID}])["created"]
    all_ids = [source, *grid]
    assert len(set(all_ids)) == len(all_ids) == 5001
    sample_ids = [source, grid[0], grid[2500], grid[-1]]
    check = recipe([TABLE, {"op": "layers", "offset": 64}, *(
        {"op": "get", "target": {"id": uid}} for uid in sample_ids)])
    before = call(check)["results"]
    assert before[0]["active"] == active and before[0]["total"] == 65
    assert all(r["object"]["editable"] for r in before[2:])

    def bench(label, execute, verify):
        value = sample(name + "." + label, execute, verify, begin)
        assert "digest" in value, (name, label, value)
        return value

    single = [layer(active, visible=False)]
    many = [layer(n, locked=True) for n in names]
    def find(writable):
        return {"op": "find_objects", "filter": {"editable": writable}, "limit": 3}

    scan = [*single, find(False), layer(active, visible=True, locked=True), find(True), TABLE]
    for label, steps, targets in [
            ("hide", single, [active]),
            ("select", scan, [active]),
            ("lock", [*many, TABLE], names)]:
        def verify(result):
            delta = accept(result)
            assert not any(delta[k] for k in ("created", "updated", "removed"))
            assert delta["layers_updated"] == targets
            assert delta["active_layer"] == {"before": active, "after": "Layer 0"}
            after = call(check)["results"]
            controls = after[0]["items"] + after[1]["items"]
            assert [r["name"] for r in controls if r["locked"] or not r["visible"]] == targets
            assert controls[1]["locked"] == controls[1]["visible"] == (label != "hide")
            assert after[2] == before[2]
            for a, b in zip(after[3:], before[3:], strict=True):
                assert a["object"] == {**b["object"], "editable": False}
            if label == "select":
                _, blocked, _, free, table = result["results"]
                assert blocked["total"] == 5000 and free["total"] == 1
                assert [g["id"] for g in blocked["items"]] == grid[:3]
                assert not any(g["editable"] for g in blocked["items"])
                assert free["items"][0]["id"] == source and table == after[0]
            back = write(action="undo")
            assert back["layers_updated"] == targets
            assert back["active_layer"] == {"before": "Layer 0", "after": active}
            assert call(check)["results"] == before
            return {"count": len(targets), "digest": digest([delta, result["results"], after, back], sample_ids + grid[1:3])}

        direct = bench(label, lambda base: call(recipe(steps, "apply", base)), verify)
        if label == "lock" and guest:
            value = bench("plugin-lock", lambda base: call(
                {"base": base, "action": "apply", "arguments": {"names": names}}, TOOL), verify)
            assert value == direct

    missing = [*names[:-1], "Unknown"]

    def rejected(result):
        assert not result["ok"] and not result["events"] and not result["results"]
        assert result["revision"] == rev and result["error"]["code"] == "missing_layer"
        assert result["error"]["step"] == 63 and call(check)["results"] == before
        return {"count": 0, "digest": digest(result["error"], [])}

    invalid = [*(layer(n, locked=True) for n in missing), TABLE]
    failure = bench("abort", lambda base: call(recipe(invalid, "apply", base)), rejected)
    if guest:
        assert failure == bench("plugin-abort", lambda base: call(
            {"base": base, "action": "apply", "arguments": {"names": missing}}, TOOL), rejected)
    assert write(action="redo")["layers_updated"] == names
    assert write(action="undo")["layers_updated"] == names and call(check)["results"] == before
    assert write(action="undo")["removed"] == grid
    assert write(action="undo")["removed"] == [source]
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, extra_plugins=(os.environ["FORMO_LEVELS_WASM"],), heartbeat=True)
