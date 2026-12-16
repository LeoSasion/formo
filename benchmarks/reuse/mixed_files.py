# SPDX-License-Identifier: GPL-3.0-or-later
"""Actual workbench files sharing geometry across top-level and embedded uses."""
import argparse
import json
from pathlib import Path

from hierarchy import EXAMPLE, model
from workbench_files import measure, prepare

# (first definition is a visible leaf, independent families, exposed leaves)
CASES = {"small": (True, 1, 2), "nested": (False, 1, 2),
         "visible": (True, 1, 2), "many": (True, 500, 500)}


def generate(tag, folder, _):
    from core.group import copy_group
    from scripts.formo_workbench import Document
    from scripts.workbench_model_api import _private_mesh

    tower = folder / "tower.fm"
    model(tower)
    first, families, count = CASES[tag]
    doc = Document(EXAMPLE if tag == "small" else tower)
    try:
        root, = doc.scene.groups
        columns = [c for floor in root.children for c in floor.children]
        first_mesh = columns[0].mesh
        meshes = [first_mesh, *(_private_mesh(first_mesh) for _ in range(families - 1))]
        assert len(set(meshes)) == families
        for i, col in enumerate(columns):
            col.mesh = meshes[i % families]
        top = []
        for j in range(count):
            group = copy_group(columns[j])
            group.uid = f"04{j + 1:014x}"
            group.hidden = group.locked = False
            group.xform.translate(0, 0, -10)
            assert group.mesh is meshes[j % families]
            top.append(group)
        doc.scene.groups[:] = [*top, root] if first else [root, *top]
        data = doc.download()
        scene = json.loads(data)["scene"]
        assert len(scene["protos"]) == families + 2
        saved = scene["groups"][-1 if first else 0]
        inside = [c for floor in saved["children"] for c in floor["children"]]
        assert len(inside) == (6 if tag == "small" else 5000)
        visible = scene["groups"][:-1] if first else scene["groups"][1:]
        assert len(visible) == count
        assert all(c["proto"] == visible[i % families]["proto"] for i, c in enumerate(inside))
        return data
    finally:
        doc.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("folder", type=Path)
    parser.add_argument("cli", type=Path)
    parser.add_argument("example", type=Path)
    parser.add_argument("--prepare", type=Path, help="Previous CLI which rejected these files")
    args = parser.parse_args()
    if args.prepare:
        prepare(args.folder, args.example, args.prepare, CASES, generate=generate)
    else:
        measure(args.folder, args.cli, args.example, CASES, include_save=True)
