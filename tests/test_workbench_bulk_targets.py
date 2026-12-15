# SPDX-License-Identifier: GPL-3.0-or-later
"""A large request must enforce the same live permissions as one ID."""
import pytest
from PySide6.QtGui import QVector3D as V

from core.group import Group
from core.layers import Layer
from core.mesh import Edge, Face
from scripts import formo_workbench as wb


@pytest.fixture
def batch():
    doc = wb.Document()
    try:
        mesh = doc.scene.mesh
        for i in range(80):
            x = 2 * i
            mesh.add_face([V(x, 0, 0), V(x + 1, 0, 0), V(x + 1, 1, 0), V(x, 1, 0)])
        doc.snapshot("s")
        # A repeated key keeps its first place in the request.
        objects = mesh.edges[::-1] + mesh.faces
        keys = [doc.edge_ids[e] for e in mesh.edges[::-1]] + [doc.face_ids[f] for f in mesh.faces]
        assert len(keys) == 400
        yield doc, objects, {"ids": keys + keys[::-13]}
    finally:
        doc.close()


def watch_flags(monkeypatch):
    seen = []
    real = wb._native.native.mesh_display_flags

    def observe(layers, rows, default, inherited):
        seen.append((len(rows), inherited))
        return real(layers, rows, default, inherited)

    monkeypatch.setattr(wb._native.native, "mesh_display_flags", observe)
    return seen


def denied(doc, args, **kw):
    with pytest.raises(ValueError, match=r"^Choose an editable object\.$"):
        doc._targets(args, **kw)


def test_one_batch_in_request_order_on_cold_and_warm_ids(batch, monkeypatch):
    doc, expected, args = batch
    seen = watch_flags(monkeypatch)
    expected[-1].interior = True  # ID already published. This is not a draw pass.
    for _ in range(2):
        assert doc._targets(args) == (expected, [])
    assert seen == [(1, ""), (1, "")]
    assert doc._mesh_target(args["ids"][0]) is expected[0]
    assert doc._mesh_target(args["ids"][399]) is expected[-1]


@pytest.mark.parametrize("slot", ["soft", "hidden", "layer"])
def test_edge_permission_is_fresh_even_for_unhide_or_unlock(batch, slot):
    doc, expected, args = batch
    edge = expected[99]
    doc._targets(args)
    doc.scene.layers.append(Layer("A", locked=True))
    setattr(edge, slot, "A" if slot == "layer" else True)
    denied(doc, args)
    denied(doc, args, allow_hidden=True, allow_locked=True)
    setattr(edge, slot, None if slot == "layer" else False)
    assert doc._targets(args) == (expected, [])


def test_face_hide_layer_lock_unknown_and_duplicate_tags(batch):
    doc, expected, args = batch
    name = "楼层\x00\ud800"
    face = expected[-2]
    face.attrs.update(layer=name)
    assert doc._targets(args) == (expected, [])
    first = Layer(name)
    doc.scene.layers.extend([first, Layer(name, locked=True)])
    assert doc._targets(args) == (expected, [])
    first.visible = False
    denied(doc, args)
    assert doc._targets(args, allow_hidden=True) == (expected, [])
    first.visible, first.locked = True, True
    denied(doc, args)
    assert doc._targets(args, allow_locked=True) == (expected, [])
    first.locked = False
    face.attrs["hidden"] = True
    denied(doc, args)
    assert doc._targets(args, allow_hidden=True) == (expected, [])


def test_open_mesh_membership_and_already_published_ids(batch):
    doc, expected, args = batch
    scene = doc.scene
    owner = Group()
    owner.layer = "外层"
    scene.layers.append(Layer(owner.layer))
    scene.edit_group = Group()
    scene._edit_stack = [{"group": owner}, {"group": scene.edit_group}]
    default = scene.layer(wb.layers.DEFAULT_LAYER)
    assert default is not None
    default.locked = True
    expected[-1].attrs["layer"] = default.name
    expected[0].layer = default.name
    assert doc._targets(args) == (expected, [])
    # A plugin replaces one face without republishing the ID table.
    face = expected[-1]
    other = Face(face.loop)
    scene.mesh.faces[-1] = other
    doc.face_ids[other] = doc.face_ids[face]
    doc._faces_by_id = None
    denied(doc, args)
    scene.version += 1
    assert doc._targets(args) == (expected[:-1] + [other], [])
    # Fresh membership also rejects an ID pointing outside the open mesh.
    scene.mesh.faces[-1] = face
    scene.version += 1
    denied(doc, args)


def test_group_collision_keeps_mesh_first_unless_edge_denied(batch):
    doc, expected, args = batch
    g = Group(uid=args["ids"][0])
    doc.scene.groups.append(g)
    assert doc._targets(args) == (expected, [])
    expected[0].hidden = True
    assert doc._targets(args) == ([g] + expected[1:], [g])
    g.locked = True
    denied(doc, args)


@pytest.mark.parametrize("switch", ["edge", "display", "layer", "table"])
def test_custom_readers_are_not_bypassed_or_called_twice(batch, monkeypatch, switch):
    doc, expected, args = batch
    seen = watch_flags(monkeypatch)
    events = []

    def log(method):
        def record(*values):
            events.append(values[-1])
            return method(*values)
        return record

    if switch == "edge":
        monkeypatch.setattr(wb, "editable_edge", log(wb.editable_edge))
    elif switch == "display":
        cls = type(doc.scene)
        monkeypatch.setattr(cls, "entity_display_state", log(cls.entity_display_state))
    elif switch == "layer":
        monkeypatch.setattr(doc.scene, "layer", log(doc.scene.layer))
    else:
        monkeypatch.setattr(doc, "_mesh_target", log(doc._mesh_target))
    assert doc._targets(args) == (expected, [])
    assert not seen
    if switch == "table":
        assert events == args["ids"][:400]
    elif switch == "layer":
        assert len(events) == 400
    else:
        assert events == (expected[:320] if switch == "edge" else expected)


def test_custom_attribute_mapping_changes_the_next_face(batch, monkeypatch):
    doc, expected, args = batch
    seen = watch_flags(monkeypatch)
    calls = []

    class Attrs(dict):
        def get(self, key, *default):
            if key == "layer":
                calls.append(key)
                expected[-1].attrs["hidden"] = True
            return super().get(key, *default)

    expected[-2].attrs = Attrs(layer="A")
    denied(doc, args)
    assert calls == ["layer"] and not seen


def test_a_later_cold_table_stays_cold_if_the_first_read_fails(batch, monkeypatch):
    doc, expected, args = batch
    assert doc._faces_by_id is None

    def explode(_):
        raise RuntimeError("blocked")

    monkeypatch.setattr(Edge, "soft", property(explode))
    with pytest.raises(RuntimeError, match="^blocked$"):
        doc._targets(args)
    assert doc._faces_by_id is None and doc._edges_by_id is not None


@pytest.mark.parametrize("what", ["unknown", "invalid", "edge", "face"])
def test_missing_or_invalid_id_in_a_large_request(batch, what):
    doc, _, args = batch
    args["ids"].insert(1, None if what == "invalid" else what + "-missing")
    with pytest.raises(ValueError, match="^Choose one or more editable objects" if what == "invalid"
                       else r"^Choose an editable object\.$"):
        doc._targets(args)


@pytest.mark.parametrize("slot", ["show_guides", "layers"])
def test_display_read_can_hide_a_later_edge(batch, monkeypatch, slot):
    doc, expected, args = batch
    host = type(doc.scene.display_style) if slot == "show_guides" else type(doc.scene)
    reads = []

    def read(owner):
        reads.append(slot)
        expected[1].hidden = True
        return vars(owner)[slot]

    monkeypatch.setattr(host, slot, property(read), raising=False)
    denied(doc, args)
    # The newly hidden edge short-circuits without reading its display.
    assert len(reads) == 319


def test_incomplete_edge_does_not_inherit_the_enclosing_layer(batch, monkeypatch):
    doc, expected, args = batch
    parent = Group()
    parent.layer = "Owner"
    doc.scene._edit_stack = [{"group": parent}]
    doc.scene.layers.append(Layer(parent.layer))
    doc.scene.layer(wb.layers.DEFAULT_LAYER).locked = True
    monkeypatch.delattr(expected[1], "v0")
    denied(doc, args)


@pytest.mark.parametrize("missing", ["visible", "locked", "name"])
def test_unrelated_incomplete_layer_after_first_match_is_never_read(batch, missing):
    doc, expected, args = batch
    unused = Layer("Unused")
    delattr(unused, missing)
    doc.scene.layers.append(unused)
    assert doc._targets(args) == (expected, [])


def test_explicit_layers_never_touch_unrelated_deferred_mesh(batch):
    doc, expected, args = batch
    owner = Group()
    owner.layer = "Owner"
    doc.scene._edit_stack = [{"group": owner}]
    for entity in expected:
        if type(entity) is Face:
            entity.attrs["layer"] = "Local"
        else:
            entity.layer = "Local"

    def fail(mesh):
        pytest.fail("must not materialize an unrelated mesh")

    doc.scene.mesh = wb.Mesh()
    assert wb.DeferredMesh.defer(doc.scene.mesh, fail, 1)
    assert doc._targets(args) == (expected, [])
    assert type(doc.scene.mesh) is wb.DeferredMesh


@pytest.mark.parametrize("index", [0, 2, 19, 319, 331, 399])
def test_one_veto_survives_every_other_row_of_the_layer(batch, monkeypatch, index):
    doc, expected, args = batch
    for j, obj in enumerate(expected):
        name = "Layer 0" if j % 3 == 2 else ("A" if j % 3 == 1 else None)
        if type(obj) is Face:
            obj.attrs["layer"] = name
        else:
            obj.layer = name
    seen = watch_flags(monkeypatch)
    assert doc._targets(args) == (expected, [])
    obj = expected[index]
    if type(obj) is Face:
        obj.attrs["hidden"] = True
    else:
        obj.hidden = True
    denied(doc, args)
    assert seen == [(3, ""), (3, "")]


@pytest.mark.parametrize("reason", ["soft", "hidden", "locked", "invisible", "face", "explicit"])
def test_rejection_publishes_only_the_id_maps_the_command_reached(batch, reason):
    doc, expected, args = batch
    obj = expected[30]
    if reason in ("soft", "hidden"):
        setattr(obj, reason, True)
    elif reason == "face":
        expected[340].attrs["hidden"] = True
    elif reason == "explicit":
        owner = Group()
        owner.layer = "Parent"
        doc.scene._edit_stack = [{"group": owner}]
        for item in expected:
            if type(item) is Face:
                item.attrs["layer"] = "Here"
            else:
                item.layer = "Here"
        expected[-1].attrs["hidden"] = True
    else:
        obj.layer = "A"
        doc.scene.layers.append(Layer("A", visible=reason != "invisible", locked=reason == "locked"))
    assert doc._faces_by_id is None and doc._edges_by_id is None
    denied(doc, args)
    assert doc._faces_by_id == dict(zip(doc.face_ids.values(), doc.face_ids))
    assert doc._edges_by_id == dict(zip(doc.edge_ids.values(), doc.edge_ids))
    assert "_open_mesh_ids" not in vars(doc.scene)
    assert not doc.history.undo_stack and not doc.history.redo_stack


def test_all_hidden_inherited_rejection_keeps_the_membership_cache_cold(batch):
    doc, expected, args = batch
    owner = Group()
    owner.layer = "Parent"
    doc.scene._edit_stack = [{"group": owner}]
    for item in expected:
        if type(item) is Face:
            item.attrs["hidden"] = True
        else:
            item.hidden = True
    denied(doc, args)
    assert "_open_mesh_ids" not in vars(doc.scene)
    expected[0].hidden = False
    denied(doc, args)
    assert id(expected[0]) in doc.scene._open_mesh_ids[1]


def _locked_parent(doc):
    owner = Group()
    owner.layer = "Parent"
    doc.scene.layers.append(Layer("Parent", locked=True))
    doc.scene._edit_stack = [{"group": owner}]


def test_rejection_still_checks_the_edges_even_if_the_first_face_is_hidden(batch):
    doc, expected, args = batch
    _locked_parent(doc)
    expected[-1].attrs["hidden"] = True
    denied(doc, {"ids": [args["ids"][399], *args["ids"]]})
    assert id(expected[0]) in doc.scene._open_mesh_ids[1]


@pytest.mark.parametrize("locked", [False, True])
def test_custom_membership_writer_sees_the_same_published_ids(batch, monkeypatch, locked):
    doc, expected, args = batch
    _locked_parent(doc)
    doc.scene.layers[-1].locked = locked
    seen = []
    write = wb.Scene.__setattr__

    def observe(obj, name, value):
        if name == "_open_mesh_ids":
            seen.append((doc._edges_by_id is not None, doc._faces_by_id is not None))
        write(obj, name, value)

    monkeypatch.setattr(wb.Scene, "__setattr__", observe)
    if locked:
        denied(doc, args)
    else:
        assert doc._targets(args) == (expected, [])
    assert seen == [(True, False)]


def test_custom_membership_reader_keeps_order_and_stops_at_denied_edge(batch):
    doc, expected, args = batch
    _locked_parent(doc)
    scene = doc.scene
    mesh = scene.mesh
    seen = []

    class Members(set):
        def __contains__(self, item):
            seen.append(item)
            return super().__contains__(item)

    key = (id(mesh), scene.version, len(mesh.faces), len(mesh.edges))
    scene._open_mesh_ids = key, Members(map(id, expected))
    denied(doc, args)
    assert seen == list(map(id, expected[:320]))


def test_custom_member_id_may_change_the_next_edge_before_permission_is_read(batch):
    doc, expected, args = batch
    _locked_parent(doc)
    scene = doc.scene
    scene.layers[-1].locked = False
    mesh = scene.mesh

    class Identity(int):
        __hash__ = int.__hash__

        def __eq__(self, other):
            expected[1].hidden = True
            return int.__eq__(self, other)

    key = (id(mesh), scene.version, len(mesh.faces), len(mesh.edges))
    members = set(map(id, expected[1:]))
    members.add(Identity(id(expected[0])))
    scene._open_mesh_ids = key, members
    assert not expected[1].hidden
    denied(doc, args)
    assert expected[1].hidden
