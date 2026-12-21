# SPDX-License-Identifier: GPL-3.0-or-later
"""Absolute FM asset costs. The old reader did not resolve painted edges."""

from hashlib import sha256
import json
import os
from pathlib import Path
import zipfile

from PySide6.QtGui import QImage

from core import _native
from core.mesh import DeferredMesh
from formats import igz
from samples import sample
from sdk_painted_fm import CASES, Document, PANELS


def fixture(folder, output, name, image):
    data = json.loads((folder / (name + ".fm")).read_bytes())
    data["igz_format"] = 2
    painted = [row["material"] for row in data["scene"]["edges"] if "material" in row]
    assert len(painted) == CASES[name]
    for paint in painted:
        paint["texture"] = {"embed": "textures/red.png", "sw": 3.5, "sh": 2}
    source = output / (name + ".fm")
    with zipfile.ZipFile(source, "x", compression=zipfile.ZIP_DEFLATED) as z:
        z.writestr("document.json", json.dumps(data, indent=2))
        z.writestr("textures/red.png", image)
    return source


def measure(name, source, destination, image):
    count = CASES[name]

    def verify(doc):
        try:
            assert not doc.history.undo_stack and not doc.history.redo_stack
            mesh = doc.scene.mesh
            assert type(mesh) is DeferredMesh
            src = mesh.__dict__["_deferred_source"]
            assert len(src["edges"]) == 4 * PANELS and len(src["counts"]) == PANELS
            rows = src["meta"]["edge_materials"]
            assert len(rows) == count
            paths = {row["material"]["texture"]["path"] for row in rows}
            assert len(paths) == 1 and Path(paths.pop()).read_bytes() == image
            assert all(row["material"]["texture"]["sw"] == 3.5 for row in rows)
            return dict(paints=count, sha256=sha256(image).hexdigest(), panels=PANELS)
        finally:
            doc.close()

    def resave(_):
        doc = Document(source, embedded_only=True)
        try:
            return igz.save_scene(doc.scene, destination)
        finally:
            doc.close()

    def check_output(result):
        assert result == {"embedded": 1, "missing": 0}
        with zipfile.ZipFile(destination) as z:
            (member,) = [k for k in z.namelist() if k.startswith("textures/")]
            assert z.read(member) == image
            data = json.loads(z.read("document.json"))
            assert data["igz_format"] == 3
            rows = data["scene"]["geom"]["edge_materials"]
            assert len(rows) == count
            assert all(
                row["material"]["texture"] == {"embed": member, "sw": 3.5, "sh": 2} for row in rows
            )
        return verify(Document(destination, embedded_only=True))

    read = sample(f"assets.{name}.open", lambda _: Document(source, embedded_only=True), verify)
    assert "error" not in read
    assert sample(f"assets.{name}.open_resave", resave, check_output) == read


if __name__ == "__main__":
    folder = Path(os.environ["FORMO_PAINT_INPUT"])
    output = Path(os.environ["FORMO_PAINT_OUT"]) / os.environ["FORMO_AUDIT_LABEL"]
    output.mkdir(parents=True, exist_ok=False)
    os.environ["INGETRAZO_TEXTURE_CACHE"] = str(output / "cache")
    img = QImage(2, 2, QImage.Format_RGB32)
    img.fill(0xD31821)
    assert img.save(str(output / "red.png"))
    image = (output / "red.png").read_bytes()
    print(json.dumps({"core": _native.require().SOURCE_HASH}), flush=True)
    for name in ("spot", "sparse", "dense"):
        source = fixture(folder, output, name, image)
        measure(name, source, output / (name + "-binary.fm"), image)
