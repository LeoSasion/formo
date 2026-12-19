# SPDX-License-Identifier: GPL-3.0-or-later
"""Cost of one full live make_unique command, excluding setup, verification and undo."""
from __future__ import annotations

import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path

from live_cases import load_adapter, ROOT
from samples import sample


def run(adapter, version, segments, *, eager=False, first=False):
    from core import lazy_mesh
    from scripts.formo_workbench import Document

    doc = Document()
    try:
        def call(steps, action="apply"):
            return adapter.execute(doc, dict(version=1, unit="mm", action=action, steps=steps,
                                             base=doc.revision), allow_edit=True)

        recipe = json.loads((ROOT / "examples/model/shared-columns.json").read_text(encoding="utf8"))
        recipe["steps"][0]["segments"] = segments
        assert call(recipe["steps"])["ok"]
        a, b, c = doc.scene.groups
        group = a if first else b
        old = a.mesh
        if eager:
            assert len(old.faces) == segments + 2
        plan = lazy_mesh.plan_of(old)
        if plan is None:
            old.edges[0].material = {"mat": "砖红", "test": [0]}
            old.faces[0].attrs["test"] = [0]
        step = {"op": "make_unique", "target": {"id": group.uid}}
        target = f"cylinder{segments}." + ("first" if first else "sibling") + (".eager" if eager else "")

        def verify(reply):
            assert reply["ok"] and reply["revision"] == doc.revision
            changes = reply["events"][0]["changes"]
            assert len(changes["updated"]) == (3 if first else 1)
            assert reply["results"][0]["object"]["prototype_id"] == group.uid
            mesh = group.mesh
            assert mesh is not old and c.mesh is old and b.material["mat"] == "砖红"
            assert lazy_mesh.plan_of(old) is plan
            if plan is not None:
                assert lazy_mesh.plan_of(mesh) is not plan and lazy_mesh.plan_of(mesh).nfaces == segments + 2
            else:
                mesh.edges[0].material["test"].append(1)
                mesh.faces[0].attrs["test"].append(1)
                assert old.edges[0].material["test"] == old.faces[0].attrs["test"] == [0]
            assert len(mesh.faces) == segments + 2 and len(mesh.edges) == 3 * segments
            assert sum(e.soft for e in mesh.edges) == segments and all(len(e.faces) == 2 for e in mesh.edges)
            assert sorted(Counter(e.curve for e in mesh.edges if e.curve is not None).values()) == [segments] * 2
            vi = {v: i for i, v in enumerate(mesh.vertices)}
            fi = {f: i for i, f in enumerate(mesh.faces)}
            rows = [[v.position.toTuple() for v in mesh.vertices],
                    [[vi[e.v0], vi[e.v1], e.soft, e.hidden, e.layer, [fi[f] for f in e.faces]] for e in mesh.edges],
                    [[vi[v] for v in f.loop] for f in mesh.faces]]
            value = {"digest": sha256(json.dumps(rows, allow_nan=False).encode()).hexdigest(),
                     "faces": len(mesh.faces), "deferred": plan is not None}
            assert call([], "undo")["ok"] and a.mesh is b.mesh is c.mesh is old
            return value

        assert "digest" in sample(target, lambda _: call([step]), verify, version=version)
    finally:
        doc.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--adapter", type=Path)
    parser.add_argument("--label", required=True)
    args = parser.parse_args()
    api = load_adapter(args.adapter)
    for n in (96, 16, 248, 768):
        run(api, args.label, n)
        run(api, args.label, n, first=True)
    run(api, args.label, 768, eager=True)
