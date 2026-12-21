# SPDX-License-Identifier: GPL-3.0-or-later
"""A public WASM guest proposes local edits anchored to a verified source graph."""
import os
import subprocess
from urllib.parse import urlsplit

import pytest

from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_build_mesh import NONMANIFOLD, PANEL, SPLIT
from tests.test_formo_model_edit_topology import graph, results
from tests.test_formo_model_object_state import edit
from tests.test_formo_model_topology import meshes
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import INSPECT, bound_flags, guest, inspect
from tests.test_formo_workbench import request_workbench  # noqa: F401


ALIGN = "formo.solid.align"
WRONG = dict(SPLIT, faces=[[[0, 1, 2]], [[0, 3, 2]]], soft=[2], hidden=[0])
FACE = {"op": "build_mesh", "mesh": WRONG}


def align(handles, action="query", base=None, face=0):
    return {"action": action, "arguments": {"seeds": [{"face": face, "handle": h} for h in handles]},
            **({"base": base} if base else {})}


@pytest.mark.parametrize("bound", [False, True])
def test_public_sdk_repairs_two_and_rolls_back_on_locked_last_group(request, bound):
    flags, env = bound_flags(request, bound)
    with connect(*flags, env=env) as call:
        base = call(body=recipe("query"))["revision"]
        last = {"ref": "last"}
        created = call(body=recipe("apply", [FACE, FACE, dict(FACE, **{"as": "last"}),
                                             edit([last], "locked")], base))
        assert created["ok"], created.get("error")
        ids = created["events"][0]["changes"]["created"]
        base = created["revision"]
        query = recipe("query", [meshes(*({"id": uid} for uid in ids))])
        before = call(body=query)
        inspection = inspect(ids)
        inspection["arguments"]["with_handles"] = True
        lookup = call(INSPECT, inspection)
        assert lookup["ok"] and lookup["plugin"]["source_revision"] == base
        handles = [row["handle"] for row in lookup["plugin"]["data"]["instances"]]
        assert handles == [row["handle"] for row in before["results"][0]["instances"]]
        assert all("handle" not in row for row in call(INSPECT, inspect(ids))["plugin"]["data"]["instances"])
        invalid = inspect(ids)
        invalid["arguments"]["with_handles"] = 1
        assert call(INSPECT, invalid)["error"]["code"] == "plugin_arguments"
        assert call(ALIGN, align(handles, "apply", base))["error"]["code"] == "locked"
        assert call(body=query) == before
        handles = handles[:2]
        assert call(ALIGN, align(handles, "apply"))["error"]["code"] == "base_required"
        assert call(ALIGN, align(handles, face=77))["error"]["code"] == "face"
        assert call(ALIGN, align([dict(handles[0], stamp="stale")]))["error"]["code"] == "conflict"
        proposal = call(ALIGN, align(handles))
        assert proposal["ok"] and not proposal["results"] and not proposal["events"]
        assert proposal["plugin"]["data"]["patches"] == [
            {"id": uid, "connected": 2, "reference": 0, "reverse": [1]} for uid in ids[:2]]
        check = call(ALIGN, align(handles, "validate", base))
        assert check["ok"] and not check["results"] and "plugin" not in check
        dry = call(ALIGN, align(handles, "preview", base))
        assert dry["plugin"] == proposal["plugin"]
        assert call(body=query) == before
        changed = call(ALIGN, align(handles, "apply", base))
        assert changed["ok"], changed.get("error")
        assert changed["plugin"] == dry["plugin"] and changed["results"] == dry["results"]
        assert len(changed["events"]) == 1
        assert set(changed["events"][0]["changes"]["updated"]) == set(ids[:2])
        assert call(ALIGN, align(handles, "apply", base))["error"]["code"] == "conflict"
        assert call(ALIGN, align(handles, "apply", changed["revision"]))["error"]["code"] == "conflict"
        after = call(body=query)
        assert [r["same_direction"] for r in call(INSPECT, inspect(ids))["plugin"]["data"]["definitions"]] == [[], [], [2]]
        for i, pair in enumerate(zip(before["results"][0]["definitions"], after["results"][0]["definitions"])):
            a, b = pair
            if i == 2:
                assert a == b
            else:
                assert b == dict(a, faces=[a["faces"][0], [[0, 2, 3]]])
        back = call(body=recipe("undo", base=changed["revision"]))
        assert back["ok"] and call(body=query)["results"] == before["results"]
        again = call(body=recipe("redo", base=back["revision"]))
        assert again["ok"] and call(body=query)["results"] == after["results"]


def test_cli_mcp_live_reopen_keep_unrelated_components_and_attribution(document, tmp_path):
    cli, _ = binaries()
    # A disconnected three-way edge is legal. Do not change its incidence or let
    # it block fixing an otherwise orientable sheet in the same group.
    mesh = dict(WRONG, points=WRONG["points"]+[[x+3000, y, z] for x, y, z in NONMANIFOLD["points"]],
                faces=WRONG["faces"]+[[[i+4 for i in f[0]]] for f in NONMANIFOLD["faces"]],
                edges=[[9, 10]], soft=[3], hidden=[0])
    results(document, [dict(PANEL, mesh=mesh)])
    target = {"id": document.scene.groups[0].uid}
    handle, raw = graph(document, target)
    src, dst = tmp_path / "original.fm", tmp_path / "aligned.fm"
    igz.save_scene(document.scene, src)
    args = ["--plugin", guest(), "--open", src]
    preview = execute_cli([cli, "run", *args, "--command", ALIGN], align([handle], "preview", face=1))
    assert preview["plugin"]["data"]["patches"][0]["reverse"] == [0]
    with connect(*args) as call:
        assert call(ALIGN, align([handle], "apply", preview["revision"]))["error"]["code"] == "permission"
        assert call(ALIGN, align([handle], face=2))["error"]["code"] == "non_manifold"
        assert call(ALIGN, align([handle], "preview", face=1))["results"] == preview["results"]
    saved = execute_cli([cli, "run", *args, "--command", ALIGN, "--output", dst],
                        align([handle], "apply", face=1))
    assert saved["results"] == preview["results"]
    after = Document(dst)
    try:
        changed, data = graph(after, target)
        assert changed == saved["results"][0]["handle"]
        assert data == dict(raw, faces=[[[raw["faces"][0][0][i] for i in [0, 2, 1]]], *raw["faces"][1:]])
    finally:
        after.close()


@pytest.mark.parametrize("scope", ["group", "instance", "definition", "nested", "nested_instance"])
def test_desktop_public_plugin_uses_the_displayed_session(request_workbench, document, tmp_path, scope):
    from core.group import Group
    from tests.test_formo_model_component_height import family
    binary = os.environ.get("FORMO_WORKBENCH_TESTS")
    if not binary:
        pytest.skip("Build the Rust desktop library tests")
    web = request_workbench
    headers = {"X-Formo-Client": "desktop"}
    steps = [FACE] if scope in ("group", "nested") else family([dict(FACE, **{"as": "panel"})])
    nested = scope in ("nested", "nested_instance")
    if nested:
        results(document, steps)
        root = Group(name="Patch")
        root.adopt(list(document.scene.groups))
        root.component = False
        document.scene.groups[:] = [root]
        source = tmp_path / "source.fm"
        igz.save_scene(document.scene, source)
        state = web("/api/session/open?name=source.fm&sync=1", source.read_bytes(),
                    "application/octet-stream", **headers)
        ids = [leaf.uid for leaf in root.children]
        targets = [{"root_id": root.uid, "path": [uid]} for uid in ids]
        created = state
    else:
        state = web("/api/session?sync=1", {"kind": "new"}, **headers)
    route = "/api/session/" + state["session"] + "/model"
    if not nested:
        created = web(route, recipe("apply", steps, state["revision"]), **headers)
        ids = created["events"][0]["changes"]["created"]
        targets = [{"id": uid} for uid in ids]
    env = {**os.environ, "FORMO_TEST_ALIGN_SCOPE": scope, "FORMO_WASM_PLUGINS": guest(), "FORMO_WASM_ALLOW_MODELING": "1",
           "FORMO_TEST_SESSION": state["session"], "FORMO_TEST_LOOPBACK_PORT": str(urlsplit(web.base).port),
           "FORMO_TEST_REVISION": created["revision"]}
    test = "app::python_console::plugins::live_tests::live_desktop_align"
    p = subprocess.run([binary, "--ignored", "--exact", test], env=env, capture_output=True, timeout=55)
    assert p.returncode == 0 and b"1 passed" in p.stdout, "Desktop repair round trip failed"
    report = web(route, recipe("query", [meshes(*targets)]), **headers)
    data = report["results"][0]
    single_index = {"instance": 1, "nested_instance": 0}.get(scope)
    assert len(data["definitions"]) == (2 if single_index is not None else 1)
    for i, item in enumerate(data["instances"]):
        mesh = data["definitions"][item["definition"]]
        assert item["object"]["id"] == ids[i]
        if single_index is not None and i != single_index:
            assert mesh["faces"] == WRONG["faces"]
        else:
            assert mesh["faces"] == [[[0, 1, 2]], [[0, 2, 3]]]


def test_dense_authored_sheet_uses_bounded_loop_work():
    # More than twelve thousand corners, fewer than four thousand vertices.
    # Vertex-only budgeting used to refuse this valid local repair.
    n = 56
    points = [[250*x, 250*y, 0] for y in range(n+1) for x in range(n+1)]
    faces = []
    for i in range(n*n):
        y, x = divmod(i, n)
        a = y*(n+1)+x
        ring = [a, a+1, a+n+2, a+n+1]
        if (x+y) % 2:
            ring[1:] = reversed(ring[1:])
        faces.append([ring])
    with connect("--allow-modeling", "--plugin", guest()) as call:
        base = call(body=recipe("query"))["revision"]
        shape = {"op": "build_mesh", "mesh": {"points": points, "faces": faces}}
        created = call(body=recipe("apply", [shape], base))
        uid, = created["events"][0]["changes"]["created"]
        read = recipe("query", [meshes({"id": uid})])
        source = call(body=read)
        handle = source["results"][0]["instances"][0]["handle"]
        reply = call(ALIGN, align([handle], "apply", created["revision"]))
        assert reply["ok"], reply.get("error")
        patch, = reply["plugin"]["data"]["patches"]
        assert patch["connected"] == n*n
        assert patch["reverse"] == [i for i in range(n*n) if sum(divmod(i, n)) % 2]
        assert call(body=recipe("undo", base=reply["revision"]))["ok"]
        assert call(body=read)["results"] == source["results"]
