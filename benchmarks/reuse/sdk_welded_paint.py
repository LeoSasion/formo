# SPDX-License-Identifier: GPL-3.0-or-later
"""Release controls on unambiguous FM edges. No timing claim for lost paint."""

from hashlib import sha256
import json
import os
from pathlib import Path
import sys
import zipfile

from core import _native, lazy_mesh
from core.mesh import DeferredMesh
from formats import igz
from samples import sample
from sdk_painted_fm import CASES, MATERIAL, PANELS, Document


def prepare(folder, binary):
    doc = Document(folder / "spot.fm")
    try:
        assert not binary.exists()
        # Only lower the format selection threshold when creating this fixture.
        igz._LARGE_DOCUMENT = 0
        igz.save_scene(doc.scene, binary, fmt="auto")
        with zipfile.ZipFile(binary) as z:
            block = json.loads(z.read("document.json"))["scene"]["geom"]
            assert len(block["edge_materials"]) == 1
    finally:
        doc.close()


def measure(name, source, count, output):
    def open_plan(_):
        doc = Document(source)
        try:
            return lazy_mesh.plan_of(doc.scene.mesh)
        finally:
            doc.close()

    def check_plan(plan):
        assert plan.nfaces == PANELS and len(plan.edges) == 4 * PANELS
        digest = sha256()
        for array in (plan.pos, plan.edges, plan.corners, plan.ring_counts, plan.ring_sizes):
            digest.update(array.tobytes())
        return dict(sha256=digest.hexdigest(), panels=plan.nfaces, edges=len(plan.edges))

    def resave(_):
        doc = Document(source)
        try:
            igz.save_scene(doc.scene, output, fmt="json")
            return type(doc.scene.mesh) is DeferredMesh
        finally:
            doc.close()

    def check_output(deferred):
        assert deferred
        raw = output.read_bytes()
        mesh = json.loads(raw)["scene"]
        edges = mesh["edges"]
        assert len(edges) == 4 * PANELS and len(mesh["faces"]) == PANELS
        rows = [(i, row["material"]["mat"]) for i, row in enumerate(edges) if "material" in row]
        step = len(edges) // count if count else 1
        assert rows == [(i * step, MATERIAL) for i in range(count)]
        return dict(sha256=sha256(raw).hexdigest(), paints=count, bytes=len(raw))

    fingerprint = sha256(source.read_bytes()).hexdigest()
    for label, run, verify in (
        ("open_plan", open_plan, check_plan),
        ("open_resave", resave, check_output),
    ):
        assert "error" not in sample(f"weld.{name}.{label}", run, verify, source=fingerprint)
    assert fingerprint == sha256(source.read_bytes()).hexdigest()


if __name__ == "__main__":
    folder = Path(os.environ["FORMO_PAINT_INPUT"])
    output = Path(os.environ["FORMO_PAINT_OUT"])
    binary = output / "binary.fm"
    if sys.argv[1:] == ["prepare"]:
        output.mkdir(parents=True, exist_ok=False)
        prepare(folder, binary)
    else:
        assert Path(igz.__file__).resolve().parents[1] == Path(os.environ["FORMO_QUERY_ROOT"]).resolve()
        assert (
            Path(_native.require().__file__).resolve().parents[1]
            == Path(os.environ["FORMO_QUERY_BINDING"]).resolve()
        )
        target = output / os.environ["FORMO_AUDIT_LABEL"]
        target.mkdir(exist_ok=False)
        print(json.dumps({"core": _native.require().SOURCE_HASH}), flush=True)
        for name in ("clean", "spot", "dense", "binary"):
            path = binary if name == "binary" else folder / (name + ".fm")
            measure(name, path, CASES.get(name, 1), target / (name + ".fm"))
