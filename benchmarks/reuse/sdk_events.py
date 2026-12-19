# SPDX-License-Identifier: GPL-3.0-or-later
"""Bounded, filtered reads and a real Model Info WASM observer over the same history."""
import os
from time import monotonic

from agent import encode, pipe, recipe, report, server
from instances import digest
from placements import GRID
from samples import sample

NAME = "formo.info.activity"


def exercise(label, env=None, refresh=None):
    last = 0.

    def pulse():
        nonlocal last
        if refresh and monotonic() - last > 2:
            refresh()
            last = monotonic()

    with pipe(True, env, extra_plugins=[os.environ["FORMO_INFO_WASM"]]) as (call, proc):
        pulse()
        current = call(recipe())
        revisions = [current["revision"]]
        events = []

        def write(steps=(), action="apply"):
            pulse()
            reply = call(recipe(steps, action, revisions[-1]))
            assert reply["ok"] and len(reply["events"]) == 1
            event, = reply["events"]
            assert event["action"] == action and event["revision"] == reply["revision"]
            events.append(event)
            revisions.append(reply["revision"])
            return event["changes"]

        parent, = write([{"op": "box", "as": "column", "size": [200, 200, 2800]},
                         {"op": "make_component", "target": {"ref": "column"}}])["created"]
        placements = write([{"op": "place_instances", "target": {"id": parent}, "grid": GRID}])["created"]
        assert len(placements) == len(set(placements)) == 5000
        for i in range(16):
            write([{"op": "rename", "target": {"id": placements[-1]}, "name": f"Last {i}"}])
        write(action="undo")
        write(action="redo")
        head = revisions[-1]
        symbols = [parent, *placements, *revisions]
        assert len(revisions) == 21
        for name, begin, limit, filters, indices in [
            ("idle", 20, 16, {}, []),
            ("exclude", 0, 16, {"topics": ["materials"]}, []),
            ("bulk", 1, 1, {"ids": [placements[-1]]}, [1]),
            ("updates", 2, 16, {"ids": placements[:255] + [placements[-1]]}, list(range(2, 18))),
            ("history", 0, 64, {"actions": ["undo", "redo"], "origins": ["model"]}, [18, 19]),
            ("all", 0, 64, {}, list(range(20))),
        ]:
            params = {"since": revisions[begin], "limit": limit, "filter": filters}
            items = [events[i] for i in indices]
            end = min(begin + limit, len(events))
            expected = [{"kind": "changes", "items": items, "next": revisions[end], "more": end != len(events)}]
            changes = [item["changes"] for item in items]
            ids = {uid for c in changes for k in ("created", "updated", "removed") for uid in c[k]}
            stats = {"transactions": len(items), "net_objects": sum(len(c["created"]) - len(c["removed"]) for c in changes),
                     "objects": len(ids), "topics": list(dict.fromkeys(t for c in changes for t in c["topics"])),
                     "undos": sum(item["action"] == "undo" for item in items),
                     "redos": sum(item["action"] == "redo" for item in items)}
            raw = recipe([dict(op="changes_since", **params)], base=head)
            args = {"action": "query", "base": head, "arguments": params}
            for plugin in (False, True):
                def read(_):
                    return call(args, NAME) if plugin else call(raw)

                def verify(reply):
                    if not reply["ok"]:
                        return {"error": reply["error"]["code"]}
                    assert not reply["events"] and reply["revision"] == head and reply["results"] == expected
                    if items and plugin:
                        assert reply["plugin"] == {"command": NAME, "source_revision": head, "data": stats}
                    else:
                        assert "plugin" not in reply
                    return {"count": len(items), "objects": len(ids), "digest": digest(reply["results"], symbols),
                            "summary": digest(reply.get("plugin", {}).get("data"), []),
                            "reply_bytes": len(encode(reply))}

                sample(f"{label}.{'observer' if plugin else 'direct'}.{name}", read, verify, pulse)

        for fault, args in [
            ("gap", {"action": "query", "arguments": {"since": "different-session"}}),
            ("conflict", {"action": "query", "base": revisions[0], "arguments": {"since": head}}),
            ("write", {"action": "apply", "base": head, "arguments": {"since": head}}),
        ]:
            def reject(reply):
                assert not reply["ok"] and not reply["events"] and not reply["results"] and "plugin" not in reply
                code = {"gap": "resync_required", "conflict": "conflict", "write": "permission"}[fault]
                assert reply["error"]["code"] == code
                return {"expected_rejection": code}

            sample(f"{label}.observer.{fault}", lambda _: call(args, NAME), reject, pulse)
        assert call(recipe())["revision"] == head
        report(proc, "native", label)


if __name__ == "__main__":
    exercise("mcp")
    with server(heartbeat=True) as (_, backend, env, refresh):
        exercise("bound", env, refresh)
        report(backend, "server", "bound")
