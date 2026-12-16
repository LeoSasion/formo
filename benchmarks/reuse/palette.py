# SPDX-License-Identifier: GPL-3.0-or-later
"""Change the palette of 5,000 references to one mesh and verify the full batch."""
from time import monotonic

from agent import recipe, report, routes
from instances import digest
from placements import GRID
from samples import sample

TOOL = "formo.example.recolor"


def paints(colors):
    return [{"op": "set_material_color", **color} for color in colors]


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

    names = [f"Panel {i:02d}" for i in range(20)]
    colors = [{"name": n, "rgb": [99, 40 + i, 95]} for i, n in enumerate(names)]
    source, = write([{"op": "cylinder", "name": "Column", "as": "part", "radius": 200,
                      "height": 2800, "segments": 768}, {"op": "make_component", "target": {"ref": "part"}},
                     *({"op": "define_material", "name": n, "rgb": [61, 65, i]} for i, n in enumerate(names))])["created"]
    grid = write([{"op": "place_instances", "target": {"id": source}, "grid": GRID}])["created"]
    assert len(set([source, *grid])) == len(grid) + 1 == 5001
    applied = write([{"op": "edit_objects", "targets": [{"id": uid} for uid in grid[i * 250:(i + 1) * 250]],
                      "edit": {"op": "paint", "material": key}} for i, key in enumerate(names)])
    assert applied["updated"] == grid
    ids = [source, *grid[::250], grid[-1]]
    check = recipe([{"op": "materials"}, *({"op": "get", "target": {"id": uid}} for uid in ids)])
    before = call(check)["results"]
    assert [row["object"]["material"] for row in before[2:]] == [*names, names[-1]]
    assert all(row["object"]["prototype_id"] == source for row in before[1:])

    def bench(label, execute, verify):
        value = sample(name + "." + label, execute, verify, begin)
        assert "digest" in value, (name, label, value)
        return value

    def trial(label, rows, verify):
        direct = bench(label, lambda base: call(recipe(paints(rows), "apply", base)), verify)
        if guest and label != "one":
            wasm = bench("plugin-" + label, lambda base: call(
                {"base": base, "action": "apply", "arguments": {"colors": rows}}, TOOL), verify)
            assert wasm == direct

    for label, rows in [("one", colors[:1]), ("many", colors)]:
        def verify(result):
            delta = accept(result)
            assert not any(delta[k] for k in ("created", "updated", "removed", "materials_added", "materials_removed"))
            assert delta["materials_updated"] == names[:len(rows)]
            after = call(check)["results"]
            assert after[1:] == before[1:]
            assert after[0]["items"][len(rows):] == before[0]["items"][len(rows):]
            assert [dict(x, rgb=list(x["rgb"])) for x in after[0]["items"][:len(rows)]] == rows
            back = write(action="undo")
            assert back == delta and call(check)["results"] == before
            return {"count": len(rows), "digest": digest([delta, result["results"], after, back], ids)}
        trial(label, rows, verify)

    def rejected(result):
        assert not result["ok"] and not result["events"] and not result["results"]
        assert result["revision"] == rev and result["error"]["code"] == "missing_material"
        assert result["error"]["step"] == 19 and call(check)["results"] == before
        return {"count": 0, "digest": digest(result["error"], [])}

    trial("abort", [*colors[:-1], dict(colors[-1], name="Missing")], rejected)
    assert write(action="redo")["materials_updated"] == names
    assert write(action="undo")["materials_updated"] == names and call(check)["results"] == before
    assert write(action="undo")["updated"] == grid
    assert write(action="undo")["removed"] == grid
    assert write(action="undo")["removed"] == [source]
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, heartbeat=True)
