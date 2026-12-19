# SPDX-License-Identifier: GPL-3.0-or-later
"""A changed plugin command still fails within the document transaction."""
import pytest
from PySide6.QtGui import QVector3D as V

from core.group import Group
from core.history import CompoundCommand, RenameGroupCommand
from scripts.formo_workbench import Document


@pytest.mark.parametrize("batch", [True, False])
@pytest.mark.parametrize("missing", ["group", "name"])
def test_a_missing_rename_field_uses_the_normal_failure_path(batch, missing, monkeypatch):
    d = Document()
    try:
        scene = d.scene
        a, b = scene.groups = [Group(name="A"), Group(name="B")]
        scene.mesh.add_face([V(), V(1, 0, 0), V(0, 1, 0)])
        part = RenameGroupCommand(b, "New")
        cmd = CompoundCommand([RenameGroupCommand(a, "First"), part]) if batch else part
        delattr(part, missing)
        monkeypatch.setattr(d.history, "_log_failure", lambda *args: None)
        state = scene.mesh.capture_state()
        assert not d.history.execute(cmd)
        assert missing in d.history.last_error
        assert (a.name, b.name) == ("A", "B")
        assert scene.mesh.capture_state() == state
        assert not d.history.undo_stack and not d.history.redo_stack
    finally:
        d.close()
