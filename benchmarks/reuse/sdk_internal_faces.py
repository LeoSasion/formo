# SPDX-License-Identifier: GPL-3.0-or-later
"""Keep the same editable mesh alive across matched Inspector observations."""

from PySide6.QtGui import QVector3D

from core.mesh import Mesh
from plugins.solid_inspector import inspect_mesh, internal_faces
from samples import sample


def row(rooms):
    mesh = Mesh()
    for i in range(rooms):
        corners = [
            QVector3D(2 * (i + x), 2 * y, 2 * z)
            for z in (0, 1)
            for x, y in [(0, 0), (1, 0), (1, 1), (0, 1)]
        ]
        for order in [(3, 2, 1, 0), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7), (4, 5, 6, 7)]:
            mesh.add_face([corners[a] for a in order])
    return mesh


def measure(rooms):
    mesh = row(rooms)
    assert len(mesh.faces) == 6 * rooms and len(mesh.edges) == 8 * rooms + 4
    walls = [mesh.faces[i * 6 + 4] for i in range(1, rooms)] + [
        mesh.faces[i * 6 - 4] for i in range(1, rooms)
    ]
    assert len({id(f) for f in walls}) == len(walls)

    def check(got):
        assert len(got) == len(walls)
        assert all(f is g for f, g in zip(got, walls, strict=True))
        return dict(rooms=rooms, faces=len(mesh.faces), internal=len(got), original_order=True)

    def full(record):
        assert record["faces"] == len(mesh.faces) and record["edges"] == len(mesh.edges)
        assert not record["open"] and not record["stray"] and not record["reversed"]
        assert not record["watertight"] and record["volume"] is None
        assert len(record["over"]) == 4 * (rooms - 1)
        return {**check(record["internal"]), "crowded": len(record["over"])}

    for name, run, test in (("internal", internal_faces, check), ("inspect", inspect_mesh, full)):
        result = sample(f"inspector.{rooms}.{name}", run, test, lambda: mesh)
        assert "error" not in result


if __name__ == "__main__":
    for size in (2, 32, 256, 1024):
        measure(size)
