# SPDX-License-Identifier: GPL-3.0-or-later
"""One face property edit in an explicit definition, confirmed and undone each time."""

import os
from collections import Counter
from pathlib import Path

from samples import sample
from scripts import workbench_model_api
from scripts.formo_workbench import Document
from agent import pipe, recipe, report
from sdk_attributes import setup


def exercise(label, call, faces, dense):
    steps, table = setup(faces, faces * 3 + 1)
    if not dense:
        table["edges"] = table["edges"][:1]
        table["faces"] = table["faces"][:1]
    revision = call(recipe())["revision"]
    made = call(recipe(steps, "apply", revision))
    assert made["ok"], made.get("error")
    ids = made["events"][0]["changes"]["created"]
    assert len(set(ids)) == len(ids) == 64
    head = made["revision"]
    target = {"id": ids[0]}
    graph = {"op": "read_meshes", "targets": [target, {"id": ids[-1]}], "with_attributes": True}

    def current():
        reply = call(recipe([graph], base=head))
        assert reply["ok"] and not reply["events"] and reply["revision"] == head
        return reply["results"][0]

    original = current()
    assert original["attributes"] == [table] and len(original["definitions"]) == 1
    handle = original["instances"][0]["handle"]
    index = faces - 1
    row = {"face": index, "layer": "Edges", "back_material": "Stone", "hidden": True}
    edit = {
        "op": "edit_topology",
        "target": target,
        "expected": handle,
        "scope": {"kind": "definition", "expected": 64},
        "edit": {"kind": "set_attributes", "attributes": {"faces": [row]}},
    }
    expected = dict(table, faces=[*table["faces"][:index], row])

    def verify(reply):
        nonlocal head
        assert reply["ok"] and len(reply["events"]) == 1, reply.get("error")
        (event,) = reply["events"]
        (result,) = reply["results"]
        head = reply["revision"]
        change = result["change"]
        assert list(change["input"]) == list(change["output"]) == [2 * faces + 2, 3 * faces + 1, faces]
        assert not change.get("relations") and change["before"] == handle["stamp"]
        assert result["handle"]["stamp"] == change["after"] != handle["stamp"]
        assert Counter(event["changes"]["updated"]) == Counter(ids)
        assert {"materials", "layers", "topology"} <= set(event["changes"]["topics"])
        edited = current()
        assert edited["definitions"] == original["definitions"] and edited["attributes"] == [expected]
        for now, old in zip(edited["instances"], original["instances"], strict=True):
            assert now["handle"] == dict(old["handle"], stamp=change["after"])
        restored = call(recipe(action="undo", base=head))
        assert restored["ok"] and restored["events"][0]["replay_of"] == head
        head = restored["revision"]
        assert current() == original
        return {
            "objects": len(ids),
            "faces": faces,
            "rows": sum(map(len, table.values())),
            "stamp": change["after"],
            "original": change["before"],
            "graph": change["graph"],
        }

    tag = f"{label}.{faces}." + ("dense" if dense else "sparse")
    stats = sample(tag, lambda body: call(body), verify, lambda: recipe([edit], "apply", head))
    assert stats["objects"] == 64


def main():
    expected = os.environ.get("FORMO_VERIFY_EDIT_HOST")
    if expected:
        assert Path(workbench_model_api.__file__).samefile(expected)
    for faces, dense in [(32, True), (512, True), (2048, False), (2048, True)]:
        with pipe(True) as (call, child):
            exercise("mcp", call, faces, dense)
            report(child, "native", f"{faces}.{'dense' if dense else 'sparse'}")
        doc = Document()
        try:

            def live(body):
                return workbench_model_api.execute(doc, body, allow_edit=True)

            exercise("workbench", live, faces, dense)
        finally:
            doc.close()


if __name__ == "__main__":
    main()
