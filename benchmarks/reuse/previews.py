# SPDX-License-Identifier: GPL-3.0-or-later
"""Selected PNG preview through native, workbench and real inspection guests."""
from base64 import b64decode
import os
import struct
from time import monotonic

from agent import recipe, report, routes
from instances import digest
from samples import sample

TOOL = "formo.inspect.preview"


def exercise(name, call, guest=False, report_child=None, refresh=None):
    tick = 0.
    rev = call(recipe())["revision"]

    def begin():
        nonlocal tick
        if refresh and monotonic() - tick > 1:
            refresh()
            tick = monotonic()
        return rev

    def write(steps=(), action="apply"):
        nonlocal rev
        result = call(recipe(steps, action, begin()))
        assert result["ok"] and rev != result["revision"], result.get("error")
        rev = result["revision"]
        event, = result["events"]
        return event["changes"]

    # The first placement is kept outside the grid. Include it only in the pair.
    ids = write([
        {"op": "cylinder", "radius": 360, "height": 2400, "segments": 48, "as": "seed"},
        {"op": "make_component", "target": {"ref": "seed"}},
        {"op": "place_instances", "target": {"ref": "seed"}, "grid": {
            "origin": [2000, 0, 0], "counts": [8, 8, 1], "spacing": [2000, 2000, 0]}}
    ])["created"]
    assert len(set(ids)) == len(ids) == 65
    pair = [{"id": uid} for uid in (ids[-1], ids[0])]
    grid = {"filter": {"instances_of": {"id": ids[0]}, "origin": {
        "min": [2000, 0, 0], "max": [16000, 14000, 0]}}, "expected": 64}

    def trial(label, targets, view, selected, plugin=False):
        params = {"targets": targets, "view": view, "size": 256}

        def verify(reply):
            assert reply["revision"] == rev and not reply["events"]
            if not selected:
                assert not reply["ok"] and not reply["results"]
                assert reply["error"]["code"] == "count_mismatch", reply["error"]
                return {"count": 0, "digest": digest(reply["error"], [])}
            assert reply["ok"], reply.get("error")
            row, = reply["results"]
            assert row["ids"] == selected and row["kind"] == "render_selection"
            assert row["size"] == 256 and row["view"] == view
            raw = b64decode(row["png_base64"], validate=True)
            assert raw.startswith(b"\x89PNG\r\n\x1a\n") and struct.unpack(">II", raw[16:24]) == (256, 256)
            return {"count": len(selected), "bytes": len(raw), "digest": digest(row, ids)}

        direct = sample(name + "." + label, lambda base: call(recipe(
            [{"op": "render_selection", **params}], base=base)), verify, begin)
        assert "digest" in direct
        if guest and plugin:
            other = sample(name + ".plugin-" + label, lambda base: call(
                {"action": "query", "base": base, "arguments": params}, TOOL), verify, begin)
            assert direct == other

    trial("pair", pair, "quad", [ids[-1], ids[0]])
    trial("iso", grid, "iso", ids[1:], True)
    trial("top", [{"id": uid} for uid in ids[1:]], "top", ids[1:])
    trial("abort", dict(grid, expected=63), "iso", [], True)
    assert write(action="undo")["removed"] == ids
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, extra_plugins=[os.environ["FORMO_INSPECTOR_WASM"]], heartbeat=True)
