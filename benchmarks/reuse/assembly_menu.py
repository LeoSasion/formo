# SPDX-License-Identifier: GPL-3.0-or-later
"""Whole-building menu transforms on the same real FM trees as the command API."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path

from agent import encode_sorted, recipe
from assemblies import reference
from core.group import iter_placements
from hierarchy import EXAMPLE, model
from samples import sample
from scripts.formo_workbench import Document
from scripts.workbench_model_api import ModelBatch, execute


def run(path, unified):
    uid, tip, page, n, expected = reference(path)
    doc = Document(path)
    try:
        root, = doc.scene.groups
        assert root.uid == uid and not doc.history.undo_stack
        saved = [(group, group.uid, group.mesh, group.xform, group.hidden, group.locked,
                  group.layer, group.material) for group, _ in iter_placements(root) if group is not root]
        identities = [g.uid for g, *_ in saved]
        print(json.dumps({"columns": n, "sha256": sha256(path.read_bytes()).hexdigest(),
                          "path_ids": sha256(encode_sorted(identities)).hexdigest()}), flush=True)
        target = {"id": uid}
        checks = [{"op": "measure", "target": target}, page]

        def call(instruction):
            doc.command(instruction)
            doc.api_generation += 1
            return doc.revision

        def check(label):
            geometry, world, pose = expected[label]
            assert list(root.xform.data()[12:15]) == pose["origin"]
            reply = execute(doc, recipe(checks, base=doc.revision), allow_edit=False)
            assert reply["ok"] and not reply["events"]
            measured, listing = json.loads(json.dumps(reply["results"]))
            assert measured["geometry"] == geometry
            entry, = listing["items"]
            assert entry["world"] == world and entry["id"] == tip
            assert all(g.uid == key and g.mesh is mesh and g.xform is mat and g.hidden == hidden
                       and g.locked == locked and g.layer == layer and g.material is paint
                       for g, key, mesh, mat, hidden, locked, layer, paint in saved)
            assert len(doc.history.undo_stack) == int(label != "initial")
            return [measured, listing, root.xform.data()]

        start = check("initial")
        moves = {
            "move": {"op": "move", "ids": [uid, uid], "delta": [2, -3, 1]},
            "turn": {"op": "rotate", "ids": [uid], "axis": [1, 0, 0], "center": [0, 0, 0], "angle_deg": 90},
        }
        for label, command in moves.items():
            def verify(result):
                assert doc.revision == result and doc.scene.selection == {root}
                assert isinstance(doc.history.undo_stack[-1], ModelBatch) == unified
                after = check(label)
                call({"op": "undo"})
                assert check("initial") == start
                call({"op": "redo"})
                assert check(label) == after
                call({"op": "undo"})
                assert check("initial") == start
                if unified:
                    changed = {"op": "changes_since", "since": result}
                    reply = execute(doc, recipe([changed], base=doc.revision), allow_edit=False)
                    items = reply["results"][0]["items"]
                    assert [e["action"] for e in items] == ["undo", "redo", "undo"]
                    assert all(e["changes"]["updated"] == [uid] for e in items)
                return {"count": n, "digest": sha256(encode_sorted(after)).hexdigest()}

            case = ("small." if n == 6 else "large.") + label
            result = sample(case, lambda _: call(command), verify)
            assert "digest" in result
    finally:
        doc.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--unified", action="store_true")
    args = parser.parse_args()
    path = Path(os.environ["FORMO_HIERARCHY_FILE"])
    model(path)
    run(EXAMPLE, args.unified)
    run(path, args.unified)
