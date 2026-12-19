# SPDX-License-Identifier: GPL-3.0-or-later
"""Real document edge pages, preserving local IDs and world placement across hosts."""
import math
import os
from time import monotonic

from agent import recipe, report, routes
from instances import digest
from samples import sample

TOOL = "formo.inspect.edges"


def exercise(name, call, guest=False, report_child=None, refresh=None):
    tick = 0.
    rev = call(recipe())["revision"]

    def begin():
        nonlocal tick
        if refresh and monotonic() - tick > 1:
            refresh()
            tick = monotonic()
        return rev

    made = call(recipe([
        {"op": "cylinder", "radius": 1000, "height": 3000, "segments": 768, "as": "core"},
        {"op": "make_component", "target": {"ref": "core"}},
        {"op": "instance", "target": {"ref": "core"}, "as": "twin", "origin": [10000, 0, 0]},
        {"op": "mirror", "target": {"ref": "twin"}, "axis": "y"},
        {"op": "box", "size": [1000, 1000, 1000]},
        {"op": "linework", "points": [[0, 0, i * 1000] for i in range(4096)]},
    ], "apply", begin()))
    assert made["ok"], made.get("error")
    ids = made["events"][0]["changes"]["created"]
    rev = made["revision"]
    assert len(ids) == len(set(ids)) == 4

    def trial(label, index, offsets, plugin=False):
        uid = ids[index]
        total = (2304, 2304, 12, 4095)[index]
        steps = [{"op": "list_edges", "target": {"id": uid}, "offset": k, "limit": 100}
                 for k in offsets]

        def verify(reply):
            assert reply["revision"] == rev and not reply["events"]
            if label == "abort":
                assert not reply["ok"] and not reply["results"]
                assert reply["error"]["code"] == "limit"
                return {"edges": 0, "digest": digest(reply["error"], [])}
            assert reply["ok"], reply.get("error")
            seen = 0
            vertices = {}
            for k, page in zip(offsets, reply["results"], strict=True):
                assert page["id"] == uid and page["total"] == total and page["offset"] == k
                for i, row in zip(range(k, min(total, k + 100)), page["items"], strict=True):
                    seen += 1
                    assert row["index"] == i and not row["hidden"]
                    assert row["faces"] == (0 if index == 3 else 2)
                    a, b = row["start"], row["end"]
                    assert math.isclose(math.dist(a, b), row["length_m"], abs_tol=2e-14)
                    assert len(set(row["vertices"])) == 2
                    for vertex, xyz in zip(row["vertices"], (a, b), strict=True):
                        assert vertices.setdefault(vertex, xyz) == xyz
                    if index < 2:
                        assert row["soft"] == (i % 3 == 2) and row["curved"] == (i % 3 != 2)
                        angle = (i // 3) * math.tau / 768
                        assert abs(a[0] - (index * 10 + math.cos(angle))) < 1e-6
                        assert abs(a[1] - (1 - 2 * index) * math.sin(angle)) < 1e-6
                        assert a[2] == (3 if i % 3 == 1 else 0)
                    else:
                        assert not row["curved"] and not row["soft"] and row["length_m"] == 1
                        if index == 3:
                            assert list(row["vertices"]) == [i, i + 1] and a[2] == i and b[2] == i + 1
            return {"edges": seen, "digest": digest(reply["results"], ids)}

        direct = sample(name + "." + label, lambda base: call(recipe(steps, base=base)), verify, begin)
        if guest and plugin:
            args = {"id": uid, "offset": offsets[0], "limit": 100}
            other = sample(name + ".plugin-" + label,
                           lambda base: call({"action": "query", "arguments": args, "base": base}, TOOL),
                           verify, begin)
            assert direct == other

    trial("box", 2, [0])
    trial("tail", 1, [2204], True)
    trial("pages", 0, list(range(1000, 2000, 100)))
    trial("path", 3, [4045], True)
    trial("abort", 0, [2**31])
    undone = call(recipe([], "undo", begin()))
    assert undone["events"][0]["changes"]["removed"] == ids
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, extra_plugins=[os.environ["FORMO_INSPECTOR_WASM"]], heartbeat=True)
