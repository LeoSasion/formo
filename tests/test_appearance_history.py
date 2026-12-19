# SPDX-License-Identifier: GPL-3.0-or-later
"""Display controls, history and new-object tagging on an active layer."""
from dataclasses import replace

import pytest
from PySide6.QtGui import QVector3D

from core import layers
from core.mesh import Mesh
from scripts import formo_workbench as wb, workbench_appearance as appearance


@pytest.fixture
def styled():
    doc = wb.Document()
    s = doc.scene
    s.mesh.add_edge(QVector3D(), QVector3D(2, 0, 0))
    s.layers.append(layers.Layer("Notes"))
    layers.set_active(s, "Notes")
    try:
        yield doc
    finally:
        doc.close()


def _never(*args, **kwargs):
    pytest.fail("An appearance change inspected the editable geometry.")


CONTROLS = [
    dict(op="appearance_set", style={"xray": True}),
    dict(op="appearance_set", pane=2, style={"edges": False}),
    dict(op="modeling_aids", aids={"show_guides": False}),
]


@pytest.mark.parametrize("args", CONTROLS)
def test_controls_do_not_retag_geometry(styled, monkeypatch, args):
    monkeypatch.setattr(layers, "object_ids", _never)
    edge = styled.scene.mesh.edges[0]
    layer = edge.layer
    styled.command(args.copy())
    assert styled.history.undo()
    assert styled.history.redo()
    assert edge.layer == layer


def test_derived_display_command_can_still_draw(styled):
    class Draw(appearance.SetAppearance):
        def do(self, scene):
            super().do(scene)
            self.edge = scene.mesh.add_edge(QVector3D(), QVector3D(3, 2, 1))

    s = styled.scene
    change = Draw(s.display_style.copy(), replace(s.shadows), s.show_axes)
    assert styled.history.execute(change)
    assert change.edge.layer == "Notes"

@pytest.mark.parametrize("args", CONTROLS)
def test_controls_do_not_copy_topology(styled, monkeypatch, args):
    monkeypatch.setattr(Mesh, "capture_state", _never)
    monkeypatch.setattr(Mesh, "_capture_state", _never)
    styled.command(args.copy())
    assert styled.history.undo()
    assert styled.history.redo()


def test_replaced_do_still_rolls_back_geometry(styled):
    from core.history import CommandRejected

    scene = styled.scene
    cmd = appearance.SetAppearance(scene.display_style.copy(), replace(scene.shadows), False)
    edges = tuple(scene.mesh.edges)

    def reject(s):
        s.mesh.add_edge(QVector3D(), QVector3D(3, 2, 1))
        raise CommandRejected("stop")

    cmd.do = reject
    assert not styled.history.execute(cmd)
    assert tuple(scene.mesh.edges) == edges
    assert not styled.history.undo_stack and not styled.history.redo_stack
