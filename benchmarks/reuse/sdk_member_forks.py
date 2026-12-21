# SPDX-License-Identifier: GPL-3.0-or-later
"""One nested component edit, with its family and history checked outside the timer."""
from copy import deepcopy
from time import monotonic

from agent import recipe, report, routes
from samples import sample
from sdk_topology import ALIGN, PLUGIN, digest, panel


def exercise(name, call, guest=False, report_child=None, refresh=None):
    tick = 0.
    for count in (64, 5000):
        part, flips = panel(8)
        part["as"] = "sheet"
        proto = {"ref": "sheet"}
        steps = [part, {"op": "make_component", "target": proto}, {
            "op": "place_assembly", "name": "Tower", "children": [
                {"op": "place_instances", "target": proto,
                 "origins": [[i*3000, 0, 0] for i in range(count)]}]}]
        made = call(recipe(steps, "apply", call(recipe())["revision"]))
        assert made["ok"], made.get("error")
        top, root = made["events"][0]["changes"]["created"]
        base = made["revision"]
        pages = [{"op": "list_children", "target": {"id": root}, "offset": i, "limit": 1}
                 for i in (0, count//2, count-1)]
        children = call(recipe(pages))["results"]
        assert all(page["total"] == count for page in children)
        refs = [{"root_id": root, "path": [row["items"][0]["id"]]} for row in children]
        query = recipe([{"op": "read_meshes", "targets": [*refs, {"id": top}]}])
        before, = call(query)["results"]
        original, = before["definitions"]
        aligned = deepcopy(original)
        for index in flips:
            ring, = aligned["faces"][index]
            ring[1:] = reversed(ring[1:])
        assert len(original["faces"]) == 64 and len(flips) == 32

        def setup():
            nonlocal tick
            if refresh and monotonic() - tick > 1:
                refresh()
                tick = monotonic()
            return base

        for slot, mode in enumerate(("first", "middle")):
            handle = before["instances"][slot]["handle"]
            op = {"op": "edit_topology", "target": refs[slot], "expected": handle,
                  "scope": {"kind": "instance"}, "edit": {"kind": "reverse_faces", "faces": flips}}
            args = {"seeds": [{"handle": handle, "face": 0, "scope": op["scope"]}]}

            def verify(reply):
                nonlocal base
                assert reply["ok"] and len(reply["events"]) == 1, reply.get("error")
                assert reply["events"][0]["changes"]["updated"] == [root]
                if "plugin" in reply:
                    patch, = reply["plugin"]["data"]["patches"]
                    assert patch["path"] == handle["path"] and patch["reverse"] == flips
                result, = reply["results"]
                assert result["handle"]["path"] == handle["path"] and result["handle"] != handle
                after, = call(query)["results"]
                assert len(after["definitions"]) == 2
                for i, instance in enumerate(after["instances"]):
                    graph = after["definitions"][instance["definition"]]
                    assert graph == (aligned if i == slot else original)
                    assert instance["handle"] == (result["handle"] if i == slot else before["instances"][i]["handle"])
                back = call(recipe(action="undo", base=reply["revision"]))
                assert back["ok"] and call(query)["results"] == [before]
                base = back["revision"]
                return {"graphs": 2, "updated": 1, "flips": len(flips), "aligned": digest(aligned),
                        "unchanged": digest(original), "restored": True}

            key = f"{name}.{count}.{mode}"
            command = sample(f"{key}.command", lambda rev: call(recipe([op], "apply", rev)), verify, setup)
            assert "error" not in command
            if guest:
                wasm = sample(f"{key}.plugin", lambda rev: call(
                    {"action": "apply", "base": rev, "arguments": args}, ALIGN), verify, setup)
                assert wasm == command
        assert call(recipe(action="undo", base=base))["events"][0]["changes"]["removed"] == [top, root]
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, extra_plugins=[PLUGIN], heartbeat=True)
