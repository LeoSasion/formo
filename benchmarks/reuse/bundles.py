# SPDX-License-Identifier: GPL-3.0-or-later
"""A project library of 95 reusable level profiles and one shared schedule."""
import base64
import io
import json
import os
from time import monotonic
import zipfile

from agent import encode, recipe, report, routes
from instances import digest
from samples import sample

OWNER = "formo.levels"
ROOT = {"type_key": OWNER + ":schedule", "resource_id": "标准层", "version": "1"}
LIST = {"op": "list_resources", "plugin": OWNER, "limit": 100}
EXPORT = {"op": "export_resource_bundle", "plugin": OWNER, "root": ROOT}


def fixture():
    rows = []
    blob = io.BytesIO()
    with zipfile.ZipFile(blob, "w") as z:
        def add(path, data):
            z.writestr(zipfile.ZipInfo(path), data, compress_type=zipfile.ZIP_DEFLATED)

        for i in range(96):
            root = i == 95
            pts = [[0, 0], [1200 + i, 0], [1200 + i, 2100], [0, 2100]]
            data = encode({"height_mm": 3200} if root else {"vertices_mm": pts, "name": f"窗框{i:02d}"})
            ref = ROOT if root else {"type_key": OWNER + ":profile", "resource_id": f"P{i:02d}", "version": "1"}
            deps = [row["ref"] for row in rows] if root else []
            path = f"resources/{i:04d}.bin"
            rows.append({"ref": ref, "payload": path, "dependencies": deps})
            add(path, data)
        add("manifest.json", encode({"format": "formo-resource-bundle", "format_version": 1,
                                     "root": ROOT, "entries": rows}))
    return base64.b64encode(blob.getvalue()).decode(), [row["ref"] for row in rows]


def exercise(name, call, guest=False, report_child=None, refresh=None):
    data, refs = fixture()
    install = {"op": "import_resource_bundle", "plugin": OWNER, "data_base64": data}
    check = {"op": "inspect_resource_bundle", "data_base64": data}
    args = {"data_base64": data}
    rev = call(recipe())["revision"]
    tick = 0.

    def begin():
        nonlocal tick
        if refresh and monotonic() - tick > 1:
            refresh()
            tick = monotonic()
        return rev

    def trial(label, action, steps, verify, tool=None, arguments=None):
        result = sample(name + "." + label, lambda base: call(recipe(steps, action, base)), verify, begin)
        assert "digest" in result
        if tool and guest:
            plugin = sample(name + ".plugin-" + label, lambda base: call(
                {"action": action, "arguments": arguments, "base": base}, tool), verify, begin)
            assert plugin == result

    def assert_empty():
        rows, groups = call(recipe([LIST, {"op": "list"}]))["results"]
        assert rows["total"] == groups["total"] == 0

    metadata = call(recipe([check]))["results"][0]
    assert metadata["external"] == [] and [x["ref"] for x in metadata["items"]] == refs
    assert all(row["bytes"] > 0 and "data_base64" not in row for row in metadata["items"])
    assert metadata["items"][-1]["dependencies"] == refs[:-1]

    def result(reply):
        return {"resources": 96, "digest": digest(reply["results"], []), "archive_chars": len(data)}

    def inspected(reply):
        assert reply["ok"] and reply["revision"] == rev and not reply["events"]
        assert reply["results"] == [metadata]
        return result(reply)

    trial("inspect", "query", [check], inspected, "formo.inspect.bundle", args)
    preview = call(recipe([install, LIST], "preview", rev))
    assert preview["ok"] and preview["revision"] == rev and not preview["events"]
    assert preview["results"][1]["items"] == metadata["items"]
    assert_empty()

    def verified(reply):
        nonlocal rev
        assert reply["ok"] and len(reply["events"]) == 1 and reply["revision"] != rev
        changes = reply["events"][0]["changes"]
        assert changes["resource_libraries"] == [OWNER] and "document_data" not in changes
        assert reply["results"] == preview["results"][:1] and reply["results"][0]["imported"] == refs
        assert call(recipe([LIST]))["results"] == preview["results"][1:]
        assert call(recipe([install], "apply", rev))["error"]["code"] == "conflict"
        before = call(recipe(action="undo", base=reply["revision"]))
        assert before["ok"] and before["events"][0]["changes"] == changes
        assert_empty()
        restored = call(recipe(action="redo", base=before["revision"]))
        assert restored["ok"] and restored["events"][0]["changes"] == changes
        assert call(recipe([LIST]))["results"] == preview["results"][1:]
        reset = call(recipe(action="undo", base=restored["revision"]))
        assert reset["ok"]
        rev = reset["revision"]
        assert_empty()
        return result(reply)

    trial("import", "apply", [install], verified, OWNER + ".import_bundle", args)

    def aborted(reply):
        assert not reply["ok"] and not reply["results"] and not reply["events"] and reply["revision"] == rev
        error = reply["error"]
        assert error["step"] == 2 and error["code"] == "resource_missing"
        assert_empty()
        return {"resources": 0, "digest": digest(error, [])}

    trial("abort", "apply", [install, {"op": "box", "size": [1000] * 3},
                            dict(EXPORT, root=dict(ROOT, resource_id="missing"))], aborted)
    commit = call(recipe([install], "apply", rev))
    assert commit["ok"]
    rev = commit["revision"]

    def skipped(reply):
        assert reply["ok"] and reply["revision"] == rev and not reply["events"]
        row, = reply["results"]
        assert row["imported"] == [] and row["skipped"] == refs
        return result(reply)

    trial("skip", "apply", [install], skipped)
    archive = call(recipe([EXPORT]))["results"][0]
    assert archive["entries"] == 96 and archive["root"] == ROOT
    with zipfile.ZipFile(io.BytesIO(base64.b64decode(data))) as source, zipfile.ZipFile(
            io.BytesIO(base64.b64decode(archive["data_base64"]))) as target:
        assert source.namelist() == target.namelist()
        for path in source.namelist():
            if path == "manifest.json":
                assert json.loads(source.read(path)) == json.loads(target.read(path))
            else:
                assert source.read(path) == target.read(path)

    def exported(reply):
        assert reply["ok"] and reply["revision"] == rev and not reply["events"]
        assert reply["results"] == [archive]
        return result(reply)

    trial("export", "query", [EXPORT], exported, OWNER + ".export_bundle", {"root": ROOT})
    assert call(recipe(action="undo", base=rev))["ok"]
    assert_empty()
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, extra_plugins=[os.environ["FORMO_INSPECTOR_WASM"], os.environ["FORMO_LEVELS_WASM"]],
           heartbeat=True)
