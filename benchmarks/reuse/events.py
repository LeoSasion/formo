# SPDX-License-Identifier: GPL-3.0-or-later
"""Observed costs of event pages on a document with 5,001 top-level placements."""
import os
from time import monotonic

from agent import recipe, report, routes
from instances import digest
from placements import GRID
from samples import sample

TOOL = "formo.inspect.changes"


def exercise(name, call, guest=False, report_child=None, refresh=None):
    last = 0.

    def pulse():
        nonlocal last
        if refresh and monotonic() - last > 2:
            refresh()
            last = monotonic()

    pulse()
    initial = call(recipe())
    rev = initial["revision"]
    commits = []
    cursors = [rev]

    def write(steps=(), action="apply"):
        nonlocal rev
        pulse()
        result = call(recipe(steps, action, rev))
        assert result["ok"] and len(result["events"]) == 1, result.get("error")
        event, = result["events"]
        rev = result["revision"]
        assert event["revision"] == rev and event["action"] == action
        commits.append(event)
        cursors.append(rev)
        return event["changes"]

    source, = write([{"op": "cylinder", "name": "Column", "as": "p", "radius": 200,
                      "height": 2800, "segments": 768},
                     {"op": "make_component", "target": {"ref": "p"}}])["created"]
    ids = write([{"op": "place_instances", "target": {"id": source}, "grid": GRID}])["created"]
    assert len(set(ids)) == len(ids) == 5000
    tail = {"id": ids[-1]}
    for i in range(16):
        assert write([{"op": "rename", "target": tail, "name": f"Last {i}"}])["updated"] == [ids[-1]]
    write(action="undo")
    write(action="redo")
    failed = call(recipe([{"op": "rename", "target": tail, "name": "never"},
                          {"op": "get", "target": {"id": "absent"}}], "apply", rev))
    assert not failed["ok"] and not failed["events"] and failed["revision"] == rev

    def run(label, invoke, verify):
        proof = sample(name + "." + label, lambda _: invoke(), verify, pulse)
        assert "digest" in proof, (name, label)
        return proof

    ordered = [source, *ids]
    symbols = [*ordered, *cursors]
    for label, index, limit in [("idle", 20, 16), ("latest", 19, 16), ("page", 2, 16),
                                ("bulk", 1, 1), ("all", 0, 64)]:
        since = cursors[index]
        items = commits[index:index + limit]
        stop = index + len(items)
        params = {"since": since, "limit": limit}
        expected = [{"kind": "changes", "items": items, "more": stop < len(commits), "next": cursors[stop]}]
        query = recipe([dict(op="changes_since", **params)], base=rev)

        def verify(r):
            assert r["ok"] and r["revision"] == rev and not r["events"]
            assert r["results"] == expected, (name, label, r.get("error"))
            return {"count": len(items), "digest": digest(r["results"], symbols)}

        proof = run(label, lambda: call(query), verify)
        if guest:
            args = {"action": "query", "base": rev, "arguments": params}
            assert run("plugin-" + label, lambda: call(args, TOOL), verify) == proof

    # The event contains IDs, not object fields. Include explicit refresh costs.
    def refresh_one():
        change = call(recipe([{"op": "changes_since", "since": cursors[-2]}]))
        assert change["ok"] and not change["events"]
        event, = change["results"][0]["items"]
        uid, = event["changes"]["updated"]
        return call(recipe([{"op": "get", "target": {"id": uid}}], base=change["revision"]))

    def verify_one(r):
        assert r["ok"] and not r["events"] and r["revision"] == rev
        item = r["results"][0]["object"]
        assert item["id"] == ids[-1] and item["prototype_id"] == source and item["name"] == "Last 15"
        assert tuple(item["translation"]) == (100, -76, 27)
        return {"count": 1, "digest": digest(item, ordered)}

    run("refresh", refresh_one, verify_one)

    # A full refresh returns additional data. Treat this as another absolute workload.
    def read_all():
        return [call(recipe([{"op": "list", "limit": 100, "offset": i}], base=rev))
                for i in range(0, len(ordered), 100)]

    def verify_all(pages):
        assert all(p["ok"] and p["revision"] == rev and not p["events"]
                   and p["results"][0]["total"] == len(ordered) for p in pages)
        objects = [item for page in pages for item in page["results"][0]["items"]]
        assert [x["id"] for x in objects] == ordered
        assert all(o["prototype_id"] == source and o["name"] == "Column" for o in objects[:-1])
        assert objects[-1]["name"] == "Last 15"
        return {"count": len(ordered), "digest": digest(objects, ordered)}

    run("list", read_all, verify_all)
    expired = recipe([{"op": "changes_since", "since": "different-document"}])

    def rejected(r):
        assert not r["ok"] and not r["events"] and not r["results"] and r["revision"] == rev
        assert r["error"]["code"] == "resync_required"
        return {"count": 0, "digest": digest(r["error"], [])}

    run("gap", lambda: call(expired), rejected)
    for _ in range(18):
        write(action="undo")
    assert call(recipe([{"op": "list"}]))["results"][0]["total"] == 0
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, extra_plugins=[os.environ["FORMO_INSPECTOR_WASM"]], heartbeat=True)
