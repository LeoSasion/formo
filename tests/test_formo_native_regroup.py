# SPDX-License-Identifier: GPL-3.0-or-later
"""A native parent change is one reversible operation, including its paths."""
import json
from pathlib import Path

from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_files import native_query
from tests.test_formo_model_observers import NAME, info, read
from tests.test_formo_native_save import connect


BUILDING = Path(__file__).with_name("data") / "standalone" / "revised-building.fm"


def wrap(*ids):
    return [{"op": "group_objects", "ids": list(ids), "name": "南北墙"}]


def lift(root):
    return [{"op": "ungroup", "id": root}]


def test_activity_counts_top_level_transitions_one_commit_at_a_time():
    with connect("--allow-modeling", "--plugin", info(), "--compact") as call:
        start = call(body=recipe("query"))["revision"]
        box = {"op": "box", "size": [500, 300, 2000]}
        r = call(body=recipe("apply", [box, dict(box, origin=[1000, 0, 0])], start))
        a, b = r["events"][0]["changes"]["created"]
        base = r["revision"]

        def change(action, steps, expected):
            nonlocal base
            done = call(body=recipe(action, steps, base))
            assert done["ok"], done
            event, = done["events"]
            result = call(NAME, read(base, limit=1))
            totals = result["plugin"]["data"]
            assert totals["transactions"] == 1 and totals["objects"] == 3
            assert totals["net_objects"] == expected
            assert totals["undos"] == int(action == "undo")
            assert totals["redos"] == int(action == "redo")
            assert event == result["results"][0]["items"][0]
            base = done["revision"]
            return event["changes"]

        add = change("apply", wrap(b, a), -1)
        group, = add["created"]
        assert add["updated"] == [a, b]
        assert add["reparented"] == {"before": None, "after": group}
        inverse = change("undo", [], 1)
        assert change("redo", [], -1) == add
        assert change("apply", lift(group), 1) == inverse
        assert change("undo", [], -1) == add
        assert change("redo", [], 1) == inverse


def targets(ids, group=None):
    if group is None:
        return [{"id": uid} for uid in ids]
    return [{"root_id": group, "path": [uid]} for uid in ids]


def inspect(target):
    return [{"op": "read_meshes", "targets": target},
            {"op": "inspect_skin", "targets": target},
            {"op": "cast_rays", "targets": target, "with_handles": True, "rays": [
                {"origin": [700, 7000, 1400], "direction": [0, -1, 0]},
                {"origin": [700, -1000, 1400], "direction": [0, 1, 0]}]},
            {"op": "list_dimensions", "limit": 10}]


def verify_paths(rows, ids, parent=None):
    graph, skin, rays, dimensions = rows
    handles = [i["handle"] for i in graph["instances"]]
    assert handles == rays["targets"] == [i["handle"] for i in skin["instances"]]
    paths = [[parent, uid] if parent else [uid] for uid in ids]
    assert [h["path"] for h in handles] == paths
    assert [hit["id"] for hit in rays["items"]] == ids
    assert [hit["target"] for hit in rays["items"]] == [0, 1]
    assert next(d for d in dimensions["items"] if d["paths"][0][-1] == ids[0])["paths"] == [paths[0]] * 2
    return handles[0]


def test_existing_walls_change_paths_once_across_events_rays_and_reopen(tmp_path):
    cli, _ = binaries()
    original = BUILDING.read_bytes()
    ids = [row["uid"] for row in json.loads(original)["scene"]["groups"][1:3]]
    src = inspect(targets(ids))
    before = native_query(cli, BUILDING, src)
    first = verify_paths(before, ids)
    steps = wrap(*reversed(ids))
    grouped = tmp_path / "南北墙.fm"
    with connect("--open", BUILDING, "--allow-modeling", "--allow-save", "--output", grouped) as call:
        state = call(body=recipe("query", src))
        base = state["revision"]
        assert state["results"] == before
        assert call(body=recipe("query", src)) == state
        assert call(body=recipe("apply", steps + src, base))["error"]["code"] == "invalid_request"
        preview = call(body=recipe("preview", steps, base))
        assert preview["ok"] and preview["results"][0]["ids"] == ids
        assert preview["results"][0]["parent"]["after"].startswith("preview:")
        assert call(body=recipe("query", src)) == state
        committed = call(body=recipe("apply", steps, base))
        change = committed["events"][0]["changes"]
        root, = change["created"]
        assert change["updated"] == ids and change["removed"] == []
        assert change["reparented"] == {"before": None, "after": root}
        assert call(body=recipe("query", src))["error"]["code"] == "not_found"
        nested = targets(ids, root)
        q = inspect(nested)
        active = call(body=recipe("query", q))
        after = active["results"]
        current = verify_paths(after, ids, root)
        assert current != first
        assert before[2]["items"] == after[2]["items"]
        stale = [{"op": "edit_topology", "target": nested[0], "expected": first,
                  "edit": {"kind": "reverse_faces", "faces": [0]}}]
        rev = committed["revision"]
        blocked = call(body=recipe("apply", stale, rev))
        assert blocked["error"]["code"] == "conflict" and not blocked["events"]
        assert call(body=recipe("query", q)) == active
        update = call(body=recipe("query", [{"op": "changes_since", "since": base,
                                               "filter": {"ids": [ids[0]]}}]))
        assert update["results"][0]["items"] == committed["events"]
        undo = call(body=recipe("undo", base=rev))
        assert call(body=recipe("query", src))["results"] == before
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert call(body=recipe("query", q))["results"] == after
        assert call("save_document", {"base": redo["revision"]})["saved"]
    assert native_query(cli, grouped, q) == after
    restored = tmp_path / "两墙.fm"
    execute_cli([cli, "run", "--open", grouped, "--output", restored], recipe("apply", lift(root)))
    assert restored.read_bytes() == original
    assert native_query(cli, restored, src) == before
    assert BUILDING.read_bytes() == original


def test_group_requires_an_edit_grant_and_an_eligible_native_host(document):
    original = json.loads(BUILDING.read_bytes())
    ids = [g["uid"] for g in original["scene"]["groups"][1:3]]
    with connect("--open", BUILDING) as call:
        base = call(body=recipe("query"))["revision"]
        result = call(body=recipe("apply", wrap(*ids), base))
        assert result["error"]["code"] == "permission" and not result["events"]
    box = {"op": "box", "size": [100, 100, 100]}
    made = apply(document, [box, dict(box, origin=[200, 0, 0])])
    before = document.revision
    denied = apply(document, wrap(*made["events"][0]["changes"]["created"]))
    assert denied["error"]["code"] == "unsupported_host"
    assert document.revision == before
    assert len(document.scene.groups) == 2


def test_moved_desktop_group_can_be_lifted_and_edited_again(tmp_path):
    cli, _ = binaries()
    src = BUILDING.with_name("grouped-building.fm")
    original = src.read_bytes()
    scene = json.loads(original)["scene"]
    group, = scene["groups"]
    ids = [item["uid"] for item in group["children"]]
    walls = ids[1:]
    dst, edited = tmp_path / "移出.fm", tmp_path / "继续编辑.fm"
    result = execute_cli([cli, "run", "--open", src, "--output", dst],
                         recipe("apply", lift(group["uid"])))
    assert result["events"][0]["changes"]["updated"] == ids
    lifted = json.loads(dst.read_bytes())["scene"]
    assert [item["uid"] for item in lifted["groups"]] == ids
    assert [item["layer"] for item in lifted["groups"]] == ["结构", "围护", "围护"]
    assert [item["material"]["mat"] for item in lifted["groups"]] == ["混凝土", "陶土", "陶土"]
    assert all(row["xform"][12] == 0.5 for row in lifted["groups"])
    resize = {"op": "resize_prism", "target": {"id": walls[0]},
              "x": [0, 2500, 5500, 8000], "y": [0, 900, 2400, 3400], "height": 200}
    execute_cli([cli, "run", "--open", dst, "--output", edited], recipe("apply", [resize]))
    updated = json.loads(edited.read_bytes())["scene"]
    assert updated["dimensions"][1] == lifted["dimensions"][1]
    for i, uid in enumerate(walls):
        dim = updated["dimensions"][i]
        assert abs(dim["b"][2] - (3.4, 3.2)[i]) < 1e-6
        for end in ("a", "b"):
            assert scene["dimensions"][i]["anchors"][end]["path"] == [group["uid"], uid]
            assert dim["anchors"][end]["path"] == [uid]
            assert dim[end][0] == 8.5
    items = native_query(cli, edited, [{"op": "list_dimensions", "limit": 10}])[0]["items"]
    assert [d["paths"] for d in items] == [[[uid], [uid]] for uid in walls]
    assert src.read_bytes() == original
