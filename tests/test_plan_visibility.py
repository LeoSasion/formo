# SPDX-License-Identifier: GPL-3.0-or-later
"""Progress can cancel or change face visibility even in a large deferred mesh."""
from itertools import count
from types import SimpleNamespace

import pytest
from PySide6.QtGui import QVector3D as V

from core import hlr, progress
from core.group import Group
from core.layers import Layer
from core.mesh import DeferredMesh
from core.scene import Scene
from formats import igz


def _read(tmp_path, n):
    s = Scene()
    s.layers.extend([Layer("A"), Layer("B")])
    g = Group()
    g.layer = "A"
    s.groups.append(g)
    for i in range(n):
        f = g.mesh.add_face([V(i, 0., 1.), V(i+1, 0., 1.),
                             V(i+1, .75, 1.), V(i, .75, 1.)])
        if i % 3 == 1:
            f.attrs["hidden"] = True
        if i % 2 == 0:
            f.attrs["layer"] = "B"
    for edge in g.mesh.edges[::5]:
        edge.soft = True
    path = tmp_path / "strip.igz"
    igz.save_scene(s, path)
    result = Scene()
    igz.load_into(result, path)
    assert type(result.groups[0].mesh) is DeferredMesh
    return result


def _capture(scene):
    out = hlr.collect_geometry(scene, layers=True, arrays=True)
    assert type(scene.groups[0].mesh) is DeferredMesh
    return [(a.shape, a.dtype, a.tolist() if a.dtype == object else a.tobytes()) for a in out]


@pytest.mark.parametrize("size", [127, 128, 129, 1025])
def test_large_array_masks_follow_changes_and_resume_after_cancel(tmp_path, monkeypatch, size):
    scene = _read(tmp_path, size)
    before = _capture(scene)
    hook = []
    monkeypatch.setattr(progress, "time", SimpleNamespace(monotonic=count().__next__))

    def stop(value):
        hook.append(value)
        if len(hook) == 123:
            raise RuntimeError("stopped")

    with progress.reporting(stop), pytest.raises(RuntimeError, match="stopped"):
        _capture(scene)
    hook.clear()
    with progress.reporting(hook.append):
        assert before == _capture(scene)
    assert len(hook) == size
    table = vars(scene.groups[0].mesh)["_deferred_source"]["meta"]["face_attrs"]
    hidden = next(row for row in table if row.get("hidden"))
    hidden["hidden"] = False
    after = _capture(scene)
    assert before != after
    with progress.reporting(hook.append):
        assert after == _capture(scene)
    hidden["hidden"] = True
    assert before == _capture(scene)


def test_replaced_progress_function_observes_every_row_without_reporter(tmp_path, monkeypatch):
    scene = _read(tmp_path, 171)
    before = _capture(scene)
    calls = []
    monkeypatch.setattr(progress, "tick", lambda: calls.append(True))
    assert before == _capture(scene)
    assert len(calls) == 171
