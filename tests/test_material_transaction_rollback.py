# SPDX-License-Identifier: GPL-3.0-or-later
"""Fail late in a registry edit, after a different placement was painted."""
from copy import deepcopy

import pytest
from PySide6.QtGui import QColor, QImage, QVector3D as V

from core import history
from core.group import Group
from core.materials import Material
from scripts.formo_workbench import Document


@pytest.fixture
def project(tmp_path, monkeypatch):
    monkeypatch.setenv("INGETRAZO_TEXTURE_CACHE", str(tmp_path / "images"))
    source = tmp_path / "sample.png"
    image = QImage(4, 2, QImage.Format.Format_RGBA8888)
    image.fill(QColor("#507c84"))
    assert image.save(str(source))
    doc = Document()
    doc.history.error_log = str(tmp_path / "failures.log")
    scene = doc.scene
    clay = Material("Clay", (.2, .3, .4), {"path": str(source), "sw": 2., "sh": 1.})
    for entry in (Material("First"), clay, Material("Sand", (.6, .7, .5))):
        scene.materials[entry.name] = entry
    outer, child, late, kept = (Group() for _ in range(4))
    instance = Group(child.mesh)
    outer.children.append(child)
    scene.groups.extend([outer, instance, late])
    scene.kept_components.append(kept)
    groups = [outer, child, instance, late, kept]
    meshes = [scene.loose_mesh, outer.mesh, child.mesh, late.mesh, kept.mesh]
    for i, g in enumerate(groups):
        g.material = clay.face_attrs()
        g.material["texture"]["sw"] = i + .3
    for i, m in enumerate(meshes):
        f = m.add_face([V(), V(1., 0., 0.), V(0., 1., 0.)])
        f.attrs.update(clay.face_attrs())
        f.attrs["opacity"] = None  # distinct from a missing key
        f.attrs["back"] = {"color": (.1, .2, .3)}
        f.attrs["texture"]["sw"] = 3. + i
        m.edges[0].material = clay.face_attrs()
        m.edges[0].material["texture"]["rot"] = 10 * i
    # Dropping a pre-existing redo entry on failure would lose user work.
    doc._execute(history.AddEdgeCommand(V(3., 1., 0.), V(3., 2., 0.)))
    assert doc.history.undo()
    try:
        yield doc, groups, meshes
    finally:
        doc.close()


def checkpoint(project):
    doc, groups, meshes = project
    h, s = doc.history, doc.scene
    stack = (h.state, list(h.undo_stack), list(h.redo_stack))
    registry = s.materials
    values = list(registry.items())
    attrs = [(f, f.attrs) for m in meshes for f in m.faces]
    owners = [(obj, obj.material) for obj in [*groups, *(e for m in meshes for e in m.edges)]]
    recipes = [a for _, a in attrs + owners if a is not None]
    fields = [(r, list(r.items()), deepcopy(r)) for r in recipes]

    def verify():
        assert s.materials is registry
        assert list(registry) == [name for name, _ in values]
        assert all(registry[name] is old for name, old in values)
        assert all(f.attrs is old for f, old in attrs)
        assert all(obj.material is old for obj, old in owners)
        for r, previous, saved in fields:
            assert r == saved and list(r) == [key for key, _ in previous]
            assert all(r[key] is v for key, v in previous)
        assert (h.state, h.undo_stack, h.redo_stack) == stack
    return verify


@pytest.mark.parametrize("where", ["face", "edge", "container", "kept_edge"])
def test_invalid_base_after_other_objects_changed(project, where):
    doc, groups, meshes = project
    late, kept = groups[-2:]
    broken = {"face": late.mesh.faces[0].attrs, "edge": late.mesh.edges[0].material,
              "container": late.material, "kept_edge": kept.mesh.edges[0].material}[where]
    broken["texture"]["base"] = 1
    verify = checkpoint(project)
    command = dict(op="material_edit", material="Clay", color=[78, 58, 189, 190])
    with pytest.raises(ValueError, match="CompoundCommand"):
        doc.command(command)
    verify()
    del broken["texture"]["base"]
    doc.command(command)
    assert doc.history.undo() and doc.history.redo()


@pytest.mark.parametrize("wrapped", [False, True])
def test_rejected_rename_restores_collision_and_attribute_order(project, monkeypatch, wrapped):
    doc, groups, meshes = project
    verify = checkpoint(project)

    def reject(*_args, **_kw):
        assert groups[1].material["mat"] == "Sand"
        assert meshes[-1].edges[0].material["mat"] == "Sand"
        raise history.CommandRejected("late refusal")

    monkeypatch.setattr(history.RestampMaterialCommand, "_count_meshes", reject)
    cmd = history.RestampMaterialCommand("Clay", Material("Sand", (.25, .5, .9)))
    if wrapped:
        cmd = history.CompoundCommand([history.CompoundCommand([cmd])])
    assert not doc.history.execute(cmd)
    assert doc.history.last_rejected == "late refusal"
    verify()


def test_a_previous_part_and_an_incomplete_part_both_roll_back(project, monkeypatch):
    doc, groups, meshes = project
    verify = checkpoint(project)
    first = history.EditTexturedMaterialCommand("Clay", None, size=(7., 8., 12.))
    last = history.RestampMaterialCommand("Clay", Material("Ceramic"))

    def reject(*args, **kwargs):
        assert groups[1].material["mat"] == "Ceramic"
        raise history.CommandRejected("second part")

    monkeypatch.setattr(last, "_count_meshes", reject)
    assert not doc.history.execute(history.CompoundCommand([first, last]))
    assert doc.history.last_rejected == "second part"
    verify()


def test_failed_redo_can_be_retried(project):
    doc, groups, meshes = project
    doc._execute(history.EditTexturedMaterialCommand("Clay", (.65, .25, .3)))
    assert doc.history.undo()
    damaged = meshes[-2].faces[0].attrs["texture"]
    damaged["base"] = 1
    verify = checkpoint(project)
    with pytest.raises(TypeError):
        doc.history.redo()
    verify()
    damaged.pop("base")
    assert doc.history.redo()
    assert doc.history.undo()


def test_failed_undo_remains_undoable(project, monkeypatch):
    doc, groups, meshes = project
    cmd = history.RestampMaterialCommand("Clay", Material("Brick", (.8, .6, .4)))
    doc._execute(cmd)
    verify = checkpoint(project)

    def refuse(*_args, **_kw):
        assert groups[0].material["mat"] == "Clay"
        raise history.CommandRejected("undo refused")

    with monkeypatch.context() as patch:
        patch.setattr(cmd, "_count_meshes", refuse)
        with pytest.raises(history.CommandRejected, match="undo refused"):
            doc.history.undo()
    verify()
    assert doc.history.undo()
    assert doc.history.redo()


def test_replaced_command_recovers_targets_outside_open_mesh(project):
    doc, groups, meshes = project
    verify = checkpoint(project)
    cmd = history.RestampMaterialCommand("Clay", Material("Sand"))

    def custom(scene):
        scene.materials.pop("Clay")
        groups[1].material = None
        meshes[-2].faces[0].attrs.clear()
        meshes[-1].edges[0].material = None
        raise history.CommandRejected("custom")

    cmd.do = custom
    assert not doc.history.execute(cmd)
    assert doc.history.last_rejected == "custom"
    verify()


def test_retry_same_edit_after_repairing_the_registry_source(project):
    doc, _groups, _meshes = project
    old = doc.scene.materials["Clay"]
    old.texture["base"] = 1
    command = history.EditTexturedMaterialCommand("Clay", (.2, .5, .8), size=(8., 4., 5.))
    verify = checkpoint(project)
    assert not doc.history.execute(command)
    verify()
    old.texture.pop("base")
    assert doc.history.execute(command)
    new = doc.scene.materials["Clay"]
    assert isinstance(new, Material) and new.texture["sw"] == 8.
    assert doc.history.undo()
    assert doc.scene.materials["Clay"] is old
    assert doc.history.redo()
    assert doc.scene.materials["Clay"] is new


@pytest.mark.parametrize("wrapped", [False, True])
def test_retry_resamples_the_current_recipe_and_targets(project, monkeypatch, wrapped):
    doc, groups, meshes = project
    clay = doc.scene.materials["Clay"]
    cmd = history.RestampMaterialCommand("Clay", Material("Brick", (.8, .6, .4)))
    op = history.CompoundCommand([cmd]) if wrapped else cmd

    def refuse(*_args, **_kw):
        raise history.CommandRejected("late refusal")

    verify = checkpoint(project)
    with monkeypatch.context() as patch:
        patch.setattr(cmd, "_count_meshes", refuse)
        assert not doc.history.execute(op)
    verify()
    # The user may have fixed the material or painted something else before retrying.
    changed = meshes[-2].faces[0]
    new = meshes[-2].add_face([V(0., 0., 2.), V(1., 0., 2.), V(0., 1., 2.)])
    new.attrs.update(clay.face_attrs())
    changed.attrs["mat"] = "Sand"
    groups[-2].material = other = doc.scene.materials["Sand"].face_attrs()
    assert doc.history.execute(op)
    assert new.attrs["mat"] == "Brick"
    assert changed.attrs["mat"] == "Sand" and groups[-2].material is other
    assert doc.history.undo()
    assert doc.scene.materials["Clay"] is clay and "Brick" not in doc.scene.materials
    assert new.attrs["mat"] == "Clay" and changed.attrs["mat"] == "Sand"
    assert groups[-2].material is other
    assert doc.history.redo()
    assert new.attrs["mat"] == "Brick" and changed.attrs["mat"] == "Sand"


def test_failed_undo_restores_finish_and_pending_registration(project, monkeypatch):
    doc, _groups, _meshes = project
    sand = doc.scene.materials["Sand"]
    clay = history.RestampMaterialCommand("Clay", Material("Brick"))
    salt = Material("Salt")
    cmd = history.CompoundCommand([
        clay, history.SetMaterialFinishCommand("Sand", "metal"),
        history.SetFaceMaterialTagCommand([], "Salt", salt),
    ])
    doc._execute(cmd)
    verify = checkpoint(project)

    def reject(*_args, **_kw):
        assert sand.finish is None and "Salt" not in doc.scene.materials
        raise history.CommandRejected("undo refused")

    with monkeypatch.context() as patch:
        patch.setattr(clay, "_count_meshes", reject)
        with pytest.raises(history.CommandRejected, match="undo refused"):
            doc.history.undo()
    verify()
    assert sand.finish == "metal"
    assert doc.history.undo()
    assert sand.finish is None and "Salt" not in doc.scene.materials
    assert doc.history.redo()
    assert sand.finish == "metal" and doc.scene.materials["Salt"] is salt


def test_mixed_retry_captures_paint_changes_between_attempts(project, monkeypatch):
    doc, _groups, meshes = project
    f = meshes[-1].faces[0]
    f.attrs["mat"] = "Sand"
    edge = meshes[-1].edges[1]
    clay = history.RestampMaterialCommand("Clay", Material("Brick"))
    cmd = history.CompoundCommand([
        history.SetFaceColorCommand([f], (.8, .7, .6)),
        history.SetFaceOpacityCommand([f], .85),
        history.SetFaceTextureCommand([f], None),
        history.SetEdgeMaterialCommand([edge], {"mat": "Sand"}),
        clay,
    ])
    verify = checkpoint(project)

    def reject(*_args, **_kw):
        raise history.CommandRejected("rejected paint batch")

    with monkeypatch.context() as patch:
        patch.setattr(clay, "_count_meshes", reject)
        assert not doc.history.execute(cmd)
    verify()
    f.attrs.update(color=[.6, .3, .1], opacity=.25, texture={"path": "replacement"})
    edge.material = {"mat": "First"}
    expected = deepcopy(f.attrs)
    doc._execute(cmd)
    assert doc.history.undo()
    assert f.attrs == expected and edge.material == {"mat": "First"}


def test_replaced_command_restores_in_place_paint_and_base_edits(project):
    doc, groups, meshes = project
    clay = doc.scene.materials["Clay"]
    original = clay.texture
    source = original["path"]
    verify = checkpoint(project)
    cmd = history.RestampMaterialCommand("Clay", Material("Brick"))

    def fail(scene):
        scene.materials["Clay"].texture["path"] = "partial"
        scene.materials["Clay"].texture = None
        groups[1].material["texture"]["sw"] = 0.
        meshes[-2].faces[0].attrs["back"].clear()
        meshes[-1].edges[0].material.clear()
        raise history.CommandRejected("stop")

    cmd.do = fail
    assert not doc.history.execute(cmd)
    verify()
    assert clay.texture is original and clay.texture["path"] == source


@pytest.mark.parametrize("role", ["face", "edge", "kept_edge"])
def test_rejected_registry_edit_restores_previously_unpainted_targets(project, role):
    doc, groups, meshes = project
    late, kept = meshes[-2:]
    face = late.faces[0]
    face.attrs.clear()
    edge = (late if role == "edge" else kept).edges[-1]
    assert edge.material is None
    verify = checkpoint(project)
    cmd = history.RestampMaterialCommand("Clay", Material("Brick"))

    def fail(scene):
        if role == "face":
            face.attrs["mat"] = "Brick"
        else:
            edge.material = {"mat": "Brick"}
        raise history.CommandRejected("stop")

    cmd.do = fail
    assert not doc.history.execute(cmd)
    verify()


def test_failed_registry_edit_keeps_shared_color_and_placement_lists(project):
    doc, groups, meshes = project
    clay = doc.scene.materials["Clay"]
    color = [.1, .2, .3]
    corner = [4., 2., 1.]
    pins = [corner, [1., 1., 3.]]
    face = meshes[-2].faces[0]
    face.attrs["color"] = color
    face.attrs["texture"]["uvw"] = pins
    groups[1].material["texture"]["uvw"] = pins
    clay.texture["uvw"] = pins
    verify = checkpoint(project)
    cmd = history.RestampMaterialCommand("Clay", Material("Brick"))

    def fail(scene):
        color[0] = .9
        pins.reverse()
        corner.clear()
        raise history.CommandRejected("stop")

    cmd.do = fail
    assert not doc.history.execute(cmd)
    verify()
    assert clay.texture["uvw"] is face.attrs["texture"]["uvw"] is pins
    assert groups[1].material["texture"]["uvw"] is pins
    assert pins[0] is corner and corner == [4., 2., 1.]
    assert face.attrs["color"] is color and color == [.1, .2, .3]


@pytest.mark.parametrize("outer", ["drawing", "stitch", "group_context"])
def test_failed_edit_inside_a_mesh_command_restores_other_paints(project, outer):
    doc, groups, meshes = project
    kept = meshes[-1].edges[0].material["texture"]
    kept["base"] = 1
    restore = checkpoint(project)
    edit = history.EditTexturedMaterialCommand("Clay", (.1, .2, .8))
    if outer == "drawing":
        batch = history.SnapshotCompound([edit], heal=False)
    elif outer == "stitch":
        batch = history.MeshSnapshotCommand([edit], [])
    else:
        batch = history.GroupInContextCommand(edit, groups[0])
    assert not doc.history.execute(history.CompoundCommand([batch]))
    assert doc.history.last_error
    restore()
    assert edit._old_faces is None


def _component_frame(cmd):
    """The instance must point to the same part list and definition on failure."""
    group = cmd.group
    held = [(g, g.mesh, g.children, g.xform, g.axes, g.explode_offset)
            for g in [group, *group.children, *(sib for sib, _ in cmd._shared)]]
    links = cmd._shared

    def verify():
        assert cmd._shared is links
        for g, mesh, children, xform, axes, offset in held:
            assert g.mesh is mesh and g.children is children
            assert g.xform is xform and g.axes is axes and g.explode_offset is offset
    return verify


@pytest.mark.parametrize("operation", ["undo", "redo"])
def test_failed_material_replay_after_closing_a_component(project, operation):
    doc, groups, meshes = project
    from PySide6.QtGui import QMatrix4x4

    # The identity fixture distinguishes a missing key from None. Use
    # displayable values for the initial Workbench snapshot.
    for mesh in meshes:
        mesh.faces[0].attrs.pop("opacity", None)
    parent, child = groups[:2]
    parent.xform = QMatrix4x4()
    parent.xform.translate(6., 3., 2.)
    parent.xform.scale(1.25)
    child.explode_offset = (.3, .4, .2)
    child.xform = QMatrix4x4()
    other = Group(parent.mesh, name="Copy")
    other.xform = QMatrix4x4()
    other.children = [Group(child.mesh)]
    doc.scene.groups.append(other)
    doc.snapshot("s")
    doc.command(dict(op="enter_group", id=parent.uid))
    edit = history.EditTexturedMaterialCommand("Clay", (.2, .4, .8))
    doc._execute(edit)
    doc.command(dict(op="leave_all_groups"))
    cmd = doc.history.undo_stack[-1]
    assert isinstance(cmd, history.ReshareDefinitionCommand) and edit in cmd.inner
    if operation == "redo":
        assert doc.history.undo()
        tex = meshes[-2].faces[0].attrs["texture"]
        tex["base"] = 1
    else:
        undo = edit.undo

        def fail(scene):
            undo(scene)
            raise history.CommandRejected("failed after changing paint")
        edit.undo = fail
    restore = checkpoint(project)
    check_frame = _component_frame(cmd)
    with pytest.raises((history.CommandRejected, TypeError)):
        getattr(doc.history, operation)()
    restore()
    check_frame()
    if operation == "redo":
        del tex["base"]
        assert doc.history.redo()
    else:
        del edit.undo
        assert doc.history.undo()


def test_failed_later_step_does_not_leave_a_completed_paint_snapshot(project):
    doc, groups, meshes = project
    replacement = Material("Clay", (.4, .9, .6))
    edit = history.RestampMaterialCommand("Clay", replacement)
    drawing = history.SnapshotCompound([edit], heal=False)
    later = history.CompoundCommand([])
    batch = history.CompoundCommand([drawing, later])

    def stop(scene):
        raise history.CommandRejected("blocked after drawing")

    later.do = stop
    restore = checkpoint(project)
    assert not doc.history.execute(batch)
    assert doc.history.last_rejected == "blocked after drawing"
    restore()
    assert drawing.before is drawing.after is None
    del later.do
    assert doc.history.execute(batch)
    assert doc.scene.materials["Clay"] is replacement
    assert groups[0].material["color"] == replacement.face_attrs()["color"]
