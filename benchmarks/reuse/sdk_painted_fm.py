# SPDX-License-Identifier: GPL-3.0-or-later
"""Release workbench opens. Use one fresh process per case and series."""

import gc
from hashlib import sha256
import json
import os
from pathlib import Path
import sys
import zipfile

import numpy as np
from PySide6.QtGui import QVector3D

from core import _native
from core.layers import Layer
from core.materials import Material
from core.mesh import DeferredMesh, Mesh
from core.scene import Scene
from formats import igz
from samples import memory, sample
from scripts.formo_workbench import Document

PANELS = 8192
CASES = {"clean": 0, "spot": 1, "packed": 1, "sparse": PANELS // 16, "dense": PANELS * 4}
LAYER = "结构"
MATERIAL = "朱红"
FALLBACK = {"first_null": 0, "last_null": -1}


def prepare(folder):
    folder.mkdir(parents=True, exist_ok=False)
    scene = Scene(ifc_namespace="b9b2154e7ee24200b69a23cd939e9891")
    scene.layers.append(Layer(LAYER))
    scene.materials[MATERIAL] = Material(MATERIAL, color=(1.0, 0.25, 0.125))
    for i in range(PANELS):
        x = (i % 128) * 1.5
        y = (i // 128) * 1.5
        face = scene.mesh.add_face(
            [QVector3D(x + a, y + b, 0) for a, b in [(0, 0), (1, 0), (1, 1), (0, 1)]]
        )
        if i % 64 == 0:
            face.attrs["color"] = [0.5, 0.5, 0.25]
    edges = scene.mesh.edges
    assert len(edges) == 4 * PANELS
    for i, edge in enumerate(edges):
        if i % 64 == 0:
            edge.layer = LAYER
            edge.curve = i // 64 + 1
            edge.soft = True
            edge.hidden = i % 128 == 0
    for name, count in CASES.items():
        path = folder / (name + ".fm")
        if name == "packed":
            # Same document bytes in a legacy compressed document member.
            with zipfile.ZipFile(path, "x", compression=zipfile.ZIP_DEFLATED) as archive:
                archive.write(folder / "spot.fm", "document.json")
        else:
            if count:
                for i in range(0, len(edges), len(edges) // count):
                    edges[i].material = {"color": [1.0, 0.25, 0.125], "mat": MATERIAL}
            igz.save_scene(scene, path, fmt="json")
        print(name, path.stat().st_size, count)


def prepare_fallback(folder):
    """The same clean drawing with one non-object field at either end."""
    for key, index in FALLBACK.items():
        data = json.loads((folder / "clean.fm").read_bytes())
        data["scene"]["edges"][index]["material"] = None
        with (folder / f"{key}.fm").open("xb") as out:
            out.write(json.dumps(data, ensure_ascii=False, indent=2).encode("utf-8"))


def audit(mesh, expected):
    assert type(mesh) is DeferredMesh
    src = mesh.__dict__["_deferred_source"]
    meta = src["meta"]
    assert len(src["flags"]) == 4 * PANELS and len(src["counts"]) == PANELS
    paints = meta.get("edge_materials", [])
    assert len(paints) == expected
    if expected:
        assert paints[0]["material"]["mat"] == MATERIAL and paints[0]["layer"] == LAYER
    digest = sha256()
    for key in ("pos", "edges", "flags", "curves", "layers", "rings", "sizes", "counts", "face_attr"):
        a = np.asarray(src[key], dtype="<f8" if key == "pos" else "<i8")
        digest.update(key.encode() + str(a.shape).encode())
        digest.update(a.tobytes())
    digest.update(json.dumps(meta, sort_keys=True, allow_nan=False).encode())
    return dict(sha256=digest.hexdigest(), paints=expected, panels=PANELS, sequential=src["sequential"])


def measure(folder, name):
    path = folder / (name + ".fm")
    count = 0 if name in FALLBACK else CASES[name]
    assert path.is_file()
    if "PAINT_SOURCE" in os.environ:
        assert Path(igz.__file__).resolve().parents[1] == Path(os.environ["PAINT_SOURCE"]).resolve()
        assert (
            Path(_native.require().__file__).resolve().parents[1]
            == Path(os.environ["PAINT_BINARY"]).resolve()
        )
    first = []

    def check_open(doc):
        try:
            if not first:
                first.append(memory())
            assert doc.scene.layer(LAYER).name == LAYER and MATERIAL in doc.scene.materials
            assert not doc.history.undo_stack and not doc.history.redo_stack
            return audit(doc.scene.mesh, count)
        finally:
            doc.close()

    full = sample(f"fm.{name}.document", lambda _: Document(path), check_open)
    assert "error" not in full
    if name == "packed":
        with zipfile.ZipFile(path) as archive:
            raw = archive.read("document.json")
    else:
        raw = path.read_bytes()
    assert len(raw) >= igz._NATIVE_JSON_MIN
    native = _native.require()
    taken = native.json_mesh_blocks(raw) is not None
    print(
        json.dumps(
            dict(
                loader=name,
                native=taken,
                size=len(raw),
                digest=sha256(raw).hexdigest(),
                first_open=first[0],
                source=native.SOURCE_HASH,
            )
        ),
        flush=True,
    )
    if name == "packed":
        return

    def decode(_):
        # Match load_into's GC policy. Include conversion into the deferred mesh.
        gc.disable()
        try:
            data = igz._parse_document(lambda: raw)
            mesh = Mesh()
            igz._load_mesh(mesh, data["scene"])
            return mesh
        finally:
            gc.enable()

    assert sample(f"fm.{name}.arrays", decode, lambda mesh: audit(mesh, count)) == full

    if name in FALLBACK:
        assert not taken

        def rejected(result):
            assert result is None
            return dict(delegated=True, panels=PANELS)

        assert "error" not in sample(
            f"fm.{name}.delegate", lambda _: native.json_mesh_blocks(raw), rejected
        )
    elif taken:

        def check_kernel(result):
            text, (block,) = result
            assert not json.loads(text)["scene"]["edges"]
            assert len(block[1]) == 4 * PANELS and len(block[6]) == PANELS
            return dict(panels=PANELS, paints=count)

        assert "error" not in sample(
            f"fm.{name}.kernel", lambda _: native.json_mesh_blocks(raw), check_kernel
        )


if __name__ == "__main__":
    root = Path(sys.argv[1])
    if sys.argv[2] == "prepare":
        prepare(root)
    elif sys.argv[2] == "prepare_fallback":
        prepare_fallback(root)
    else:
        measure(root, sys.argv[2])
