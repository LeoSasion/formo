# SPDX-License-Identifier: GPL-3.0-or-later
"""The existing workbench component_make action over a document with unrelated lines."""
import argparse
from PySide6.QtGui import QVector3D

from agent import recipe
from core.group import Group
from core.layers import Layer
from instances import digest
from samples import sample
from scripts import workbench_model_api
from scripts.formo_workbench import Document


def bench(version, case, edges, count, active):
    doc = Document()
    try:
        scene = doc.scene
        scene.layers.append(Layer("Upper"))
        if active:
            scene.active_layer = "Upper"
        for i in range(edges):
            y = float(i + 5)
            scene.loose_mesh.add_edge(QVector3D(0, y, 0), QVector3D(1, y, 0))
        for i in range(count):
            g = Group(name=f"Frame {i}")
            g.mesh.add_face([QVector3D(x, y, i) for x, y in [(0, 0), (4, 0), (4, 2), (0, 2)]])
            scene.groups.append(g)
        doc.snapshot("check")
        t = {"id": g.uid}
        original_name = g.name
        mesh = g.mesh
        face = mesh.faces[0]
        sentinel = list(scene.loose_mesh.edges)
        body = {"op": "component_make", "ids": [g.uid], "name": "Component"}
        query = recipe([{"op": "get", "target": t}, {"op": "measure", "target": t}])

        def check():
            assert g.is_component() and g.xform.isIdentity()
            assert g.name == "Component" and g.layer is None
            assert len(doc.history.undo_stack) == 1 and not doc.history.redo_stack
            assert g.mesh is mesh and mesh.faces[0] is face
            result = workbench_model_api.execute(doc, query, allow_edit=False)
            assert result["ok"] and result["results"][0]["object"]["prototype_id"] == g.uid
            return result["results"]

        def verify(_):
            assert scene.selection == {g}
            applied = check()
            doc.command({"op": "undo"})
            assert not g.is_component() and g.name == original_name and g.xform is None
            assert g.mesh is mesh and mesh.faces[0] is face
            doc.command({"op": "redo"})
            assert applied == check()
            doc.command({"op": "undo"})
            assert g.xform is None and g.name == original_name
            assert scene.loose_mesh.edges == sentinel and all(e.layer is None for e in sentinel)
            assert scene.active_layer == ("Upper" if active else None)
            scene.select([])
            return {"digest": digest(applied, [g.uid]), "edges": edges, "groups": count, "active": active}

        record = sample(case, lambda _: doc.command(body), verify, version=version)
        assert "digest" in record
    finally:
        doc.close()


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("version")
    args = p.parse_args()
    for scenario in [("mixed", 5000, 32, True), ("default", 5000, 32, False),
                     ("empty", 0, 1, False), ("groups", 0, 256, True)]:
        bench(args.version, *scenario)
