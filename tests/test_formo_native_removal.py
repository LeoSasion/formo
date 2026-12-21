# SPDX-License-Identifier: GPL-3.0-or-later
"""A specific native selection can be removed once without cascading to dependents."""
import json
from pathlib import Path
import subprocess

import pytest

from formats import igz
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_files import native_query
from tests.test_formo_model_painted_primitives import painted
from tests.test_formo_native_save import connect

BUILDING = Path(__file__).with_name("data") / "standalone" / "revised-building.fm"


def grants(*ids):
    return [arg for uid in ids for arg in ("--allow-remove", uid)]


def step(*ids):
    return [{"op": "remove_objects", "ids": list(ids)}]


def model(call):
    tool, = [item for item in call(method="tools/list")["tools"] if item["name"] == "formo_model"]
    return tool.get("_meta", {}).get("formo/confirmedRemovalCount")


@pytest.mark.parametrize("compact", [False, True])
def test_removal_grant_is_separate_exact_and_consumed_only_by_an_accepted_edit(tmp_path, compact):
    cli, _ = binaries()
    original = BUILDING.read_bytes()
    doc = json.loads(original)["scene"]
    slab, north, south, west, east, owner, b, c = (g["uid"] for g in doc["groups"])
    flags = ["--open", BUILDING]
    removal = step(c, south)
    rejected = tmp_path / "不能发布.fm"
    for extra in [[], grants(c), grants(east, c), grants(south, c, west)]:
        proc = subprocess.run([cli, "run", *flags, *extra, "--output", rejected],
                              input=json.dumps(recipe("apply", removal)).encode(), capture_output=True, timeout=15)
        assert proc.returncode and not rejected.exists()
        assert json.loads(proc.stdout)["error"]["code"] == "permission"
    with connect(*flags, "--allow-modeling") as call:
        base = call(body=recipe("query"))["revision"]
        assert model(call) is None
        assert call(body=recipe("apply", removal, base))["error"]["code"] == "permission"
    ids = grants(south, c)
    first = tmp_path / "CLI-门窗.fm"
    expected = execute_cli([cli, "run", *flags, *ids, "--output", first], recipe("apply", removal))
    assert expected["events"][0]["source"]["entry"] == "cli"
    assert expected["events"][0]["changes"]["removed"] == [c, south]
    query = [{"op": "list"}, {"op": "list_dimensions", "limit": 10}]
    prior = native_query(cli, BUILDING, query)
    answer = native_query(cli, first, query)
    assert answer[1] == prior[1]
    assert [g["id"] for g in answer[0]["items"]] == [slab, north, west, east, owner, b]
    mcp = tmp_path / "MCP-门窗.fm"
    options = ["--compact"] if compact else []
    with connect(*flags, "--allow-modeling", *ids, "--allow-save", "--output", mcp, *options) as call:
        assert model(call) == 2
        state = call(body=recipe("query", query))
        base = state["revision"]
        assert state["results"] == prior
        for action in ("preview", "validate"):
            check = call(body=recipe(action, removal, base))
            assert check["ok"] and not check["events"] and check["revision"] == base
        for subset in [step(c), step(c, c), step(south, b), step(south, c, west),
                       [*removal, {"op": "list"}]]:
            bad = call(body=recipe("apply", subset, base))
            assert bad["error"]["code"] == "permission" and not bad["events"]
        assert call(body=recipe("apply", removal, "stale"))["error"]["code"] == "conflict"
        assert call(body=recipe("query", query)) == state
        issued = dict(recipe("apply", removal, base), operation_id=f"{71:032x}")
        done = call(body=issued)
        # A lost reply never authorizes another delete. The ordinary
        # write grant is enough to probe this ID without replaying the edit.
        assert call(body=issued)["error"]["code"] == "permission"
        receipt = call(body=dict(recipe("query"), operation_id=issued["operation_id"]))
        assert receipt["error"]["code"] == "operation_used" and not receipt["events"]
        assert receipt["operation_revision"] == done["revision"]
        event, = done["events"]
        assert event["source"]["entry"] == "mcp"
        assert event["changes"] == expected["events"][0]["changes"]
        assert done["results"] == expected["results"]
        assert call(body=recipe("query", query))["results"] == answer
        assert model(call) is None
        back = call(body=recipe("undo", base=done["revision"]))
        assert back["events"][0]["changes"]["created"] == [c, south]
        assert call(body=recipe("query", query))["results"] == prior
        assert call(body=recipe("apply", removal, back["revision"]))["error"]["code"] == "permission"
        redo = call(body=recipe("redo", base=back["revision"]))
        assert redo["events"][0]["changes"] == event["changes"]
        assert call("save_document", {"base": redo["revision"]})["saved"]
    assert first.read_bytes() == mcp.read_bytes()
    assert native_query(cli, mcp, query) == answer
    assert BUILDING.read_bytes() == original


def test_flags_must_be_explicit_before_a_local_session_is_started():
    cli, _ = binaries()
    for flags in [
        ["run"], ["mcp", "--open", BUILDING], ["mcp", "--allow-modeling", "--workbench"],
        ["run", "--open", BUILDING, "--command", "some.plugin"],
        ["run", "--open", BUILDING, *grants("same")],
    ]:
        result = subprocess.run([cli, *flags, *grants("same")], input=b"", capture_output=True, timeout=15)
        assert result.returncode and b"--allow-remove" in result.stderr


def test_unrelated_write_then_undo_cannot_revive_an_old_confirmation():
    south = json.loads(BUILDING.read_bytes())["scene"]["groups"][2]["uid"]
    with connect("--open", BUILDING, "--allow-modeling", *grants(south)) as call:
        first = call(body=recipe("query"))
        assert model(call) == 1
        wrote = call(body=recipe("apply", [{"op": "box", "size": [100, 100, 100]}], first["revision"]))
        assert wrote["ok"] and model(call) is None
        back = call(body=recipe("undo", base=wrote["revision"]))
        assert back["ok"] and model(call) is None
        denied = call(body=recipe("apply", step(south), back["revision"]))
        assert denied["error"]["code"] == "permission"
        assert call(body=recipe("redo", base=back["revision"]))["ok"]

@pytest.mark.parametrize("layer, setting", [("边线", {"locked": True}), ("内饰", {"visible": False})])
def test_a_protected_mesh_below_one_instance_refuses_the_whole_request(document, tmp_path, layer, setting):
    cli, _ = binaries()
    targets, _ = painted(document, "shared-columns")
    steps = [{"op": "box", "size": [300, 200, 200]}, {"op": "set_layer_state", "name": layer, **setting}]
    extra, = apply(document, steps)["events"][0]["changes"]["created"]
    choice = [extra, targets[-1]["id"]]
    source = tmp_path / "锁定属性.fm"
    igz.save_scene(document.scene, source, fmt="json")
    output = tmp_path / "副本.fm"
    prior = native_query(cli, source, [{"op": "list"}])
    with connect("--open", source, "--allow-modeling", *grants(*choice),
                 "--allow-save", "--output", output) as call:
        state = call(body=recipe("query", [{"op": "list"}]))
        assert state["results"] == prior
        for action in ["validate", "preview", "apply"]:
            refused = call(body=recipe(action, step(*choice), state["revision"]))
            assert refused["error"]["code"] == "layer" and refused["error"]["item"] == 1
            assert refused["revision"] == state["revision"] and not refused["events"]
            assert model(call) == len(choice)
        assert call("save_document", {"base": state["revision"]})["saved"]
        assert call(body=recipe("query", [{"op": "list"}])) == state
    assert json.loads(output.read_bytes()) == json.loads(source.read_bytes())
    assert native_query(cli, output, [{"op": "list"}]) == prior


def test_reopen_after_removing_copy_then_fork_only_the_dimensioned_post(tmp_path):
    """Second desktop process in the 6c4cf175 release walkthrough."""
    cli, _ = binaries()
    original = BUILDING.read_bytes()
    ids = {g["name"]: g["uid"] for g in json.loads(original)["scene"]["groups"]}
    post = {"id": ids["柱 2"]}
    query = [{"op": "list_dimensions", "limit": 10}, {"op": "measure", "target": post},
             {"op": "measure", "target": {"id": ids["柱"]}}]
    first = tmp_path / "纠正误画.fm"
    execute_cli([cli, "run", "--open", BUILDING, *grants(ids["柱 3"]), "--output", first],
                recipe("apply", step(ids["柱 3"])))
    prior = native_query(cli, BUILDING, query)
    assert native_query(cli, first, query) == prior
    edit = [{"op": "make_unique", "target": post},
            {"op": "set_component_height", "target": post, "expected": 1, "height": 3600}]
    second = tmp_path / "续改柱.fm"
    execute_cli([cli, "run", "--open", first, "--output", second], recipe("apply", edit))
    now = native_query(cli, second, query)
    assert len(prior[0]["items"]) == len(now[0]["items"]) == 4
    (a, b), = [(a, b) for a, b in zip(prior[0]["items"], now[0]["items"]) if a != b]
    assert a["paths"] == b["paths"] == [[post["id"]], [post["id"]]]
    assert a["length_m"] == prior[1]["geometry"]["bounds"][1][2] == 3.200000047683716
    assert b["length_m"] == now[1]["geometry"]["bounds"][1][2] == 3.5999999046325684
    start, end = a["anchors_m"]
    assert dict(a, length_m=b["length_m"], anchors_m=[start, [*end[:2], b["length_m"]]]) == b
    assert prior[2] == now[2]
    copy = tmp_path / "对照.fm"
    with connect("--open", first, "--allow-modeling", "--allow-save", "--output", copy) as call:
        base = call(body=recipe("query"))["revision"]
        r = call(body=recipe("apply", edit, base))
        assert r["events"][0]["changes"]["updated"] == [post["id"]]
        back = call(body=recipe("undo", base=r["revision"]))
        assert call(body=recipe("query", query))["results"] == prior
        redo = call(body=recipe("redo", base=back["revision"]))
        assert call(body=recipe("query", query))["results"] == now
        assert call("save_document", {"base": redo["revision"]})["saved"]
    assert second.read_bytes() == copy.read_bytes()
    assert BUILDING.read_bytes() == original
