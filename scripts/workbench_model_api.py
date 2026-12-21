# SPDX-License-Identifier: GPL-3.0-or-later
"""Live adapter for formo_core.model. No command dispatch or modeling math here."""
from __future__ import annotations

from contextlib import contextmanager
from dataclasses import replace
from itertools import islice
import json

from PySide6.QtGui import QMatrix4x4, QVector3D

from core import _native, layers, lazy_mesh, openings
from core.group import Group, _local_points
from core.history import (
    Command, CompoundCommand, RestampMaterialCommand, SetPluginDataCommand, _MaterialState,
)
from core.materials import Material
from formats.igz import _SharedTopology
from scripts import workbench_mesh_attributes, workbench_terrain


def _matrix(translation, degrees, mirrored, frame):
    if frame is not None:
        # Rust already composed the full signed frame, including reflection.
        x, y, z = translation
        return QMatrix4x4(*frame[0], x, *frame[1], y, *frame[2], z, 0., 0., 0., 1.)
    result = QMatrix4x4()
    result.translate(*translation)
    if degrees:
        result.rotate(degrees, 0., 0., 1.)
    if mirrored:
        result.scale(1., -1., 1.)
    return result


def _managed(group, *, assembly=False):
    if ((group.children and not assembly) or group.images or group.billboard or group.exploded
            or group.explode_offset):
        return True
    ext = group.ext
    if not ext:
        return False
    if not isinstance(ext, dict):
        raise ValueError("Expected a valid group extension record.")
    return ((openings.EXT_KEY in ext and (openings.wants_opening(group) or openings.made(group)))
            or (workbench_terrain.KEY in ext and workbench_terrain._entry(group) is not None))


def _placement(group, *, assembly=False):
    if group.xform is None or _managed(group, assembly=assembly):
        return None
    data = group.xform.data()
    if tuple(data[:12]) == (1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0) and data[15] == 1:
        return data[12:15], 0, False, None
    orientation = _native.require().model_orientation(data)
    return (data[12:15], *orientation) if orientation is not None else None


def _explicit(ext):
    return (isinstance(ext, dict) and ext.keys() <= {"formo.mesh.v1", "formo.topology.v1"}
            and type(ext.get("formo.mesh.v1")) is int and ext["formo.mesh.v1"] == 1
            and isinstance(ext.get("formo.topology.v1", []), (list, _SharedTopology)))


def _copy_source(ext):
    if _explicit(ext):
        history = ext.get("formo.topology.v1")
        if isinstance(history, list) and history:
            return dict(ext, **{"formo.topology.v1": _SharedTopology.freeze(history)})
        if history == []:
            return {"formo.mesh.v1": 1, "formo.topology.v1": []}
        return ext.copy()
    return {"formo.cylinder.v1": dict(ext["formo.cylinder.v1"])}


def _source_tag(mesh, *, shared=False):
    if "explicit" in mesh:
        tag = {"formo.mesh.v1": 1}
        if "history" in mesh:
            rows = mesh.pop("history")
            tag["formo.topology.v1"] = _SharedTopology.freeze(rows) if shared else rows
        return tag
    if "cylinder" in mesh:
        return {"formo.cylinder.v1": mesh.pop("cylinder")}
    return None


def _placed_group(uid, name, layer, translation, degrees, mirrored, frame, prototype):
    group = Group(mesh=prototype.mesh if prototype is not None else None, name=name, uid=uid)
    group.layer = layer
    group.xform = _matrix(translation, degrees, mirrored, frame)
    if prototype is not None:
        # The new placement owns its paint and metadata. Only geometry is shared.
        group.component = True
        if prototype.ext:
            group.ext = _copy_source(prototype.ext)
    return group


def _new_group(creation, paint, prototype=None):
    item, mesh = creation["object"], creation.get("mesh")
    group = _placed_group(item["id"], item["name"], item["layer"], item["translation"],
                          item.get("rotation_z", 0), item.get("mirrored", False), item.get("frame"), prototype)
    group.material = paint(item["material"])
    group.hidden, group.locked = item.get("hidden", False), item.get("locked", False)
    if prototype is not None:
        return group
    group.component = item.get("prototype_id") is not None
    if "container" in creation:
        return group
    if tag := _source_tag(mesh, shared=group.component):
        group.ext = tag
    _populate(group.mesh, mesh, paint)
    return group


def _populate(target, mesh, paint, rims=None, topology=None):
    # The live graph is cheaper for small primitives. Use a planned mesh
    # for large wires, with the same topology, drawing, and edit history.
    if "refs" in mesh:
        return _planned_mesh(target, mesh, paint, rims, topology)
    if "attributes" in mesh:
        raise ValueError("Mesh attributes require the indexed transfer.")
    points = [QVector3D(*p) for p in mesh["points"]]
    roles = mesh.get("edge_roles")
    if roles:
        curves = {1: rims[0], 2: rims[1]} if rims is not None else {}
    for index, (a, b) in enumerate(mesh["edges"]):
        edge = target.add_edge(points[a], points[b])
        if roles:
            role = roles[index]
            if role:
                if role not in curves:
                    curves[role] = target.next_curve_id()
                edge.curve = curves[role]
            else:
                edge.soft = True
    holes = mesh.get("holes", ())
    for index, face in enumerate(mesh["faces"]):
        inner = holes[index] if index < len(holes) else ()
        built = target.add_face([points[i] for i in face],
                                [[points[i] for i in ring] for ring in inner])
        if len(built.hole_loops) != len(inner):
            raise ValueError("The mesh did not retain its inner boundaries.")
    if (len(target.vertices) != len(points) or len(target.edges) != len(mesh["edges"])
            or len(target.faces) != len(mesh["faces"])):
        raise ValueError("The mesh did not retain the planned topology.")
    return target


def _planned_mesh(target, mesh, paint, rims=None, topology=None):
    """Use the same topology plan as indexed geometry loaded from disk."""
    import numpy as np
    from core.mesh import DeferredMesh
    from formats.igz import _PlannedPlacement

    roles = mesh.pop("edge_roles", None)
    refs = mesh.pop("refs")
    ne, nf = mesh.pop("edge_count"), len(mesh["counts"])
    if "explicit" in mesh:
        curves, flags = None, mesh.pop("explicit")
        topology = None  # A staged height edit cannot supply the new connectivity.
    elif roles is None:
        curves, flags = None, np.zeros(ne, dtype=np.uint8)
    else:
        if rims is None:
            rims = target.next_curve_id(), target.next_curve_id()
        curves = np.array([-1, *rims], np.int64)[roles]
        flags = (roles == 0).view(np.uint8)
    mesh.update(meta={}, edges=refs[:2 * ne].reshape(ne, 2), rings=refs[2 * ne:],
                curves=curves, layers=None, flags=flags, sequential=True)
    if "attributes" in mesh:
        workbench_mesh_attributes.install(mesh, mesh.pop("attributes"), paint)
    build = _PlannedPlacement(mesh)

    def materialize(m):
        build(m, plan)

    if not DeferredMesh.defer(target, materialize, nf, mesh, build_from_plan=build):
        raise ValueError("The new group must own an empty mesh.")
    if topology is not None:
        # Rust proved every original edge, corner, rim and vertex ordinal.
        # A height edit replaces positions only. Keep private arrays and no
        # derived caches across the two sides of the history entry.
        plan = lazy_mesh.Plan(
            mesh["pos"].astype(np.float64), topology.edges.copy(),
            topology.soft.copy(), topology.hidden.copy(), topology.curve.copy(),
            topology.layer.copy(), topology.corners.copy(), topology.ring_sizes.copy(),
            topology.ring_counts.copy(), topology.ef_start.copy(), topology.ef_face.copy())
        target.__dict__["_deferred_plan"] = plan
    elif mesh.pop("checked_wire", False):
        # Rust already validated this new, undecorated wire. Keep the usual
        # source and cached editable plan without welding the same points twice.
        plan = lazy_mesh.Plan(
            mesh["pos"].astype(np.float64), mesh["edges"].astype(np.int64),
            np.zeros(ne, dtype=bool), np.zeros(ne, dtype=bool), [None] * ne, [None] * ne,
            np.empty(0, np.int64), np.empty(0, np.int64), np.empty(0, np.int64),
            np.zeros(ne + 1, np.int64), np.empty(0, np.int64))
        target.__dict__["_deferred_plan"] = plan
    else:
        plan = lazy_mesh.plan_of(target)
    if len(plan.pos) != len(mesh["pos"]) or len(plan.edges) != ne or plan.nfaces != nf:
        raise ValueError("The mesh did not retain the planned topology.")
    return target


def _private_mesh(mesh):
    """Prepare an independent editable graph without baking or rewelding a placement."""
    from copy import deepcopy
    from core.mesh import DeferredMesh, Edge, Face, Mesh, Vertex

    if type(mesh) is not DeferredMesh:
        return _native.require().model_fork_mesh(mesh, (Mesh, Vertex, Edge, Face))

    result = Mesh()
    from formats import igz
    # Retain the original file loader's choice of topology and keep
    # mutable attributes, including nested paint, private to each mesh.
    src = deepcopy(mesh.__dict__["_deferred_source"])
    original = mesh.__dict__.get("_deferred_build_from_plan")

    def build(target):
        if "sequential" in src:
            igz._load_mesh_json(target, igz._payload_from_arrays(src))
        else:
            igz._build_geometry(target, src["meta"], src["pos"], src["edges"], src["flags"],
                                src["curves"], src["layers"], src["rings"], src["sizes"],
                                src["counts"], src["face_attr"])

    planned = None
    if isinstance(original, igz._PlannedPlacement):
        planned = igz._PlannedPlacement(src, build if original.fallback is not None else None)
    if not DeferredMesh.defer(result, build, len(src["counts"]), src, build_from_plan=planned):
        raise ValueError("Could not prepare a private mesh.")
    lazy_mesh.plan_of(result)
    return result


def _fields(group):
    return (group.name, group.xform, group.material, group.layer, group.mesh, group.component,
            group.ext, group.hidden, group.locked)


def _restore(group, state):
    (group.name, group.xform, group.material, group.layer, group.mesh, group.component,
     group.ext, group.hidden, group.locked) = state


def _dimension_transfers(view, patch, private, replacements, after, attribute):
    """Prepare both sides of each affected hold before publishing a mesh."""
    from core.dimension import VertexAnchor

    maps = patch.get("vertex_maps", {})
    by_mesh = {mesh: maps.get(uid) for uid, mesh in private.items()}
    by_mesh.update((mesh, maps.get(owner)) for owner, (mesh, _) in replacements.items())
    indices = {}
    for group, endpoints in view.bound_endpoints().items():
        if group not in after:
            continue
        mesh = after[group][0 if attribute == "topology" else 4]
        if mesh is group.mesh:
            continue
        # Copies preserve vertex order. Ordered prism validation proves the
        # same first-use order on a height change. Profile and explicit edits
        # use the kernel's composition of every permutation in this transaction.
        transfer = by_mesh[mesh]
        source = group.mesh
        if source not in indices:
            indices[source] = {v: i for i, v in enumerate(source.vertices)}
        if len(indices[source]) != (len(mesh.vertices) if transfer is None else len(transfer)):
            raise ValueError("Incomplete dimension vertex correspondence.")
        for dim, which, anchor in endpoints:
            i = indices[source][anchor.vertex]
            index = i if transfer is None else int(transfer[i])
            if not 0 <= index < len(mesh.vertices):
                raise ValueError("The edit would retire a dimension endpoint.")
            v = mesh.vertices[index]
            new = VertexAnchor(v, mesh, anchor.chain)
            if not new.alive():
                raise ValueError("The replacement vertex cannot hold a dimension.")
            yield dim, which, dim.endpoint_state(which), new


class ModelBatch(Command):
    """Keep real object references on the workbench's one existing history stack."""

    # Rust assigned each placement at its creation step. A final active-layer
    # pass would also relabel earlier creations belonging to Layer 0.
    edits_layer_settings = True

    def __init__(self, view, patch, changes):
        self.changes = changes
        self.owner = view.owner
        self.new_layers = [layers.Layer(item["name"]) for item in patch["layers"]]
        self.layer_changes = []
        if states := patch.get("layer_changes"):
            created = {item.name: item for item in self.new_layers}
            for name, change in states.items():
                layer = created.get(name) or view.scene.layer(name)
                if layer is None:
                    raise ValueError("Missing layer in the document.")
                self.layer_changes.append((layer, change["before"], change["after"]))
        self.activation = patch["active_layer"]
        self.previous_layer = view.scene.active_layer
        self.effective_layer = view.active
        self.records = [SetPluginDataCommand.from_snapshot(key, value)
                        for key, value in patch.get("plugin_snapshots", {}).items()]
        self.added = {m["name"]: Material(m["name"], tuple(c / 255 for c in m["rgb"]))
                      for m in patch["materials"]}

        # The live scene stores paint on faces, edges and containers. Use the
        # same reversible stamps as the material editor on those references.
        self.recolors = [
            RestampMaterialCommand(name, replace(view.scene.materials[name],
                                                color=tuple(c / 255 for c in delta["after"])),
                                   preserve_texture=True)
            for name, delta in patch.get("colors", {}).items()
        ]

        def paint(key):
            if key is None:
                return None
            return (self.added.get(key) or view.scene.materials[key]).face_attrs()

        # Finish allocation and all lookups before exposing anything in the document.
        forks = patch.get("forks", {})
        sources = forks.get("sources", {})
        replacing = patch.get("definitions", {})
        private = {uid: _private_mesh(view.index[uid].mesh) for uid in forks.get("private", ())
                   if uid not in replacing}
        sources_after = {}
        if "geometry" in patch:
            from core.mesh import Mesh
            for uid, data in patch["geometry"].items():
                if tag := _source_tag(data):
                    sources_after[uid] = tag
                private[uid] = _populate(Mesh(), data, paint, view.rims.get(uid), view.prism_plans.get(uid))
        if "placements" in patch:
            owner, name, layer, degrees, mirrored, frame, positions = patch["placements"]
            prototype = view.index[owner]
            self.created = [_placed_group(uid, name, layer, xyz, degrees, mirrored, frame, prototype)
                            for uid, xyz in positions]
        else:
            self.created = []
        definitions, assemblies = {}, []
        for c in patch["created"]:
            if "container" in c:
                root = _new_group(c, paint)
                assemblies.append((root, c["container"]))
                self.created.append(root)
                continue
            owner = c["object"].get("prototype_id")
            prototype = None
            promoted = owner == c["object"]["id"] and owner in sources
            source = sources[owner] if promoted else owner
            if "mesh" not in c:
                prototype = definitions.get(source) or view.index[source]
            group = _new_group(c, paint, prototype)
            if promoted and owner not in replacing:
                # A source may have been extruded earlier in this transaction.
                group.mesh = _private_mesh(private.get(source, group.mesh))
            elif owner in private:
                group.mesh = private[owner]
            if source in sources_after:
                group.ext = _copy_source(sources_after[source])
            if owner == group.uid:
                definitions[owner] = group
            self.created.append(group)
        # The original owner may have split before or after a resize.
        # Assign replacements only after resolving all original sources.
        replacements = {}
        for key, (source, data) in patch.get("definitions", {}).items():
            from core.mesh import Mesh
            tag = _source_tag(data, shared=True)
            mesh = _populate(Mesh(), data, paint, view.rims.get(source), view.prism_plans.get(source))
            replacements[key] = mesh, tag
        if replacements:
            for group, record in zip(self.created, patch["created"], strict=True):
                key = record["object"].get("prototype_id")
                if key in replacements:
                    group.mesh, tag = replacements[key]
                    if tag is not None:
                        group.ext = _copy_source(tag)
        if assemblies:
            # Rust resolved the source at the creation step. Adopt the same
            # final mesh as the top-level owner after staged edits and splits.
            from types import SimpleNamespace

            def prototype_for(key):
                source = definitions.get(key) or view.index[key]
                if key in replacements:
                    mesh, tag = replacements[key]
                    return SimpleNamespace(mesh=mesh, ext=tag)
                if key in private:
                    return SimpleNamespace(mesh=private[key], ext=sources_after.get(key, source.ext))
                return source

            def adopt(node, branch):
                if "placements" in branch:
                    key, name, layer, degrees, mirrored, frame, positions = branch["placements"]
                    source = prototype_for(key)
                    node.adopt(_placed_group(uid, name, layer, xyz, degrees, mirrored, frame, source)
                               for uid, xyz in positions)
                else:
                    node.adopt(child(item) for item in branch["children"])

            def child(record):
                if "container" in record:
                    node = _new_group(record, paint)
                    adopt(node, record["container"])
                    return node
                return _new_group(record, paint, prototype_for(record["object"]["prototype_id"]))

            for root, branch in assemblies:
                adopt(root, branch)
        self.before, self.after = {}, {}
        self.attribute = view.attribute
        if "object_state" in patch:
            self.attribute, value, ids = patch["object_state"]
            index = view.index
            groups = (index[uid] for uid in ids)
            self.before = {g: getattr(g, self.attribute) for g in groups}
            self.after = dict.fromkeys(self.before, value)
        elif "topology_members" in patch:
            # The kernel checked every placement field and sent a single
            # replacement. Keep mutable extension dictionaries independent.
            (mesh, tag), = replacements.values()
            self.attribute = "topology"
            index = view.index
            for uid in patch["topology_members"]:
                group = index[uid]
                self.before[group] = group.mesh, group.ext
                self.after[group] = mesh, tag.copy()
        elif "poses" in patch:
            self.attribute = "xform"
            for uid, xyz, degrees, reflected, frame in patch["poses"]:
                group = view.index[uid]
                self.before[group] = group.xform
                self.after[group] = _matrix(xyz, degrees, reflected, frame)
        for uid, name, layer, moved, repaint, material, owner, hidden, locked in patch.get("edited", ()):
            group = view.index[uid]
            if self.attribute is not None:
                self.before[group] = getattr(group, self.attribute)
                if self.attribute == "material":
                    # One independent container dictionary per placement.
                    if not repaint or material != view.stamp["mat"]:
                        raise ValueError("Inconsistent selection paint.")
                    self.after[group] = view.stamp.copy()
                else:
                    self.after[group] = name if self.attribute == "name" else layer
                continue
            self.before[group] = _fields(group)
            pose = _matrix(*moved) if moved is not None else group.xform
            mesh, ext = private.get(uid, group.mesh), sources_after.get(uid, group.ext)
            if owner in replacements:
                mesh, tag = replacements[owner]
                if tag is not None:
                    ext = _copy_source(tag)
            elif owner is not None and not group.is_component() and _explicit(ext):
                ext = _copy_source(ext)
            self.after[group] = (name, pose, paint(material) if repaint else group.material,
                                 layer, mesh, owner is not None or group.component, ext, hidden, locked)
        for uid, path in patch.get("member_paths", {}).items():
            # The kernel checked each ancestor. Resolve the *same* occurrence
            # once more before publication without admitting child IDs to index.
            group = view.index[path[0]]
            for key in path[1:]:
                group, = (child for child in group.children if child.uid == key)
            if self.attribute is not None or group is not view._member_groups[uid]:
                raise ValueError("The selected member changed during planning.")
            before = self.before[group] = _fields(group)
            self.after[group] = (*before[:4], private[uid], before[5], sources_after[uid], *before[7:])
        self.endpoints = ()
        if view.scene.dimensions and (private or replacements):
            self.endpoints = tuple(_dimension_transfers(view, patch, private, replacements,
                                                        self.after, self.attribute))
        # Only pure placement commands can use the menu's partial mesh reply.
        # A general recipe can move existing groups and create others together.
        self.moved = self.after.keys() if view.menu and self.attribute == "xform" else ()
        self.keeps_paint = bool(self.moved) or not (self.added or self.created or self.before or self.recolors)

    def _publish_layers(self, scene, *, undo=False):
        for layer, before, after in self.layer_changes:
            state = before if undo else after
            layer.visible, layer.locked = state["visible"], state["locked"]
        if self.activation is not None or self.layer_changes:
            if undo:
                scene.active_layer = self.previous_layer
            elif self.activation is not None:
                name = self.activation["after"]
                scene.active_layer = None if name == layers.DEFAULT_LAYER else name
            else:
                scene.active_layer = self.effective_layer

    def _publish(self, scene, rows, *, rollback=False):
        if self.attribute is None:
            visibility_changed = False
            for group, state in rows.items():
                was_hidden, was_locked = group.hidden, group.locked
                _restore(group, state)
                if group.hidden != was_hidden:
                    visibility_changed = True
                if (group.hidden and not was_hidden) or (group.locked and not was_locked):
                    scene.selection.discard(group)
            if visibility_changed and not rollback:
                from core.history import _dirty_group_chunks
                _dirty_group_chunks(scene)
        elif self.attribute == "topology":
            for group, (mesh, ext) in rows.items():
                group.mesh, group.ext = mesh, ext
        else:
            flags = self.attribute in ("hidden", "locked")
            for group, value in rows.items():
                setattr(group, self.attribute, value)
                if flags and value:
                    scene.selection.discard(group)
            if self.attribute in ("hidden", "layer") and not rollback:
                from core.history import _dirty_group_chunks
                _dirty_group_chunks(scene)

        if not rollback:
            for dim, which, before, target in self.endpoints:
                # Evaluate the final pose only after all transforms have been installed.
                state = before if rows is self.before else (target, [target], target.position())
                dim.restore_endpoint(which, state)

    def do(self, scene):
        if self.added.keys() & scene.materials.keys():
            raise ValueError("A material with this name already exists.")
        if any(scene.layer(item.name) is not None for item in self.new_layers):
            raise ValueError("A layer with this name already exists.")
        scene.layers.extend(self.new_layers)
        self._publish_layers(scene)
        scene.materials.update(self.added)
        self._publish(scene, self.after)
        scene.groups.extend(self.created)
        if scene.selection and any(before["visible"] and not after["visible"]
                                   for _, before, after in self.layer_changes):
            # Match the layer eye control. Prune only after final assignments.
            scene.selection.difference_update([e for e in scene.selection if not scene.entity_selectable(e)])
        for record in self.records:
            record.publish(scene)
        # Include newly painted groups and private component copies.
        if self.recolors:
            RestampMaterialCommand.publish_colors(scene, self.recolors)
        scene.version += 1

    def undo(self, scene):
        if self.new_layers and any(a is not b for a, b in
                                   zip(scene.layers[-len(self.new_layers):], self.new_layers, strict=True)):
            raise ValueError("The layer history is out of order.")
        if self.recolors:
            RestampMaterialCommand.publish_colors(scene, self.recolors, undo=True)
        if self.created:
            if scene.groups[-len(self.created):] != self.created:
                raise ValueError("The group history is out of order.")
            del scene.groups[-len(self.created):]
            if scene.selection:
                scene.selection.difference_update(self.created)
        self._publish(scene, self.before)
        self._publish_layers(scene, undo=True)
        if self.new_layers:
            del scene.layers[-len(self.new_layers):]
        for name in self.added:
            del scene.materials[name]
        for record in self.records:
            record.restore(scene)
        scene.version += 1

    @contextmanager
    def atomic(self, history):
        """Protect the write set through history callbacks, including redo failures."""
        scene = history.scene
        registry = _MaterialState.capture(scene, CompoundCommand(self.recolors)) if self.recolors else None
        count = len(scene.groups)
        previous_layers = scene.layers[:] if self.new_layers else None
        layer_states = [(layer, layer.visible, layer.locked) for layer, _, _ in self.layer_changes]
        active = scene.active_layer
        version = scene.version
        selection = scene.selection.copy()
        # History refresh also touches formerly dead holds on other dimensions.
        # This temporary snapshot lives only until publication finishes.
        endpoints = [(dim, which, dim.endpoint_state(which))
                     for dim in scene.dimensions for which in ("a", "b")]
        if self.attribute == "topology":
            states = {g: (g.mesh, g.ext) for g in self.before}
        elif self.attribute is None:
            states = {g: _fields(g) for g in self.before}
        else:
            states = {g: getattr(g, self.attribute) for g in self.before}
        old = {key: scene.materials[key] for key in self.added if key in scene.materials}
        records = {r.key: scene.plugin_data[r.key] for r in self.records if r.key in scene.plugin_data}
        undo, redo = history.undo_stack[:], history.redo_stack[:]
        base, last = history._base_state, history._last_state
        if self.keeps_paint:
            caches = history.paint_cv, history.rows_cv, history.tags_cv, history.groups_cv.copy()
        try:
            yield
        except Exception:
            if len(scene.groups) < count:
                scene.groups.extend(self.created)
            else:
                del scene.groups[count:]
            if previous_layers is not None:
                scene.layers[:] = previous_layers
            scene.active_layer = active
            for layer, visible, locked in layer_states:
                layer.visible, layer.locked = visible, locked
            if registry is not None:
                registry.restore(scene)
            self._publish(scene, states, rollback=True)
            for dim, which, state in endpoints:
                dim.restore_endpoint(which, state)
            for key in self.added:
                scene.materials.pop(key, None)
            scene.materials.update(old)
            for record in self.records:
                scene.plugin_data.pop(record.key, None)
            scene.plugin_data.update(records)
            scene.selection.clear()
            scene.selection.update(selection)
            scene.version = version
            scene.__dict__.pop("_anchor_placements", None)
            history.undo_stack[:], history.redo_stack[:] = undo, redo
            history._base_state, history._last_state = base, last
            if self.keeps_paint:
                history.paint_cv, history.rows_cv, history.tags_cv, groups_cv = caches
                history.groups_cv.clear()
                history.groups_cv.update(groups_cv)
            raise


def _face_indices(mesh, ids):
    """Flatten the same ordered graph for inspection and geometry edits."""
    import numpy as np

    corners, sizes, counts = [], [], []
    for face in mesh.faces:
        counts.append(1 + len(face.hole_loops))
        for ring in (face.loop, *face.hole_loops):
            if len(corners) + len(ring) > 32768:
                return None
            sizes.append(len(ring))
            corners.extend(ids[v] for v in ring)
    return tuple(np.ascontiguousarray(a, dtype=np.int64) for a in (corners, sizes, counts))


class _LiveScene:
    def __init__(self, doc, owner, *, menu=False):
        self.doc, self.scene, self.owner = doc, doc.scene, owner
        self.journal = doc.model_journal
        self.menu = menu
        self.rejection = None
        self.attribute = None
        self._index = None
        self._definitions = {}
        self._mixed_sources = set()
        self._verified_members = set()
        self._member_groups, self._member_meshes = {}, {}
        self._edge_indices = {}
        self._attribute_layers = None
        self.rims = {}
        self.prism_plans = {}
        self._endpoints = None
        self._unseen = None
        self._shared = None
        self._member_ids = None

    @property
    def index(self):
        if self._index is None:
            self._index = {group.uid: group for group in self.scene.groups}
            if len(self._index) != len(self.scene.groups):
                raise ValueError("The document contains ambiguous top-level group IDs.")
        return self._index

    def context(self):
        layer = layers.active_layer(self.scene)
        self.active = None if layer == layers.DEFAULT_LAYER else layer
        return {"document_id": self.scene.document_id, "generation": self.doc.api_generation,
                "namespace": self.scene.ifc_namespace,
                "active_layer": self.active,
                "blocked_layers": [item.name for item in self.scene.layers if not item.visible or item.locked],
                "editing_group": self.scene.edit_group is not None,
                "has_dimensions": bool(self.scene.dimensions)}

    def bound_endpoints(self):
        """Index current holds once for this request, without resolving by coordinates."""
        if self._endpoints is None:
            self._endpoints = {}
            for dim in self.scene.dimensions:
                for which in ("a", "b"):
                    hold = dim.bound_hold(which, self.scene, self.index)
                    if hold is not None and hold.chain:
                        self._endpoints.setdefault(hold.chain[-1], []).append((dim, which, hold))
        return self._endpoints

    def held_vertices(self, changed):
        """Only original vertex ordinals. Rust resolves the final owner of each hold."""
        watched = set(changed)
        indices = {}
        result = []
        for group, endpoints in self.bound_endpoints().items():
            if group.uid not in watched:
                continue
            mesh = group.mesh
            if mesh not in indices:
                indices[mesh] = {v: i for i, v in enumerate(mesh.vertices)}
            result.extend((group.uid, indices[mesh][hold.vertex]) for _, _, hold in endpoints)
        return result

    @staticmethod
    def _plain(group):
        # Do not turn a BIM host or a linked asset into a geometry-only placement.
        ext = group.ext
        return (not group.ifc and not group.text3d
                and not group.source and group.axes is None
                and (not ext or _explicit(ext) or (isinstance(ext, dict) and len(ext) == 1
                     and isinstance(ext.get("formo.cylinder.v1"), dict))))

    @staticmethod
    def _shareable(group):
        return group.is_component() and _LiveScene._plain(group)

    def _prototype_id(self, group, *, nested=False):
        if not self._shareable(group):
            return None
        # First supported placement in document order, regardless of which
        # sibling the caller asked for. Continue the same scan only on a miss.
        owner = self._definitions.get(group.mesh)
        if owner is None:
            if self._unseen is None:
                self._unseen = iter(self.index.values())
            for item in self._unseen:
                if self._shareable(item) and _placement(item) is not None:
                    self._definitions.setdefault(item.mesh, item)
                    if item.mesh is group.mesh:
                        owner = item
                        break
        if owner is None:
            return None
        if owner.ext != group.ext:
            self._mixed_sources.add(owner.uid)
            return None
        # This view lives for one plan. Only a supported placement with
        # the same source as the first placement reaches this point.
        # Resolving a read-only subtree must never grant definition-edit
        # rights to a container which owns a local mesh.
        if not nested:
            self._verified_members.add(group)
        return owner.uid

    def consistent_definition(self, uid):
        # Called only after the Rust planner scanned all supported placements.
        return uid not in self._mixed_sources

    def _placement_state(self, group):
        # Keep ownership independent of the two reversible placement flags.
        # The planner applies the current layer after earlier recipe steps.
        return (group.owner is None or not self.scene.entity_locked(group.owner),
                group.hidden, group.locked)

    def _editable(self, group):
        allowed, hidden, locked = self._placement_state(group)
        return allowed and not hidden and not locked

    def group_count(self):
        return len(self.scene.groups)

    def event_prototype(self, group):
        # Attribute-only edits still invalidate a supported leaf's family.
        # Use the same eligibility and first owner as a full object read.
        if group.is_component() and _placement(group) is not None:
            return self._prototype_id(group)
        return None

    def layer_candidates(self, start, end, for_edit):
        state = self._placement_state
        return [(g.uid, g.layer, state(g), self.event_prototype(g) if for_edit else None)
                for g in self.scene.groups[start:end]]

    def candidates(self, start, end, fields):
        """Project the requested fields. Rust owns matching and edit overlays."""
        name, layer, material, editable, prototype, origin = fields
        records = []
        for g in self.scene.groups[start:end]:
            pose = _placement(g, assembly=True) if prototype or origin else None
            records.append((g.uid, g.name if name else "", g.layer if layer else None,
                            (g.material or {}).get("mat") if material else None,
                            self._placement_state(g) if editable else (False, False, False),
                            self._prototype_id(g) if prototype and pose is not None and not g.children else None,
                            pose if origin else None, len(g.children)))
        return records

    def _row(self, group):
        pose = _placement(group, assembly=True)
        return (group.uid, group.name, group.layer, (group.material or {}).get("mat"),
                self._placement_state(group),
                self._prototype_id(group) if pose is not None and not group.children else None,
                pose, len(group.children))

    def object(self, uid):
        group = self.index.get(uid)
        return self._row(group) if group is not None else None

    def objects(self, offset, limit):
        groups = self.scene.groups
        return len(groups), [self._row(group) for group in groups[offset:offset + limit]]

    @staticmethod
    def _layer(item):
        return {"name": item.name, "visible": item.visible, "locked": item.locked}

    def layer(self, name):
        item = self.scene.layer(name)
        return self._layer(item) if item is not None else None

    def layers(self, offset, limit):
        items = self.scene.layers
        return len(items), [self._layer(item) for item in items[offset:offset + limit]]

    @staticmethod
    def _resource(material):
        rgb = [round(v * 255) for v in material.color[:3]] if material.color is not None else None
        return {"name": material.name, "rgb": rgb}

    def document_data(self, key):
        values = self.scene.plugin_data
        if key not in values:
            return None
        return json.dumps(values[key], ensure_ascii=False, allow_nan=False, separators=(",", ":")).encode()

    def document_data_count(self, prefix):
        return sum(isinstance(key, str) and key.startswith(prefix) and not key.endswith(":schema")
                   for key in self.scene.plugin_data)

    def supports_color_edit(self, name):
        item = self.scene.materials.get(name)
        return (item is not None and item.name == name and item.color is not None
                and item.texture is None)

    def solid_stamp(self, name):
        return workbench_mesh_attributes.solid_stamp(self.scene.materials, name)

    def material(self, name):
        item = self.scene.materials.get(name)
        return self._resource(item) if item is not None else None

    def materials(self, offset, limit):
        items = self.scene.materials
        return len(items), [self._resource(m) for m in islice(items.values(), offset, offset + limit)]

    def _index_mesh_uses(self):
        from core.outliner import walk

        seen = {self.scene.loose_mesh}
        self._shared = set()
        self._member_ids = {}
        for other, _, _ in walk([*self.scene.groups, *self.scene.kept_components]):
            if other.mesh in seen:
                self._shared.add(other.mesh)
            seen.add(other.mesh)
            self._member_ids[other.uid] = other if other.uid not in self._member_ids else None

    def editable_member(self, group):
        if self._member_ids is None:
            self._index_mesh_uses()
        return (self._member_ids.get(group.uid) is group and self._plain(group)
                and group.owner is None and group.context is None)

    def _independent(self, group):
        if (group.is_component() or not self._plain(group)
                or group.owner is not None or group.context is not None):
            return False
        if self._shared is None:
            # Include hidden, nested and retained definitions. Check ownership
            # once per batch, without walking any sibling's vertices.
            self._index_mesh_uses()
        return group.mesh not in self._shared

    def can_promote(self, uid):
        group = self.index[uid]
        # A classic group has no matrix and its raw component flag is unused.
        return self._independent(group) and (
            not _managed(group) if group.xform is None else _placement(group) is not None)

    def profile(self, uid, want_wire):
        """Borrow one plain face or a wire graph. Rust verifies edges and rings."""
        from core.mesh import DeferredMesh

        group = self.index[uid]
        if group.ext or _placement(group) is None or not self._independent(group):
            return None
        measured = bool(self.scene.dimensions) and group in self.bound_endpoints()
        mesh = group.mesh
        expected = 0 if want_wire else 1
        if type(mesh) is DeferredMesh:
            src = mesh.__dict__["_deferred_source"]
            if (mesh.__dict__["_deferred_nfaces"] != expected or len(src["edges"]) > 512
                    or len(src["rings"]) > 512 or src["meta"].get("edge_materials")
                    or any(i >= 0 for i in src["face_attr"])):
                return None
            plan = lazy_mesh.plan_of(mesh)
            if (plan.nfaces != expected or len(plan.pos) > 512 or plan.soft.any() or plan.hidden.any()
                    or any(v is not None for v in plan.curve) or any(v is not None for v in plan.layer)
                    or not ((plan.ef_start[1:] - plan.ef_start[:-1]) == expected).all()):
                return None
            corners = iter(plan.corners.tolist())
            rings = [list(islice(corners, size)) for size in plan.ring_sizes.tolist()]
            return plan.pos.tolist(), plan.edges.tolist(), rings, measured
        if len(mesh.faces) != expected or len(mesh.edges) > 512 or len(mesh.vertices) > 512:
            return None
        face = mesh.faces[0] if expected else None
        if face is not None and (face.attrs or face.interior or len(face.hole_loops) > 32):
            return None
        if any(e.soft or e.hidden or e.curve is not None or e.layer is not None or e.material is not None
               or len(e.faces) != expected or (expected and e.faces[0] is not face) for e in mesh.edges):
            return None
        vertices = {v: i for i, v in enumerate(mesh.vertices)}
        return ([v.position.toTuple() for v in mesh.vertices],
                [(vertices[e.v0], vertices[e.v1]) for e in mesh.edges],
                [] if want_wire else [[vertices[v] for v in ring] for ring in (face.loop, *face.hole_loops)],
                measured)

    def _complete_definition(self, group):
        """Every use of this mesh must participate in the Rust family scan."""
        from core.outliner import walk

        mesh = group.mesh
        if mesh is self.scene.loose_mesh or any(g.mesh is mesh for g, _, _ in walk(self.scene.kept_components)):
            return False
        # Rust has just scanned every top-level prototype. A row without a
        # valid pose or with a different source was never admitted. Check
        # ownership against the original tree, including non-top-level uses.
        return all(parent is None and g.owner is None and g.context is None and g in self._verified_members
                   for g, parent, _ in walk(self.scene.groups) if g.mesh is mesh)

    def prism(self, uid, shared=False):
        """Borrow one undecorated solid. Rust proves all ordered rings and edges."""
        import numpy as np
        from core.mesh import DeferredMesh

        group = self.index[uid]
        if _explicit(group.ext):
            return None
        if shared and group.is_component():
            if not self._complete_definition(group):
                return "definition_conflict"
        elif _placement(group) is None or not self._independent(group):
            return None
        mesh = group.mesh
        if type(mesh) is DeferredMesh:
            src = mesh.__dict__["_deferred_source"]
            if (not 5 <= mesh.__dict__["_deferred_nfaces"] <= 2050
                    or any(len(src[k]) > 32768 for k in ("pos", "edges", "rings"))
                    or src["meta"].get("edge_materials") or np.any(src["face_attr"] >= 0)):
                return None
            plan = lazy_mesh.plan_of(mesh)
            if (plan is None or plan.hidden.any() or any(v is not None for v in plan.layer)
                    or not ((plan.ef_start[1:] - plan.ef_start[:-1]) == 2).all()):
                return None
            self.prism_plans[uid] = plan
            pos, edges, soft, curves = plan.pos, plan.edges, plan.soft, plan.curve
            corners, sizes, counts = plan.corners, plan.ring_sizes, plan.ring_counts
        else:
            if (not 5 <= len(mesh.faces) <= 2050 or not 6 <= len(mesh.vertices) <= 4096
                    or not 9 <= len(mesh.edges) <= 6144
                    or any(f.attrs or f.interior or len(f.hole_loops) > 32 for f in mesh.faces)
                    or any(e.hidden or e.layer is not None or e.material is not None
                           or len(e.faces) != 2 or e.faces[0] is e.faces[1] for e in mesh.edges)):
                return None
            ids = {v: i for i, v in enumerate(mesh.vertices)}
            rings = _face_indices(mesh, ids)
            if rings is None:
                return None
            corners, sizes, counts = rings
            pos = _local_points(mesh)
            edges = np.asarray([(ids[e.v0], ids[e.v1]) for e in mesh.edges], dtype=np.int64)
            soft = np.asarray([e.soft for e in mesh.edges], dtype=bool)
            curves = [e.curve for e in mesh.edges]
        cylinder = group.ext.get("formo.cylinder.v1") if group.ext else None
        if cylinder is not None:
            self.rims[uid] = curves[:2]
        return pos, edges, corners, sizes, counts, soft, curves, cylinder

    def member_source(self, group):
        """Register a read handle for this request only, outside the edit index."""
        # A container may contribute its own local mesh to an explicit
        # assembly summary. Never allow a child to shadow a top-level ID.
        if (self.index.get(group.uid, group) is not group
                or self._member_groups.setdefault(group.uid, group) is not group):
            return None
        if not self._shareable(group):
            return group.uid, None
        # All eligible occurrences of this mesh and extension see the same
        # original top-level definition in this plan. Staged forks are
        # handled separately by the kernel for every occurrence.
        source = self._member_meshes.get(group.mesh)
        if source is None:
            source = (group, self._prototype_id(group, nested=True))
            self._member_meshes[group.mesh] = source
        owner, visible = source
        if owner.ext != group.ext:
            return None
        return owner.uid, visible

    def _query_group(self, uid):
        return self.index.get(uid) or self._member_groups[uid]

    def _valid_projection(self, uid, group):
        # Only a node already visited by the checked assembly walk can
        # supply a container mesh. Mesh reads never expand its descendants.
        own_mesh = bool(group.children) and self._member_groups.get(uid) is group
        if group.xform is None:
            return not _managed(group, assembly=own_mesh)
        return _placement(group, assembly=own_mesh) is not None

    def local_measurement(self, uid):
        group = self._query_group(uid)
        if (group.images or group.billboard
                or (group.children or group.xform is not None) and not self._valid_projection(uid, group)):
            return None
        return self._mesh_measurement(group.mesh)

    @staticmethod
    def mesh_dependency_labels(mesh, remaining):
        """Export local paint and layer names once per live mesh, without coordinates."""
        from core.mesh import DeferredMesh

        from core.layers import DEFAULT_LAYER
        layers, paints = set(), set()

        def add(attrs):
            if attrs:
                if name := attrs.get("layer"):
                    layers.add(name)
                if name := attrs.get("mat"):
                    paints.add(name)
                back = attrs.get("back")
                if isinstance(back, dict) and (name := back.get("mat")):
                    paints.add(name)
            return len(layers) <= 256 and len(paints) <= 256

        # A deferred mesh stores dictionaries once for all their users.
        # Unused table entries may conservatively trigger a reread.
        src = mesh.__dict__.get("_deferred_source") if type(mesh) is DeferredMesh else None
        if src is not None and "meta" in src:
            meta = src["meta"]
            faces = meta.get("face_attrs") or ()
            edges = meta.get("edge_materials") or ()
            names = meta.get("edge_layers") or ()
            cost = len(faces) + len(edges) + len(names)
            if cost > remaining or len(names) > 256:
                return None
            layers.update(name for name in names if name)
            # Inspect the indexed layer masks without materializing the mesh.
            # Unassigned subelements still respond to Layer 0 on a named group.
            indices = src.get("layers")
            face_ids = src["face_attr"]
            if ((len(src["edges"]) and (indices is None or (indices < 0).any()))
                    or (len(face_ids) and (not faces or (face_ids < 0).any()
                        or any(not (row or {}).get("layer") for row in faces)))):
                layers.add(DEFAULT_LAYER)
            for attrs in faces:
                if not add(attrs):
                    return None
            for row in edges:
                if row.get("layer"):
                    layers.add(row["layer"])
                if not add(row.get("material")):
                    return None
        else:
            cost = len(mesh.faces) + len(mesh.edges)
            if cost > remaining:
                return None
            for face in mesh.faces:
                if not face.attrs.get("layer"):
                    layers.add(DEFAULT_LAYER)
                if not add(face.attrs):
                    return None
            for edge in mesh.edges:
                layers.add(edge.layer or DEFAULT_LAYER)
                if not add(edge.material):
                    return None
        return cost, list(layers), list(paints)

    @staticmethod
    def assembly_mesh(group):
        """Only supply local data. Rust composes and validates every placement."""
        if (_managed(group, assembly=True) or group.source or group.ifc or group.text3d
                or group.axes is not None or group.context is not None or group.owner is not None):
            return None
        return group.mesh

    @staticmethod
    def _mesh_measurement(mesh):
        plan = lazy_mesh.plan_of(mesh)
        if plan is None:
            points, edges, faces = _local_points(mesh), len(mesh.edges), len(mesh.faces)
        else:
            points, edges, faces = plan.pos, len(plan.edges), plan.nfaces
        if points is None or not len(points):
            return None
        return {"vertices": len(points), "edges": edges, "faces": faces,
                "bounds": [points.min(axis=0).tolist(), points.max(axis=0).tolist()]}

    def edge_page(self, uid, offset, limit):
        """Borrow the requested directed edge rows. Rust applies the staged transform."""
        from core.mesh import DeferredMesh

        group = self._query_group(uid)
        if not self._valid_projection(uid, group):
            return None
        mesh = group.mesh
        if type(mesh) is DeferredMesh and "_deferred_plan" not in mesh.__dict__:
            data = mesh.__dict__["_deferred_source"]
            if any(len(data[k]) > 32768 for k in ("pos", "edges", "rings")):
                return "limit"
        plan = lazy_mesh.plan_of(mesh)
        page = slice(offset, offset + limit)
        if plan is not None:
            if len(plan.pos) > 8192 or len(plan.edges) > 32768:
                return "limit"
            return plan
        if len(mesh.vertices) > 8192 or len(mesh.edges) > 32768:
            return "limit"
        if offset >= len(mesh.edges):
            return len(mesh.edges), []
        ids = self._edge_indices.get(mesh)
        if ids is None:
            self._edge_indices[mesh] = ids = {v: i for i, v in enumerate(mesh.vertices)}
        return len(mesh.edges), [
            ((ids[e.v0], ids[e.v1]), (e.v0.position.toTuple(), e.v1.position.toTuple()),
             len(e.faces), bool(e.soft), bool(e.hidden), e.curve is not None)
            for e in mesh.edges[page]]

    def mesh_attributes(self, uid, selection=None):
        group = self._query_group(uid)
        if not self._valid_projection(uid, group):
            return None
        if self._attribute_layers is None:
            if len(self.scene.layers) > workbench_mesh_attributes.LIMIT:
                return None
            self._attribute_layers = {item.name for item in self.scene.layers}
        if len(self._attribute_layers) != len(self.scene.layers):
            return None
        return workbench_mesh_attributes.read(group.mesh, self._attribute_layers, self.scene.materials,
                                              selection)

    def editable_topology(self, uid, shared=None):
        """Report the original explicit-mesh tag, or None for an ineligible source."""
        from core.mesh import DeferredMesh

        group = self._query_group(uid)
        if ((group.ext and not _explicit(group.ext)) or _placement(group) is None
                or group.owner is not None or group.context is not None):
            return None
        if shared is not None and group.is_component():
            # A private copy can leave nested uses alone. Replacing a whole
            # definition requires proof that the Rust selection saw all uses.
            if not self._shareable(group):
                return None
            if shared and not self._complete_definition(group):
                return "definition_conflict"
        elif not self._independent(group):
            return None
        mesh = group.mesh
        if type(mesh) is DeferredMesh:
            src = mesh.__dict__["_deferred_source"]
            if len(src["edges"]) > 8192 or len(src["rings"]) > 24576:
                return None
        elif len(mesh.edges) > 8192 or len(mesh.faces) > 8192:
            return None
        # Use a tagged row. A legacy False (protected) must never be
        # interpreted as an editable compact primitive by the native bridge.
        return (_explicit(group.ext),)

    def surface(self, uid, topology=False, partitions=False, project=False):
        """Borrow the same original ring buffers for projections and exact graph reads."""
        import numpy as np
        from core.mesh import DeferredMesh

        group = self._query_group(uid)
        if not self._valid_projection(uid, group):
            return "placement"
        mesh = group.mesh
        if type(mesh) is DeferredMesh:
            data = mesh.__dict__["_deferred_source"]
            if len(data["pos"]) > 32768 or len(data["rings"]) > 32768 or len(data["edges"]) > 32768:
                return None
        plan = lazy_mesh.plan_of(mesh)
        if plan is None:
            if not mesh.vertices or len(mesh.vertices) > 8192 or len(mesh.faces) > 8192 or len(mesh.edges) > 32768:
                return None
            ids = {vertex: i for i, vertex in enumerate(mesh.vertices)}
            rings = _face_indices(mesh, ids)
            if rings is None:
                return None
            corners, sizes, counts = rings
            points = _local_points(mesh)
            if topology:
                edges = np.asarray([(ids[e.v0], ids[e.v1]) for e in mesh.edges],
                                   dtype=np.int64).reshape(-1, 2)
                soft = np.fromiter((e.soft for e in mesh.edges), dtype=bool)
                hidden = np.fromiter((e.hidden for e in mesh.edges), dtype=bool)
                curves = [e.curve for e in mesh.edges]
            if not topology or project:
                loose = sum(not edge.faces for edge in mesh.edges)
        else:
            if not len(plan.pos) or len(plan.pos) > 8192 or plan.nfaces > 8192:
                return None
            points, corners, sizes, counts = plan.pos, plan.corners, plan.ring_sizes, plan.ring_counts
            if topology:
                if len(plan.edges) > 32768 or len(corners) > 32768:
                    return None
                edges, soft, hidden, curves = plan.edges, plan.soft, plan.hidden, plan.curve
            if not topology or project:
                loose = int(np.count_nonzero(plan.ef_start[1:] == plan.ef_start[:-1]))
        rings = (points, np.ascontiguousarray(corners, dtype=np.int64),
                 np.ascontiguousarray(sizes, dtype=np.int64), np.ascontiguousarray(counts, dtype=np.int64))
        if topology:
            history = group.ext.get("formo.topology.v1", []) if _explicit(group.ext) else []
            # Only materialized faces can have a transient interior flag.
            # Keep deferred meshes lazy and return indices in graph order.
            marked = ([i for i, face in enumerate(mesh.faces) if face.interior]
                      if partitions and plan is None else ())
            graph = ((*rings, edges, soft, hidden, curves), history, marked)
            if not project:
                return graph
        surface = (*rings, loose, _native.qt_hypot() if len(sizes) > len(counts) else None,
                   group.ext.get("formo.cylinder.v1") if isinstance(group.ext, dict) else None)
        return (graph, surface) if topology else surface

    def commit(self, patch, changes):
        cmd = ModelBatch(self, patch, changes)
        if any(group.uid in self.index for group in cmd.created):
            raise ValueError("A group with this ID already exists.")
        history = self.doc.history
        with cmd.atomic(history):
            try:
                self.doc._execute(cmd)
            except ValueError:
                if self.menu:
                    self.rejection = history.last_rejected or history.last_error
                raise
        if not self.menu:
            # The workbench command endpoint already advances its revision.
            self.doc.api_generation += 1

    def menu_edit(self, action, *args):
        """Keep the local menu's rejection details private to the workbench."""
        try:
            return action(self, *args)
        except ValueError:
            if not self.rejection:
                raise
            if self.doc.history.last_error:
                # Unexpected command failures invalidate the local selection.
                self.scene.selection.clear()
            raise ValueError(self.rejection) from None

    def history(self, undo):
        history = self.doc.history
        stack = history.undo_stack if undo else history.redo_stack
        if not stack or not isinstance(stack[-1], ModelBatch):
            return None
        cmd = stack[-1]
        if self.owner is not None and cmd.owner != self.owner:
            return None
        with cmd.atomic(history):
            if not (history.undo() if undo else history.redo()):
                raise ValueError("The model batch could not be replayed.")
        if not self.menu:
            self.doc.api_generation += 1
        return cmd.changes


def replay(doc, redo):
    """The workbench command endpoint advances the revision once after dispatch."""
    _native.require().model_replay(_LiveScene(doc, None, menu=True), redo)


def check_root_groups(doc, groups):
    """Resolve a layer once for this selection. Check every individual lock."""
    by_layer = {}
    view = _LiveScene(doc, None, menu=True)
    for group in groups:
        tag = group.layer
        if tag not in by_layer:
            visible, locked = view.scene._layer_state(group)
            by_layer[tag] = visible and not locked
        if not by_layer[tag] or not view._editable(group):
            raise ValueError("Choose an editable object.")


def edit_selected_groups(doc, groups, *, layer=None, names=None, material=None, index=None):
    """Publish the groups authorized by _targets, _entity or _rename_selection only."""
    scene = doc.scene
    if scene.edit_group is not None:
        return False
    if layer is not None and (not layer.visible or layer.locked or not layer.name.isprintable()):
        return False
    if names is not None and not all(name.isprintable() for name in names):
        return False
    if material is not None and (not material.name.isprintable()
                                 or scene.materials.get(material.name) is not material):
        return False
    if index is None:
        index = {g.uid: g for g in scene.groups}
    if len(index) != len(scene.groups):
        return False
    view = _LiveScene(doc, None, menu=True)
    view._index = index
    rows = []
    for group in groups:
        if (group.hidden or not group.uid.isprintable() or not group.name.isprintable()
                or (group.layer is not None and not group.layer.isprintable())):
            return False
        rows.append((group.uid, group.name, group.layer, view.event_prototype(group)))
    if material is not None:
        view.attribute = "material"
        view.stamp = material.face_attrs()
    else:
        view.attribute = "name" if names is not None else "layer"
    return view.menu_edit(_native.require().model_edit_groups, rows,
                          layer.name if layer is not None else None, names,
                          material.name if material is not None else None)


def edit_group_state(doc, requested, *, hidden=None, locked=None):
    """Rust checks the flag and layer restrictions once for root placements."""
    scene = doc.scene
    if scene.edit_group is not None or any(uid.startswith(("edge-", "face-")) for uid in requested):
        return False
    index = {g.uid: g for g in scene.groups}
    if len(index) != len(scene.groups):
        return False
    view = _LiveScene(doc, None, menu=True)
    view._index = index
    rows = []
    state = view._placement_state
    for uid in requested:
        group = index.get(uid)
        if group is None or not uid.isprintable():
            return False
        rows.append((uid, group.layer or None, state(group), view.event_prototype(group)))
    return view.menu_edit(_native.require().model_group_state, rows, hidden, locked)


def _transform_selection(doc, groups, index, action, *args):
    """Use the exact workbench selection and its single-precision poses."""
    # A moved wall may have a separate cutting object. The general command
    # owns the resulting host mesh and opening records in that history step.
    if index is None or len(index) != len(doc.scene.groups) or openings._marked(doc.scene):
        return False
    view = _LiveScene(doc, None, menu=True)
    view._index = index
    rows = []
    for group in groups:
        pose = _placement(group, assembly=True)
        if pose is None or not group.uid.isprintable():
            return False
        # Transform only the root. Its own mesh may be shared with a leaf
        # elsewhere, but the whole group is never a component source.
        owner = None if group.children else view._prototype_id(group)
        rows.append((group.uid, group.layer, owner, pose, len(group.children)))
    return view.menu_edit(action, rows, *args)


def move_selected_groups(doc, groups, delta, index):
    return _transform_selection(doc, groups, index, _native.require().model_move_groups, delta.toTuple())


def rotate_selected_groups(doc, groups, center, axis, angle, index):
    """Resolve only exact quarter turns. Leave arbitrary axes and copies to their tool."""
    if index is None or angle not in (-270, -180, -90, 90, 180, 270):
        return False
    from core.history import rotation_matrix

    # The tool rounds the rotation's translation before composing it with
    # each placement. Supply its two offsets once, including the inverse.
    offsets = [rotation_matrix(center, axis, turn).data()[12:15] for turn in (angle, -angle)]
    return _transform_selection(doc, groups, index, _native.require().model_rotate_groups,
                                axis.toTuple(), int(angle), center.toTuple(), offsets)


def edit_material_color(doc, name, rgb):
    """Submit a global color change after the menu has checked the other fields."""
    if doc.scene.edit_group is not None or not name.isprintable():
        return False
    view = _LiveScene(doc, None, menu=True)
    return view.menu_edit(_native.require().model_material_color, name, rgb)


def edit_layer(doc, name, target=None, *, visible=None, locked=None):
    """The activation gesture can reveal a layer. Recipes require an explicit edit."""
    scene = doc.scene
    if scene.edit_group is not None or not name.isprintable():
        return False
    if scene.active_layer is not None and scene.active_layer != layers.active_layer(scene):
        # The older host may retain a raw pointer to an unavailable layer.
        return False
    if target is not None and (not target.visible or target.locked):
        if name == layers.DEFAULT_LAYER:
            return False
        visible, locked = True, False
    view = _LiveScene(doc, None, menu=True)
    return view.menu_edit(_native.require().model_layer, name, target is not None, visible, locked)


def promote_group(doc, group, name):
    """Route an eligible single-selection menu command through the same Rust plan."""
    view = _LiveScene(doc, None, menu=True)
    return view.can_promote(group.uid) and view.menu_edit(_native.require().model_promote_group, group.uid, name)


def execute(doc, request, *, allow_edit, owner=None):
    """The caller supplies host access. It must never come from recipe fields."""
    if not isinstance(request, bytes):
        request = json.dumps(request, ensure_ascii=False, separators=(",", ":")).encode()
    return _native.require().model_request(_LiveScene(doc, owner), request, allow_edit)
