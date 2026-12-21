# SPDX-License-Identifier: GPL-3.0-or-later
"""Repeated scoped queries of an FM definition owned only by nested placements."""

from hashlib import sha256
import json
from pathlib import Path
import sys

from agent import ENV, encode_sorted, pipe, recipe
from samples import process_memory, sample
from sdk_topology import panel


def prepare(folder, n):
    from core.group import Group
    from formats import igz
    from scripts.formo_workbench import Document
    from scripts.workbench_model_api import execute

    doc = Document()
    try:
        sheet, flips = panel(n)
        for index in flips:
            (ring,) = sheet["mesh"]["faces"][index]
            ring[1:] = reversed(ring[1:])
        ref = {"ref": "sheet"}
        steps = [
            {**sheet, "as": "sheet"},
            {"op": "make_component", "target": ref},
            {"op": "place_instances", "target": ref, "origins": [[20_000, 0, 0], [40_000, 0, 0]]},
        ]
        made = execute(doc, recipe(steps, "apply", doc.revision), allow_edit=True)
        assert made["ok"], made.get("error")
        a, b, c = doc.scene.groups
        tower, level = Group(name="Frame"), Group(name="Mirrored")
        level.adopt([b, c])
        tower.adopt([a, level])
        tower.component = level.component = False
        tower.xform.translate(10, 5, 0)
        level.xform.scale(-1, 1, 1)
        doc.scene.groups[:] = [tower]
        path = folder / f"panel-{n}.fm"
        igz.save_scene(doc.scene, path, fmt="json")
        targets = [
            {"root_id": tower.uid, "path": p} for p in [[a.uid], [level.uid, b.uid], [level.uid, c.uid]]
        ]
        (folder / f"panel-{n}.json").write_bytes(encode_sorted(targets))
        print(n, path.stat().st_size)
    finally:
        doc.close()


def request(targets, tag):
    if tag == "skin":
        return recipe([{"op": "inspect_skin", "targets": targets}]), "formo_model"
    if tag == "guest":
        return {"action": "query", "arguments": {"targets": targets}}, "formo.solid.inspect"
    rays = [
        {"origin": [x + sign * (250 * i + 50), 5063, 1000], "direction": [0, 0, -1]}
        for x, sign in ((10_000, 1), (-10_000, -1))
        for i in range(8)
    ]
    return recipe([{"op": "cast_rays", "targets": targets, "rays": rays}]), "formo_model"


def check(reply, tag, targets, n, revision, probes):
    assert reply["ok"] and reply["revision"] == revision and not reply["events"], reply.get("error")
    if tag == "guest":
        assert reply["plugin"]["source_revision"] == revision
        data = reply["plugin"]["data"]
    else:
        (data,) = reply["results"]
    if tag == "rays":
        assert len(data["items"]) == probes
        for i, hit in enumerate(data["items"]):
            assert hit["id"] == targets[(i // 8) % 2]["path"][-1]
            assert hit["face"] == i % 8 and hit["distance_m"] == 1
    else:
        (result,) = data["definitions"]
        assert result["faces"] == n * n and result["edges"] == 2 * n * (n + 1)
        assert len(result["boundary"]) == 4 * n
        assert not (result["non_manifold"] or result["same_direction"] or result["loose"])
        assert not result.get("duplicate_faces") and not result.get("internal_walls")
        for item, target in zip(data["instances"], targets, strict=True):
            assert item["definition"] == 0
            assert item["handle"]["path"] == [target["root_id"], *target["path"]]
    return sha256(encode_sorted(data)).hexdigest()


def exercise(folder, n, tag, count, probes=16):
    targets = json.loads((folder / f"panel-{n}.json").read_bytes())
    path = folder / f"panel-{n}.fm"
    body, tool = request(targets, tag)
    case = f"nested.{n}.{tag}.x{count}"
    if tag == "rays" and probes != 16:
        (step,) = body["steps"]
        step["rays"] = (step["rays"] * 2)[:probes]
        case += f".p{probes}"
    clients = []
    peaks = []

    def setup():
        ctx = pipe(True, document=path, extra_plugins=[ENV["FORMO_SOLIDS_WASM"]])
        call, proc = ctx.__enter__()
        clients.append((ctx, proc, call(recipe())["revision"]))
        return call

    def run(call):
        return [call(body, tool) for _ in range(count)]

    def verify(replies):
        ctx, proc, rev = clients[-1]
        try:
            ids = {check(r, tag, targets, n, rev, probes) for r in replies}
            assert len(replies) == count and len(ids) == 1
            peaks.append(process_memory(proc))
            return dict(digest=ids.pop(), queries=count, panels=n * n)
        finally:
            clients.pop()
            ctx.__exit__(None, None, None)

    try:
        result = sample(case, run, verify, setup)
        assert "error" not in result
        print(json.dumps({"peaks": peaks, "case_name": case}), flush=True)
        return result["digest"]
    finally:
        if clients:
            clients.pop()[0].__exit__(None, None, None)


if __name__ == "__main__":
    root = Path(sys.argv[1])
    sizes = (16, 32, 60)
    if sys.argv[2:] == ["prepare"]:
        root.mkdir(parents=True, exist_ok=False)
        for size in sizes:
            prepare(root, size)
    elif sys.argv[2:] == ["rays"]:
        for size in sizes:
            for probes, count in ((1, 32), (16, 4), (32, 4)):
                assert exercise(root, size, "rays", 1, probes) == exercise(
                    root, size, "rays", count, probes
                )
    else:
        for size in sizes:
            for mode in ("skin", "rays", "guest"):
                assert exercise(root, size, mode, 1) == exercise(root, size, mode, 4)
