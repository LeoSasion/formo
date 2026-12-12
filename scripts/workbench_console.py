# SPDX-License-Identifier: GPL-3.0-or-later
"""Desktop Python prompt over the same scene and history as the workbench."""

from contextlib import redirect_stderr, redirect_stdout
from copy import deepcopy
from io import StringIO
import traceback

from PySide6.QtGui import QVector3D

from core import bim
from core.ai import _check_scene_lists
from core.group import Group
from core.history import Command, SnapshotImport
from core.layers import Layer
from core.mesh import Edge, Face, Mesh, Vertex
from core.purge import iter_groups
from core.scene import Scene
from georef.geopath import GeoPath


def _mesh_state(mesh, state=None):
    if state is None:
        state = mesh.capture_state()
    # Mesh snapshots normally assume paint recipes are replaced as a whole.
    # Console code can also mutate a nested dictionary.
    for _, _, attrs, _ in state["face_state"]:
        if attrs:
            attrs.update(deepcopy(attrs))
    state["paint"] = [deepcopy(edge.material) for edge in state["edges"]]
    return state


def _restore_mesh(mesh, state):
    mesh.restore_state(state)
    for face in mesh.faces:
        face.attrs = deepcopy(face.attrs)
    for edge, paint in zip(mesh.edges, state["paint"]):
        edge.material = deepcopy(paint)
    mesh.note_rewound()


def _properties(scene, groups):
    # Keep the objects referenced by older history entries and console aliases.
    # Copy the values of their editable fields, not the entire scene graph.
    for name, *_ in SnapshotImport._TRACKED:
        yield scene, name, list
    for name in ("kept_components", "section_planes", "section_boxes", "geo_paths",
                 "geo_points", "image_planes"):
        yield scene, name, list
    yield scene, "materials", dict
    for name in ("active_layer", "units", "north_deg", "ifc_project", "plugin_data",
                 "layer_folders", "folder_parents", "scene_folders", "scene_folder_parents",
                 "dimension_style", "display_style", "shadows", "animation",
                 "camera_home", "views_home", "show_axes", "show_hidden_objects",
                 "show_hidden_geometry", "show_section_planes", "show_section_cuts"):
        yield scene, name, deepcopy
    for group in groups:
        for name in Group.__slots__:
            if name in ("mesh", "owner", "context"):
                yield group, name, _identity
            else:
                yield group, name, list if name in ("children", "images") else deepcopy
    for dim in scene.dimensions:
        for name in ("_a", "_b", "offset", "axis", "layer", "text"):
            yield dim, name, deepcopy
    for sheet in scene.compositions:
        for name, value in vars(sheet).items():
            if name == "cajetin":
                yield sheet, name, _identity
            else:
                yield sheet, name, list if isinstance(value, list) else deepcopy
    for path in scene.geo_paths:
        # Derived surface triangles can be large and are rebuilt from the nodes.
        for name in ("points", "closed", "name", "surface", "uid", "terrain_uid"):
            yield path, name, deepcopy
    for obj in (*scene.layers, *scene.guides, *scene.saved_views, *scene.text_labels, *scene.geo_points,
                *scene.section_planes, *scene.section_boxes, *scene.image_planes,
                *scene.sheet_folders, *(item for sheet in scene.compositions for item in sheet.all_items()),
                *scene.materials.values(), *(image for group in groups for image in group.images)):
        for name in getattr(type(obj), "__slots__", ()) or vars(obj):
            yield obj, name, deepcopy


def _identity(value):
    return value


class _ConsoleEdit(Command):
    """Replay only changed fields so Undo cannot replace unrelated entities."""

    uses_rollback_snapshot = True

    def __init__(self, mutate):
        self.mutate = mutate
        self.fields = []
        self.meshes = []

    @property
    def changed(self):
        return bool(self.fields or self.meshes)

    def do(self, scene, *, _rollback_snapshot=None):
        if self.mutate is None:
            self._restore(scene, 1)
            return
        groups = list(iter_groups([*scene.groups, *scene.kept_components]))
        fields = [(obj, name, clone, clone(getattr(obj, name)))
                  for obj, name, clone in _properties(scene, groups)]
        active = scene.mesh
        before = {active: _mesh_state(active, _rollback_snapshot)}
        for group in groups:
            if group.mesh not in before:
                before[group.mesh] = _mesh_state(group.mesh)
        try:
            self.mutate(scene)
            if scene.mesh is not active:
                raise ValueError("Edit the current mesh in place instead of replacing it.")
            for obj, name, clone, old in fields:
                new = clone(getattr(obj, name))
                if new != old:
                    self.fields.append((obj, name, clone, (old, new)))
                    if isinstance(obj, GeoPath):
                        obj._surface_tris = None
            for mesh, old in before.items():
                new = _mesh_state(mesh)
                if new != old:
                    self.meshes.append((mesh, (old, new)))
                    mesh._mut_serial += 1
                    mesh._attrs_dirty = True
                    mesh.note_rewound()
        except BaseException:
            scene.mesh = active
            for obj, name, clone, old in fields:
                self._put(obj, name, clone, old)
            for mesh, old in before.items():
                _restore_mesh(mesh, old)
            raise
        finally:
            self.mutate = None
        if self.changed:
            scene.version += 1

    @staticmethod
    def _put(obj, name, clone, value):
        if isinstance(obj, GeoPath):
            obj._surface_tris = None
        if clone is list and isinstance(getattr(obj, name, None), list):
            getattr(obj, name)[:] = value
        else:
            setattr(obj, name, clone(value))

    def _restore(self, scene, index):
        for obj, name, clone, values in self.fields:
            self._put(obj, name, clone, values[index])
        for mesh, states in self.meshes:
            _restore_mesh(mesh, states[index])
        scene.version += 1

    def undo(self, scene):
        self._restore(scene, 0)


def run(doc, source, *, ids=None):
    if not isinstance(source, str) or not source.strip():
        raise ValueError("Enter Python code.")
    scene = doc.scene
    if ids is not None:
        targets = [] if ids == [] else doc._targets({"ids": ids})[0]
        scene.select(targets)
    scope = doc.__dict__.setdefault("console_scope", {"__name__": "__console__"})
    scope.update(scene=scene, model=scene, mesh=scene.mesh, selection=scene.selection,
                 groups=scene.groups, layers=scene.layers, QVector3D=QVector3D, Group=Group,
                 Layer=Layer, Edge=Edge, Face=Face, Mesh=Mesh, Vertex=Vertex, Scene=Scene, bim=bim)
    stdout, stderr = StringIO(), StringIO()

    def mutate(scene):
        with redirect_stdout(stdout), redirect_stderr(stderr):
            try:
                try:
                    expression = compile(source, "<FORMO console>", "eval")
                except SyntaxError:
                    expression = None
                if expression is None:
                    exec(compile(source, "<FORMO console>", "exec"), scope)
                elif (result := eval(expression, scope)) is not None:
                    scope["_"] = result
                    print(repr(result))
                _check_scene_lists(scene)
            except BaseException as error:
                traceback.print_exc(file=stderr)
                raise RuntimeError(str(error)) from error

    history = doc.history
    previous_undo, previous_redo = list(history.undo_stack), list(history.redo_stack)
    previous_base = history._base_state
    step = _ConsoleEdit(mutate)
    ok = history.execute(step)
    if not ok and not stderr.tell():
        print(history.last_error or history.last_rejected, file=stderr)
    changed = ok and (step.changed or bool(getattr(step, "_followers", None)))
    if not changed:
        history.undo_stack[:] = previous_undo
        history.redo_stack[:] = previous_redo
        history._base_state = previous_base
    # Rollback can rebuild mesh identities even when no content changed.
    refresh = changed or not ok
    if refresh:
        doc.api_generation += 1
    return {"output": stdout.getvalue()[-60000:], "error": stderr.getvalue()[-60000:],
            "refresh": refresh, "rolled_back": not ok}
