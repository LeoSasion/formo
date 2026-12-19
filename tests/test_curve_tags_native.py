# SPDX-License-Identifier: GPL-3.0-or-later
"""Registration of split edges preserves curve identity, including near endpoints."""
import pytest
from PySide6.QtGui import QVector3D as V

from core import _native
from core.mesh import Mesh


@pytest.mark.parametrize("calibrated", [True, False])
def test_path_order_and_endpoint_tolerance(monkeypatch, calibrated):
    if calibrated:
        _native.qt_hypot()
    else:
        monkeypatch.setattr(_native, "qt_hypot", lambda **kw: None)
    m = Mesh()
    a, b, c, p = V(), V(2, 0, 0), V(2, 2, 0), V(1, 0, 0)
    first, last = m.add_edge(a, p), m.add_edge(p, b)
    claimed = m.add_edge(b, c)
    claimed.curve = m.next_curve_id()
    old_id = claimed.curve
    chord = m.add_edge(a, c)
    cid = m.tag_curve([a, b, c], closed=False)
    assert cid is not None and first.curve == last.curve == cid
    assert claimed.curve == old_id and old_id != cid and chord.curve is None
    assert m.tag_curve([a, b, c], closed=False) is None
    assert m.tag_curve([a], closed=True) is None
    assert m.tag_curve([a, b, c]) == cid + 1 == chord.curve


def test_indexed_path_checks_the_exact_segment():
    from core.topology import _point_on_seg_incl

    mesh = Mesh()
    path = [V(i, (i % 2) * 0.5, 0) for i in range(90)]
    for a, b in zip(path, path[1:]):
        mesh.add_edge(a, b)
    for a, b in zip(path, path[2:]):
        mesh.add_edge(a, b)
    p = V(89.00009, .500045, 0)
    # Query the actual unrounded endpoints, also covering the extended t range.
    mesh.add_edge(V(88.5, .25, 0), p)
    expected = [any(_point_on_seg_incl(e.a, a, b) and _point_on_seg_incl(e.b, a, b)
                    for a, b in zip(path, path[1:])) for e in mesh.edges]
    cid = mesh.tag_curve(path, closed=False)
    assert cid is not None
    assert [e.curve == cid for e in mesh.edges] == expected


@pytest.mark.parametrize("calibrated", [False, True])
def test_first_path_claims_each_edge_and_only_nonempty_groups_consume_ids(monkeypatch, calibrated):
    if calibrated:
        _native.qt_hypot()
    else:
        monkeypatch.setattr(_native, "qt_hypot", lambda **kw: None)
    m = Mesh()
    a, b, c, d = V(), V(2, 0, 0), V(2, 2, 0), V(2, 2, 2)
    first = m.add_edge(a, b)
    second = m.add_edge(c, b)
    third = m.add_edge(c, d)
    third.curve = m.next_curve_id()
    saved = third.curve
    paths = [[], [c], [c, d], [b, a], [a, b, c], [b, c]]
    serial = m._mut_serial
    assert m.tag_curves(paths, closed=False) == [None, None, None, saved + 1, saved + 2, None]
    assert m._mut_serial == serial + len(paths)
    assert first.curve == saved + 1 and second.curve == saved + 2
    assert third.curve == saved
    assert m.next_curve_id() == saved + 3
