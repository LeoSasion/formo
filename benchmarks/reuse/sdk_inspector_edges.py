# SPDX-License-Identifier: GPL-3.0-or-later
"""Edge reports from the same editable meshes, including cold workbench rows."""

import hashlib
import json
import os
from pathlib import Path

import formo_core
from PySide6.QtGui import QVector3D as V

from core import bim
from core.mesh import Mesh
from plugins import solid_inspector
from scripts.formo_workbench import Document
from scripts.workbench_solid_inspector import _rows
from samples import sample
from sdk_internal_faces import row


def sheet(size):
    mesh = Mesh()
    for x in range(size):
        for y in range(size):
            mesh.add_face([V(x + u, y + v, 0.0) for u, v in ((0, 0), (1, 0), (1, 1), (0, 1))])
    return mesh


def islands(count):
    mesh = Mesh()
    boxes = [
        [V(3 * i + x, y, z) for z in (0, 1) for x, y in ((0, 0), (1, 0), (1, 1), (0, 1))]
        for i in range(count)
    ]
    for ring in ((3, 2, 1, 0), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)):
        for box in boxes:
            mesh.add_face([box[i] for i in ring])
    return mesh


def check_report(mesh, expected, name, size):
    volume = bim.face_set_volume(mesh.faces) if name == "boxes" else None
    if name == "boxes":
        assert abs(volume - size) < 1e-9
    index = {id(e): i for i, e in enumerate(mesh.edges)}
    index.update({id(f): i for i, f in enumerate(mesh.faces)})

    def verify(report):
        assert report["faces"] == len(mesh.faces) and report["edges"] == len(mesh.edges)
        assert not report["stray"] and not report["reversed"]
        assert len(report["open"]) == (4 * size if name == "sheet" else 0)
        assert len(report["over"]) == (4 * (size - 1) if name == "rooms" else 0)
        assert len(report["internal"]) == (2 * (size - 1) if name == "rooms" else 0)
        assert report["watertight"] == (name == "boxes")
        assert report["volume"] == volume
        ordered = {k: [index[id(e)] for e in report[k]] for k in ("open", "over", "internal")}
        assert expected.setdefault("order", ordered) == ordered
        return dict(
            faces=report["faces"],
            edges=report["edges"],
            volume=report["volume"],
            order=hashlib.sha256(json.dumps(ordered).encode()).hexdigest(),
        )

    return verify


def measure(name, generate, size):
    doc = Document()
    try:
        mesh = doc.scene.mesh = generate(size)
        initial = mesh.capture_state()
        verify = check_report(mesh, {}, name, size)
        prefix = f"edges.{name}.{size}"
        assert "error" not in sample(
            prefix + ".inspect", solid_inspector.inspect_mesh, verify, lambda: mesh
        )

        def setup():
            doc._solid_diagnostics_cache = None
            return doc

        def check(rows):
            (active,) = rows
            assert active["mesh"] is mesh and active["id"] == "active"
            expected = {"boxes": 0, "sheet": 1, "rooms": 2 * (size - 1)}[name]
            assert len(active["issues"]) == len(active["reasons"]) == expected
            return {**verify(active["report"]), "issues": expected}

        assert "error" not in sample(prefix + ".rows", _rows, check, setup)
        assert mesh.capture_state() == initial
    finally:
        doc.close()


if __name__ == "__main__":
    if "FORMO_EDGE_ROOT" in os.environ:
        assert Path(solid_inspector.__file__).parents[1].samefile(os.environ["FORMO_EDGE_ROOT"])
        assert Path(formo_core.__file__).parents[1].samefile(os.environ["FORMO_EDGE_BINDING"])
        assert hasattr(formo_core, "inspector_edge_incidence") == (
            os.environ["FORMO_EDGE_CURRENT"] == "1"
        )
    for size in (2, 128, 1024):
        measure("rooms", row, size)
    for size in (8, 64):
        measure("sheet", sheet, size)
    for size in (2, 256):
        measure("boxes", islands, size)
