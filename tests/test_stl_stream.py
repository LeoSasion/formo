# SPDX-License-Identifier: GPL-3.0-or-later
"""The export walk must not advance an extension's callback across a block."""
import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core import _native
from core.group import Group
from core.mesh import Mesh, Vertex
from core.scene import Scene
from formats import meshexport, stl


def _plate(n=1):
    m = Mesh()
    for i in range(n):
        m.add_face([V(i*2., 0., .5), V(i*2.+1, 0., 0.), V(i*2.+1, 1., 0.)])
    return m


@pytest.mark.parametrize("mode", ["faces", "children", "method", "unplaced", "loose", "hidden",
                                   "layer", "layers", "group", "attrs", "edge",
                                   "style", "keys", "section", "unused"])
def test_extensions_are_called_in_face_block_order(tmp_path, mode):
    key = _native.qt_hypot()
    if key is None:
        pytest.skip("calibrated normal unavailable")
    s = Scene()
    m = _plate()
    s.mesh = _plate()
    moved = m.faces[0].loop[0].position
    calls = []

    def move():
        calls.append(1)
        moved.setZ(4. + len(calls))

    class Faces(list):
        def __iter__(self):
            move()
            return super().__iter__()

    class Kids(list):
        def __bool__(self):
            move()
            return len(self) > 0

    class Name(str):
        def __bool__(self):
            move()
            return True

    class Layers(list):
        def __iter__(self):
            move()
            return super().__iter__()

    class Late(V):
        def toTuple(self):
            move()
            return super().toTuple()

    large = _plate(176)
    for i, src in enumerate([m, m, large, m, m]):
        g = Group(src)
        g.xform = QMatrix4x4()
        g.xform.translate(float(i*3.), 1., 0.)
        s.groups.append(g)
    mid = s.groups[2]
    if mode == "unused":
        v = Vertex(V(2., 0., 0.))
        m.vertices.append(v)
        read = v.position.toTuple

        def unused():
            move()
            return read()

        v.position.toTuple = unused
    elif mode == "style":
        class Options:
            @property
            def show_guides(self):
                move()
                return True

        s.display_style = Options()
    elif mode == "keys":
        class Key(str):
            __hash__ = str.__hash__

            def __eq__(self, other):
                move()
                return super().__eq__(other)

        m.faces[0].attrs[Key("layer")] = "visible"
    elif mode == "section":
        s.section_boxes = Kids()
    elif mode in ("faces", "hidden"):
        large.faces = Faces(large.faces)
        mid.hidden = mode == "hidden"
    elif mode == "children":
        mid.children = Kids()
    elif mode == "layers":
        s.layers = Layers(s.layers)
    elif mode == "group":
        mid.hidden = Kids()
    elif mode == "layer":
        mid.layer = Name("tagged")
    elif mode == "attrs":
        m.faces[0].attrs["hidden"] = Kids()
    elif mode == "edge":
        m.edges[0].hidden = Kids()
    elif mode == "method":
        pt = large.faces[-1].loop[0].position
        read = pt.toTuple

        def custom():
            move()
            return read()

        pt.toTuple = custom
    elif mode == "unplaced":
        mid.xform = None
        v = large.faces[-1].loop[0]
        v.position = Late(v.position)
    else:
        v = s.mesh.faces[-1].loop[0]
        v.position = Late(v.position)
    expected = b"".join(_native.require().binary_facets(batch, 1., key, None)
                        for batch in meshexport.export_triangle_batches(stl._faces(s)))
    reads = len(calls)
    moved.setZ(.5)
    calls.clear()
    path = tmp_path / "export.stl"
    stl.save_stl(s, path)
    assert len(calls) == reads
    assert path.read_bytes()[84:] == expected
