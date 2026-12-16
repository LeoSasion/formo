# SPDX-License-Identifier: GPL-3.0-or-later
"""Bulk edits operate on stable placements and share the existing document history."""
import json
from pathlib import Path
import subprocess

from core import lazy_mesh
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401

EXAMPLES = Path(__file__).resolve().parents[1] / "examples" / "model"
TRANSLATE = {"op": "translate", "delta": [0, 0, 250]}


def example(stem):
    return json.loads((EXAMPLES / (stem + ".json")).read_bytes())["steps"]


def bulk(targets, edit):
    return {"op": "edit_objects", "targets": targets, "edit": edit}


def test_filtered_floor_is_one_live_history_slot_with_stable_placements(document, tmp_path):
    doc = document
    made = apply(doc, example("column-grid"))
    keys = made["events"][0]["changes"]["created"]
    original = list(doc.scene.groups)
    shared = original[0].mesh
    plan = lazy_mesh.plan_of(shared)
    assert plan is not None
    ids = keys[1001:1501]
    steps = example("raise-columns")
    state = doc.history.state, len(doc.history.undo_stack), doc.scene.version, doc.revision
    assert apply(doc, steps, action="validate", access=False)["ok"]
    preview = apply(doc, steps, action="preview", access=False)
    assert preview["ok"] and not preview["events"]
    assert apply(doc, steps, access=False)["error"]["code"] == "permission"
    assert state == (doc.history.state, len(doc.history.undo_stack), doc.scene.version, doc.revision)
    done = apply(doc, steps)
    assert preview["results"] == done["results"]
    assert done["results"][1] == {"kind": "edited", "count": 500, "first_id": ids[0], "last_id": ids[-1]}
    assert done["results"][3]["id"] == ids[138]
    assert done["events"][0]["changes"]["updated"] == ids and len(doc.history.undo_stack) == state[1] + 1
    assert doc.scene.groups == original and lazy_mesh.plan_of(shared) is plan
    assert all(g.mesh is shared and g.uid == k for g, k in zip(original, keys, strict=True))
    assert all(g.xform.data()[14] == 6.25 for g in original[1001:1501])
    assert original[1000].xform.data()[14] == 3 and original[1501].xform.data()[14] == 9
    failed = apply(doc, steps)
    assert failed["error"]["code"] == "count_mismatch" and failed["error"]["step"] == 1
    assert not failed["results"] and not failed["events"] and done["revision"] == doc.revision
    assert apply(doc, [], action="undo")["events"][0]["changes"]["updated"] == ids
    assert all(g.xform.data()[14] == 6 for g in original[1001:1501])
    assert apply(doc, [], action="redo")["events"][0]["changes"]["updated"] == ids
    path = tmp_path / "原型.fm"
    igz.save_scene(doc.scene, path)
    loaded = Document(path)
    try:
        assert [g.uid for g in loaded.scene.groups] == keys
        assert len({g.mesh for g in loaded.scene.groups}) == 1
        assert [g.uid for g in loaded.scene.groups if g.xform.data()[14] == 6.25] == ids
    finally:
        loaded.close()


def test_last_protected_object_or_callback_failure_cancels_the_entire_edit(document, monkeypatch):
    doc = document
    b = {"op": "box", "name": "X", "size": [200, 300, 400]}
    ids = apply(doc, [dict(b, origin=[i*1000, 0, 0]) for i in range(32)])["events"][0]["changes"]["created"]
    targets = [{"id": k} for k in ids]
    assert apply(doc, [bulk(targets, TRANSLATE)])["ok"]
    assert apply(doc, [], action="undo")["ok"]
    earlier = doc.revision, doc.history.state, doc.scene.version
    stacks = doc.history.undo_stack[:], doc.history.redo_stack[:]
    before = [(g, g.name, g.xform, g.material, g.layer) for g in doc.scene.groups]
    setup = [{"op": "define_layer", "name": "New"}, {"op": "activate_layer", "name": "New"},
             {"op": "define_material", "name": "Panel", "rgb": [103, 141, 152]}]
    edits = [bulk(targets, {"op": "assign_layer", "layer": "New"}),
             bulk({"filter": {"layer": "New"}, "expected": 32}, {"op": "paint", "material": "Panel"}),
             bulk(targets, {"op": "rename", "names": [f"p{i}" for i in range(32)]}),
             bulk(targets, {"op": "rotate_z", "degrees": 90, "pivot": [0, 0]})]

    def unchanged():
        assert before == [(g, g.name, g.xform, g.material, g.layer) for g in doc.scene.groups]
        assert stacks == (doc.history.undo_stack, doc.history.redo_stack)
        assert earlier == (doc.revision, doc.history.state, doc.scene.version)
        assert not doc.scene.layer("New") and "Panel" not in doc.scene.materials
        assert not doc.scene.active_layer
        poll = apply(doc, [{"op": "changes_since", "since": earlier[0]}], action="query")
        assert poll["results"][0]["items"] == []

    doc.scene.groups[-1].locked = True
    locked = apply(doc, setup + edits)
    assert locked["error"]["code"] == "locked" and locked["error"]["item"] == 31
    assert locked["error"]["step"] == len(setup) and not locked["events"]
    unchanged()
    doc.scene.groups[-1].locked = False

    def late():
        assert all(g.material["mat"] == "Panel" and g.layer == "New" for g in doc.scene.groups)
        assert doc.scene.groups[-1].name == "p31"
        raise ValueError("late rejection")

    with monkeypatch.context() as ctx:
        ctx.setattr(doc.history, "_rebind_dimensions", late)
        bad = apply(doc, setup + edits)
        assert bad["error"]["code"] == "commit" and not bad["events"]
    unchanged()
    assert apply(doc, [], action="redo")["ok"]
    assert apply(doc, [], action="undo")["ok"]
    assert apply(doc, setup + edits)["events"][0]["changes"]["updated"] == ids
    assert doc.scene.groups[-1].xform.data()[12:15] == (0., 31., 0.)
    assert apply(doc, [], action="undo")["ok"]
    assert before == [(g, g.name, g.xform, g.material, g.layer) for g in doc.scene.groups]


def test_direct_and_rust_plugin_produce_the_same_native_document(tmp_path):
    cli, guest = binaries()
    files = [tmp_path / name for name in ("in.fm", "direct.fm", "guest.fm")]
    raw, direct, module = files
    made = execute_cli([cli, "run", "--output", raw], recipe("apply", example("column-grid")))
    keys = made["events"][0]["changes"]["created"]
    before = raw.read_bytes()
    done = execute_cli([cli, "run", "--open", raw, "--output", direct], recipe("apply", example("raise-columns")))
    args = {"source_id": keys[-1], "min_mm": [4000, -76000, 6000],
            "max_mm": [100000, 0, 6000], "expected": 500, "delta_mm": TRANSLATE["delta"]}
    cmd = [cli, "run", "--open", raw, "--plugin", guest, "--command", "formo.example.shift_instances"]
    result = execute_cli([*cmd, "--output", module], {"action": "apply", "arguments": args})
    assert done["events"][0]["changes"] == result["events"][0]["changes"]
    assert result["results"] == [done["results"][1]]
    assert module.read_bytes() == direct.read_bytes() and raw.read_bytes() == before
    bad = subprocess.run(cmd, input=json.dumps({"action": "apply", "arguments": dict(args, expected=499)}).encode(),
                         capture_output=True, timeout=30)
    assert bad.returncode == 1 and json.loads(bad.stdout)["error"]["code"] == "count_mismatch"
    assert raw.read_bytes() == before


def test_all_positions_after_edit_match_the_original_grid_and_still_share_one_mesh(document):
    from tests.test_formo_model_grid import positions

    doc = document
    keys = apply(doc, example("column-grid"))["events"][0]["changes"]["created"]
    groups = doc.scene.groups[:]
    expected = positions()
    shape = groups[0].mesh
    fields = {"layer": "东区", "instances_of": {"id": keys[0]}}
    targets = {"filter": fields, "expected": 5000}

    def verify(z_offset):
        assert doc.scene.groups == groups and len(groups) == 5001
        assert groups[0].xform.data()[12:15] == (0., 0., 0.)
        for uid, g, xyz in zip(keys[1:], groups[1:], expected, strict=True):
            x, y, z = xyz
            assert g.xform.data()[12:15] == (x / 1000, y / 1000, z / 1000 + z_offset)
            assert g.name == "圆柱" and g.layer == "东区" and g.mesh is shape and g.uid == uid

    verify(0)
    answer = apply(doc, [bulk(targets, TRANSLATE)])
    assert answer["events"][0]["changes"]["updated"] == keys[1:]
    verify(.25)
    assert apply(doc, [], action="undo")["ok"]
    verify(0)
    assert apply(doc, [], action="redo")["ok"]
    verify(.25)
    assert lazy_mesh.plan_of(shape) is not None
