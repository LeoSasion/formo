# SPDX-License-Identifier: GPL-3.0-or-later
"""Custom delivery identity readers retain access to full placed geometry."""
from types import SimpleNamespace

import pytest
from PySide6.QtGui import QMatrix4x4

from core import ifc_identity
from scripts import workbench_delivery as service
from tests.test_turkiye_delivery import example


@pytest.mark.parametrize("grouped", [False, True])
@pytest.mark.parametrize("origin", ["object_key", "object_identity"])
def test_identity_readers_get_geometry_and_quantities(monkeypatch, grouped, origin):
    scene = example(grouped=grouped)
    scene.ifc_project.update(name="House", project_type="Model", delivery_version=2)
    if grouped:
        transform = QMatrix4x4()
        transform.translate(3.75, 0., -5.)
        scene.groups[0].xform = transform
    seen = []
    owner = service if origin == "object_key" else ifc_identity
    original = getattr(owner, origin)

    def observe(*args):
        obj = args[-1]
        seen.append((len(obj.get("faces", ())), obj.get("volume"), obj.get("area")))
        return original(*args)

    monkeypatch.setattr(owner, origin, observe)
    snapshot = service.snapshot(SimpleNamespace(scene=scene, revision=1))
    assert snapshot["objects"]
    item = service.collect_objects(scene)[0]
    expected = (len(item["faces"]), item["volume"], item["area"])
    assert expected[0] and expected[-1] > 0
    assert seen and seen[-1] == expected
