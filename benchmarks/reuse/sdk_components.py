# SPDX-License-Identifier: GPL-3.0-or-later
"""A scoped orientation edit of a component, with exact graph/owner/undo checks."""
from contextlib import nullcontext
from hashlib import sha256
import json
from pathlib import Path

from agent import CLI, ENV, encode, pipe, recipe, report, server
from samples import sample
from sdk_topology import ALIGN, PLUGIN, digest, panel


def measure(bound, n, count):
    tag = f"mcp.{'bound' if bound else 'native'}.{n}.{count}"
    shape, flips = panel(n)
    shape["as"] = "panel"
    target = {"ref": "panel"}
    init = [shape, {"op": "make_component", "target": target},
            {"op": "place_instances", "target": target, "grid": {
                "counts": [count-1, 1, 1], "origin": [20000, 0, 0], "spacing": [20000, 0, 0]}}]
    with server(heartbeat=True) if bound else nullcontext((None, None, None, lambda: None)) as live:
        _, pid, env, refresh = live
        with pipe(True, env, extra_plugins=[PLUGIN]) as (call, proc):
            created = call(recipe(init, "apply", call(recipe())["revision"]))
            assert created["ok"], created.get("error")
            ids = created["events"][0]["changes"]["created"]
            assert len(ids) == len(set(ids)) == count
            refs = [{"id": uid} for uid in (ids[0], ids[count//2], ids[-1])]
            read = {"op": "read_meshes", "targets": refs}
            query = recipe([read])
            before = call(query)["results"][0]
            source, = before["definitions"]
            assert len(source["faces"]) == n*n and len(source["edges"]) == 2*n*(n+1)
            modified = json.loads(encode(source))
            for index in flips:
                ring, = modified["faces"][index]
                ring[1:] = reversed(ring[1:])
            for index, face in enumerate(modified["faces"]):
                y, x = divmod(index, n)
                p, = face
                assert [modified["points"][v] for v in p] == [
                    [0.25*(x+i), 0.25*(y+j), 0.] for i, j in ((0, 0), (1, 0), (1, 1), (0, 1))]
            current = created["revision"]
            inputs = {"version": ENV["FORMO_AUDIT_LABEL"], "faces": n*n, "flips": len(flips),
                      "placements": count, "input_bytes": len(encode(init)), "source": digest(source)}

            def setup():
                refresh()
                return current

            for mode, scope, i in (
                ("one", {"kind": "instance"}, 1),
                ("first", {"kind": "instance"}, 0),
                ("all", {"kind": "definition", "expected": count}, 1),
                ("wrong_count", {"kind": "definition", "expected": count+1}, 1),
            ):
                chosen = refs[i]
                handle = before["instances"][i]["handle"]
                op = {"op": "edit_topology", "target": chosen, "scope": scope, "expected": handle,
                      "edit": {"kind": "reverse_faces", "faces": flips}}
                ref = {"op": "resolve_elements", "target": chosen, "from": handle,
                       "elements": [{"kind": "face", "index": f} for f in flips[:256]]}
                args = {"seeds": [{"handle": handle, "face": 0, "scope": scope}]}

                def plugin(base):
                    return call({"action": "apply", "base": base, "arguments": args}, ALIGN)

                def checked(reply):
                    nonlocal current
                    if mode == "wrong_count":
                        assert not reply["ok"] and not reply["events"] and not reply["results"]
                        assert reply["error"]["code"] == "count_mismatch"
                        original = call(query)
                        assert original["revision"] == current and original["results"] == [before]
                        return {"error": "count_mismatch", "digest": inputs["source"]}
                    assert reply["ok"] and len(reply["events"]) == 1, reply.get("error")
                    event, = reply["events"]
                    updates = event["changes"]["updated"]
                    expected_updates = [chosen["id"]] if mode == "one" else ids
                    assert sorted(updates) == sorted(expected_updates)
                    if "plugin" in reply:
                        assert reply["plugin"]["source_revision"] == current
                        assert reply["plugin"]["data"]["patches"] == [
                            {"id": chosen["id"], "connected": n*n, "reference": 0, "reverse": flips}]
                    edit, = reply["results"]
                    assert edit["change"]["before"] == handle["stamp"] and not edit["change"]["relations"]
                    assert ("fork" in edit["change"]) == (mode == "one")
                    check = call(recipe([read, ref]))
                    assert check["ok"] and check["revision"] == reply["revision"]
                    after, history = check["results"]
                    assert history["handle"] == after["instances"][i]["handle"] == edit["handle"]
                    for row, face in zip(history["matches"], flips[:256], strict=True):
                        assert row["state"] == "unique" and row["targets"] == [face]
                    assert len(after["definitions"]) == (1 if mode == "all" else 2)
                    for j, instance in enumerate(after["instances"]):
                        obj = instance["object"]
                        assert obj["id"] == refs[j]["id"] and instance["handle"]["path"] == [obj["id"]]
                        old = before["instances"][j]["object"]
                        owner = ids[1] if mode == "first" and j else ids[0]
                        if mode == "one" and i == j:
                            owner = chosen["id"]
                        assert obj == dict(old, prototype_id=owner)
                        expected = modified if j == i or mode == "all" else source
                        assert after["definitions"][instance["definition"]] == expected
                    undo = call(recipe(action="undo", base=reply["revision"]))
                    assert undo["ok"] and call(query)["results"] == [before]
                    current = undo["revision"]
                    return {"digest": digest(after["definitions"]), "updated": len(updates),
                            "graphs": len(after["definitions"]), "matches": len(history["matches"])}

                direct = sample(f"{tag}.{mode}.command",
                                lambda base: call(recipe([op], "apply", base)), checked, setup, **inputs)
                guest = sample(f"{tag}.{mode}.plugin", plugin, checked, setup, **inputs)
                assert direct == guest
            report(proc, "mcp", tag)
            if pid is not None:
                report(pid, "workbench", tag)


if __name__ == "__main__":
    print(json.dumps({Path(k).name: sha256(Path(k).read_bytes()).hexdigest()
                      for k in [CLI, PLUGIN, ENV["FORMO_WALL_WASM"]]}))
    for size, placements in [(8, 3), (32, 64), (8, 5000)]:
        for workbench in (False, True):
            measure(workbench, size, placements)
