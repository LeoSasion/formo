# SPDX-License-Identifier: GPL-3.0-or-later
"""The IFC check also accepts live readers installed by plugins."""
from types import SimpleNamespace

from PySide6.QtGui import QVector3D
import pytest

from core import bim, delivery_workflow as workflow
from core.mesh import Face, Vertex


def _space(name):
    loop = [Vertex(QVector3D(x, y, 0.)) for x, y in [(0., 0.), (1., 0.), (1., 1.)]]
    f = Face(loop)
    f.attrs["ifc"] = {"class": "IfcSpace"}
    return {"faces": [f], "class": "IfcSpace", "name": name}


def test_quantity_extensions_own_their_extent_reads(monkeypatch):
    calls = []

    def extents(faces):
        calls.append(faces)
        return 2., 3., 4.

    monkeypatch.setattr(bim, "_extents", extents)
    obj = _space("a")
    workflow.geometry_checks(SimpleNamespace(ifc_project={}), [obj])
    assert calls == [obj["faces"]]


def test_unpack_even_the_final_room_before_continuing(monkeypatch):
    seen = []

    def bounds(space):
        seen.append(space["name"])
        return ()

    monkeypatch.setattr(workflow, "bounds", bounds)
    with pytest.raises(ValueError, match="unpack"):
        list(workflow._room_pairs([_space("a"), _space("b")]))
    assert seen == ["a"]
    with pytest.raises(ValueError, match="unpack"):
        list(workflow._room_pairs([_space("c")]))
    assert seen == ["a", "c"]


def test_live_bounds_may_supply_single_pass_iterables(monkeypatch):
    reads = []

    def bounds(space):
        reads.append(space["name"])
        yield (0., 0., 0.)
        yield (1., 1., 1.)

    monkeypatch.setattr(workflow, "bounds", bounds)
    a, b = _space("a"), _space("b")
    assert list(workflow._room_pairs([a, b])) == [(a, b)]
    assert reads == ["a", "b", "b"]
