# SPDX-License-Identifier: GPL-3.0-or-later
"""Measure one complete fill, extrusion, measurement and solid diagnostic."""

import json
import os
from pathlib import Path
import subprocess
from itertools import count

from samples import sample

# Select the intended workbench before importing the reusable CLI harness.
from core.scene import Scene
from formats import igz
from scripts import workbench_model_api
from scripts.formo_workbench import Document
from tests.test_formo_model_api import _openings, apply
from tests.test_formo_model_dimension_profiles import check_boundary, measure_boundary
from tests.test_formo_model_fill import FRAME, raise_group, shuffled

from agent import CLI, ENV, encode, pipe, recipe, report


def inputs(root, large):
    seed = shuffled(_openings(8, 4)[0], 98) if large else FRAME
    count = len(seed["edges"])
    files = [root / f"{count}.{labels}.fm" for labels in (0, count)]
    if not any(p.exists() for p in files):
        doc = Document()
        try:
            assert apply(doc, [seed])["ok"]
            igz.save_scene(doc.scene, files[0], fmt="json")
            measure_boundary(doc.scene, doc.scene.groups[0])
            igz.save_scene(doc.scene, files[1], fmt="json")
        finally:
            doc.close()
    assert all(p.is_file() for p in files)
    return files, count, 37 if large else 5


def run_trial(path, out, n, volume):
    original = path.read_bytes()
    scene = json.loads(original)["scene"]
    target = {"id": scene["groups"][0]["uid"]}
    expected = [
        [(tuple(d["anchors"][key]["local"]), tuple(d[key])) for key in ("a", "b")]
        for d in scene.get("dimensions", [])
    ]
    labels = len(expected)
    steps = raise_group(target)
    tag = f"slab.{n}.{labels}"
    summary = {"vertices": n * 2, "dimensions": labels, "volume_m3": volume}

    def geometry(reply):
        assert reply["ok"], reply.get("error")
        measure, inspect = reply["results"][-2:]
        assert measure["geometry"]["vertices"] == 2 * n
        assert abs(inspect["topology"]["volume_m3"] - volume) < 1e-8
        if len(reply["results"]) == 4:
            assert len(reply["events"]) == 1
            assert reply["events"][0]["changes"]["updated"] == [target["id"]]
        return summary

    def check(scene):
        assert len(scene.groups) == 1 and len(scene.groups[0].mesh.vertices) == 2 * n
        assert len(scene.groups[0].mesh.faces[0].hole_loops) == (32 if n == 132 else 1)
        check_boundary(scene, expected)
        return summary

    doc = Document(path)
    try:
        depth = len(doc.history.undo_stack)

        def restore():
            if len(doc.history.undo_stack) > depth:
                assert apply(doc, [], action="undo")["ok"]
            assert len(doc.history.undo_stack) == depth
            check_boundary(doc.scene, expected)

        def checked(reply):
            geometry(reply)
            assert len(doc.history.undo_stack) == depth + 1
            return check(doc.scene)

        assert sample(tag + ".workbench", lambda _: apply(doc, steps), checked, restore) == summary
    finally:
        doc.close()

    with pipe(False, document=path) as (call, child):
        state = call(recipe())

        def fresh():
            nonlocal state
            if state.get("events"):
                state = call(recipe(action="undo", base=state["revision"]))
                assert state["ok"] and len(state["events"]) == 1
            return state["revision"]

        def verify(reply):
            nonlocal state
            state = reply
            return geometry(reply)

        def replay(_):
            undo = call(recipe(action="undo", base=state["revision"]))
            assert undo["ok"] and len(undo["events"]) == 1
            return call(recipe(action="redo", base=undo["revision"]))

        def restored(reply):
            nonlocal state
            state = reply
            assert reply["ok"] and len(reply["events"]) == 1
            return geometry(call(recipe(steps[-2:])))

        assert (
            sample(tag + ".native", lambda rev: call(recipe(steps, "apply", rev)), verify, fresh)
            == summary
        )
        assert sample(tag + ".undo_redo", replay, restored) == summary
        report(child, "native", tag)

    def cli(args, data):
        return json.loads(
            subprocess.run(
                [CLI, "run", *args],
                env=ENV,
                input=encode(data),
                capture_output=True,
                timeout=60,
                check=True,
            ).stdout
        )

    def cycle(dst):
        edited = cli(["--open", path, "--output", dst], recipe(steps, "apply"))
        return edited, cli(["--open", dst], recipe(steps[-2:])), dst

    def file_check(row):
        edit, read, saved = row
        geometry(edit)
        geometry(read)
        scene = Scene()
        igz.load_into(scene, saved)
        return check(scene)

    files = (out / f"{tag}.{num}.fm" for num in count())
    assert sample(tag + ".save_open", cycle, file_check, files.__next__) == summary
    assert path.read_bytes() == original


if __name__ == "__main__":
    if wanted := os.environ.get("FORMO_VERIFY_PROFILE_HOST"):
        assert os.path.samefile(wanted, workbench_model_api.__file__)
    root = Path(os.environ["FORMO_ANCHOR_FIXTURES"])
    out = root / os.environ["FORMO_ANCHOR_RUN"]
    out.mkdir(parents=True, exist_ok=False)
    for many in (False, True):
        paths, n, volume = inputs(root, many)
        run_trial(paths[0], out, n, volume)
        if os.environ.get("FORMO_UNMEASURED_ONLY") != "1":
            run_trial(paths[1], out, n, volume)
