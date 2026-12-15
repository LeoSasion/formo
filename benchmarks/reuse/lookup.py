# SPDX-License-Identifier: GPL-3.0-or-later
"""Real live-component searches, normalized by document order. No UI."""
from __future__ import annotations

import argparse
from pathlib import Path
import json

from live_cases import load_adapter
from samples import sample


def profile_sample(case, run, verify, *, version, adapter):
    import cProfile
    import pstats

    if case.split(".")[-1] not in ("name", "family", "missing", "page", "repeat"):
        return verify(run(None))
    profile = cProfile.Profile()
    result = profile.runcall(run, None)
    values = verify(result)
    counts = dict.fromkeys(("_row", "_placement", "_prototype_id", "entity_display_state",
                            "_managed", "_shareable", "candidates", "objects"), 0)
    for (file, _, name), (_, calls, *_) in pstats.Stats(profile).stats.items():
        if name in counts and Path(file).name in {adapter, "scene.py"}:
            counts[name] += calls
    print(json.dumps(dict(version=version, case=case, calls=counts, values=values)))
    return values


def run(api, count, version, *, profile=False):
    from scripts.formo_workbench import Document
    from core import lazy_mesh

    doc = Document()
    try:
        groups = doc.scene.groups

        def run_steps(steps, action="query"):
            body = {"version": 1, "base": doc.revision, "action": action, "steps": steps}
            return api.execute(doc, body, allow_edit=action == "apply")

        for start in range(0, count, 250):
            ops = []
            for i in range(start, min(count, start + 250)):
                name = f"柱 {i}"
                if not i:
                    ops.extend([{"op": "cylinder", "name": name, "as": "root", "radius": .2,
                                 "height": 3, "segments": 768},
                                {"op": "make_component", "target": {"ref": "root"}}])
                else:
                    origin = [i % 25 * 4, i // 25 % 20 * 4, i // 500 * 3]
                    ops.append({"op": "instance", "name": name, "origin": origin,
                                "target": {"id": groups[0].uid} if start else {"ref": "root"}})
            result = run_steps(ops, "apply")
            assert result["ok"], result.get("error")
        model = tuple(groups)
        assert len(model) == count and all(g.mesh is model[0].mesh for g in model)
        plan = lazy_mesh.plan_of(model[0].mesh)
        revision = doc.revision
        ids = {g.uid: i for i, g in enumerate(model)}
        assert len(ids) == count

        def verify(result):
            assert result["ok"] and result["revision"] == revision and not result["events"]
            assert plan is not None and lazy_mesh.plan_of(model[0].mesh) is plan
            rows = result["results"]
            for row in rows:
                for obj in row.get("items", []):
                    i = ids[obj["id"]]
                    assert obj["prototype_id"] == model[0].uid
                    assert obj["translation"] == (i % 25 * 4, i // 25 % 20 * 4, i // 500 * 3)
                    assert obj["name"] in (model[i].name, "新名称")
            return stable(rows, ids)

        def case(key, steps, action="query"):
            if profile:
                return profile_sample(f"{count}.{key}", lambda _: run_steps(steps, action), verify,
                                      version=version, adapter=Path(api.__file__).name)
            data = sample(f"{count}.{key}", lambda _: run_steps(steps, action), verify, version=version)
            assert "error" not in data
            return data

        last = {"id": model[-1].uid}
        find = {"op": "find_objects", "filter": {"name": model[-1].name}, "limit": 1}
        family = {"op": "find_objects", "filter": {"instances_of": last}, "limit": 1, "offset": count - 1}
        keys = [{"op": "rename", "target": last, "name": "新名称"},
                {**find, "filter": {"name": "新名称", "editable": True}, "as": "changed"},
                {"op": "measure", "target": {"ref": "changed"}}]
        assert case("name", [find])["total"] == 1
        assert case("family", [family])["total"] == count
        assert case("combined", [{**find, "filter": {"instances_of": last, "name": model[-1].name,
                                                    "editable": True}}])["total"] == 1
        assert case("missing", [{**find, "filter": {"material": "未设置"}}])["total"] == 0
        assert case("page", [{**family, "limit": min(100, count), "offset": 0}])["total"] == count
        assert case("preview", keys, "preview")["total"] == 1
        assert case("repeat", [family, find] * 4)["total"] == 1
        assert tuple(groups) == model and doc.revision == revision
    finally:
        doc.close()


def stable(rows, ids):
    from hashlib import sha256

    def replace(item):
        if isinstance(item, dict):
            return {k: replace(v) for k, v in item.items()}
        if isinstance(item, (list, tuple)):
            return [replace(v) for v in item]
        return ids.get(item, item)

    values = json.dumps(replace(rows), sort_keys=True, allow_nan=False).encode()
    return {"total": next(row["total"] for row in reversed(rows) if "total" in row),
            "digest": sha256(values).hexdigest()}


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--adapter", type=Path)
    parser.add_argument("--label", default="current")
    parser.add_argument("--counts", type=int, nargs="+", default=[5000, 128, 3])
    parser.add_argument("--profile", action="store_true", help="Count calls separately from timing")
    args = parser.parse_args()
    for n in args.counts:
        run(load_adapter(args.adapter), n, args.label, profile=args.profile)
