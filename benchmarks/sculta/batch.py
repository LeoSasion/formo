# SPDX-License-Identifier: GPL-3.0-or-later
"""Compare *separate* cutters in both orders. This is a kernel experiment.
The current two-object Subtract command is measured separately in compare.py.
"""
from pathlib import Path
import json
import sys

from compare import ENGINES, convert, digest, rebuild

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "reuse"))
from samples import sample
from core import solids
from tests.test_solid_tools import _box, RED, BLUE


def operands(case):
    wall = _box(0, 0, 0, 10, .2, 3, RED, "Wall")
    spans = {"separate": [(i + .25, i + .75) for i in range(8)],
             "overlap": [(1, 3), (2, 4)], "coincident": [(1, 3), (1, 3)],
             "nested": [(1, 4), (2, 3)], "touch": [(1, 2), (2, 3)]}[case]
    source = [wall]
    for i, (x1, x2) in enumerate(spans):
        tool = _box(x1, -1, 1, x2, 1, 2, BLUE, f"Opening {i}")
        for f in tool.mesh.faces:
            f.attrs.update(mat=f"Reveal {i}", layer=f"Level {i}", opacity=.8)
        source.append(tool)
    rows = []
    for item in source:
        rows.append(solids._need_solid(item, sum(len(r[1]) for r in rows)))
    return source, rows


def cut(engine, wall, tools):
    if engine == "formo":
        import manifold3d as m3
        result = m3.Manifold.batch_boolean([wall, *tools], m3.OpType.Subtract)
        result.num_tri()
        return result
    return wall.batch(tools)


def cases():
    for case in ("separate", "overlap", "coincident", "nested", "touch"):
        source, rows = operands(case)
        for direction in ("forward", "reverse"):
            for engine in ENGINES:
                # Preserve source IDs across permutations. Reverse only the
                # cutter order sent to the engine, never the minuend.
                attrs, meshes = convert(source, rows, engine)
                wall, tools = meshes[0], meshes[1:]
                if direction == "reverse":
                    tools.reverse()

                def check(result):
                    item = {}
                    if engine != "formo":
                        item = {k: v for k, v in json.loads(result.audit()).items()
                                if k != "geometry"}
                    else:
                        out = result.to_mesh64()
                        item.update(triangles=result.num_tri(), volume=result.volume(),
                                    face_ids=sorted(set(map(int, out.face_id))))
                    try:
                        shape = digest(rebuild([source[1], source[0]], result, attrs))
                    except Exception as exc:
                        shape = {"error": type(exc).__name__}
                    return {"source": item, "shape": shape}

                sample(f"{case}.{direction}.{engine}", lambda _: cut(engine, wall, tools), check)


if __name__ == "__main__":
    cases()
