# SPDX-License-Identifier: GPL-3.0-or-later
"""An ordered forest is common to workbench views, layers, and IGZ."""
from types import SimpleNamespace

from core import scene_folders as sf
from core._native import native
from core.scene import Scene


def test_only_paths_entering_a_cycle_lose_their_parent():
    # A missing grandparent still leaves the direct link visible.
    assert native.folder_links([1, 5, 1, 0, 2]) == [1, -1, 1, 0, 2]
    assert native.folder_links([1, 0, 1, 2, -1, 4]) == [-1, -1, -1, -1, -1, 4]
    assert native.folder_links([-2**63, 2**63 - 1, 0]) == [-1, -1, 0]
    assert native.folder_links([]) == []
    chain = [*range(1, 6000), -1]
    assert native.folder_links(chain) == chain
    chain[-1] = 0
    assert native.folder_links(chain) == [-1] * len(chain)


def test_names_are_not_row_indices_and_query_keys_are_not_declared_folders():
    huge = str(2**97)
    scene = Scene()
    scene.scene_folders = ["街景", huge, "街景", "A", "B", "", 1, "Tail"]
    scene.scene_folder_parents = {"街景": huge, huge: "ghost", "ghost": "街景",
                                  "A": "B", "B": "A", "Tail": "B", "延伸": "街景"}
    scene.saved_views = [SimpleNamespace(folder=f) for f in (None, "延伸", "A", "延伸")]
    expected = {"街景": huge, huge: None, "A": None, "B": None, "Tail": None, "延伸": "街景"}
    assert list(sf.relationships(scene).items()) == list(expected.items())
    assert [sf.folder_parent(scene, key) for key in expected] == list(expected.values())
    assert sf.folder_parent(scene, "ghost") == "街景"
    assert sf.subfolders(scene, None) == [huge, "A", "B", "Tail"]
    assert sf.subfolders(scene, huge, deep=True) == ["街景", "延伸"]
    scene.scene_folder_parents["B"] = "街景"
    assert sf.relationships(scene)["Tail"] == "B"
    assert sf.subfolders(scene, huge, deep=True) == ["街景", "B", "延伸", "A", "Tail"]

def test_tree_order_uses_identity_and_first_appearance_of_implicit_folders():
    scene = Scene()
    scene.scene_folders = ["1", "2", "3", "4"]
    scene.scene_folder_parents = {"2": "1", "3": "1", "4": "2"}
    views = [SimpleNamespace(folder=name)
             for name in ("1", None, "1", "4", "3", "2", "5", "", "5")]
    scene.saved_views = original = views + [views[5]]
    ordered = sf.tree_order(scene)
    expected = [3, 5, 5, 4, 0, 2, 6, 8, 1, 7]
    assert [id(v) for v in ordered] == [id(views[i]) for i in expected]
    sf.sync_order(scene)
    assert scene.saved_views is original
    assert [id(v) for v in original] == [id(views[i]) for i in expected]
    sf.move_rows(scene, [views[0], views[6]], [], "2", before=views[5])
    expected = [3, 0, 6, 5, 5, 4, 2, 8, 1, 7]
    assert [id(v) for v in original] == [id(views[i]) for i in expected]

def test_explicit_and_inferred_layer_folder_links_round_trip(tmp_path):
    import json
    from core import layers
    from formats import igz

    scene = Scene()
    scene.layer_folders = ["A", "B", "D", "E"]
    scene.folder_parents = {"A": "B", "B": "A", "C": "A", "D": "C", "E": "D"}
    for name in "CDE":
        layer = layers.Layer("Layer-" + name)
        layer.folder = name
        scene.layers.append(layer)
    assert layers.folders_of(scene) == ["A", "B", "D", "E", "C"]
    assert layers.folder_parent(scene, "E") is None
    assert "folder_parents" not in layers.template_of(scene)
    scene.folder_parents.pop("B")
    assert layers.subfolders(scene, "B", deep=True) == ["A", "C", "D", "E"]
    assert layers.ordered_names(scene)[-3:] == ["Layer-E", "Layer-D", "Layer-C"]
    assert layers.template_of(scene)["folder_parents"] == scene.folder_parents
    path = tmp_path / "folders.igz"
    igz.save_scene(scene, path, fmt="json")
    raw = json.loads(path.read_bytes())["scene"]
    assert raw["layer_folder_parents"] == {"A": "B", "D": "C", "E": "D"}
    back = Scene()
    igz.load_into(back, path)
    assert layers.folder_parent(back, "D") == "C"
    assert layers.folder_parent(back, "C") is None
