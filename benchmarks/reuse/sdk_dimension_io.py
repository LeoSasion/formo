# SPDX-License-Identifier: GPL-3.0-or-later
"""Real dimension writing and FM round trips with a shared workbench model."""

import json
import os
from hashlib import sha256
from itertools import count
from pathlib import Path

from samples import sample
from sdk_dimension_anchors import check, setup

from core.scene import Scene
from formats import igz
from formats.igz_dimensions import DimensionBindings
from scripts.formo_workbench import Document


def trial(source, outputs, size, labels):
    if not source.exists():
        fresh = Document()
        try:
            setup(fresh, size, labels)
            igz.save_scene(fresh.scene, source, fmt="json")
        finally:
            fresh.close()
    content = source.read_bytes()
    reference = json.loads(content)["scene"]["dimensions"]
    ordered = json.dumps(reference, ensure_ascii=True)
    digest = sha256(json.dumps(reference, sort_keys=True).encode()).hexdigest()
    tag = f"live.{size}.{labels}"
    doc = Document(source)
    try:
        scene = doc.scene
        assert check(scene, size, labels, 2, 8)
        definitions = {id(scene.groups[0].mesh): 0}

        def pack(_):
            return DimensionBindings(scene, definitions).write_all(scene.dimensions)

        def verify_pack(rows):
            assert json.dumps(rows, ensure_ascii=True) == ordered
            return {"dimensions": labels, "sha256": digest}

        def cycle(path):
            igz.save_scene(scene, path, fmt="json")
            new = Scene()
            igz.load_into(new, path)
            return path, new

        def verify_file(result):
            path, new = result
            assert (
                json.dumps(json.loads(path.read_bytes())["scene"]["dimensions"], ensure_ascii=True)
                == ordered
            )
            return dict(check(new, size, labels, 2, 8), sha256=digest)

        files = (outputs / f"{tag}.{n}.fm" for n in count())
        packed = sample(tag + ".pack", pack, verify_pack)
        saved = sample(tag + ".save_open", cycle, verify_file, files.__next__)
        assert "error" not in packed and "error" not in saved and source.read_bytes() == content
    finally:
        doc.close()


if __name__ == "__main__":
    root = Path(os.environ["FORMO_ANCHOR_FIXTURES"])
    output = root / os.environ["FORMO_ANCHOR_RUN"]
    output.mkdir(parents=True, exist_ok=False)
    if os.environ.get("FORMO_VERIFY_DIMENSION_SOURCE"):
        import formats.igz_dimensions as bindings

        assert os.path.samefile(os.environ["FORMO_VERIFY_DIMENSION_SOURCE"], bindings.__file__)
    for size, labels in [(32, 2), (5000, 128), (1024, 1024)]:
        trial(root / f"{size}.{labels}.fm", output, size, labels)
