# SPDX-License-Identifier: GPL-3.0-or-later
"""Matched Inspector cases. The destructive command operates on a fresh private mesh."""

from core.history import History
from core.scene import Scene
from plugins.solid_inspector import RepairSolidsCommand, repair_item
from samples import sample
from sdk_internal_faces import measure, row


def repairs(rooms, single):
    def setup():
        scene = Scene()
        scene.mesh = row(rooms)
        src = tuple(scene.mesh.faces)
        issue = {"kind": "internal", "ents": [src[-2]]}
        fix = (lambda mesh: repair_item(mesh, issue)) if single else None
        return scene.mesh, src, History(scene), RepairSolidsCommand([scene.mesh], fix)

    def run(state):
        _, _, history, command = state
        ok = history.execute(command)
        return (*state, ok)

    def verify(result):
        mesh, src, history, command, ok = result
        assert ok and len(history.undo_stack) == 1
        copies = {src[-2]} if single else set(src[10::6])
        assert len(copies) == (1 if single else rooms - 1)
        expected = [face for face in src if face not in copies]
        assert mesh.faces == expected and command.done["duplicates"] == len(copies)
        marks = [i for i, face in enumerate(mesh.faces) if face.interior]
        assert len(marks) == (0 if single else rooms - 1)
        assert history.undo() and mesh.faces == list(src)
        assert not any(face.interior for face in src)
        assert history.redo() and mesh.faces == expected
        assert marks == [i for i, face in enumerate(mesh.faces) if face.interior]
        return dict(counts=command.done, left=len(expected), marked=len(marks), history=True)

    scope = "selected" if single else "all"
    record = sample(f"inspector.{rooms}.repair.{scope}", run, verify, setup)
    assert "error" not in record


if __name__ == "__main__":
    for size in (2, 32, 256, 1024):
        measure(size)
    for size in (2, 32, 128):
        repairs(size, True)
        repairs(size, False)
