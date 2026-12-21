# SPDX-License-Identifier: GPL-3.0-or-later
"""A writable group must not bypass its profile's implicit default layer."""

import pytest

from tests.test_formo_model_api import apply, document, recipe  # noqa: F401
from tests.test_formo_model_component_height import resize
from tests.test_formo_model_build_mesh import PANEL
from tests.test_formo_model_dimension_profiles import check_boundary, measure_boundary
from tests.test_formo_model_edit_topology import results
from tests.test_formo_model_fill import FRAME, fill, raise_group
from tests.test_formo_rust_sdk import bound_flags
from tests.test_formo_workbench import request_workbench  # noqa: F401
from tests.test_formo_native_save import connect

SETUP = [
    {"op": "define_layer", "name": "结构"},
    {"op": "activate_layer", "name": "结构"},
    FRAME,
]
LOCK = {"op": "set_layer_state", "name": "Layer 0", "locked": True}
HIDE = {"op": "set_layer_state", "name": "Layer 0", "visible": False}
ALLOW = {"op": "set_layer_state", "name": "Layer 0", "visible": True, "locked": False}
BOX = {"op": "box", "size": [400, 300, 2000], "as": "post"}
CYLINDER = {"op": "cylinder", "radius": 300, "height": 1250, "segments": 64}


@pytest.mark.parametrize("bound", [False, True])
@pytest.mark.parametrize("block", [LOCK, HIDE])
@pytest.mark.parametrize("filled", [False, True])
def test_profiles_follow_effective_layer_state_across_hosts(request, bound, block, filled):
    flags, env = bound_flags(request, bound)
    with connect(*flags, env=env) as call:
        base = call(body=recipe("query"))["revision"]
        prefix = [*SETUP, *([fill({"ref": "slab"})] if filled else [])]
        made = call(body=recipe("apply", prefix, base))
        assert made["ok"], made.get("error")
        target = {"id": made["events"][0]["changes"]["created"][0]}
        op = raise_group(target)[int(filled)]
        before = call(body=recipe("query", [{"op": "measure", "target": target}, {"op": "layers"}]))
        assert before["ok"], before.get("error")
        for action in ("validate", "preview", "apply"):
            reply = call(body=recipe(action, [block, op], before["revision"]))
            assert reply["error"]["code"] == "layer" and reply["error"]["step"] == 1
            assert (
                not reply["results"] and not reply["events"] and reply["revision"] == before["revision"]
            )
            assert (
                call(body=recipe("query", [{"op": "measure", "target": target}, {"op": "layers"}]))
                == before
            )
        locked = call(body=recipe("apply", [block], before["revision"]))
        assert locked["ok"]
        failed = call(body=recipe("apply", [op], locked["revision"]))
        assert failed["error"]["code"] == "layer" and not failed["events"]
        done = call(body=recipe("apply", [ALLOW, op], locked["revision"]))
        assert done["ok"] and len(done["events"]) == 1
        undo = call(body=recipe("undo", base=done["revision"]))
        failed = call(body=recipe("apply", [op], undo["revision"]))
        assert failed["error"]["code"] == "layer" and not failed["events"]
        assert call(body=recipe("redo", base=undo["revision"]))["ok"]


@pytest.mark.parametrize("block", [LOCK, HIDE])
def test_new_profiles_and_measured_boundaries_are_atomic(document, block):
    plan = [*SETUP, block, fill({"ref": "slab"})]
    denied = apply(document, plan)
    assert denied["error"]["code"] == "layer" and not denied["events"]
    assert not document.scene.groups and not document.history.undo_stack
    results(document, SETUP)
    (group,) = document.scene.groups
    expected = measure_boundary(document.scene, group)
    before = group.mesh, document.revision, len(document.history.undo_stack)
    flat, raised = raise_group({"id": group.uid})[:2]
    reply = apply(document, [flat, block, raised])
    assert reply["error"]["code"] == "layer" and reply["error"]["step"] == 2
    assert not reply["results"] and not reply["events"]
    assert before == (group.mesh, document.revision, len(document.history.undo_stack))
    check_boundary(document.scene, expected)
    results(document, [flat, block, ALLOW, raised])
    check_boundary(document.scene, expected)


@pytest.mark.parametrize("bound", [False, True])
@pytest.mark.parametrize("block", [LOCK, HIDE])
def test_height_changes_must_respect_the_layers_of_the_internal_surfaces(request, bound, block):
    flags, env = bound_flags(request, bound)
    with connect(*flags, env=env) as call:
        base = call(body=recipe("query"))["revision"]
        ref = {"ref": "post"}
        objects = [
            *SETUP[:2],
            BOX,
            {"op": "make_component", "target": ref},
            {"op": "instance", "target": ref, "origin": [500, 0, 0]},
            CYLINDER,
        ]
        made = call(body=recipe("apply", objects, base))
        assert made["ok"], made.get("error")
        ids = made["events"][0]["changes"]["created"]
        root, peer, can = targets = [{"id": uid} for uid in ids]
        query = recipe(
            "query",
            [
                {"op": "read_dependencies", "targets": targets},
                {"op": "read_meshes", "targets": targets},
                {"op": "layers"},
            ],
        )
        before = call(body=query)
        assert before["results"][0]["affected"]["layers"] == ["Layer 0", "结构"]
        height = {"op": "set_height", "target": can, "height": 1900}
        shared = resize(peer, expected=2)
        for action in ("validate", "preview", "apply"):
            for earlier, op in ((height, shared), (shared, height)):
                denied = call(body=recipe(action, [earlier, block, op], made["revision"]))
                assert not denied["ok"] and not denied["events"] and not denied["results"]
                assert denied["error"]["code"] == "layer" and denied["error"]["step"] == 2
                assert call(body=query) == before
        locked = call(body=recipe("apply", [block], made["revision"]))
        assert locked["ok"]
        # A new placement of an existing definition writes only the active group layer.
        new_placement = {"op": "instance", "target": root, "origin": [1200, 0, 0]}
        placed = call(body=recipe("preview", [new_placement], locked["revision"]))
        assert placed["ok"] and not placed["events"] and placed["revision"] == locked["revision"]
        for op in (height, shared, resize(root, expected=2)):
            assert call(body=recipe("apply", [op], locked["revision"]))["error"]["code"] == "layer"
        current = call(body=query)
        allowed = call(body=recipe("apply", [ALLOW, height, shared], locked["revision"]))
        assert allowed["ok"] and len(allowed["events"]) == 1
        assert sorted(allowed["events"][0]["changes"]["updated"]) == sorted(ids)
        after = call(body=query)
        assert after["results"][1] != current["results"][1]
        undo = call(body=recipe("undo", base=allowed["revision"]))
        assert undo["ok"] and call(body=query)["results"] == current["results"]
        assert call(body=recipe("apply", [shared], undo["revision"]))["error"]["code"] == "layer"
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert redo["ok"] and call(body=query)["results"] == after["results"]


@pytest.mark.parametrize("bound", [False, True])
@pytest.mark.parametrize("block", [LOCK, HIDE])
def test_primitive_construction_and_fully_assigned_mesh_have_distinct_dependencies(request, bound, block):
    flags, env = bound_flags(request, bound)
    with connect(*flags, env=env) as call:
        base = call(body=recipe("query"))["revision"]
        prefix = [*SETUP[:2], block]
        for op in (
            BOX,
            CYLINDER,
            FRAME,
            {"op": "rectangle", "size": [100, 200]},
            {"op": "polygon", "vertices": [[0, 0], [100, 0], [100, 200]]},
            PANEL,
        ):
            denied = call(body=recipe("apply", [*prefix, op], base))
            assert denied["error"]["code"] == "layer" and denied["error"]["step"] == 3, op["op"]
            assert not denied["results"] and not denied["events"] and denied["revision"] == base
        sheet = {"points": [[0, 0, 0], [100, 0, 0], [100, 100, 0]], "faces": [[[0, 1, 2]]]}
        attrs = {
            "edges": [{"edge": i, "layer": "结构"} for i in range(3)],
            "faces": [{"face": 0, "layer": "结构"}],
        }
        explicit = dict(PANEL, mesh=sheet, attributes=attrs)
        follow = {"op": "read_dependencies", "targets": [{"ref": explicit["as"]}]}
        result = call(body=recipe("apply", [*prefix, explicit, follow], base))
        assert result["ok"] and result["results"][-1]["affected"]["layers"] == ["结构"]
        allowed = call(body=recipe("apply", [ALLOW, BOX], result["revision"]))
        assert allowed["ok"] and len(allowed["events"]) == 1
