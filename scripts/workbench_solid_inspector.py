# SPDX-License-Identifier: GPL-3.0-or-later
"""Session transport for the same solid diagnosis and repairs used by Qt."""
from core import outliner
from plugins import solid_inspector as inspector


def _rows(doc):
    scene = doc.scene
    cache = getattr(doc, "_solid_diagnostics_cache", None)
    if cache is not None and cache[0] == scene.version:
        return cache[1]
    active = scene.edit_group
    active_row = {"id": "active", "name": active.name if active else "", "top": None,
                  "mesh": scene.mesh, "matrix": inspector._matrix_of(scene, active),
                  "allowed": active is None or scene.entity_selectable(active)}
    paths = outliner.parents(scene.groups)
    rows = [active_row]
    for row in inspector._group_rows(scene):
        group = row["group"]
        allowed = True
        ancestor = group
        while allowed and ancestor is not None:
            allowed = scene.entity_visible(ancestor) and scene.entity_selectable(ancestor)
            ancestor = paths.get(id(ancestor))
        rows.append({**row, "id": group.uid, "top": row["top"].uid, "allowed": allowed})
    for row in rows:
        result = inspector.inspect_mesh(row["mesh"])
        row["report"] = result
        row["issues"] = items = inspector.problem_items(result)
        row["reasons"] = [inspector.repair_blocker(row["mesh"], item) for item in items]
    doc._solid_diagnostics_cache = scene.version, rows
    return rows


def _bounds(points):
    if not points:
        return None
    axes = list(zip(*points))
    return [[min(axis) for axis in axes], [max(axis) for axis in axes]]


def _point(matrix, point):
    return (matrix.map(point) if matrix is not None else point).toTuple()


def _issue_geometry(doc, row, issue):
    matrix = row["matrix"]
    if issue is None:
        points = [_point(matrix, vertex.position) for vertex in row["mesh"].vertices if vertex.edges]
        return {"bounds": _bounds(points), "segments": [], "selection": [row["top"]] if row["top"] else []}
    segments = []
    for ent in issue["ents"]:
        if hasattr(ent, "loop"):
            for loop in (ent.loop, *ent.hole_loops):
                points = [_point(matrix, vertex.position) for vertex in loop]
                segments.extend(zip(points, points[1:] + points[:1]))
        else:
            segments.append((_point(matrix, ent.v0.position), _point(matrix, ent.v1.position)))
    if row["top"]:
        selected = [row["top"]]
    else:
        selected = [ident for ent in issue["ents"]
                    if (ident := doc.edge_ids.get(ent) or doc.face_ids.get(ent)) is not None]
    return {"bounds": _bounds([v for pair in segments for v in pair]),
            "segments": segments, "selection": selected}


def _can_repair(row):
    return row["allowed"] and any(reason is None for reason in row["reasons"])


def snapshot(doc, row_key=None, issue_index=0, preferred=None):
    rows = _rows(doc)
    row = next((row for row in rows if row["id"] == row_key), None)
    if row is None and preferred:
        row = next((row for row in rows if row["id"] == preferred), None)
        if row is None:
            row = next((row for row in rows if row["top"] == preferred), None)
    if row is None:
        row = next((row for row in rows if row["issues"]), rows[0])
    items = row["issues"]
    index = min(max(issue_index, 0), len(items) - 1) if items else 0
    entries = []
    for item, reason in zip(items, row["reasons"]):
        entries.append({"kind": item["kind"], "repairable": row["allowed"] and reason is None,
                        "blocked": "protected" if not row["allowed"] else reason})
    return {"rows": [{"id": value["id"], "top": value["top"], "name": value["name"],
                      "count": len(value["issues"]), "sound": inspector.is_sound(value["report"]),
                      "empty": not (value["report"]["faces"] or value["report"]["edges"]),
                      "repairable": _can_repair(value)} for value in rows],
            "row": row["id"], "index": index,
            "issues": entries, "geometry": _issue_geometry(doc, row, items[index] if items else None)}


def repair(doc, args):
    rows = _rows(doc)
    row = next((row for row in rows if row["id"] == args.get("row")), None)
    if args.get("all") is True:
        meshes = [row["mesh"] for row in rows if _can_repair(row)]
        if not meshes:
            raise ValueError("No automatically repairable solid problems were found.")
        command = inspector.RepairSolidsCommand(meshes)
    else:
        index = args.get("index")
        if (row is None or not row["allowed"] or type(index) is not int
                or not 0 <= index < len(row["issues"])):
            raise ValueError("Choose an editable solid problem.")
        item = row["issues"][index]
        if (reason := inspector.why_not_repairable(row["mesh"], item)) is not None:
            raise ValueError(reason)
        command = inspector.RepairSolidsCommand([row["mesh"]],
                                                 fix=lambda mesh: inspector.repair_item(mesh, item))
    doc._execute(command)
