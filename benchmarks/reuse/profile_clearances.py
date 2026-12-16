# SPDX-License-Identifier: GPL-3.0-or-later
"""Separate diagnostic, untimed. Inspect the workbench boundary without replacing callbacks."""
from collections import Counter
import json
import sys

from agent import recipe
from instances import digest
from scripts import workbench_model_api as api
from scripts.formo_workbench import Document


def profile(columns):
    doc = Document()
    try:
        made = api.execute(doc, recipe([
            {"op": "box", "size": [1000] * 3, "origin": [-2000, 0, 0], "as": "first"},
            {"op": "make_component", "target": {"ref": "first"}},
            {"op": "place_instances", "target": {"ref": "first"}, "grid": {
                "origin": [0, 0, 0], "counts": [columns, 8, 1], "spacing": [1500, 1500, 0]}}
        ], "apply", doc.revision), allow_edit=True)
        ids = made["events"][0]["changes"]["created"]
        targets = {"filter": {"instances_of": {"id": ids[0]}, "origin": {
            "min": [0, 0, 0], "max": [10500, 10500, 0]}}, "expected": 64}
        request = recipe([{"op": "check_clearances", "targets": targets, "max_gap": 500,
                           "offset": 0, "limit": 100}], base=doc.revision)
        calls = Counter()
        codes = {getattr(api._LiveScene, key).__code__: key for key in
                 ["group_count", "object", "objects", "candidates", "surface", "_row", "_prototype_id"]}
        codes[api._placement.__code__] = "_placement"

        def record(frame, event, arg):
            if event == "call" and frame.f_code in codes:
                calls[codes[frame.f_code]] += 1

        previous = sys.getprofile()
        try:
            sys.setprofile(record)
            reply = api.execute(doc, request, allow_edit=False)
        finally:
            sys.setprofile(previous)
        assert reply["ok"] and not reply["events"] and reply["revision"] == made["revision"]
        row, = reply["results"]
        assert row["total"] == 112 and len(row["items"]) == 100
        print(json.dumps({"groups": len(ids), "calls": dict(calls), "digest": digest(row, ids)}))
    finally:
        doc.close()


if __name__ == "__main__":
    profile(8)
    profile(16)
