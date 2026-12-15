# SPDX-License-Identifier: GPL-3.0-or-later
"""Cold workbench projection must respect custom Qt operators and plane readers."""
import pytest
from PySide6.QtGui import QVector3D

from core import _native, mesh, triangulate
from scripts import formo_workbench as wb


@pytest.mark.parametrize("owner,key", [
    (mesh, "_newell_normal"), (triangulate, "plane_axes"), (_native, "qt_hypot"),
    (QVector3D, "x"), (QVector3D, "z"), (QVector3D, "crossProduct"),
    (QVector3D, "__sub__"), (QVector3D, "__mul__"),
])
def test_custom_plane_readers_keep_the_existing_policy(owner, key, monkeypatch):
    rows = [object()] * 64
    assert wb._edit_calibration(rows, rows) is None
    with monkeypatch.context() as patch:
        original = getattr(owner, key)
        patch.setattr(owner, key, lambda *a, **kw: original(*a, **kw))
        assert wb._edit_calibration(rows, rows) is False
        assert wb._edit_calibration(rows * 64, rows * 64) is True
    assert wb._edit_calibration(rows, rows) is None
