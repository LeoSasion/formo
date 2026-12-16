# SPDX-License-Identifier: GPL-3.0-or-later
"""Place, remember, retrieve, undo, and abort a shared level schedule."""
import os
import sys
from time import monotonic

from agent import encode, recipe, report, routes
from instances import digest
from samples import sample

# --plain replays the original pre-schema guest and its pinned host.
VERSIONED = "--plain" not in sys.argv
OWNER = "formo.levels"
GET = {"op": "get_document_data", "plugin": OWNER}


def put(value):
    return {"op": "set_document_data", "plugin": OWNER, "value": value}


def exercise(name, call, guest=False, report_child=None, refresh=None):
    rev = call(recipe())["revision"]
    tick = 0.

    def begin():
        nonlocal tick
        if refresh and monotonic() - tick > 1:
            refresh()
            tick = monotonic()
        return rev

    def update(reply):
        nonlocal rev
        assert reply["ok"] and reply["revision"] != rev, reply.get("error")
        rev = reply["revision"]
        event, = reply["events"]
        assert event["revision"] == rev
        return event["changes"]

    def write(steps=(), action="apply"):
        return update(call(recipe(steps, action, begin())))

    def test(label, run, verify):
        result = sample(name + "." + label, run, verify, begin)
        assert "digest" in result, (name, label, result)
        return result

    source, = write([{"op": "box", "as": "source", "size": [6000, 4000, 250]},
                     {"op": "make_component", "target": {"ref": "source"}}])["created"]
    levels = [{"name": f"楼板 {i}", "elevation_mm": 3000. * i} for i in range(1, 129)]
    data = {"source_id": source, "anchor_mm": [1000., 2000.], "levels": levels}
    part = {"op": "place_instances", "target": {"id": source},
            "origins": [[1000., 2000., lvl["elevation_mm"]] for lvl in levels],
            "names": [lvl["name"] for lvl in levels]}
    schema = {"version": 1, "objects": [{"id": source}]}

    def store(value, current=1, links=schema):
        operation = put(value)
        if VERSIONED:
            operation["schema"] = {"from": current, "to": links}
        return operation

    direct = [store(data), part]
    previous = ({**data, "anchor_mm": [550., 500.]} if VERSIONED
                else {"source_id": source, "original": True})
    assert call(recipe([GET]))["results"][0]["value"] is None
    assert write([put(previous)])["document_data"] == [OWNER]

    if VERSIONED:
        def check_upgrade(r):
            changes = update(r)
            assert not changes["created"] and changes["document_data"] == [OWNER]
            assert r["results"][0]["schema_version"] == 1
            checked, = call(recipe([GET]))["results"]
            assert checked == {"kind": "document_data", "plugin": OWNER, "value": previous, "schema": schema}
            assert write(action="undo")["document_data"] == [OWNER]
            old, = call(recipe([GET]))["results"]
            assert old["value"] == previous and "schema" not in old
            return {"count": 128, "digest": digest([changes, r["results"], checked], [source])}

        migrated = test("upgrade", lambda base: call(recipe([store(previous, 0)], "apply", base)), check_upgrade)
        if guest:
            plugin = test("plugin-upgrade", lambda base: call(
                {"action": "apply", "base": base, "arguments": {}}, OWNER + ".upgrade"), check_upgrade)
            assert migrated == plugin
        assert write(action="redo")["document_data"] == [OWNER]

    def place(r):
        changes = update(r)
        created = changes["created"]
        assert len(set(created)) == len(created) == 128
        assert changes["document_data"] == [OWNER] and not changes["updated"]
        stored = {"kind": "data_stored", "plugin": OWNER, "bytes": len(encode(data))}
        if VERSIONED:
            stored["schema_version"] = 1
        assert r["results"][0] == stored
        placed = r["results"][1]
        assert (placed["count"], placed["first_id"], placed["last_id"]) == (128, created[0], created[-1])
        read = call(recipe([GET, {"op": "list", "limit": 100}, {"op": "list", "offset": 100}]))
        saved, page1, page2 = read["results"]
        assert saved["value"] == data and page1["total"] == page2["total"] == 129
        if VERSIONED:
            assert saved["schema"] == schema
        seed, *all_items = page1["items"] + page2["items"]
        assert seed["id"] == source
        for i, item in enumerate(all_items):
            assert item["id"] == created[i] and item["prototype_id"] == source
            assert item["name"] == levels[i]["name"] and list(item["translation"]) == [1., 2., 3. * (i + 1)]
        undone = write(action="undo")
        assert undone["removed"] == created and undone["document_data"] == [OWNER]
        assert call(recipe([GET]))["results"][0]["value"] == previous
        return {"count": 128, "digest": digest([changes, r["results"], saved, all_items], [source, *created])}

    saved = test("place", lambda base: call(recipe(direct, "apply", base)), place)
    if guest:
        plugin = test("plugin-place", lambda base: call(
            {"action": "apply", "base": base, "arguments": data}, OWNER + ".place"), place)
        assert plugin == saved
    assert write(action="redo")["document_data"] == [OWNER]

    def verify_read(r):
        assert r["ok"] and not r["events"] and r["revision"] == rev
        item, = r["results"]
        expected = {"kind": "document_data", "plugin": OWNER, "value": data}
        if VERSIONED:
            expected["schema"] = schema
        assert item == expected
        return {"count": 128, "digest": digest(item, [source])}

    read = test("read", lambda base: call(recipe([GET], base=base)), verify_read)
    if guest:
        plugin = test("plugin-read", lambda base: call(
            {"action": "query", "base": base, "arguments": {}}, OWNER + ".read"), verify_read)
        assert read == plugin
    assert write(action="undo")["document_data"] == [OWNER]

    big = {"title": "Data", "labels": ["板" * 100] * 200}
    assert 60000 < len(encode(big)) <= 65536

    def check(r):
        changes = update(r)
        assert changes["document_data"] == [OWNER] and not changes["created"]
        assert r["results"][1]["value"] == big
        assert write(action="undo")["document_data"] == [OWNER]
        assert call(recipe([GET]))["results"][0]["value"] == previous
        if VERSIONED:
            assert r["results"][1]["schema"] == schema
        return {"count": len(encode(big)), "digest": digest([changes, r["results"]], [source])}

    test("large", lambda base: call(recipe([store(big), GET], "apply", base)), check)

    def abort(r):
        assert not r["ok"] and not r["events"] and not r["results"] and r["revision"] == rev
        assert r["error"]["step"] == (0 if VERSIONED else 1) and r["error"]["code"] == "not_found"
        assert call(recipe([GET]))["results"][0]["value"] == previous
        return {"count": 0, "digest": digest(r["error"], [])}

    missing = {"id": "missing"}
    invalid = [store({**data, "source_id": "missing"} if VERSIONED else data,
                     links={**schema, "objects": [missing]}), {**part, "target": missing}]
    failure = test("abort", lambda base: call(recipe(invalid, "apply", base)), abort)
    if guest:
        plugin = test("plugin-abort", lambda base: call(
            {"action": "apply", "base": base, "arguments": {**data, "source_id": "missing"}},
            OWNER + ".place"), abort)
        assert failure == plugin
    assert write(action="redo")["document_data"] == [OWNER]
    assert call(recipe([GET]))["results"][0]["value"] == big
    assert write(action="undo")["document_data"] == [OWNER]
    assert write(action="undo")["document_data"] == [OWNER]
    if VERSIONED:
        assert write(action="undo")["document_data"] == [OWNER]
    assert write(action="undo")["removed"] == [source]
    assert call(recipe([GET]))["results"][0]["value"] is None
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, extra_plugins=(os.environ["FORMO_LEVELS_WASM"],), heartbeat=True)
