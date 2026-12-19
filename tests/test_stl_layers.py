# SPDX-License-Identifier: GPL-3.0-or-later
"""Read-only grouping never changes STL placement visibility."""
import struct

import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core.group import Group
from core.layers import Layer
from core.mesh import Mesh
from core.scene import Scene
from formats import stl


def _placed():
    s = Scene()
    s.layers.extend([Layer("upper"), Layer("lower")])
    s.layers[-1].visible = False
    m = Mesh()
    m.add_face([V(), V(1, 0, 0), V(1, 1, 0)])
    for i in range(60):
        g = Group(m)
        g.xform = QMatrix4x4()
        g.xform.translate(float(i), .25*i, -1.)
        g.layer = ["upper", "lower", None, "missing", ""][i % 5]
        g.hidden = i % 7 == 0
        g.billboard = i % 13 == 1
        s.groups.append(g)
    return s


def _bytes(path, s):
    stl.save_stl(s, path)
    return path.read_bytes()


def test_layer_changes_invalidate_the_read_pass_and_hidden_stays_individual(tmp_path):
    s = _placed()
    seen = set()
    for visible, layer in ((False, "upper"), (True, "upper"), (True, "lower")):
        s.layers[-1].visible = visible
        s.layers[-2].visible = layer == "upper"
        path = tmp_path / "instance.stl"
        body = _bytes(path, s)
        shown = [g for g in s.groups if s.entity_visible(g) and not g.billboard]
        assert struct.unpack_from("<I", body, 80)[0] == len(shown)
        previous = s.entity_visible
        s.entity_visible = lambda group: previous(group)
        assert _bytes(path, s) == body
        del s.entity_visible
        seen.add(body)
    assert len(seen) == 3


@pytest.mark.parametrize("hidden", [True, False])
def test_group_subclass_uses_its_individual_attributes(tmp_path, hidden):
    class Tagged(Group):
        pass

    s = _placed()
    special = Tagged(s.groups[0].mesh)
    special.attrs = {"layer": "upper", "hidden": hidden}
    special.xform = QMatrix4x4()
    s.groups.append(special)
    path = tmp_path / "custom.stl"
    data = _bytes(path, s)
    expected = sum(s.entity_visible(g) and not g.billboard for g in s.groups)
    assert struct.unpack_from("<I", data, 80)[0] == expected
