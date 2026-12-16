# SPDX-License-Identifier: GPL-3.0-or-later
"""Place, remember, retrieve, undo, and abort a shared level schedule."""
import os
from time import monotonic

from agent import encode, recipe, report, routes
from instances import digest
from samples import sample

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
    direct = [put(data), part]
    previous = {"source_id": source, "original": True}
    assert call(recipe([GET]))["results"][0]["value"] is None
    assert write([put(previous)])["document_data"] == [OWNER]

    def place(r):
        changes = update(r)
        created = changes["created"]
        assert len(set(created)) == len(created) == 128
        assert changes["document_data"] == [OWNER] and not changes["updated"]
        assert r["results"][0] == {"kind": "data_stored", "plugin": OWNER, "bytes": len(encode(data))}
        placed = r["results"][1]
        assert (placed["count"], placed["first_id"], placed["last_id"]) == (128, created[0], created[-1])
        read = call(recipe([GET, {"op": "list", "limit": 100}, {"op": "list", "offset": 100}]))
        saved, page1, page2 = read["results"]
        assert saved["value"] == data and page1["total"] == page2["total"] == 129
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
        assert item == {"kind": "document_data", "plugin": OWNER, "value": data}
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
        return {"count": len(encode(big)), "digest": digest([changes, r["results"]], [])}

    test("large", lambda base: call(recipe([put(big), GET], "apply", base)), check)

    def abort(r):
        assert not r["ok"] and not r["events"] and not r["results"] and r["revision"] == rev
        assert r["error"]["step"] == 1 and r["error"]["code"] == "not_found"
        assert call(recipe([GET]))["results"][0]["value"] == previous
        return {"count": 0, "digest": digest(r["error"], [])}

    invalid = [put(data), {**part, "target": {"id": "missing"}}]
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
    assert write(action="undo")["removed"] == [source]
    assert call(recipe([GET]))["results"][0]["value"] is None
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, extra_plugins=(os.environ["FORMO_LEVELS_WASM"],), heartbeat=True)
