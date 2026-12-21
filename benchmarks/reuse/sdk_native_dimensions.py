# SPDX-License-Identifier: GPL-3.0-or-later
"""Whole native transactions on the same measured FM documents as the live suite."""

import json
import os
from itertools import count
from pathlib import Path
import subprocess

from agent import CLI, ENV, encode, pipe, recipe, report
from samples import sample
from sdk_dimension_anchors import check, setup

from core.scene import Scene
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_component_height import resize
from tests.test_formo_model_component_topology import change, definition
from tests.test_formo_model_edit_topology import graph, split


def prepare(root, size, labels):
    path = root / f"{size}.{labels}.fm"
    if not path.exists():
        doc = Document()
        try:
            setup(doc, size, labels)
            igz.save_scene(doc.scene, path, fmt="json")
        finally:
            doc.close()
    doc = Document(path)
    try:
        check(doc.scene, size, labels, 2, 8)
        first = {"id": doc.scene.groups[0].uid}
        last = {"id": doc.scene.groups[-1].uid}
        handle, _ = graph(doc, first)
        cut = change(first, split(0), handle, definition(size))
        query = recipe([{"op": "measure", "target": target} for target in (first, last)])
        return path, query, resize(first, size), cut
    finally:
        doc.close()


def exercise(root, outputs, size, labels):
    path, query, height, cut = prepare(root, size, labels)
    profile = f"native.{size}.{labels}"
    source = path.read_bytes()

    def checked(state, z, n):
        assert state["ok"] and not state["events"]
        first, last = [item["geometry"] for item in state["results"]]
        for item in (first, last):
            assert item["vertices"] == n and item["bounds"][1][2] == z
        assert first["bounds"][0][0] == 0 and last["bounds"][0][0] == 2 * (size - 1)
        return {"placements": size, "dimensions": labels, "vertices": n, "height_m": z}

    with pipe(False, document=path) as (call, child):
        state = call(query)
        checked(state, 2, 8)

        def apply(step, revision):
            return call(recipe([step], "apply", revision))

        def replay(action, revision):
            reply = call(recipe(action=action, base=revision))
            assert reply["ok"] and len(reply["events"]) == 1
            return reply

        def fresh():
            nonlocal state
            if state.get("events"):
                state = replay("undo", state["revision"])
            current = call(query)
            checked(current, 2, 8)
            return current["revision"]

        for case, step, z, n in [("height", height, 3.25, 8), ("split", cut, 2, 9)]:

            def verify(reply):
                nonlocal state
                assert reply["ok"] and len(reply["events"]) == 1, reply.get("error")
                assert len(reply["events"][0]["changes"]["updated"]) == size
                state = reply
                return checked(call(query), z, n)

            assert "error" not in sample(f"{profile}.{case}", lambda rev: apply(step, rev), verify, fresh)

        def cycle(_):
            return replay("redo", replay("undo", state["revision"])["revision"])

        assert "error" not in sample(f"{profile}.undo_redo", cycle, verify)
        report(child, "native", profile)

    def run(args, data):
        result = subprocess.run(
            [CLI, "run", *args], env=ENV, input=encode(data), capture_output=True, timeout=60, check=True
        )
        return json.loads(result.stdout)

    def roundtrip(out):
        result = run(["--open", path, "--output", out], recipe([cut], "apply"))
        return result, run(["--open", out], query), out

    def verify_file(result):
        made, again, out = result
        assert made["ok"] and len(made["events"]) == 1
        summary = checked(again, 2, 9)
        back = Scene()
        igz.load_into(back, out)
        assert check(back, size, labels, 2, 9) == summary
        return summary

    files = (outputs / f"{profile}.{trial}.fm" for trial in count())
    assert "error" not in sample(f"{profile}.split_save_open", roundtrip, verify_file, files.__next__)
    assert source == path.read_bytes()


if __name__ == "__main__":
    root = Path(os.environ["FORMO_ANCHOR_FIXTURES"])
    outputs = root / os.environ["FORMO_ANCHOR_RUN"]
    outputs.mkdir(parents=True, exist_ok=False)
    for size, labels in [(32, 2), (5000, 128)]:
        exercise(root, outputs, size, 0)
        if os.environ.get("FORMO_UNMEASURED_ONLY") != "1":
            exercise(root, outputs, size, labels)
