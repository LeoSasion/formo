# SPDX-License-Identifier: GPL-3.0-or-later
"""Multi-storey components keep the parent's identity and the visible child order."""
import json

import pytest
from PySide6.QtGui import QMatrix4x4, QVector3D as V

from core.group import Group
from core.layers import Layer
from core.mesh import Mesh
from scripts import formo_workbench as wb


def _tile():
    mesh = Mesh()
    mesh.add_face([V(), V(3., 0., 0.), V(2., 1., 0.), V(0., 1., 0.)])
    mesh.add_edge(V(0., 3., 0.), V(2., 3., 0.))
    return mesh


@pytest.fixture
def floor():
    doc = wb.Document()
    try:
        parent = Group(name="楼层")
        parent.layer = "Up"
        mesh = _tile()
        for i in range(18):
            node = Group(mesh, name=f"Piece {i}")
            node.component = True
            node.xform = QMatrix4x4()
            node.xform.translate(4.25 * i, 0., -.1)
            parent.children.append(node)
        doc.scene.layers.extend([Layer("Up"), Layer("Off", visible=False)])
        doc.scene.groups = [parent]
        yield doc, parent, mesh
    finally:
        doc.close()


def _reply(doc):
    return doc.snapshot("k", _wire=True, prototypes=True)


def _compare(doc):
    reply = _reply(doc)
    raw = wb._snapshot_json(reply)
    assert wb._compact_json(reply).encode() == raw
    public = doc.snapshot("k", prototypes=True)
    assert wb._compact_json(public).encode() == raw
    return json.loads(raw)["mesh"]


def test_identical_child_geometry_uses_one_parent_id_and_retains_history(floor):
    doc, parent, mesh = floor
    saved = _reply(doc)
    baseline = wb._snapshot_json(saved)
    before = _compare(doc)
    assert len(before["triangles"]) == 36 and len(before["edges"]) == 90
    assert {r["object"] for k in ("triangles", "edges") for r in before[k]} == {parent.uid}
    doc.command({"op": "object_hide", "id": parent.uid})
    assert not _compare(doc)["triangles"]
    doc.command({"op": "undo"})
    assert _compare(doc) == before
    doc.command({"op": "redo"})
    assert not _compare(doc)["edges"]
    doc.command({"op": "undo"})
    parent.children[2].hidden = True
    parent.children[7].layer = "Off"
    mesh.edges[2].layer = "Off"
    mesh.edges[1].soft = True
    mesh.edges[0].hidden = True
    reduced = _compare(doc)
    assert len(reduced["triangles"]) == 32 and len(reduced["edges"]) == 32
    assert wb._snapshot_json(saved) == baseline


@pytest.mark.parametrize("change", [
    "rotated", "reflected", "scaled", "zero", "color", "face", "back", "hidden",
    "parent", "locked", "tag", "subtree", "other", "negative", "custom",
])
def test_recheck_child_style_transform_and_visibility_per_reply(floor, change):
    doc, parent, mesh = floor
    _compare(doc)
    child = parent.children[7]
    if change == "rotated":
        child.xform.rotate(17., 0., 0., 1.)
    elif change == "reflected":
        child.xform.scale(-1., .5, 1.)
    elif change == "scaled":
        child.xform.scale(3., 2., .5)
    elif change == "zero":
        child.xform = QMatrix4x4(*QMatrix4x4().copyDataTo())
    elif change == "color":
        parent.material = {"color": [.2, .3, .4]}
    elif change == "face":
        mesh.faces[0].attrs["color"] = [.4, .2, .7]
    elif change == "back":
        mesh.faces[0].attrs["back"] = {"color": [.5, .7, .2]}
    elif change == "hidden":
        mesh.edges[0].soft = True
        doc.scene.show_hidden_geometry = True
    elif change == "parent":
        parent.xform = QMatrix4x4()
        parent.xform.rotate(23., 0., 1., 0.)
    elif change == "locked":
        parent.locked = True
    elif change == "tag":
        doc.scene.layers[-2].locked = True
        child.layer = "Off"
    elif change == "subtree":
        child.children.append(Group(_tile()))
    elif change == "other":
        child.mesh = _tile()
        child.mesh.add_edge(V(1., 1., 4.), V(1., 2., 4.))
    elif change == "negative":
        mesh.faces[0].loop[0].position = V(-0., 0., 0.)
    elif change == "custom":
        child.xform.map = lambda p: p + V(-7., 5., 3.)
    _compare(doc)


def test_custom_visibility_is_still_read_for_every_instance(floor):
    doc, parent, mesh = floor
    original = doc.scene.entity_visible
    first = mesh.edges[0]
    seen = []

    def visit(entity):
        if entity is first:
            seen.append(1)
            return len(seen) % 2 == 0
        return original(entity)

    doc.scene.entity_visible = visit
    reply = _reply(doc)
    raw = wb._snapshot_json(reply)
    assert len(seen) == 18
    assert len(json.loads(raw)["mesh"]["edges"]) == 81
    assert wb._compact_json(doc.snapshot("k", prototypes=True)).encode() == raw
    assert len(seen) == 36


def test_child_walk_can_mutate_the_mesh_before_the_next_matrix(floor, monkeypatch):
    doc, parent, mesh = floor
    original = wb.visible_placements
    edge = mesh.edges[1]

    def visit(*args, **kwargs):
        saved = edge.hidden
        try:
            for i, row in enumerate(original(*args, **kwargs)):
                edge.hidden = i % 3 == 0
                yield row
        finally:
            edge.hidden = saved

    monkeypatch.setattr(wb, "visible_placements", visit)
    assert len(_compare(doc)["edges"]) == 84


@pytest.mark.parametrize("translated", [False, True])
def test_first_child_is_ordinary_and_later_rows_share_the_native_drawing(floor, translated):
    doc, parent, _ = floor
    if translated:
        parent.xform = QMatrix4x4()
        parent.xform.translate(2., -1., 0.25)
    _compare(doc)
    mesh = _reply(doc)["mesh"]
    for name, count in (("triangles", 36), ("edges", 90)):
        rows = mesh[name]
        assert len(rows) == count
        runs = [entry for entry in list.__iter__(rows) if type(entry) is tuple]
        assert runs and all(run[1] == parent.uid for run in runs)
        assert all(type(run[0]) is wb._native.native.TranslatedDrawing for run in runs)


@pytest.mark.parametrize("effect", ["replace", "paint", "matrix"])
def test_keep_the_walk_and_paints_bound_before_a_child_callback(floor, effect, monkeypatch):
    doc, parent, mesh = floor
    monkeypatch.setattr(doc, "_calibrate_placements", lambda *args: False)
    children = parent.children
    second = children[1]
    other = {"color": [.13, .27, .81]}
    second.material = other
    if effect == "matrix":
        second.xform = None
    # A plain snapshot computed before the callback has the same order
    # and paint table as the in-flight walk on this private request.
    expected = doc.snapshot("k", prototypes=True)["mesh"]
    targets = [(key, expected[key]) for key in ("triangles", "edges")]

    class Hidden:
        def __bool__(self):
            children[0].hidden = False
            if effect == "paint":
                second.material = None
            else:
                parent.children = children[2:]
            return False

    children[0].hidden = Hidden()
    actual = _reply(doc)["mesh"]
    assert children[0].hidden is False
    for key, rows in targets:
        assert actual[key] == rows


def test_custom_back_color_logic_is_not_shared_between_siblings(floor, monkeypatch):
    from core import materials

    doc, parent, mesh = floor
    monkeypatch.setattr(materials, "is_translucent", lambda attrs: True)
    reply = _compare(doc)
    assert all(item["back"] for item in reply["triangles"])


def test_cut_through_a_translated_child_keeps_uncut_group_sizes(floor):
    from core.section import SectionPlane

    doc, parent, mesh = floor
    plane = SectionPlane(V(9.5, 0., 0.), V(1., 0., 0.), active=True, uid=900)
    plane.fill = {"pattern": "none"}
    doc.scene.section_planes.append(plane)
    reply = _compare(doc)
    assert 0 < len(reply["triangles"]) < 36
    assert any(row.get("caps") for row in reply["edges"])
    assert doc.group_sizes == {parent.uid: (36, 90)}


def test_first_face_can_change_the_next_child_transform(floor):
    doc, parent, mesh = floor

    class Interior:
        def __bool__(self):
            parent.children[1].xform = None
            return False

    # Both snapshots compute parent bounds before visiting the faces.
    # The identity pose and no pose cover the same world extents.
    parent.children[1].xform = QMatrix4x4()
    mesh.faces[0].interior = Interior()
    _compare(doc)
    assert parent.children[1].xform is None


def test_no_class_read_of_a_replaced_comparison(floor, monkeypatch):
    doc, parent, mesh = floor

    class Compare:
        def __get__(self, obj, cls):
            if obj is None:
                pytest.fail("unexpected class access")
            return object.__eq__.__get__(obj, cls)

    monkeypatch.setattr(Group, "__eq__", Compare())
    _compare(doc)


def test_a_walk_that_restores_itself_keeps_control_of_the_remaining_poses(floor, monkeypatch):
    doc, parent, mesh = floor
    original = wb.visible_placements
    monkeypatch.setattr(doc, "_calibrate_placements", lambda *args: False)

    def once(*args, **kwargs):
        if not kwargs.get("with_layer"):
            yield from original(*args, **kwargs)
            return
        monkeypatch.setattr(wb, "visible_placements", original)
        for i, (node, matrix, layer) in enumerate(original(*args, **kwargs)):
            yield node, None if i == 2 else matrix, layer

    monkeypatch.setattr(wb, "visible_placements", once)
    expected = wb._compact_json(doc.snapshot("k", prototypes=True)).encode()
    monkeypatch.setattr(wb, "visible_placements", once)
    assert wb._snapshot_json(_reply(doc)) == expected


@pytest.mark.parametrize("binary", [False, True])
def test_initially_deferred_siblings_use_the_first_actual_drawing(floor, monkeypatch, tmp_path, binary):
    from core.mesh import DeferredMesh
    from formats import igz

    doc, parent, mesh = floor
    monkeypatch.setattr(igz, "_LARGE_DOCUMENT", 0 if binary else 100_000)
    monkeypatch.setattr(igz, "_BULK_MIN", 1)
    path = tmp_path / "floor.fm"
    igz.save_scene(doc.scene, path)
    opened = wb.Document(path, path.name)
    try:
        root, = opened.scene.groups
        shared = root.children[0].mesh
        assert type(shared) is DeferredMesh and all(p.mesh is shared for p in root.children)
        snapshot = _reply(opened)
        assert type(shared) is Mesh
        # Small replies can expand the private rows during JSON encoding.
        for kind in ("triangles", "edges"):
            runs = [r for r in list.__iter__(snapshot["mesh"][kind]) if type(r) is tuple]
            assert len(runs) == len(root.children) - 1
            assert all(r[1] == root.uid for r in runs)
        encoded = wb._snapshot_json(snapshot)
        assert encoded == wb._compact_json(opened.snapshot("k", prototypes=True)).encode()
    finally:
        opened.close()


def test_a_hidden_deferred_child_is_not_materialized_to_check_for_sharing(floor, monkeypatch):
    from core.mesh import DeferredMesh

    doc, parent, _ = floor
    child_mesh = Mesh()
    assert DeferredMesh.defer(child_mesh, lambda _: pytest.fail("unexpected build"), 1,
                              {"pos": [[0., 1., 2.], [1., 0., 0.], [0., 2., 0.]]})
    for node in parent.children:
        node.mesh = child_mesh
        node.hidden = True
    monkeypatch.setattr(doc, "_calibrate_placements", lambda *args: False)
    assert not _reply(doc)["mesh"]["triangles"]
    assert type(child_mesh) is DeferredMesh


def test_deferred_builder_can_replace_the_parent_children_during_the_walk(floor, monkeypatch):
    from core.mesh import DeferredMesh

    doc, parent, _ = floor
    previous = parent.children
    mesh = Mesh()
    for p in previous:
        p.mesh = mesh
    monkeypatch.setattr(doc, "_calibrate_placements", lambda *args: False)

    def load(target):
        target.add_face([V(), V(2., 0., 0.), V(0., 2., 0.)])
        parent.children = previous[2:]
        previous[1].xform = None

    assert DeferredMesh.defer(mesh, load, 1, {"pos": [[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]]})
    reply = _reply(doc)
    assert len(parent.children) == 16
    assert len(reply["mesh"]["triangles"]) == 18
    assert not any(type(r) is tuple for r in list.__iter__(reply["mesh"]["triangles"]))


def test_a_face_removed_while_loading_can_still_affect_later_draws(floor, monkeypatch):
    from core.mesh import DeferredMesh

    doc, parent, _ = floor
    monkeypatch.setattr(doc, "_calibrate_placements", lambda *args: False)

    def load(target):
        face = target.add_face([V(), V(2., 0., 0.), V(0., 2., 0.)])
        edge = target.edges[0]

        class Paint(dict):
            def __bool__(self):
                if face in target.faces:
                    target.remove_face(face)
                edge.hidden = not edge.hidden
                return False

        face.attrs = Paint()

    def drawing(private):
        mesh = Mesh()
        for p in parent.children:
            p.mesh = mesh
        assert DeferredMesh.defer(mesh, load, 1, {"pos": [[0., 0., 0.], [2., 0., 0.], [0., 2., 0.]]})
        snapshot = doc.snapshot("k", _wire=private, prototypes=True)
        assert type(mesh) is Mesh and not mesh.faces
        return json.loads(wb._snapshot_json(snapshot))["mesh"]

    expected = drawing(False)
    assert len(expected["triangles"]) == len(parent.children)
    assert drawing(True) == expected
