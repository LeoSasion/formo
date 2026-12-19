# SPDX-License-Identifier: GPL-3.0-or-later
"""Drawing inputs can be modified by live Python object providers."""
from PySide6.QtGui import QVector3D as V
import pytest

from core import hlr, progress
from core.mesh import Vertex
from core.scene import Scene


@pytest.mark.parametrize("mode", ["vector", "detached", "faces", "edges", "layer", "attribute",
                                   "style", "keys", "radial", "section", "progress"])
def test_plugins_see_the_live_row_sequence(mode, monkeypatch):
    s = Scene()
    m = s.mesh
    for i in range(70):
        m.add_face([V(i*3., 0., 0.), V(i*3.+2, 0., 1.), V(i*3.+1., 1., 0.)])
    calls = []
    vertex = m.faces[0].loop[1]
    if mode == "detached":
        vertex = m.faces[0].loop[1] = Vertex(V(vertex.position))

    def change():
        calls.append(1)
        m.faces[-1].attrs["hidden"] = True
        m.edges[-1].hidden = True
        m.faces[0].loop[0].position.setZ(7.)

    class Items(list):
        def __iter__(self):
            change()
            return super().__iter__()

    class Layer(str):
        def __bool__(self):
            change()
            return True

    class Options:
        @property
        def show_guides(self):
            change()
            return True

    class Key(str):
        __hash__ = str.__hash__

        def __eq__(self, other):
            change()
            return super().__eq__(other)

    class FaceRef:
        def __hash__(self):
            change()
            return 1

    if mode == "progress":
        def tick():
            if count[0] == 1:
                change()
            count[0] += 1

        monkeypatch.setattr(progress, "tick", tick)
    elif mode == "style":
        s.display_style = Options()
    elif mode == "section":
        class Sections(list):
            def __bool__(self):
                change()
                return False

        s.section_boxes = Sections()
    elif mode == "keys":
        m.faces[1].attrs[Key("hidden")] = False
    elif mode == "radial":
        m.edges[1].soft = True
        m.edges[1].faces.append(FaceRef())
    elif mode == "faces":
        m.faces = Items(m.faces)
    elif mode == "edges":
        m.edges = Items(m.edges)
    elif mode == "layer":
        m.edges[2].layer = Layer("Wall")
    elif mode == "attribute":
        m.faces[5].attrs["hidden"] = Layer("yes")
    else:
        read = vertex.position.toTuple

        def point():
            change()
            return read()
        vertex.position.toTuple = point

    count = [0]

    def collect():
        count[0] = 0
        m.faces[-1].attrs.pop("hidden", None)
        m.edges[-1].hidden = False
        m.faces[0].loop[0].position.setZ(0.)
        calls.clear()
        rows = hlr.collect_geometry(s, layers=False, arrays=True)
        return len(calls), [r.tobytes() for r in rows]

    with progress.reporting(lambda fraction: None):
        expected = collect()
    assert collect() == expected
