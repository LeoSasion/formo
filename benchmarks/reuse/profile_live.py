# SPDX-License-Identifier: GPL-3.0-or-later
"""rust-anything profile workload for the command-to-workbench boundary."""
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from scripts import workbench_model_api as api
from scripts.formo_workbench import Document


def create(doc, steps):
    def apply(request):
        return api.execute(doc, dict(version=1, **request), allow_edit=True)
    base = apply({"action": "query"})["revision"]
    result = apply({"action": "apply", "base": base, "steps": steps})
    assert result["ok"] and len(doc.scene.groups) == len(steps)
    assert apply({"action": "undo", "base": result["revision"]})["ok"]
    assert not doc.scene.groups


def main():
    seq = [{"op": "cylinder", "radius": 1, "height": 2, "segments": 768,
            "origin": [3 * i, 0, 0]} for i in range(4)]
    boxes = [{"op": "box", "size": [4, 0.2, 3], "origin": [i * 5, 0, 0]} for i in range(32)]
    doc = Document()
    try:
        for _ in range(12):
            create(doc, seq)
            create(doc, boxes)
    finally:
        doc.close()


if __name__ == "__main__":
    main()
