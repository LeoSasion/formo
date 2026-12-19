# SPDX-License-Identifier: GPL-3.0-or-later
from core import _native, layers
from core.mesh import Edge
from core.scene import Scene
from scripts import formo_workbench as wb


def _edges():
    return [Edge(None, None) for _ in range(256)]


def test_surrogates_in_inherited_and_public_layer_names():
    flags = _native.require().mesh_display_flags
    s = "\udc80"
    assert not flags([], [], layers.DEFAULT_LAYER, s)
    states = [(s, False, False), ("\ud800", True, True)]
    rows = [(tag, False, False) for tag in (s, "", "Layer 0", "\ud800", "unknown")]
    assert list(flags(states, rows, layers.DEFAULT_LAYER, s)) == [0, 0, 0, 1, 3]


def test_nonstandard_equality_and_integer_seam_flags_stay_live():
    class Tag(str):
        def __eq__(self, other):
            return False

    scene = Scene()
    edges = scene.mesh.edges = _edges()
    edges[0].layer = Tag("Layer 0")
    assert wb._active_edge_flags(scene, edges, {}) is None
    edges[0].layer = None
    edges[0].soft = 0
    assert wb._active_edge_flags(scene, edges, {}) is None
