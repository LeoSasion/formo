# SPDX-License-Identifier: GPL-3.0-or-later
"""Timed workbench requests, with independently checked mesh identities."""

import os
from pathlib import Path

import formo_core
from core import lazy_mesh
from samples import sample
from scripts import workbench_model_api as model
from scripts.formo_workbench import Document


def request(action, steps, base):
    return {"version": 1, "unit": "mm", "action": action, "steps": steps, "base": base}


def measure(shape, segments, live):
    doc = Document()
    try:
        create = (
            {"op": "box", "size": [2000, 1000, 2500]}
            if shape == "box"
            else {"op": "cylinder", "radius": 800, "height": 2500, "segments": segments}
        )
        made = model.execute(doc, request("apply", [create], doc.revision), allow_edit=True)
        assert made["ok"]
        (group,) = doc.scene.groups
        if live:
            assert len(group.mesh.faces) == segments + 2
        assert (lazy_mesh.plan_of(group.mesh) is None) == live
        initial = doc.revision, doc.history.state
        targets = [{"id": group.uid}]

        def work(body):
            return model.execute(doc, body, allow_edit=False)

        def read(ops):
            return work(request("query", ops, doc.revision))

        (graph,) = read([{"op": "read_meshes", "targets": targets}])["results"]
        handle = graph["instances"][0]["handle"]
        ray = {"origin": [100, 100, 3000], "direction": [0, 0, -1]}
        plain = {"op": "cast_rays", "targets": targets, "rays": [ray]}
        first = dict(plain, with_handles=True)
        complete = dict(first, op="trace_rays")
        near = {
            "op": "nearest_surfaces",
            "targets": targets,
            "points": [ray["origin"]],
            "with_handles": True,
        }
        prefix = f"scoped.{shape}.{segments}." + ("live" if live else "deferred")

        for label, steps in [
            ("plain", [plain]),
            ("first", [first]),
            ("mixed", [first, complete, near, first]),
        ]:
            body = request("query", steps, doc.revision)

            def verify(reply, steps=steps):
                assert (
                    reply["ok"] and not reply["events"] and initial == (doc.revision, doc.history.state)
                )
                assert (lazy_mesh.plan_of(group.mesh) is None) == live
                hits = []
                for step, report in zip(steps, reply["results"], strict=True):
                    observed = step.get("with_handles", False)
                    if observed:
                        assert report["targets"] == [handle]
                    else:
                        assert "targets" not in report
                    (item,) = report["items"]
                    if step["op"] == "trace_rays":
                        assert item["total"] == 2
                        item = item["hits"][0]
                    elif step["op"] == "nearest_surfaces":
                        item = item["hit"]
                    else:
                        assert item["id"] == group.uid
                    assert not observed or item["target"] == 0
                    assert abs(item["distance_m"] - 0.5) < 1e-9
                    hits.append([item["face"], item["distance_m"], item["normal"]])
                return {"hits": hits, "checked": len(steps) if steps[0].get("with_handles") else 0}

            assert "error" not in sample(prefix + "." + label, work, verify, lambda body=body: body)
    finally:
        doc.close()


if __name__ == "__main__":
    if "FORMO_QUERY_ROOT" in os.environ:
        assert Path(model.__file__).parents[1].samefile(os.environ["FORMO_QUERY_ROOT"])
        assert Path(formo_core.__file__).parents[1].samefile(os.environ["FORMO_QUERY_BINDING"])
    measure("box", 4, True)
    measure("cylinder", 64, True)
    for live in (False, True):
        measure("cylinder", 768, live)
