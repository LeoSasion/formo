# SPDX-License-Identifier: GPL-3.0-or-later
"""One bounded image of the same workbench assembly in every modeling session."""
from base64 import b64decode
from hashlib import sha256
import json
import os
from pathlib import Path
from time import monotonic

from agent import encode, encode_sorted, recipe, report, routes
from assembly_totals import oracle
from hierarchy import model
from samples import sample


def run(path):
    from PySide6.QtGui import QImage

    model(path)
    uid, title, ids, full, layer = oracle(path)
    data = path.read_bytes()
    print(json.dumps({"file_bytes": len(data), "sha256": sha256(data).hexdigest(),
                      "members": sha256(encode_sorted(ids)).hexdigest()}), flush=True)
    root = {"id": uid}
    floor = {"root_id": uid, "path": ids[0]["path"][:1]}
    params = {"view": "iso", "size": 256}
    checks = [({"op": "summarize_assembly", "target": target}, n, bounds)
              for target, n, bounds in [(root, 5000, full), (floor, 100, layer)]]
    cases = {"floor": (floor, 100), "tower": (root, 5000)}

    def exercise(name, call, guest=False, report_child=None, refresh=None):
        rev = call(recipe())["revision"]
        for step, n, bounds in checks:
            value, = call(recipe([step], base=rev))["results"]
            assert value["placements"] == value["solids"] == n and value["sources"] == 1
            assert json.loads(encode(value["geometry"])) == {
                "vertices": 8*n, "edges": 12*n, "faces": 6*n, "bounds": bounds}
        tick = 0.

        def begin():
            nonlocal tick
            if refresh and monotonic() - tick > 1:
                refresh()
                tick = monotonic()
            return rev

        for label, (target, count) in cases.items():
            args = {"assembly": target, **params}
            step = {"op": "render_assembly", "target": target, **params}
            key = target["id"] if "id" in target else target["path"][-1]

            def verify(reply):
                assert reply["ok"], (name, label, reply.get("error"))
                assert reply["revision"] == rev and not reply["events"]
                single, = json.loads(encode(reply["results"]))
                raw = b64decode(single.pop("png_base64"), validate=True)
                assert single == {"kind": "render_selection", "ids": [key], **params}
                image = QImage.fromData(raw)
                assert not image.isNull() and image.height() == image.width() == 256
                assert len({image.pixel(x, y) for x in range(0, 256, 4) for y in range(0, 256, 4)}) > 2
                return {"count": count, "bytes": len(raw), "image": sha256(raw).hexdigest(),
                        "digest": sha256(encode_sorted(single) + raw).hexdigest()}

            direct = sample(name + "." + label, lambda base: call(recipe([step], base=base)), verify, begin)
            assert "digest" in direct
            if label == "tower":
                tower_result = direct
            if guest:
                plugin = sample(name + ".plugin-" + label,
                                lambda base: call({"action": "query", "arguments": args, "base": base},
                                                  "formo.inspect.preview"), verify, begin)
                assert direct == plugin

        def paired(reply):
            assert reply["ok"] and reply["revision"] == rev and not reply["events"]
            totals, image = reply["results"]
            assert totals["geometry"]["faces"] == 30000 and totals["placements"] == 5000
            row = json.loads(encode(image))
            raw = b64decode(row.pop("png_base64"), validate=True)
            assert sha256(encode_sorted(row) + raw).hexdigest() == tower_result["digest"]
            return {"count": 5000, "digest": sha256(encode_sorted([totals, tower_result])).hexdigest()}

        pair = [checks[0][0], {"op": "render_assembly", "target": root, **params}]
        both = sample(name + ".pair", lambda base: call(recipe(pair, base=base)), paired, begin)
        assert "digest" in both

        def failed(reply):
            assert not reply["ok"] and not reply["events"] and not reply["results"] and reply["revision"] == rev
            error = reply["error"]
            assert (error["code"], error["step"]) == ("limit", 2), error
            item = call(recipe([{"op": "get", "target": root}], base=rev))["results"][0]["object"]
            assert item["name"] == title
            return {"count": 0, "digest": sha256(encode_sorted(error)).hexdigest()}

        view = {"op": "render_assembly", "target": floor, **params}
        steps = [{"op": "rename", "target": root, "name": "Pending"}, view, view]
        abort = sample(name + ".abort", lambda base: call(recipe(steps, "apply", base)), failed, begin)
        assert "digest" in abort
        if report_child:
            report(report_child, "native", name)

    routes(exercise, heartbeat=True, document=path, extra_plugins=(os.environ["FORMO_INSPECTOR_WASM"],))


def check_walk(path):
    import cProfile
    from scripts.formo_workbench import Document
    from scripts.workbench_model_api import execute, _LiveScene

    doc = Document(path)
    try:
        root, = doc.scene.groups
        target = {"id": root.uid}
        measure = {"op": "summarize_assembly", "target": target}
        render = {"op": "render_assembly", "target": target, "size": 256, "view": "iso"}
        turn = {"op": "rotate", "target": target, "axis": "x", "degrees": 90}
        for steps in ([measure, render], [measure, turn, render]):
            probe = cProfile.Profile()
            probe.enable()
            result = execute(doc, recipe(steps, "preview", doc.revision), allow_edit=False)
            probe.disable()
            assert result["ok"] and not result["events"]
            count = sum(r.callcount for r in probe.getstats() if r.code == _LiveScene.assembly_mesh.__code__)
            frame = result["results"][-1]["png_base64"]
            print(json.dumps({"steps": len(steps), "reads": count,
                              "image": sha256(b64decode(frame)).hexdigest()}))
    finally:
        doc.close()


if __name__ == "__main__":
    import argparse
    parser = argparse.ArgumentParser()
    parser.add_argument("--check-walk", action="store_true")
    main = check_walk if parser.parse_args().check_walk else run
    main(Path(os.environ["FORMO_HIERARCHY_FILE"]))
