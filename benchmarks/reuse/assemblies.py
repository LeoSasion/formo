# SPDX-License-Identifier: GPL-3.0-or-later
"""Whole assembly transforms against workbench matrices and per-vertex bounds."""
from hashlib import sha256
import json
import os
from pathlib import Path
from time import monotonic

from agent import encode, encode_sorted, recipe, report, routes
from hierarchy import EXAMPLE, model, pose
from samples import sample


def reference(path):
    from PySide6.QtGui import QMatrix4x4
    from core.group import iter_placements, placement_points
    from scripts.formo_workbench import Document

    doc = Document(path)
    try:
        root, = doc.scene.groups
        matrix = root.xform
        last = root.children[-1]
        child = last.children[-1]
        count = len(root.children) * len(last.children)
        assert count in (6, 5000)
        shift, turn, mirror = QMatrix4x4(), QMatrix4x4(), QMatrix4x4()
        shift.translate(2, -3, 1)
        turn.rotate(90, 1, 0, 0)
        mirror.translate(0, 2, 0)
        mirror.scale(1, -1, 1)
        expected = {}
        for name, transform in [("initial", matrix), ("turn", turn * matrix), ("mirror", mirror * matrix),
                                ("move", shift * matrix), ("recipe", mirror * turn * shift * matrix)]:
            root.xform = transform
            points = placement_points(root).astype("float32")
            world = dict(iter_placements(root))
            assert len(world) == count + len(root.children) + 1
            assert len({g.mesh for g in world}) == 3
            assert len(points) == 8 * count
            geometry = {"vertices": len(points), "edges": 12 * count, "faces": 6 * count,
                        "bounds": [points.min(axis=0).tolist(), points.max(axis=0).tolist()]}
            expected[name] = (geometry, pose(world[child]), pose(transform))
        page = {"op": "list_children", "target": {"id": root.uid}, "path": [last.uid],
                "offset": len(last.children) - 1, "limit": 1}
        return root.uid, child.uid, page, count, expected
    finally:
        doc.close()


def run(path, small=False):
    uid, tip, page, count, expected = reference(path)
    assert (count == 6) == small
    data = path.read_bytes()
    print(json.dumps({"columns": count, "bytes": len(data), "sha256": sha256(data).hexdigest()}), flush=True)
    target = {"id": uid}
    measure = {"op": "measure", "target": target}
    checks = [measure, page, {"op": "get", "target": target}]
    move = {"op": "translate", "target": target, "delta": [2000, -3000, 1000]}
    turn = {"op": "rotate", "axis": "x", "degrees": 90, "pivot": [0, 0, 0]}
    mirror = {"op": "mirror", "axis": "y", "at": 1000}
    chain = [measure, move, {**turn, "target": target}, {**mirror, "target": target}, measure, page]

    def exercise(name, call, guest=False, report_child=None, refresh=None):
        rev = call(recipe())["revision"]
        tick = 0.

        def begin():
            nonlocal tick
            if refresh and monotonic() - tick > 1:
                refresh()
                tick = monotonic()
            return rev

        def key(label, wasm=False):
            return name + "." + ("plugin-" if wasm else "") + ("small-" if small else "") + label

        def state(label):
            reply = call(recipe(checks, base=begin()))
            assert reply["ok"] and not reply["events"] and reply["revision"] == rev
            info, branch, record = json.loads(encode(reply["results"]))
            geometry, world, origin = expected[label]
            assert info["geometry"] == geometry and info["id"] == uid
            row, = branch["items"]
            assert row["id"] == tip and row["world"] == world
            obj = record["object"]
            assert obj["id"] == uid and obj["translation"] == origin["origin"]
            return [info, branch, record]

        start = state("initial")

        def replay(action):
            nonlocal rev
            r = call(recipe(action=action, base=begin()))
            assert r["ok"] and r["revision"] != rev and r["events"][0]["changes"]["updated"] == [uid]
            rev = r["revision"]

        def trace(label, steps, plugin=None):
            preview = call(recipe(steps, "preview", begin()))
            assert preview["ok"] and not preview["events"] and preview["revision"] == rev
            assert state("initial") == start

            def verify(result):
                nonlocal rev
                assert result["ok"] and result["results"] == preview["results"], result.get("error")
                assert result["revision"] != rev and len(result["events"]) == 1
                rev = result["revision"]
                changes = result["events"][0]["changes"]
                assert changes["updated"] == [uid] and not changes["removed"] and not changes["created"]
                moved = state(label)
                if label == "recipe":
                    rows = json.loads(encode(result["results"]))
                    assert rows[0] == start[0] and rows[-2:] == moved[:2]
                replay("undo")
                assert state("initial") == start
                values = [result["results"], changes, start, moved]
                return {"count": count, "digest": sha256(encode_sorted(values)).hexdigest()}

            direct = sample(key(label), lambda base: call(recipe(steps, "apply", base)), verify, begin)
            assert "digest" in direct
            if guest and plugin:
                command, args = plugin
                wasm = sample(key(label, True), lambda base: call(
                    {"action": "apply", "arguments": args, "base": base}, command), verify, begin)
                assert wasm == direct
            replay("redo")
            state(label)
            replay("undo")
            assert state("initial") == start

        def bulk(edit):
            return [{"op": "edit_objects", "targets": [target], "edit": edit}]

        trace("turn", bulk(turn), ("formo.example.rotate_instances", {
            "targets": [target], "axis": "x", "degrees": 90, "pivot_mm": [0, 0, 0]}))
        if not small:
            trace("mirror", bulk(mirror), ("formo.example.mirror_instances", {
                "targets": [target], "axis": "y", "at_mm": 1000}))
            trace("move", [move])
            trace("recipe", chain)

            def queried(reply):
                assert reply["ok"] and reply["revision"] == rev and not reply["events"]
                assert json.loads(encode(reply["results"])) == start[:1]
                return {"count": count, "digest": sha256(encode_sorted(start[0])).hexdigest()}

            check = sample(key("measure"), lambda base: call(recipe([measure], base=base)), queried, begin)
            assert "digest" in check
            abort = [move, {**move, "delta": [100_000_000_000, 0, 0]}]

            def rejected(reply):
                assert not reply["ok"] and reply["revision"] == rev and not reply["results"] and not reply["events"]
                error = reply["error"]
                assert (error["code"], error["step"]) == ("precision", 1)
                assert state("initial") == start
                return {"count": 0, "digest": sha256(encode_sorted(error)).hexdigest()}

            failed = sample(key("abort"), lambda base: call(recipe(abort, "apply", base)), rejected, begin)
            assert "digest" in failed
            replay("redo")
            state("recipe")
            replay("undo")
            assert state("initial") == start
        if report_child:
            report(report_child, "native", name)

    routes(exercise, heartbeat=True, document=path)
    assert path.read_bytes() == data


if __name__ == "__main__":
    large = Path(os.environ["FORMO_HIERARCHY_FILE"])
    model(large)
    run(EXAMPLE, small=True)
    run(large)
