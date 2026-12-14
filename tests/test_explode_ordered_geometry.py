# SPDX-License-Identifier: GPL-3.0-or-later
"""Face-first explosion and the final registry must agree, even with loose lines."""
import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core.group import Group
from core.history import ExplodeGroupCommand, History
from core.mesh import Mesh
from core.scene import Scene


@pytest.mark.parametrize("existing", [False, True])
@pytest.mark.parametrize("mirror", [False, True])
def test_explode_preserves_order_holes_paint_and_free_line_flags(existing, mirror):
    scene = Scene()
    proto = Mesh()
    a, b, c, d = V(1, 0, 0), V(6, 0, 0), V(6, 5, 0), V(1, 5, 0)
    first = proto.add_face([a, b, c, d], [[V(2, 1, 0), V(3, 2, 0), V(4, 1, 0)]])
    first.attrs.update(mat="Foil", color=[.3, .5, .7])
    proto.add_face([b, a, V(1, 0, 2)])
    proto.edges[0].soft = True
    proto.edges[4].hidden = True
    proto.add_edge(a, c).layer = "Diagonal"
    proto.add_edge(V(-2, 0, 0), d).material = {"mat": "Pine", "color": [.1, .2, .7]}
    group = Group(proto)
    group.material = {"mat": "Floor", "color": [.2, .4, .5]}
    if mirror:
        xf = QMatrix4x4()
        xf.translate(7, 0, 2)
        xf.scale(-1.25, .75, 1.)
        group.xform = xf
    scene.groups.append(group)
    scene.selection.add(group)
    mesh = scene.mesh
    if existing:
        # The top-level free edge is reused in its original direction.
        edge = mesh.add_edge(group.xform.map(b) if mirror else b,
                             group.xform.map(a) if mirror else a)
    original, shared = mesh.capture_state(), proto.capture_state()
    history = History(scene)
    command = ExplodeGroupCommand(group)
    assert history.execute(command)
    after = mesh.capture_state()
    assert len(mesh.faces) == 2 and not scene.groups
    first, second = mesh.faces
    assert len(first.hole_loops) == 1 and first.attrs["mat"] == "Foil"
    assert second.attrs["mat"] == "Floor" and second.attrs["back"]
    assert mesh.edges[0].soft and mesh.edges[0].faces == [first, second]
    if existing:
        assert mesh.edges[0] is edge
    assert mesh.edges[4].hidden
    assert mesh.edges[-2].layer == "Diagonal"
    assert mesh.edges[-1].material == proto.edges[-1].material
    assert mesh.edges[-1].material is not proto.edges[-1].material
    assert all(e not in proto.edges for e in mesh.edges)
    assert history.undo() and mesh.capture_state() == original
    assert group in scene.selection and scene.groups == [group]
    assert history.redo()
    assert [v.position for v in mesh.vertices] == list(after["vpos"].values())
    assert [e.soft for e in mesh.edges] == [record[1] for record in after["edge_state"]]
    assert proto.capture_state() == shared


def test_collapsed_free_edge_rejects_explosion_and_restores_existing_mesh(monkeypatch):
    scene = Scene()
    scene.mesh.add_edge(V(), V(1, 0, 0))
    group = Group(Mesh())
    group.mesh.add_face([V(), V(0, 1, 0), V(2, 0, 0)])
    group.mesh.add_edge(V(4, 3, 0), V(5, 3, 0))
    group.xform = QMatrix4x4()
    group.xform.scale(0., 1., 1.)
    scene.groups.append(group)
    history = History(scene)
    monkeypatch.setattr(history, "_log_failure", lambda *args: None)
    before = scene.mesh.capture_state()
    assert not history.execute(ExplodeGroupCommand(group))
    assert scene.mesh.capture_state() == before
    assert not history.undo_stack and scene.groups == [group]
