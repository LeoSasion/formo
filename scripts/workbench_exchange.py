# SPDX-License-Identifier: GPL-3.0-or-later
"""Desktop model exchange through the Qt application's format writers."""

import io
from copy import copy, deepcopy
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZIP_DEFLATED, ZipFile

from core.group import Group
from core.mesh import Edge, Mesh
from core.materials import effective_attrs
from formats import dae, obj, stl


def scoped_scene(doc, ids):
    original = doc.scene
    if ids is None:
        if original.edit_group is None:
            return original
        snapshot = copy(original)
        doc._settle_recovery_edit(snapshot)
        return snapshot

    targets, groups = doc._targets({"ids": ids})
    snapshot = copy(original)
    snapshot.mesh = Mesh()
    snapshot.groups = []
    snapshot.edit_group = snapshot._loose_mesh = snapshot._edit_share = None
    snapshot._edit_stack = []
    snapshot.selection = set()
    paint = original.open_group_paint()
    for group in groups:
        placed = copy(group)
        placed.material = group.material or paint
        snapshot.groups.append(placed)

    pending = []
    # A dense selection can rule out all soft writes by scanning the
    # published edges once. Sparse ones should visit only incident edges.
    mesh = original.mesh
    hard_only = set()
    if len(targets) * 8 >= max(len(mesh.faces), len(mesh.edges)) and not any(
            e.soft for e in mesh.edges):
        hard_only.update(mesh.faces)
    may_be_soft = {}

    def regions():
        for face in pending:
            # Each new face already owns an independent empty dictionary.
            attrs = deepcopy(effective_attrs(face.attrs, paint)) if face.attrs or paint else None
            yield face.vertices, face.holes if face.hole_loops else (), attrs, ()

    def append_face(target):
        face = snapshot.mesh.add_face(target.vertices, target.holes)
        if target.attrs or paint:
            face.attrs = deepcopy(effective_attrs(target.attrs, paint))

    def flush():
        if not pending:
            return
        # An interleaved selection has already published some edges. Keep
        # short runs with those individual writes, without repeatedly
        # setting up an incremental bulk weld for just a few faces.
        if snapshot.mesh.edges and len(pending) < 32:
            for face in pending:
                append_face(face)
        else:
            snapshot.mesh.add_regions(regions, strict=True)
        pending.clear()

    for target in targets:
        if hard_only and target in hard_only:
            pending.append(target)
            continue
        if isinstance(target, Group):
            continue
        if isinstance(target, Edge):
            flush()
            edge = snapshot.mesh.add_edge(target.a, target.b)
            edge.soft, edge.hidden = target.soft, target.hidden
            continue
        soft = []
        for loop in (target.loop, *target.hole_loops):
            for a, b in zip(loop, (*loop[1:], loop[0])):
                if a not in may_be_soft:
                    may_be_soft[a] = any(e.soft for e in a.edges)
                if not may_be_soft[a]:
                    continue
                source = next((edge for edge in a.edges if edge.other(a) is b), None)
                if source is not None and source.soft:
                    soft.append((a.position, b.position))
        if not soft:
            pending.append(target)
            continue
        # Explicit edge writes must be interleaved with face creation. A
        # later neighbouring cell can change where a soft endpoint welds.
        flush()
        append_face(target)
        for a, b in soft:
            snapshot.mesh.add_edge(a, b).soft = True
    flush()
    return snapshot


def export(doc, data, settings):
    if not isinstance(data, dict):
        raise ValueError("Choose a model output format.")
    kind = data.get("format")
    if kind not in ("obj", "dae", "stl"):
        raise ValueError("Choose OBJ, DAE, or STL.")
    unit = data.get("unit", "mm")
    if not isinstance(unit, str) or unit not in stl.STL_UNITS:
        raise ValueError("Choose a supported STL unit.")
    scene = scoped_scene(doc, data.get("ids"))
    with TemporaryDirectory(prefix="formo-model-export-") as folder:
        path = Path(folder) / f"model.{kind}"
        if kind == "stl":
            stl.save_stl(scene, path, unit)
            if path.stat().st_size <= 84:
                raise ValueError("The current scope contains no triangles to export.")
            settings.setValue("export/stl_unit", unit)
            settings.sync()
            return "application/octet-stream", path.read_bytes()
        if kind == "obj":
            obj.save_obj(scene, path)
        else:
            dae.save_dae(scene, path)
        bundled = io.BytesIO()
        with ZipFile(bundled, "w", compression=ZIP_DEFLATED, compresslevel=3) as archive:
            for file in sorted(path.parent.iterdir()):
                if file.is_file():
                    archive.write(file, file.name)
        return "application/zip", bundled.getvalue()


def stl_unit(settings):
    unit = settings.value("export/stl_unit", "mm", type=str)
    return unit if unit in stl.STL_UNITS else "mm"
