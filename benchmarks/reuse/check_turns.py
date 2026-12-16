# SPDX-License-Identifier: GPL-3.0-or-later
"""Compare complete matrix, inverse and replay to the workbench transform tool."""
import argparse
from collections import Counter
import json
import random

from PySide6.QtGui import QMatrix4x4, QVector3D

from core.history import rotation_matrix
from scripts.formo_workbench import Document
from scripts.workbench_model_api import ModelBatch
from tests.test_formo_model_menu import apply, create, menu


def sweep(count=384, coordinate=2):
    rng = random.Random(4061145)
    stats = Counter()
    for i in range(count):
        doc = Document()
        try:
            assert apply(doc, create())["ok"]
            a, b, c = doc.scene.groups
            args = [0, 0, 0]
            args[coordinate] = rng.choice([-1, 1])
            axis = QVector3D(*args)
            angle = rng.choice([-270, -180, -90, 90, 180, 270])

            def offset():
                magnitude = (1, 8, 4096, 10000000)[i % 4]
                return rng.randrange(-1000, 1001) / 8 if i % 3 == 0 else rng.uniform(-magnitude, magnitude)

            center = QVector3D(offset(), offset(), offset())
            for group in (a, b, c):
                pose = QMatrix4x4()
                pose.translate(offset(), offset(), offset())
                pose.rotate(rng.randrange(4) * 90, 0, 0, 1)
                if coordinate != 2:
                    pose.rotate(rng.randrange(4) * 90, 1, 0, 0)
                    pose.rotate(rng.randrange(4) * 90, 0, 1, 0)
                if rng.randrange(2):
                    pose.scale(1, -1, 1)
                group.xform = pose
            turn = rotation_matrix(center, axis, angle)
            back = rotation_matrix(center, axis, -angle)
            original = [g.xform for g in (a, b, c)]
            turned = [turn * pose for pose in original]
            previous = [back * pose for pose in turned]
            menu(doc, op="rotate", ids=[b.uid, c.uid, a.uid, b.uid], center=list(center.toTuple()),
                 angle_deg=angle, axis=list(axis.toTuple()))
            shared = isinstance(doc.history.undo_stack[-1], ModelBatch)
            stats["exact_transaction" if shared else "general_transform"] += 1

            def compare(expected):
                for g, target in zip((a, b, c), expected, strict=True):
                    assert g.xform.data() == target.data(), (i, shared, g.xform.data(), target.data())
                assert a.mesh is b.mesh is c.mesh

            compare(turned)
            menu(doc, op="undo")
            compare(previous)
            if shared:
                compare(original)
                assert all(g.xform is pose for g, pose in zip((a, b, c), original, strict=True))
            menu(doc, op="redo")
            compare([turn * pose for pose in previous])
            assert len(doc.history.undo_stack) == 2
        finally:
            doc.close()
    assert all(stats.values()) and len(stats) == 2
    return dict(stats)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--tilt", action="store_true")
    opts = parser.parse_args()
    if opts.tilt:
        print(json.dumps({"seed": 4061145, "x": sweep(coordinate=0), "y": sweep(coordinate=1)}))
    else:
        print(json.dumps({"seed": 4061145, "turns": sweep()}))
