# SPDX-License-Identifier: GPL-3.0-or-later
"""Classify the workbench selection and expose FORMO's BIM takeoff/export."""
from copy import copy
from pathlib import Path
from tempfile import TemporaryDirectory

from core import bim, outliner, units
from core.history import SetBimTagsCommand
from core.mesh import Face
from formats.ifc import save_ifc
from views.outliner import open_to


def _object_id(obj):
    if "group" in obj:
        return f"group:{obj['group'].uid}"
    if "owner" in obj:
        return f"faces:{obj['owner'].uid}:{obj['tag_id']}"
    return f"faces:{obj['key'][-1]}"


def _tag_info(tag):
    return {"class": tag.get("class", ""), "name": tag.get("name", "")}


def _editable(scene, obj):
    return scene.entity_visible(obj) and scene.entity_selectable(obj)


def _targets(doc, obj):
    if "group" in obj:
        return [obj["group"].uid] if obj["group"] in doc.context_groups else []
    if "owner" in obj:
        if doc.scene.edit_group is not obj["owner"]:
            return []
        faces = _object_faces(doc.scene.mesh, obj["tag_id"])
    elif doc.scene.edit_group is None:
        faces = obj["faces"]
    else:
        return []
    return [doc.face_ids[face] for face in faces if face in doc.face_ids]


def snapshot(doc):
    scene = doc.scene
    settings = units.model_units_of(scene)
    tags = {group.uid: _tag_info(group.ifc) for group in doc.context_groups if group.ifc}
    tags.update((ident, _tag_info(face.attrs["ifc"])) for face, ident in doc.face_ids.items()
                if face.attrs.get("ifc"))
    rows = []
    for obj in bim.collect_objects(scene, doc.bim_memo):
        takeoff, unit = bim.object_metrado(obj)
        area = takeoff if takeoff is not None and unit == "m2" else obj["area"]
        volume = obj["volume"]
        rows.append({"id": _object_id(obj), "name": obj["name"] or obj["class"],
                     "class": obj["class"], "area": area, "surface_area": obj["area"],
                     "volume": volume, "area_label": units.fmt_area_with(area, settings),
                     "volume_label": units.fmt_volume_with(volume, settings) if volume is not None else "—",
                     "targets": _targets(doc, obj)})
    return {"classes": bim.IFC_CLASSES, "objects": rows, "tags": tags}


def _object_faces(mesh, tag_id):
    return [face for face in mesh.faces if (face.attrs.get("ifc") or {}).get("id") == tag_id]


def select(doc, ident):
    scene = doc.scene
    obj = next((obj for obj in bim.collect_objects(scene, doc.bim_memo)
                if _object_id(obj) == ident), None)
    if obj is None:
        raise ValueError("Choose a BIM object in this project.")
    group, owner = obj.get("group"), obj.get("owner")
    target = group or owner
    path = outliner.path_to(scene.groups, target) if target is not None else []
    if (path is None or any(not _editable(scene, node) for node in path)
            or (target is not None and not _editable(scene, target))):
        raise ValueError("Show and unlock the BIM object to select it.")
    if group is not None:
        targets = [group]
    elif owner is not None:
        path.append(owner)
        targets = _object_faces(owner.mesh, obj["tag_id"])
    else:
        targets = obj["faces"]
    if not any(_editable(scene, item) for item in targets) or not open_to(doc, path):
        raise ValueError("Show and unlock the BIM object's geometry to select it.")
    if owner is not None:
        targets = _object_faces(scene.mesh, obj["tag_id"])
    scene.select(item for item in targets if _editable(scene, item))


def command(doc, args):
    op = args["op"]
    if op == "bim_select":
        select(doc, args.get("id"))
        return
    targets, groups = doc._targets(args)
    faces = [entity for entity in targets if isinstance(entity, Face)]
    if len(faces) + len(groups) != len(targets):
        raise ValueError("Select faces or groups for BIM classification.")
    if op == "bim_tag":
        cls = args.get("class")
        name = args.get("name", "")
        if cls not in bim.IFC_CLASSES:
            raise ValueError("Choose a supported IFC class.")
        if not isinstance(name, str) or len(name.strip()) > 160:
            raise ValueError("The BIM name must have at most 160 characters.")
        doc._execute(SetBimTagsCommand(faces, groups, cls, name.strip()))
    else:
        faces = [face for face in faces if face.attrs.get("ifc")]
        groups = [group for group in groups if group.ifc]
        if faces or groups:
            doc._execute(SetBimTagsCommand(faces, groups))


def export(doc, fmt, schema="IFC4"):
    if fmt not in ("csv", "ifc"):
        raise ValueError("Choose IFC or quantities CSV.")
    scene = doc.scene
    if scene.edit_group is not None:
        # Exports use a settled model without taking the author out of a group.
        scene = copy(scene)
        doc._settle_recovery_edit(scene)
    if fmt == "csv":
        return "text/csv; charset=utf-8", bim.quantities_csv(scene).encode("utf-8")
    with TemporaryDirectory(prefix="formo-workbench-ifc-") as folder:
        path = Path(folder) / "model.ifc"
        save_ifc(scene, path, schema=schema)
        return "application/octet-stream", path.read_bytes()
