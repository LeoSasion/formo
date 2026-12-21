# SPDX-License-Identifier: GPL-3.0-or-later
"""Project authored mesh attributes into the model protocol and rebuild approved stamps."""
from sys import float_info

from core import layers, lazy_mesh
from core.mesh import DeferredMesh, edge_material_key


LIMIT = 32768
_PAINT = {"mat", "color"}
_FACE = _PAINT | {"layer", "back", "hidden"}


def _name(value):
    return (isinstance(value, str) and 0 < len(value) <= 120
            and bool(value.strip()) and not any(ord(c) < 32 or 127 <= ord(c) <= 159 for c in value))


def _rgb(values):
    return (isinstance(values, (tuple, list)) and len(values) == 3
            and all(type(c) in (int, float) and 0 <= c <= 1 for c in values))


def solid_stamp(materials, name):
    item = materials.get(name) if _name(name) else None
    return (item is not None and item.name == name and item.texture is None
            and item.opacity is None and item.finish is None and _rgb(item.color)
            and all(c == round(c * 255) / 255 for c in item.color))


def _texture(value):
    # Only mapping coefficients cross this boundary. Never copy file or asset fields.
    if not isinstance(value, dict):
        return None
    tile = [value.get("sw", 1), value.get("sh", 1), value.get("rot", 0)]
    uvw = value.get("uvw", ())
    if "uvw" in value and (not isinstance(uvw, (tuple, list)) or len(uvw) != 8):
        return None
    if not all(type(v) in (float, int) and -float_info.max <= v <= float_info.max
               for v in (*tile, *uvw)):
        return None
    if tile[0] <= 0 or tile[1] <= 0:
        return None
    result = dict(zip(("sw", "sh", "rot"), map(float, tile)))
    if uvw:
        result["uvw"] = list(map(float, uvw))
    return result


def _paint(row, attrs, materials, *, side=""):
    if not isinstance(attrs, dict):
        row["protected"] = True
        return
    name = attrs.get("mat")
    if _name(name) and name in materials:
        row[side + "material"] = name
    color = attrs.get("color")
    if (not solid_stamp(materials, name) or not _rgb(color)
            or tuple(color) != tuple(materials[name].color)):
        row["protected"] = True


def _layer(row, value, names):
    if _name(value) and value != layers.DEFAULT_LAYER and value in names:
        row["layer"] = value
    else:
        row["protected"] = True


def _face(attrs, names, materials):
    if not isinstance(attrs, dict):
        return {"protected": True}
    row = {}
    if not attrs.keys() <= _FACE:
        row["protected"] = True
    if "layer" in attrs:
        _layer(row, attrs["layer"], names)
    if "hidden" in attrs:
        if attrs["hidden"] is True:
            row["hidden"] = True
        else:
            row["protected"] = True
    if "mat" in attrs or "color" in attrs:
        _paint(row, attrs, materials)
    if mapping := _texture(attrs.get("texture")):
        row["texture"] = mapping
    if "back" in attrs:
        back = attrs["back"]
        if back is True:
            row["double_sided"] = True
        elif isinstance(back, dict):
            if not back.keys() <= _PAINT:
                row["protected"] = True
            _paint(row, back, materials, side="back_")
            if mapping := _texture(back.get("texture")):
                row["back_texture"] = mapping
        else:
            row["protected"] = True
    return row


def _edge(index, layer, paint, names, materials):
    row = {"edge": index}
    if layer is not None:
        _layer(row, layer, names)
    if paint is not None:
        if not isinstance(paint, dict) or not paint.keys() <= _PAINT:
            row["protected"] = True
        _paint(row, paint, materials)
    return row


def _deferred(mesh, names, materials, selection):
    src = mesh.__dict__["_deferred_source"]
    meta = src["meta"]
    table = meta.get("face_attrs", ())
    painted = meta.get("edge_materials", ())
    ids = src["face_attr"]
    if (len(src["edges"]) + len(ids) > LIMIT or len(table) + len(painted) > LIMIT
            or len(src["rings"]) > LIMIT or len(src["pos"]) > LIMIT
            or ids.ndim != 1 or ids.dtype.kind not in "iu"):
        return None
    plan = lazy_mesh.plan_of(mesh)
    if (len(plan.edges) + plan.nfaces > LIMIT or len(ids) != plan.nfaces
            or len(plan.layer) != len(plan.edges)):
        return None
    edge_ids, face_ids = selection if selection is not None else (None, None)

    # The saved sparse paint table uses unordered endpoints, not edge ordinals.
    # A skipped or duplicate entry cannot prove an unpainted edge.
    stamps = {}
    for entry in plan.edge_paint(painted):
        if len(entry["a"]) != 3 or len(entry["b"]) != 3:
            return None
        key = edge_material_key(entry["a"], entry["b"])
        if key in stamps or not isinstance(entry["material"], dict):
            return None
        stamps[key] = entry["material"]
    edges = []
    if stamps or plan.layer.count(None) != len(plan.layer):
        matched = set()
        # Painted edges are keyed by endpoints. Validate every match even
        # when Rust only needs a few rows. Never infer that an unmatched
        # stamp means an undecorated edge.
        selected = set(edge_ids) if edge_ids is not None and stamps else None
        indices = range(len(plan.layer)) if stamps or edge_ids is None else edge_ids
        for i in indices:
            layer = plan.layer[i]
            paint = None
            if stamps:
                a, b = plan.edges[i]
                key = edge_material_key(plan.pos[a], plan.pos[b])
                paint = stamps.get(key)
                if paint is not None:
                    if key in matched:
                        return None
                    matched.add(key)
            if selected is not None and i not in selected:
                continue
            if paint is not None or layer is not None:
                edges.append(_edge(i, layer, paint, names, materials))
        if len(matched) != len(stamps):
            return None
    if not table and (ids == -1).all():
        return {"edges": edges, "faces": []}
    faces, seen = [], {}
    if face_ids is not None and ids.size and (int(ids.min()) < -1 or int(ids.max()) >= len(table)):
        return None
    rows = enumerate(ids.tolist()) if face_ids is None else ((i, int(ids[i])) for i in face_ids)
    for i, k in rows:
        if k == -1:
            continue
        if not 0 <= k < len(table):
            return None
        if k not in seen:
            seen[k] = _face(table[k], names, materials)
        if seen[k]:
            faces.append(dict(seen[k], face=i))
    return {"edges": edges, "faces": faces}


def read(mesh, names, materials, selection=None):
    """Rust supplies sorted original ordinals after validating the queried neighborhood."""
    if type(mesh) is DeferredMesh:
        try:
            return _deferred(mesh, names, materials, selection)
        except (KeyError, IndexError, ValueError, TypeError, OverflowError, AttributeError):
            return None
    if len(mesh.edges) + len(mesh.faces) > LIMIT:
        return None
    if selection is None:
        edge_rows = enumerate(mesh.edges)
        face_rows = enumerate(mesh.faces)
    else:
        edge_ids, face_ids = selection
        if ((edge_ids and edge_ids[-1] >= len(mesh.edges))
                or (face_ids and face_ids[-1] >= len(mesh.faces))):
            return None
        edge_rows = ((i, mesh.edges[i]) for i in edge_ids)
        face_rows = ((i, mesh.faces[i]) for i in face_ids)
    edges = [_edge(i, edge.layer, edge.material, names, materials)
             for i, edge in edge_rows if edge.layer is not None or edge.material is not None]
    faces = []
    for i, face in face_rows:
        if face.attrs or face.interior or not isinstance(face.attrs, dict):
            row = _face(face.attrs, names, materials)
            if face.interior:
                row["protected"] = True
            faces.append(dict(row, face=i))
    return {"edges": edges, "faces": faces}


def install(mesh, attributes, paint):
    """Fill the same indexed source used for FM save, lazy drawing and materialization."""
    import numpy as np

    meta = mesh["meta"]
    layers_by_name, painted, paint_rows = {}, [], []
    for row in attributes.get("edges", ()):
        i = row["edge"]
        if "layer" in row:
            if mesh["layers"] is None:
                mesh["layers"] = np.full(len(mesh["edges"]), -1, dtype=np.int32)
            mesh["layers"][i] = layers_by_name.setdefault(row["layer"], len(layers_by_name))
        if "material" in row:
            a, b = mesh["edges"][i]
            paint_rows.append(i)
            painted.append({"a": mesh["pos"][a].tolist(), "b": mesh["pos"][b].tolist(),
                            "material": paint(row["material"])})
    if layers_by_name:
        meta["edge_layers"] = list(layers_by_name)
    if painted:
        meta["edge_materials"] = painted
        mesh["paint_rows"] = np.asarray(paint_rows, dtype=np.int64)

    table, indices = [], {}
    for row in attributes.get("faces", ()):
        key = (row.get("layer"), row.get("material"), row.get("back_material"),
               row.get("hidden", False), row.get("double_sided", False))
        if key not in indices:
            layer, front, back, hidden, double = key
            attrs = paint(front) or {}
            if layer is not None:
                attrs["layer"] = layer
            if hidden:
                attrs["hidden"] = True
            if back is not None:
                attrs["back"] = paint(back)
            elif double:
                attrs["back"] = True
            indices[key] = len(table)
            table.append(attrs)
        mesh["face_attr"][row["face"]] = indices[key]
    if table:
        meta["face_attrs"] = table
