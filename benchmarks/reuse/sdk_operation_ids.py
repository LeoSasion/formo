# SPDX-License-Identifier: GPL-3.0-or-later
"""Measure complete writes and recovery from a lost reply, separately."""

import os
from itertools import count
from pathlib import Path

from samples import sample
from scripts import workbench_model_api
from scripts.formo_workbench import Document
from agent import DIMS, GUEST, MODEL, normalize, pipe, recipe, report, walls

KEYS = os.environ.get("FORMO_NO_RETRY_IDS") != "1"


def exercise(label, call, guest=False):
    sequence = count(1)
    head = call(recipe())
    assert head["ok"]
    current = head["revision"]
    for n in [1] if guest else [1, 32]:
        tag = f"{label}.walls.{n}"
        steps = walls(n)
        command = GUEST if guest else MODEL

        def prepare(keyed=False):
            if guest:
                body = {"action": "apply", "arguments": DIMS, "base": current}
            else:
                body = recipe(steps, "apply", current)
            if keyed:
                body["operation_id"] = f"{next(sequence):032x}"
            return body

        def invoke(body):
            return call(body, command)

        def verify(result):
            nonlocal current
            record = normalize(result)
            assert record["objects"] == n and len(result["events"]) == 1
            ids = result["events"][0]["changes"]["created"]
            revision = result["revision"]
            assert revision != current and result["events"][0]["revision"] == revision
            undo = call(recipe(action="undo", base=revision))
            assert undo["ok"] and undo["events"][0]["replay_of"] == revision
            assert set(undo["events"][0]["changes"]["removed"]) == set(ids)
            current = undo["revision"]
            return record

        plain = sample(tag + ".plain", invoke, verify, prepare)
        assert plain["objects"] == n
        if KEYS:
            assert sample(tag + ".keyed", invoke, verify, lambda: prepare(True)) == plain
            request = prepare(True)
            made = invoke(request)
            assert normalize(made) == plain

            def recovery(result):
                assert not result["ok"] and result["error"]["code"] == "operation_used"
                assert result["operation_revision"] == result["revision"] == made["revision"]
                assert result["results"] == result["events"] == [] and "plugin" not in result
                return {"code": "operation_used", "additional_commits": 0}

            retry = sample(tag + ".retry", invoke, recovery, lambda: request)
            assert retry["code"] == "operation_used"
            page = call(recipe([{"op": "changes_since", "since": current}]))
            assert page["ok"] and page["results"][0]["items"] == made["events"]
            assert verify(made) == plain
    assert call(recipe([{"op": "list"}]))["results"][0]["total"] == 0


def main():
    expected = os.environ.get("FORMO_VERIFY_RETRY_HOST")
    if expected:
        assert Path(workbench_model_api.__file__).samefile(expected)
    for rpc, guest, label in [(False, False, "stdio"), (True, False, "mcp"), (True, True, "wall.wasm")]:
        with pipe(rpc) as (call, child):
            exercise(label, call, guest)
            report(child, "native", label)
    doc = Document()
    try:

        def live(body, command=MODEL):
            assert command == MODEL
            return workbench_model_api.execute(doc, body, allow_edit=True)

        exercise("workbench", live)
        assert not doc.scene.groups and not doc.history.undo_stack
    finally:
        doc.close()


if __name__ == "__main__":
    main()
