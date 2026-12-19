# SPDX-License-Identifier: GPL-3.0-or-later
"""Count geometry reads in a single group command, outside timing trials."""
import cProfile
import json
from PySide6.QtGui import QVector3D

from core.group import Group
from core.mesh import Mesh
from scripts.formo_workbench import Document
from scripts.workbench_model_api import ModelBatch


def check():
    doc = Document()
    try:
        scene = doc.scene
        for i in range(5000):
            scene.mesh.add_edge(QVector3D(0, i, 0), QVector3D(1, i, 0))
        scene.groups.extend(Group(name=f"Column {i}") for i in range(32))
        doc.snapshot("check")
        edges = tuple(scene.mesh.edges)
        ids = [g.uid for g in scene.groups]
        for action in ("hide", "show", "lock", "unlock"):
            profile = cProfile.Profile()
            profile.runcall(doc.command, {"op": "object_" + action, "ids": ids})
            doc.api_generation += 1
            assert tuple(scene.mesh.edges) == edges and len(edges) == 5000
            assert all(g.hidden == (action == "hide") and g.locked == (action == "lock")
                       for g in scene.groups)
            calls = {v.code: v.callcount for v in profile.getstats()}
            print(json.dumps({"action": action, "model": isinstance(doc.history.undo_stack[-1], ModelBatch),
                              "capture": calls.get(Mesh._capture_state.__code__, 0),
                              "edges": len(edges), "targets": len(ids)}))
    finally:
        doc.close()


if __name__ == "__main__":
    check()
