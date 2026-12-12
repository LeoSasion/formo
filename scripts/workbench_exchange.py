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
    for target in targets:
        if isinstance(target, Group):
            continue
        if isinstance(target, Edge):
            edge = snapshot.mesh.add_edge(target.a, target.b)
            edge.soft, edge.hidden = target.soft, target.hidden
            continue
        face = snapshot.mesh.add_face(target.vertices, target.holes)
        face.attrs = deepcopy(effective_attrs(target.attrs, paint))
        for loop in (target.loop, *target.hole_loops):
            for a, b in zip(loop, (*loop[1:], loop[0])):
                source = next((edge for edge in a.edges if edge.other(a) is b), None)
                if source is not None and source.soft:
                    snapshot.mesh.add_edge(a.position, b.position).soft = True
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
