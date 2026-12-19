# SPDX-License-Identifier: GPL-3.0-or-later
"""Bind a dimension to an occurrence in one verified FM snapshot."""
import logging

from core.dimension import VertexAnchor
from core.ifc_identity import document_guids


class DimensionBindings:
    def __init__(self, scene, prototypes):
        self.scene = scene
        self.prototypes = prototypes
        self.identity = document_guids(scene.ifc_namespace)
        self.siblings = {}
        self.legacy = []

    def _path(self, ids):
        if not isinstance(ids, list) or len(ids) > 33:
            raise ValueError("Invalid dimension path")
        chain, parent = [], None
        for uid in ids:
            if not isinstance(uid, str) or not uid:
                raise ValueError("Missing group ID")
            if parent not in self.siblings:
                index = self.siblings[parent] = {}
                for g in (self.scene.groups if parent is None else parent.children or ()):
                    index[g.uid] = g if g.uid not in index else None
            parent = self.siblings[parent].get(uid)
            if parent is None:
                raise ValueError("Missing or ambiguous group")
            chain.append(parent)
        return tuple(chain)

    def _source(self, chain):
        if not chain:
            return self.scene.loose_mesh, None
        leaf = chain[-1]
        return leaf.mesh, self.prototypes[id(leaf.mesh)] if leaf.xform is not None else None

    def _proof(self, which, path, proto, edge, end, local):
        return self.identity("formo.dimension.anchor.v1", which, path, proto, edge, end, local)

    def write_all(self, dims):
        # Keep only endpoints needed by the document. Even a shared definition
        # with many measured placements is walked at most once.
        roots = {g.uid: g for g in self.scene.groups}
        holds, addresses = [], {}
        for dim in dims:
            # Re-saving an unedited legacy document must be byte-stable.
            # New dimensions and edited documents always use explicit holds.
            if dim._scene is self.scene and getattr(dim, "_legacy_dimension_version", None) == self.scene.version:
                holds.append(None)
                continue
            row = {}
            for which in ("a", "b"):
                anchor = dim.bound_hold(which, self.scene, roots)
                if anchor is not None:
                    row[which] = anchor
                    addresses.setdefault(anchor.mesh, {})[anchor.vertex] = None
            holds.append(row)
        for mesh, index in addresses.items():
            left = len(index)
            for i, edge in enumerate(mesh.edges):
                for end, vertex in enumerate((edge.v0, edge.v1)):
                    if vertex in index and index[vertex] is None:
                        index[vertex] = i, end
                        left -= 1
                if not left:
                    break
            if left:
                raise ValueError("Dimension vertex missing from stored edges")
        return [self._write(dim, row, addresses) for dim, row in zip(dims, holds, strict=True)]

    def _write(self, dim, holds, addresses):
        data = {"version": 1}
        row = {}
        for which in ("a", "b"):
            if holds is None:
                row[which] = list(getattr(dim, which).toTuple())
                continue
            data[which] = None
            # Do not invoke dimension.a/b here. Those accessors may search
            # by position after a hold dies. A save cannot pick another object.
            row[which] = list(getattr(dim, "_" + which).toTuple())
            anchor = holds.get(which)
            if anchor is None:
                continue
            path = [g.uid for g in anchor.chain]
            if self._path(path) != anchor.chain:
                raise ValueError("Cannot preserve the dimension path")
            mesh, proto = self._source(anchor.chain)
            # Both eager JSON and binary blocks preserve directed edge order.
            # The in-memory vertex array, however, can be reordered on open.
            edge, end = addresses[mesh][anchor.vertex]
            local = anchor.vertex.position.toTuple()
            row[which] = list(anchor.position().toTuple())
            data[which] = {"path": path, "proto": proto, "edge": edge, "end": end,
                           "local": local, "proof": self._proof(which, path, proto, edge, end, local)}
        row["offset"] = list(dim.offset.toTuple())
        for field in ("axis", "layer", "text"):
            if value := getattr(dim, field, None):
                row[field] = value
        if holds is not None:
            row["anchors"] = data
        return row

    def _read(self, which, item, world):
        path = item["path"]
        chain = self._path(path)
        mesh, proto = self._source(chain)
        edge, end = item["edge"], item["end"]
        if (type(item["proto"]) is not type(proto) or item["proto"] != proto
                or type(edge) is not int or not 0 <= edge < len(mesh.edges)
                or type(end) is not int or end not in (0, 1)):
            raise ValueError("Invalid dimension address")
        link = mesh.edges[edge]
        anchor = VertexAnchor(link.v1 if end else link.v0, mesh, chain)
        local = anchor.vertex.position.toTuple()
        if (item["local"] != list(local) or anchor.position() != world
                or item["proof"] != self._proof(which, path, proto, edge, end, local)):
            raise ValueError("Dimension source changed")
        return anchor

    def bind(self, dim, raw):
        if "anchors" not in raw:
            dim.bind(self.scene)
            self.legacy.append(dim)
            return
        dim._scene = self.scene
        data = raw["anchors"]
        for which in ("a", "b"):
            try:
                if type(data["version"]) is not int or data["version"] != 1:
                    raise ValueError("Unknown dimension binding version")
                if data[which] is not None:
                    anchor = self._read(which, data[which], getattr(dim, "_" + which))
                    dim._hold(which, anchor)
            except (KeyError, TypeError, ValueError, IndexError):
                # With no remembered hold, history refresh cannot reacquire
                # a different vertex at these coordinates.
                logging.getLogger(__name__).warning("Unresolved dimension endpoint %s kept static", which)
