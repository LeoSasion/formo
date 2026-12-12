# SPDX-License-Identifier: GPL-3.0-or-later
"""Read-only previews and undoable Follow Me using the same path rules as Qt."""
from PySide6.QtGui import QVector3D

from core.history import CommandRejected, SnapshotMutation
from core.mesh import Edge, Face
from core.sweep import (manual_path_extend, manual_path_start, order_path_edges,
                        orient_closed_path, sweep_preview_faces, sweep_profile)


def _plan(doc, args):
    if not isinstance(args, dict):
        raise ValueError("Choose a profile and path.")
    face = doc._entity(args.get("id"))
    if not isinstance(face, Face) or face not in doc.scene.mesh.faces:
        raise ValueError("Open the group and choose a profile face.")
    ids = args.get("path")
    if not isinstance(ids, list) or not 1 <= len(ids) <= 1024:
        raise ValueError("Choose a single connected path.")
    entities, groups = doc._targets({"ids": ids})
    if groups or face in entities:
        raise ValueError("Choose a path distinct from the profile.")
    if len(entities) == 1 and isinstance(entities[0], Face):
        path, closed = orient_closed_path(entities[0].vertices, face), True
    elif not all(isinstance(item, Edge) for item in entities):
        raise ValueError("Select edges or a single face perimeter.")
    elif args.get("manual") is True:
        center, normal = face.centroid(), face.normal().normalized()
        def skip(edge):
            return (edge not in doc.edge_ids or edge.hidden or edge.soft
                    or not doc.scene.entity_visible(edge) or not doc.scene.entity_selectable(edge)
                    or (abs(QVector3D.dotProduct(edge.a - center, normal)) < 1e-6
                        and abs(QVector3D.dotProduct(edge.b - center, normal)) < 1e-6))
        by_id = dict(zip(dict.fromkeys(ids), entities))
        chain, start = [], None
        for key in ids:
            edge = by_id[key]
            if skip(edge):
                continue
            if not chain:
                toward = edge.b if args.get("toward_b") is True else edge.a
                start, chain = manual_path_start(face, edge, toward)
            else:
                manual_path_extend(chain, edge, skip=skip)
            if len(chain) > 2048:
                raise ValueError("Choose a shorter path.")
        closed = start is None and len(chain) >= 4 and chain[0] is chain[-1]
        path = [v.position for v in (chain[:-1] if closed else chain)]
        if start is not None:
            path.insert(0, start)
    else:
        ordered = order_path_edges(entities)
        if ordered is None:
            raise ValueError("The selected edges must form one simple path.")
        path, closed = ordered
        if closed:
            path = orient_closed_path(path, face)
        elif (path[-1] - face.centroid()).length() < (path[0] - face.centroid()).length():
            path.reverse()
    if len(path) < 2 or len(path) * (len(face.loop) + sum(map(len, face.hole_loops))) > 65536:
        raise ValueError("Choose a non-coplanar path and a simpler profile.")
    return face, path, closed


def preview(doc, args):
    face, path, closed = _plan(doc, args)
    faces = sweep_preview_faces(face, path, closed)
    return {"path": [p.toTuple() for p in path], "closed": closed,
            "loops": [[p.toTuple() for p in loop] for f in faces
                      for loop in [f.vertices, *(f.holes or [])]]}


def commit(doc, args):
    face, path, closed = _plan(doc, args)

    def apply(scene):
        if not sweep_profile(scene.mesh, face, path, closed):
            raise CommandRejected("Cannot sweep along a reversing or degenerate path.")
        scene.selection.clear()

    doc._execute(SnapshotMutation(apply))
