# SPDX-License-Identifier: GPL-3.0-or-later
"""Group attributes in the workbench, including stable ID order and history."""
import argparse

from PySide6.QtGui import QMatrix4x4, QVector3D

from core.group import Group
from core.layers import Layer
from samples import sample
from scripts.formo_workbench import Document
from scripts.workbench_model_api import execute


def run(doc, scenario, operation, version, events):
    scene = doc.scene
    groups = scene.groups[:]
    targets = list(reversed(groups[1:]))
    ids = [g.uid for g in targets]
    flag = {"hide": "hidden", "show": "hidden", "lock": "locked", "unlock": "locked"}.get(operation)
    enabling = operation in ("hide", "lock")
    painting = operation == "paint"
    rotating = operation in ("rotate", "tilt_x", "tilt_y")
    moving = operation == "move" or rotating
    if flag:
        for group in targets:
            setattr(group, flag, not enabling)
        request = {"op": "object_" + operation, "ids": [*ids, ids[0]]}
    elif rotating:
        axis = {"rotate": [0, 0, -1], "tilt_x": [1, 0, 0], "tilt_y": [0, -1, 0]}[operation]
        request = {"op": "rotate", "ids": [*ids, ids[0]], "center": [1.25, -2, 4],
                   "axis": axis, "angle_deg": 90}
    elif moving:
        request = {"op": "move", "ids": [*ids, ids[0]], "delta": [4, -1, .25]}
    elif painting:
        from core.materials import Material

        mat = Material("Dark red", (.7, .3, .1), opacity=.8)
        scene.materials[mat.name] = mat
        stamp = mat.face_attrs()
        request = {"op": "apply_material", "material": mat.name, "ids": [*ids, ids[0]]}
    elif operation == "one":
        ids = ids[:1]
        request = {"op": "object_rename", "id": ids[0], "name": "  楼面  "}
    elif operation == "many":
        request = {"op": "object_batch_rename",
                   "names": {uid: f"  板 {i}  " for i, uid in enumerate(ids)}}
    else:
        request = {"op": "object_layer", "layer": "Plan", "ids": [*ids, ids[0]]}
    original = {g.uid: (g.name, g.layer) for g in groups}
    expected = original.copy()
    for i, uid in enumerate(ids):
        if operation == "layer":
            expected[uid] = original[uid][0], "Plan"
        elif not (painting or moving or flag):
            expected[uid] = ("楼面" if operation == "one" else f"板 {i}"), original[uid][1]
    references = [(g, g.uid, g.mesh, g.xform, g.material, g.mesh.faces[0]) for g in groups]
    if moving:
        transform = QMatrix4x4()
        if rotating:
            from core.history import rotation_matrix
            transform = rotation_matrix(QVector3D(*request["center"]), QVector3D(*request["axis"]),
                                        request["angle_deg"])
        else:
            transform.translate(*request["delta"])
        original_poses = [g.xform.data() for g in groups]
        placed = [original_poses[0], *((transform * g.xform).data() for g in groups[1:])]
    loose = scene.mesh.edges[:]
    initial = doc.history.state

    def menu(command):
        doc.command(command)
        doc.api_generation += 1
        return doc.revision

    def check(applied):
        assert doc.scene.groups == groups
        if flag:
            assert all(getattr(g, flag) == (enabling == applied) for g in targets)
            other = "locked" if flag == "hidden" else "hidden"
            assert all(not getattr(g, other) for g in groups)
            assert not getattr(groups[0], flag) and scene.selection == {groups[0]}
        elif moving:
            assert scene.selection == set(targets)
            assert [g.xform.data() for g in groups] == (placed if applied else original_poses)
        elif painting:
            assert scene.selection == set(targets)
            if applied:
                assert len({id(g.material) for g in targets}) == len(targets)
                assert all(g.material == stamp for g in targets)
                assert groups[0].material is None and groups[0].mesh.faces[0].attrs.get("mat") is None
        else:
            assert scene.selection == {groups[0]}
        assert scene.mesh.edges == loose and all(edge.layer is None for edge in loose)
        assert all(g.uid == uid and g.mesh is mesh and (moving or g.xform is pose)
                   and ((painting and applied) or g.material is material)
                   and mesh.faces == [face] for g, uid, mesh, pose, material, face in references)
        assert {g.uid: (g.name, g.layer) for g in groups} == (expected if applied else original)
        assert len(doc.history.undo_stack) == int(applied)
        assert scene.active_layer == "Active"

    def verify(first):
        check(True)
        second = menu({"op": "undo"})
        check(False)
        third = menu({"op": "redo"})
        check(True)
        last = menu({"op": "undo"})
        check(False)
        assert doc.history.state == initial
        if events:
            result = execute(doc, {"version": 1, "action": "query",
                                   "steps": [{"op": "changes_since", "since": start}]}, allow_edit=False)
            assert result["ok"], result.get("error")
            page, = result["results"]
            items = page["items"]
            assert page["next"] == last and not page["more"]
            assert [e["revision"] for e in items] == [first, second, third, last]
            assert [e["action"] for e in items] == ["apply", "undo", "redo", "undo"]
            assert all(e["changes"]["updated"] == ids for e in items)
            assert not any(e["changes"]["created"] or e["changes"]["removed"] for e in items)
        return {"groups": len(groups), "targets": len(ids), "edges": len(loose),
                "active": scene.active_layer, "undo": True, "redo": True}

    start = None

    def prepare():
        nonlocal start
        if painting or moving or flag:
            scene.select(groups if flag and enabling else [groups[0]])
        start = doc.revision
        return request

    result = sample(f"{scenario}.{operation}", menu, verify, setup=prepare, version=version, journal=events)
    assert "targets" in result
    if flag:
        for group in targets:
            setattr(group, flag, False)


def bench(args, scenario, edges, count):
    doc = Document()
    try:
        scene = doc.scene
        scene.layers.extend([Layer("Active"), Layer("Plan")])
        scene.active_layer = "Active"
        for i in range(edges):
            scene.mesh.add_edge(QVector3D(0, i + 5, 0), QVector3D(1, i + 5, 0))
        source = Group(name="Base")
        source.mesh.add_face([QVector3D(x, y, 0) for x, y in [(0, 0), (4, 0), (4, 2), (0, 2)]])
        source.xform = QMatrix4x4()
        source.component = True
        scene.groups.append(source)
        for i in range(count):
            group = Group(mesh=source.mesh, name=f"Frame {i}")
            group.xform = QMatrix4x4()
            group.xform.translate(i * 5, 0, 0)
            group.component = True
            group.layer = "Active" if i % 2 else None
            scene.groups.append(group)
        doc.snapshot("check")
        scene.select([source])
        actions = (("hide", "show", "lock", "unlock") if args.flags else
                   ("tilt_x", "tilt_y") if args.tilt else ("rotate",) if args.rotate else ("move",) if args.move
                   else ("paint",) if args.paint else ("layer", "one", "many"))
        for op in actions:
            run(doc, scenario, op, args.version, args.events)
    finally:
        doc.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("version")
    parser.add_argument("--events", action="store_true")
    choose = parser.add_mutually_exclusive_group()
    choose.add_argument("--paint", action="store_true")
    choose.add_argument("--move", action="store_true")
    choose.add_argument("--rotate", action="store_true")
    choose.add_argument("--tilt", action="store_true")
    choose.add_argument("--flags", action="store_true")
    options = parser.parse_args()
    for spec in [("mixed", 5000, 32), ("array", 0, 1000), ("small", 0, 2)]:
        bench(options, *spec)
