# SPDX-License-Identifier: GPL-3.0-or-later
"""Measure one layer menu command, with geometry, history and optional journal checks."""
import argparse

from PySide6.QtGui import QVector3D

from core.group import Group
from core.layers import DEFAULT_LAYER, Layer
from samples import sample
from scripts.formo_workbench import Document
from scripts.workbench_model_api import execute


def run(doc, name, version, check_events):
    scene = doc.scene
    add = name == "add"
    scene.active_layer = "East" if name == "reset" else None
    target = DEFAULT_LAYER if name == "reset" else "East"
    body = ({"op": "layer_add", "name": "North"} if add
            else {"op": "layer_active", "layer": target})
    initial, start = scene.active_layer, doc.history.state
    expected = None if add or name == "reset" else target
    layers = scene.layers[:]
    groups = scene.groups[:]
    geometry = [(g.mesh, g.mesh.faces[0]) for g in groups]
    loose = list(scene.mesh.edges)
    origin = None

    def menu(command):
        doc.command(command)
        doc.api_generation += 1  # Command endpoint owns the revision.
        return doc.revision

    def before():
        nonlocal origin
        origin = doc.revision
        assert doc.history.state == start and not doc.history.undo_stack
        assert scene.active_layer == initial and scene.layers == layers
        return body

    def verify(first):
        layer = scene.layer("North")

        def applied():
            assert scene.active_layer == expected
            assert scene.layers == (layers + [layer] if add else layers)
            assert (layer is not None and scene.layer("North") is layer) == add
            assert len(doc.history.undo_stack) == 1 and not doc.history.redo_stack

        applied()
        second = menu({"op": "undo"})
        assert scene.layers == layers and scene.active_layer == initial
        third = menu({"op": "redo"})
        applied()
        last = menu({"op": "undo"})
        assert scene.layers == layers and scene.active_layer == initial
        assert doc.history.state == start and not doc.history.undo_stack
        assert scene.groups == groups and scene.mesh.edges == loose
        assert all(g.mesh is mesh and g.mesh.faces == [face] and g.layer is None
                   for g, (mesh, face) in zip(groups, geometry))
        assert all(e.layer is None for e in loose)
        if check_events:
            result = execute(doc, {"version": 1, "action": "query",
                                   "steps": [{"op": "changes_since", "since": origin}]},
                             allow_edit=False)
            assert result["ok"], result.get("error")
            page, = result["results"]
            events = page["items"]
            assert [r["revision"] for r in events] == [first, second, third, last]
            assert [r["action"] for r in events] == ["apply", "undo", "redo", "undo"]
            for i, event in enumerate(events):
                changes = event["changes"]
                assert not any(changes.get(k) for k in ("created", "updated", "removed"))
                if add:
                    assert changes["layers_removed" if i % 2 else "layers_added"] == ["North"]
                else:
                    a, b = initial or DEFAULT_LAYER, target
                    if i % 2:
                        a, b = b, a
                    assert changes["active_layer"] == {"before": a, "after": b}
            assert not page["more"] and page["next"] == last
        return {"start": initial, "active": expected, "added": add, "groups": len(groups),
                "edges": len(loose), "layers": len(layers), "undo": True, "redo": True}

    key = "mixed" if loose else "many" if len(layers) > 2 else "empty"
    result = sample(f"{key}.{name}", menu, verify, setup=before, version=version, journal=check_events)
    assert "undo" in result


def bench(version, check_events, edges, groups, extra):
    doc = Document()
    try:
        scene = doc.scene
        scene.layers.extend(Layer(f"Plan {i}") for i in range(extra))
        scene.layers.append(Layer("East"))
        for i in range(edges):
            y = float(i + 5)
            scene.loose_mesh.add_edge(QVector3D(0, y, 0), QVector3D(1, y, 0))
        for i in range(groups):
            group = Group(name=f"Frame {i}")
            group.mesh.add_face([QVector3D(x, y, i) for x, y in [(0, 0), (4, 0), (4, 2), (0, 2)]])
            scene.groups.append(group)
        doc.snapshot("check")
        for name in ("activate", "reset", "add"):
            run(doc, name, version, check_events)
    finally:
        doc.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("version")
    parser.add_argument("--events", action="store_true")
    args = parser.parse_args()
    for spec in [(5000, 32, 0), (0, 0, 1024), (0, 0, 0)]:
        bench(args.version, args.events, *spec)
