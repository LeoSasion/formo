# SPDX-License-Identifier: GPL-3.0-or-later
"""Compare report fields and CSV with an earlier local FORMO checkout."""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import random
import sys

from PySide6.QtGui import QMatrix4x4, QVector3D as V
from PySide6.QtWidgets import QApplication

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from core import bim, model_info as current
from core.group import Group
from core.mesh import Mesh
from core.scene import Scene
from scripts import workbench_model_info as api
from scripts.formo_workbench import Document, DEMO


def encoded(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode()


def trial(index):
    rng = random.Random(index + 906413)
    scene = Scene()
    mesh = Mesh()
    mesh.add_edge(V(-1., 0., 0.), V(1., 0., 0.))
    outer = [V(x, y, 0) for x, y in [(0, 0), (8, 0), (8, 6), (0, 6)]]
    bottom = mesh.add_face(outer)
    mesh.add_hole(bottom, [V(x, y, 0) for x, y in [(1, 1), (1, 2), (6, 2), (6, 1)]])
    for j in range(1, 6):
        altitude = rng.uniform(.2, 2.9)
        face = mesh.add_face([V(0, 0, j), V(1, 0, j), V(1.5, 2, j+altitude)])
        if j == 2:
            face.attrs.update({"mat": "砾石", "texture": {"path": "finish/gravel.png"}})
        if j == 3:
            face.attrs.update({"mat": "黑漆", "color": [0., 0., .2]})
        if j == 4 and index % 4 == 2:
            bim.tag_faces([face], "IfcSlab", "opening", obj_id=7)
    outer = Group(name="上层")
    outer.material = {"color": [.2, .8, .5], "mat": "继承,甲"}
    outer.xform = QMatrix4x4()
    if index % 2:
        outer.xform.rotate(index % 170, 0, 0, 1)
    own = []
    for k in range(rng.randrange(1, 11)):
        piece = Group(mesh, name="nested")
        piece.xform = matrix = QMatrix4x4()
        if k % 4 == 0:
            matrix.translate(2**24, -2**20, -.25)
        elif k % 4 == 1:
            matrix.translate(rng.uniform(-50, 50), 3., 0.)
        elif k % 4 == 2:
            matrix.rotate(rng.uniform(-90, 90), .25, 2, 1)
        if k % 3 == 0:
            matrix.scale(-.75, rng.uniform(.01, 5.), 1.25)
        if k % 3 == 1:
            piece.material = {"texture": {"path": "paint/条纹.png"}}
        if k % 5 == 4:
            piece.material = {"mat": "铜", "color": [1., .6, .2]}
        if k == 0 and index % 5 == 0:
            bim.tag_group(piece, "IfcBuildingElementProxy", "whole")
        own.append(piece)
    outer.adopt(own)
    scene.groups.append(outer)
    if index % 3:
        scene.groups.append(Group(mesh, name="plain"))
    scene.loose_mesh.add_edge(V(0, 0, 0), V(-3, -2, 4))
    face = scene.loose_mesh.add_face([V(0, 0, -1), V(2, 0, -1), V(1, 1, -1)])
    if index % 2:
        bim.tag_faces([face], "IfcWall", "Wall", obj_id=11)
    return scene


def run(source):
    spec = importlib.util.spec_from_file_location("previous_model_info", source)
    old = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(old)
    checksum = hashlib.sha256()

    def check(scene, i):
        prior = old._collect_stats(scene)
        now = current.collect_stats(scene)
        assert encoded(prior) == encoded(now), (i, [k for k in prior if encoded(prior[k]) != encoded(now[k])])
        assert encoded(old._material_rows(prior)) == encoded(current.material_rows(now))
        csv = old.materials_csv(prior)
        assert csv == current.materials_csv(now)
        full = api.snapshot(scene)
        public = api.snapshot(scene, for_mcp=True)
        assert public == {key: full[key] for key in ("geometry", "layers", "materials", "bim")}
        assert full["materials_csv"] == csv
        checksum.update(encoded(now))
        checksum.update(csv.encode())

    check(Scene(), "empty")
    doc = Document(DEMO)
    try:
        check(doc.scene, "pavilion")
    finally:
        doc.close()
    for i in range(96):
        check(trial(i), i)
    for i in range(10):
        scene = trial(i)
        root = scene.groups[0].children[0]
        mesh = root.mesh
        rng = random.Random(1180+i)
        for j in range(142):
            z = float(j+30)
            a, b, c = rng.random(), rng.uniform(-3., 1.), rng.random()
            face = mesh.add_face([V(-1., 0., z), V(2., .5, z+a), V(b, 4., z+c)])
            if j % 7 == 0:
                face.attrs.update({"mat": "釉面", "color": [.6, .3, .1]})
        check(scene, f"dense{i}")
    print(json.dumps({"reports": 108, "digest": checksum.hexdigest()}))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("previous_plugin", type=Path)
    app = QApplication.instance() or QApplication([])
    run(parser.parse_args().previous_plugin)
