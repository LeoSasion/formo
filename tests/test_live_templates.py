# SPDX-License-Identifier: GPL-3.0-or-later
"""A later reference must see edits by the previous placement's callbacks."""
import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core import hlr, progress
from core.group import Group
from core.mesh import Mesh, Vertex
from core.scene import Scene


def _instance(mesh, dx):
    g = Group(mesh)
    g.xform = QMatrix4x4()
    g.xform.translate(dx, .5, .25)
    return g


@pytest.mark.parametrize("mode", ["matrix", "layer", "list", "method", "unused",
                                   "other", "same", "unplaced", "faces", "entries", "hook"])
def test_custom_placement_does_not_leave_stale_points(mode):
    scene = Scene()
    shared = Mesh()
    shared.add_face([V(0, 0, .5), V(1, 0, 0), V(0, 1, 0)])
    scene.groups = [_instance(shared, 4. * i) for i in range(7)]
    mid = scene.groups[3]
    moved = shared.vertices[0].position
    changes = []

    def change():
        changes.append(True)
        moved.setZ(4. + len(changes))

    class Layer(str):
        def __bool__(self):
            change()
            return True

    class Items(list):
        def __iter__(self):
            change()
            return super().__iter__()

    class Groups(list):
        def __iter__(self):
            for i, g in enumerate(super().__iter__()):
                if i == 3:
                    change()
                yield g

    class Attrs(dict):
        def get(self, key, default=None):
            if key == "texture":
                change()
            return super().get(key, default)

    if mode in ("matrix", "hook"):
        mapping = mid.xform.map

        def visible(obj):
            change()
            return True

        def custom(v):
            change()
            if mode == "hook":
                scene.entity_visible = visible
            return mapping(v)

        mid.xform.map = custom
    elif mode == "layer":
        mid.layer = Layer("Other")
    elif mode == "list":
        scene.groups = Groups(scene.groups)
    elif mode in ("method", "unused"):
        if mode == "unused":
            shared.vertices.append(Vertex(V(3., 0., 0.)))
        v = shared.vertices[-1].position
        point = v.toTuple

        def read():
            change()
            return point()

        v.toTuple = read
    elif mode == "same":
        shared.faces[0].attrs = Attrs()
    elif mode == "faces":
        shared.faces = Items(shared.faces)
    elif mode == "entries":
        shared.vertices = Items(shared.vertices)
    else:
        mid.mesh = Mesh()
        mid.mesh.add_face([V(4, 0, 0), V(5, 0, 0), V(5, 1, 0)])
        if mode == "other":
            mid.mesh.faces[0].attrs = Attrs()
        else:
            mid.xform = None
            mid.mesh.faces = Items(mid.mesh.faces)

    def draw():
        vars(scene).pop("entity_visible", None)
        moved.setZ(.5)
        changes.clear()
        rows = hlr.collect_geometry(scene, arrays=True, layers=False)
        return len(changes), [a.tobytes() for a in rows]

    with progress.reporting(lambda _: None):
        expected = draw()
    assert draw() == expected
