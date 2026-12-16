# SPDX-License-Identifier: GPL-3.0-or-later
"""Portable .iglib v1 data through one model transaction and the real WASM guests."""
import base64
from copy import deepcopy
from io import BytesIO
import json
from pathlib import Path
import subprocess
import zipfile

import pytest

from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import WALL, apply, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_data import GET, KEY, PLUGIN, guest, put
from tests.test_formo_model_events import poll
from tests.test_formo_wasm_plugins import modules
from tests.test_resource_bundle import (
    ResourceRef, _empty_target_registry, _source_registry, export_bundle, import_bundle, read_manifest,
)

SLOT = KEY + ":resources"
ROOT = {"type_key": PLUGIN + ":level", "resource_id": "标准层"}
MAT = {"type_key": PLUGIN + ":material", "resource_id": "青砖", "version": "1"}
PROFILE = {"type_key": PLUGIN + ":profile", "resource_id": "窗框", "version": "2"}
OPTION = {"type_key": PLUGIN + ":style", "resource_id": "夜景", "optional": True}
LIST = {"op": "list_resources", "plugin": PLUGIN}
EXPORT = {"op": "export_resource_bundle", "plugin": PLUGIN, "root": ROOT}
EXAMPLE = Path(__file__).resolve().parents[1] / "examples/model/level-bundle.json"


def b64(data):
    return base64.b64encode(data).decode("ascii")


def un64(data):
    return base64.b64decode(data, validate=True)


def item(ref, data, *dependencies):
    return {"ref": ref, "dependencies": list(dependencies), "data_base64": b64(data)}


def store(*items, conflict="error", plugin=PLUGIN):
    return {"op": "put_resources", "items": list(items), "plugin": plugin, "conflict": conflict}


def inspect(data):
    return {"op": "inspect_resource_bundle", "data_base64": data}


def install(data, plugin=PLUGIN, conflict="error"):
    return {"op": "import_resource_bundle", "plugin": plugin, "data_base64": data, "conflict": conflict}


def query(doc, *steps):
    answer = apply(doc, steps, action="query", access=False)
    assert answer["ok"], answer.get("error")
    return json.loads(json.dumps(answer["results"]))


def entries():
    return [item(dict(ROOT, version="一"), b'{"height_mm":3200}', PROFILE, MAT, OPTION),
            item(PROFILE, bytes(range(256)), MAT), item(MAT, b"\xff\x00"),
            item({"type_key": PLUGIN + ":extra", "resource_id": "x"}, b"")]


def portable():
    return [store(*entries()), EXPORT]


def test_resource_library_is_independent_staged_and_reversible(document, tmp_path):
    doc = document
    start = doc.revision
    steps = [put({"levels": [1]}), *portable(), LIST, GET,
             dict(LIST, type_key=MAT["type_key"]), dict(LIST, offset=2, limit=1),
             {"op": "get_resource", "plugin": PLUGIN, "ref": PROFILE}, *WALL]
    assert apply(doc, steps, access=False)["error"]["code"] == "permission"
    assert apply(doc, steps, action="query")["error"]["code"] == "read_only"
    assert apply(doc, steps, action="validate", access=False)["results"] == []
    preview = apply(doc, steps, action="preview", access=False)
    assert preview["ok"] and not preview["events"]
    assert doc.revision == start and not doc.scene.plugin_data
    made = apply(doc, steps)
    assert made["ok"] and made["results"][:8] == preview["results"][:8]
    changes = made["events"][0]["changes"]
    assert changes["document_data"] == [PLUGIN] == changes["resource_libraries"]
    assert len(changes["created"]) == 1 and len(doc.history.undo_stack) == 1
    group, = doc.scene.groups
    assert doc.scene.plugin_data[KEY] == {"levels": [1]}
    assert doc.scene.plugin_data[SLOT] == entries()
    _, saved, output, all_items, table, select, page, one = made["results"][:8]
    assert saved["imported"] == [x["ref"] for x in entries()]
    assert table["value"] == {"levels": [1]} and all_items["total"] == 4
    assert page["total"] == 4 and select["total"] == 1
    assert select["items"] == page["items"] == [all_items["items"][2]]
    assert all("data_base64" not in x for x in all_items["items"])
    assert one["item"] == entries()[1]
    assert output["entries"] == 3 and output["root"] == ROOT
    check, = query(doc, inspect(output["data_base64"]))
    assert check["items"] == all_items["items"][2::-1] and check["external"] == [OPTION]
    assert [x["bytes"] for x in check["items"]] == [2, 256, len(b'{"height_mm":3200}')]
    assert apply(doc, [], action="undo")["ok"] and not doc.scene.plugin_data and not doc.scene.groups
    assert apply(doc, [], action="redo")["events"][0]["changes"] == changes
    assert doc.scene.groups == [group] and doc.scene.plugin_data[SLOT] == entries()
    events = poll(doc, start)["results"][0]["items"]
    assert len(events) == 3 and all(e["changes"]["resource_libraries"] == [PLUGIN] for e in events)
    assert "青砖" not in json.dumps(events, ensure_ascii=False)
    dest = tmp_path / "可移植.fm"
    igz.save_scene(doc.scene, dest)
    reopened = Document(dest)
    try:
        assert query(reopened, LIST, GET, EXPORT) == [all_items, table, output]
    finally:
        reopened.close()
    cli, _, _ = modules()
    answer = execute_cli([cli, "run", "--open", dest], recipe("query", [LIST, GET, EXPORT]))
    assert answer["results"] == [all_items, table, output]


def test_native_inspection_and_export_match_existing_iglib_providers(document, tmp_path):
    cli, _, checker = modules()
    for dependencies in (True, False):
        path = export_bundle(_source_registry(), ResourceRef("demo:wall", "wall-a"),
                             tmp_path / f"墙-{dependencies}.iglib", include_dependencies=dependencies)
        original = path.read_bytes()
        encoded = b64(original)
        reference = read_manifest(path)
        check, = query(document, inspect(encoded))
        assert check["root"] == reference["root"] and "version" not in check["root"]
        assert check["external"] == ([] if dependencies else reference["entries"][0]["dependencies"])
        with zipfile.ZipFile(path) as z:
            assert check["items"] == [{"ref": e["ref"], "dependencies": e["dependencies"],
                                        "bytes": len(z.read(e["payload"]))} for e in reference["entries"]]
        native = execute_cli([cli, "run", path], None)
        wasm = execute_cli([cli, "run", "--plugin", checker, "--command", "formo.inspect.bundle"],
                           {"action": "query", "arguments": {"data_base64": encoded}})
        assert native["results"] == wasm["results"] == [check]
        assert path.read_bytes() == original
        if not dependencies:
            assert apply(document, [install(encoded, "demo")], action="preview")["ok"]
            continue
        dest = tmp_path / "native.iglib"
        steps = [install(encoded, "demo"), {"op": "export_resource_bundle", "plugin": "demo", "root": check["root"]}]
        first = apply(document, steps)
        assert first["ok"], first.get("error")
        other = execute_cli([cli, "run", "--output", dest], recipe("apply", steps))
        assert other["results"] == first["results"]
        assert un64(other["results"][-1]["data_base64"]) == dest.read_bytes()
        assert read_manifest(dest) == reference
        with zipfile.ZipFile(path) as a, zipfile.ZipFile(dest) as b:
            assert a.namelist() == b.namelist() and b.testzip() is None
            for entry in reference["entries"]:
                assert a.read(entry["payload"]) == b.read(entry["payload"])
        target = _empty_target_registry()
        assert len(import_bundle(target, dest).imported) == 3
        assert target.require("demo:wall").get_resource("wall-a")["version"] == "3"
        empty = Document()
        try:
            single = export_bundle(_source_registry(), ResourceRef("demo:wall", "wall-a"),
                                   tmp_path / "external.iglib", include_dependencies=False)
            assert apply(empty, [install(b64(single.read_bytes()), "demo")])["error"]["code"] == "resource_missing"
            assert not empty.scene.plugin_data
        finally:
            empty.close()


def test_cli_levels_bundle_does_not_overwrite_and_preview_is_read_only(document, tmp_path):
    cli, _, _ = modules()
    level = guest()
    archive = tmp_path / "level.iglib"
    file = tmp_path / "floor.fm"
    output = execute_cli([cli, "run", EXAMPLE, "--output", archive], None)
    data = output["results"][-1]["data_base64"]
    original = archive.read_bytes()
    assert b64(original) == data
    refuse = subprocess.run([cli, "run", EXAMPLE, "--output", archive], capture_output=True, timeout=30)
    assert refuse.returncode == 2 and archive.read_bytes() == original
    right = [cli, "run", "--plugin", level, "--command", PLUGIN + ".import_bundle"]
    args = {"arguments": {"data_base64": data}}
    direct = apply(document, [install(data)], action="preview")
    dry = execute_cli(right, dict(args, action="preview"))
    assert dry["results"] == direct["results"] and not dry["events"]
    made = execute_cli([*right, "--output", file], dict(args, action="apply"))
    assert made["events"][0]["changes"]["resource_libraries"] == [PLUGIN]
    exported = execute_cli([cli, "run", "--open", file, "--plugin", level, "--command", PLUGIN + ".export_bundle"],
                           {"action": "query", "arguments": {"root": ROOT}})
    assert exported["results"] == [output["results"][-1]]
    opened = Document(file)
    try:
        assert query(opened, GET)[0]["value"] is None
        assert query(opened, EXPORT) == exported["results"]
    finally:
        opened.close()


@pytest.mark.parametrize("conflict", ["error", "skip", "replace"])
def test_version_conflict_and_identical_import_preserve_redo(document, conflict):
    doc = document
    row = item(MAT, b"old")
    assert apply(doc, [store(row)])["ok"]
    assert apply(doc, WALL)["ok"]
    assert apply(doc, [], action="undo")["ok"]
    state = doc.revision, doc.history.state, doc.scene.version
    previous = doc.scene.plugin_data[SLOT]
    again = apply(doc, [store(item(MAT, b"changed"), conflict=conflict)])
    assert again["ok"] and again["results"][0]["skipped"] == [MAT] and not again["events"]
    assert state == (doc.revision, doc.history.state, doc.scene.version)
    assert doc.scene.plugin_data[SLOT] is previous
    other = item(dict(MAT, version="2"), b"new")
    updated = apply(doc, [store(other, conflict=conflict)])
    if conflict == "replace":
        assert updated["results"][0]["imported"] == [other["ref"]]
        assert doc.scene.plugin_data[SLOT] == [other]
        assert apply(doc, [], action="undo")["ok"] and doc.scene.plugin_data[SLOT] == [row]
        assert apply(doc, [], action="redo")["ok"] and doc.scene.plugin_data[SLOT] == [other]
    else:
        if conflict == "error":
            assert updated["error"]["code"] == "resource_conflict"
        else:
            assert updated["ok"] and updated["results"][0]["skipped"] == [other["ref"]]
        assert state == (doc.revision, doc.history.state, doc.scene.version)
        assert doc.scene.plugin_data[SLOT] is previous and apply(doc, [], action="redo")["ok"]


def build(entries, manifest=None, *, extra=None, compression=zipfile.ZIP_DEFLATED):
    stream = BytesIO()
    with zipfile.ZipFile(stream, "w", compression=compression) as z:
        rows = []
        for i, value in enumerate(entries):
            payload = f"resources/{i:04d}.bin"
            z.writestr(payload, un64(value["data_base64"]))
            rows.append({"ref": value["ref"], "dependencies": value["dependencies"], "payload": payload})
        data = {"format": "formo-resource-bundle", "format_version": 1, "entries": rows, "root": ROOT}
        if manifest:
            manifest(data)
        z.writestr("manifest.json", json.dumps(data, ensure_ascii=False))
        if extra:
            z.writestr(extra, b"surplus")
    return stream.getvalue()


def test_integrity_checks_abort_even_if_conflict_would_skip_every_resource(document):
    doc = document
    rows = entries()[2::-1]
    valid = build(rows)
    assert apply(doc, [install(b64(valid))])["ok"]
    before = doc.revision, doc.history.state, doc.scene.version
    previous = doc.scene.plugin_data[SLOT]
    stored = build(rows, compression=zipfile.ZIP_STORED)
    assert query(doc, inspect(b64(valid))) == query(doc, inspect(b64(stored)))
    with pytest.warns(UserWarning):
        duplicate = build(rows, extra="resources/0000.bin")
    wrong_crc = bytearray(stored)
    wrong_crc[stored.index(bytes(range(256))) + 10] ^= 1
    mismatched_name = stored.replace(b"resources/0000.bin", b"resources/9999.bin", 1)
    loop = deepcopy(rows)
    loop[0]["dependencies"] = [ROOT]
    bad = [
        (duplicate, "bundle"), (valid[:-7], "bundle"), (wrong_crc, "bundle"),
        (mismatched_name, "bundle"), (build(rows, extra="unused.dat"), "bundle"),
        (build(rows, lambda m: m.update(format_version=2)), "bundle_version"),
        (build(rows, lambda m: m["entries"][0].update(payload="../demo.bin")), "bundle"),
        (build(rows, lambda m: m["entries"][2].update(payload="resources/0000.bin")), "bundle"),
        (build(rows, lambda m: m.update(root=MAT)), "bundle_order"),
        (build(rows, lambda m: m.update(root=dict(ROOT, version="old"))), "resource_version"),
        (build(rows[::-1]), "bundle_order"), (build(loop), "resource_cycle"),
        (build([rows[0], *rows]), "resource_duplicate"),
        (build([item(ROOT, b"x" * 65537)]), "limit"),
        (build([item(MAT, b"x" * 65536), item(ROOT, b"x" * 65536, MAT)]), "limit"),
        (b"x" * 131073, "limit"),
    ]
    for raw, expected in bad:
        for operation in (inspect(b64(raw)), install(b64(raw), conflict="skip")):
            rejected = apply(doc, [*WALL, operation])
            assert rejected["error"]["code"] == expected, (expected, rejected.get("error"))
            assert rejected["error"]["step"] == len(WALL)
            assert not rejected["results"] and not rejected["events"] and not doc.scene.groups
            assert (doc.revision, doc.history.state, doc.scene.version) == before
            assert doc.scene.plugin_data[SLOT] is previous


def test_foreign_dependencies_are_visible_but_not_writable_and_budgets_are_shared(document):
    doc = document
    foreign = dict(MAT, type_key="other:material")
    source = build([item(foreign, b"foreign"), item(ROOT, b"wall", foreign)])
    assert len(query(doc, inspect(b64(source)))[0]["items"]) == 2
    assert apply(doc, [install(b64(source))])["error"]["code"] == "resource_owner"
    assert apply(doc, [put({"bad": True}, PLUGIN + ":resources")])["error"]["code"] == "plugin_id"
    assert apply(doc, [store(item(ROOT, b"t" * 50000))])["error"]["code"] == "limit"
    assert apply(doc, [store(item(ROOT, b"t" * 23))] + [put(i, f"demo{i}") for i in range(32)])["error"]["code"] == "limit"
    check = inspect(b64(build([item(ROOT, b"x" * 65400)])))
    assert apply(doc, [check] * 17, action="query")["error"]["code"] == "limit"
    assert not doc.scene.plugin_data and not doc.history.undo_stack


@pytest.mark.parametrize("phase", ["commit", "undo", "redo"])
def test_bundle_rollback_restores_prior_library_and_model_after_publication(document, monkeypatch, phase):
    doc = document
    steps = [*portable(), put("schedule"), *WALL]
    if phase != "commit":
        assert apply(doc, steps)["ok"]
    if phase == "redo":
        assert apply(doc, [], action="undo")["ok"]
    records = doc.scene.plugin_data.copy()
    state = doc.revision, doc.history.state, doc.scene.version, doc.scene.groups[:]
    stacks = doc.history.undo_stack[:], doc.history.redo_stack[:]
    observed = []

    def fail():
        observed.append(SLOT in doc.scene.plugin_data)
        raise ValueError("injected during history change")

    with monkeypatch.context() as patch:
        patch.setattr(doc.history, "_rebind_dimensions", fail)
        failure = apply(doc, steps) if phase == "commit" else apply(doc, [], action=phase)
    assert failure["error"]["code"] == ("commit" if phase == "commit" else "document")
    assert observed == [phase != "undo"]
    assert (doc.revision, doc.history.state, doc.scene.version, doc.scene.groups) == state
    assert doc.scene.plugin_data == records and all(doc.scene.plugin_data[k] is v for k, v in records.items())
    assert (doc.history.undo_stack, doc.history.redo_stack) == stacks
    assert not failure["events"] and not failure["results"]

def test_random_shared_dependencies_export_only_the_reachable_set_once(document):
    import random

    start = document.revision
    for seed in range(32):
        rng = random.Random(8017 + seed)
        refs = [dict(ROOT, resource_id=f"层-{i}", version=str(i)) for i in range(35)]
        indexes = [rng.sample(range(i), min(i, rng.randrange(1, 5))) for i in range(len(refs))]
        items = [item(ref, rng.randbytes(rng.randrange(1, 64)), *(refs[j] for j in deps))
                 for ref, deps in zip(refs, indexes, strict=True)]
        order = []
        seen = set()

        def visit(i):
            if i in seen:
                return
            for j in indexes[i]:
                visit(j)
            seen.add(i)
            order.append(i)

        visit(32)
        values = items[:]
        rng.shuffle(values)
        export = dict(EXPORT, root=refs[32])
        steps = [store(*values), export]
        answer = apply(document, steps, action="preview", access=False)
        assert answer["ok"], (seed, answer.get("error"))
        encoded = answer["results"][1]["data_base64"]
        check, = query(document, inspect(encoded))
        assert [x["ref"] for x in check["items"]] == [refs[i] for i in order]
        assert not check["external"]
        again = apply(document, [install(encoded), export], action="preview", access=False)
        assert again["results"][1] == answer["results"][1]
        with zipfile.ZipFile(BytesIO(un64(encoded))) as z:
            for pos, i in enumerate(order):
                assert z.read(f"resources/{pos:04d}.bin") == un64(items[i]["data_base64"])
    assert document.revision == start and not document.scene.plugin_data


def test_bundle_depth_and_shared_dependencies_at_limits(document):
    refs = [dict(ROOT, resource_id=str(i), version=str(i)) for i in range(129)]
    rows = [item(ref, bytes([i]), *refs[max(i-1, 0):i]) for i, ref in enumerate(refs)]
    source = [store(*rows[:128]), dict(EXPORT, root=refs[127])]
    out = apply(document, source)
    assert out["ok"] and out["results"][1]["entries"] == 128
    version = document.revision
    check, = query(document, inspect(out["results"][1]["data_base64"]))
    assert [x["ref"] for x in check["items"]] == refs[:128]
    assert apply(document, [store(rows[-1])])["error"]["code"] == "limit"
    assert apply(document, [store(*rows)])["error"]["code"] == "limit"
    assert document.revision == version
    assert apply(document, [], action="undo")["ok"]
    assert not document.scene.plugin_data
