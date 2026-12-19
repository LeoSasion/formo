# SPDX-License-Identifier: GPL-3.0-or-later
"""Warm MCP topology and WASM wall-sheet alignment in an original editable FM graph."""
from contextlib import nullcontext
from hashlib import sha256
import json
from pathlib import Path

from agent import CLI, ENV, encode, encode_sorted, pipe, recipe, report, server
from samples import sample

PLUGIN = ENV["FORMO_SOLIDS_WASM"]
ALIGN = "formo.solid.align"


def panel(n):
    """An open quad sheet with one half of its faces pointing backwards."""
    points = [[250*x, 250*y, 0] for y in range(n+1) for x in range(n+1)]
    faces, flip = [], []
    for y in range(n):
        for x in range(n):
            a = y*(n+1)+x
            ring = [a, a+1, a+n+2, a+n+1]
            if (x+y) % 2:
                ring[1:] = reversed(ring[1:])
                flip.append(len(faces))
            faces.append([ring])
    return {"op": "build_mesh", "mesh": {"points": points, "faces": faces}}, flip


def digest(data):
    return sha256(encode_sorted(data)).hexdigest()


def measure(bound, n):
    kind = "bound" if bound else "native"
    tag = f"mcp.{kind}.{n}"
    shape, flip = panel(n)
    with server(heartbeat=True) if bound else nullcontext((None, None, None, lambda: None)) as live:
        _, pid, env, refresh = live
        with pipe(True, env, extra_plugins=[PLUGIN]) as (call, proc):
            base = call(recipe())["revision"]
            created = call(recipe([shape], "apply", base))
            assert created["ok"], created.get("error")
            uid, = created["events"][0]["changes"]["created"]
            target = {"id": uid}
            query = recipe([{"op": "read_meshes", "targets": [target]}])
            original = call(query)
            handle = original["results"][0]["instances"][0]["handle"]
            graph, = original["results"][0]["definitions"]
            assert len(graph["edges"]) == 2*n*(n+1) and len(graph["faces"]) == n*n
            assert len(graph["points"]) == (n+1)**2
            old = digest(graph)
            arguments = {"seeds": [{"handle": handle, "face": 0}]}
            location = {"op": "resolve_elements", "target": target, "from": handle,
                        "elements": [{"kind": "face", "index": i} for i in flip[:256]]}
            expected = {"patches": [{"id": uid, "connected": n*n, "reference": 0, "reverse": flip}]}
            revision = created["revision"]
            metadata = {"version": ENV["FORMO_AUDIT_LABEL"], "faces": n*n, "flips": len(flip),
                        "source": old, "input_bytes": len(encode(shape))}

            def setup():
                refresh()
                return revision

            def checked(reply):
                assert reply["revision"] == revision and reply["ok"] and not reply["events"]
                assert reply["results"] == original["results"]
                return {"digest": old, "bytes": len(encode(reply["results"]))}

            sample(tag+".read", lambda _: call(query), checked, setup, **metadata)

            def plugin(action, base):
                return call({"action": action, "base": base, "arguments": arguments}, ALIGN)

            def check(reply):
                if not reply["ok"]:
                    assert not reply["events"] and not reply["results"]
                    # A plugin error may be raised before the bound client has a
                    # reply envelope. Re-read the document and actual revision.
                    assert reply["revision"] in ("", revision)
                    checked(call(query))
                    return {"error": reply["error"]["code"], "envelope": bool(reply["revision"])}
                assert reply["plugin"]["source_revision"] == revision
                assert reply["plugin"]["data"] == expected
                return {"digest": digest(flip), "bytes": len(encode(reply["plugin"]["data"]))}

            def verify_proposal(reply):
                assert not reply["results"] and not reply["events"]
                return check(reply)

            sample(tag+".proposal", lambda base: plugin("query", base), verify_proposal, setup, **metadata)

            def edited(reply):
                nonlocal revision
                result = check(reply)
                if not reply["ok"]:
                    return result
                assert len(reply["events"]) == 1 and reply["events"][0]["changes"]["updated"] == [uid]
                change, = reply["results"]
                assert change["change"]["before"] == handle["stamp"] and not change["change"]["relations"]
                inspect = call(recipe([query["steps"][0], location]))
                assert inspect["ok"] and inspect["revision"] == reply["revision"]
                current, refs = inspect["results"]
                assert refs["handle"] == change["handle"] == current["instances"][0]["handle"]
                assert len(refs["matches"]) == len(flip[:256])
                assert all(row["state"] == "unique" and row["targets"] == [i]
                           for i, row in zip(flip, refs["matches"]))
                data, = current["definitions"]
                assert data["points"] == graph["points"] and data["edges"] == graph["edges"]
                for before, after in zip(graph["faces"], data["faces"], strict=True):
                    (a, b, c, d), = before
                    p, q, r, s = after[0]
                    assert [a, b, c, d] in ([p, q, r, s], [p, s, r, q])
                    points = data["points"]
                    assert points[q][0] > points[p][0] and points[r][1] > points[q][1]
                back = call(recipe(action="undo", base=reply["revision"]))
                assert back["ok"]
                revision = back["revision"]
                checked(call(query))
                return {**result, "after": digest(data)}

            sample(tag+".apply", lambda base: plugin("apply", base), edited, setup, **metadata)
            report(proc, "mcp", tag)
            if pid is not None:
                report(pid, "workbench", tag)


if __name__ == "__main__":
    print(json.dumps({Path(k).name: sha256(Path(k).read_bytes()).hexdigest()
                      for k in [CLI, PLUGIN, ENV["FORMO_WALL_WASM"]]}))
    for size in (8, 32, 56):
        for via_workbench in (False, True):
            measure(via_workbench, size)
