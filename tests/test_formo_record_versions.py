# SPDX-License-Identifier: GPL-3.0-or-later
"""Versioned plugin data uses the real document, namespace and transaction."""
import copy
import json
import subprocess
import sys

import pytest

from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_data import GET, KEY, PLUGIN, READ, SEED, guest, put, schedule
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import bound_flags
from tests.test_formo_workbench import request_workbench  # noqa: F401


UPGRADE = "formo.levels.upgrade"
PLACE = "formo.levels.place"
LIST = {"op": "list"}


def header(version, uid):
    return {"version": version, "objects": [{"id": uid}]}


def upgrade(action, base=None):
    return {"action": action, "arguments": {}, **({"base": base} if base else {})}


def init(doc):
    reply = apply(doc, SEED)
    uid, = reply["events"][0]["changes"]["created"]
    assert apply(doc, [put(schedule(uid))])["ok"]
    return uid


def schema(value, current, version, **links):
    return dict(put(value), schema={"from": current, "to": {"version": version, **links}})


def icon(version):
    return {"resource_id": "板材", "type_key": PLUGIN + ":tile", "version": str(version)}


def library(version):
    return {"op": "put_resources", "conflict": "replace", "plugin": PLUGIN,
            "items": [{"ref": icon(version), "data_base64": "AQIDBA=="}]}


@pytest.mark.parametrize("bound", [False, True])
def test_guest_upgrades_an_existing_schedule_and_recovers_it_in_the_same_session(request, bound):
    flags, env = bound_flags(request, bound)
    with connect(*flags, "--plugin", guest(), env=env) as call:
        def direct(action="query", steps=(), base=None):
            return call(body=recipe(action, steps, base))

        base = direct()["revision"]
        assert call(UPGRADE, READ)["error"]["code"] == "schema_missing"
        made = direct("apply", SEED, base)
        uid, = made["events"][0]["changes"]["created"]
        data = schedule(uid)
        legacy = direct("apply", [put(data)], made["revision"])
        base = legacy["revision"]
        observed = direct(steps=[GET, LIST])
        assert "schema" not in observed["results"][0]
        assert call(PLACE, dict(upgrade("apply", base), arguments=data))["error"]["code"] == "schema_required"
        assert call(UPGRADE, upgrade("apply"))["error"]["code"] == "base_required"
        proposal = call(UPGRADE, READ)
        assert proposal["ok"] and not proposal["events"]
        assert proposal["plugin"]["data"] == {"from": 0, "version": 1, "levels": 2, "source_id": uid}
        preview = call(UPGRADE, upgrade("preview", base))
        assert preview["plugin"] == proposal["plugin"] and not preview["events"]
        checked = call(UPGRADE, upgrade("validate", base))
        assert checked["ok"] and not checked["results"] and "plugin" not in checked
        assert direct(steps=[GET, LIST]) == observed
        upgraded = call(UPGRADE, upgrade("apply", base))
        assert upgraded["ok"] and upgraded["results"] == preview["results"]
        assert upgraded["plugin"] == preview["plugin"]
        assert len(upgraded["events"]) == 1
        changes = upgraded["events"][0]["changes"]
        assert changes["document_data"] == [PLUGIN] and not changes["created"]
        assert call(UPGRADE, upgrade("apply", base))["error"]["code"] == "conflict"
        current = upgraded["revision"]
        assert call(UPGRADE, upgrade("apply", current))["error"]["code"] == "schema_current"
        assert call(UPGRADE, READ)["plugin"]["data"]["from"] == 1
        now = direct(steps=[GET, LIST])
        assert now["results"] == [dict(observed["results"][0], schema=header(1, uid)), observed["results"][1]]
        assert direct("apply", [put(data)], current)["error"]["code"] == "schema_required"
        assert direct(steps=[GET, LIST]) == now
        undo = direct("undo", base=current)
        assert direct(steps=[GET, LIST])["results"] == observed["results"]
        redo = direct("redo", base=undo["revision"])
        assert redo["events"][0]["changes"] == changes
        assert direct(steps=[GET, LIST])["results"] == now["results"]
        more = call(PLACE, dict(upgrade("apply", redo["revision"]), arguments=data))
        assert more["ok"] and len(more["events"][0]["changes"]["created"]) == 2
        assert more["plugin"]["data"]["from"] == 1
        assert direct("undo", base=more["revision"])["ok"]
        assert direct(steps=[GET, LIST])["results"] == now["results"]


@pytest.mark.parametrize("bad, code", [
    (lambda uid: put(dict(schedule(uid), extra=[1, 2])), "levels_record"),
    (lambda uid: put(schedule("missing")), "not_found"),
    (lambda uid: schema({"future": {"x": 23}}, None, 99), "schema_newer"),
    (lambda uid: schema(schedule(uid), None, 1), "levels_record"),
])
def test_damage_and_newer_schemas_are_never_overwritten_by_the_wasm_guest(bad, code):
    with connect("--allow-modeling", "--plugin", guest()) as call:
        base = call(body=recipe("query"))["revision"]
        create = call(body=recipe("apply", SEED, base))
        uid, = create["events"][0]["changes"]["created"]
        made = call(body=recipe("apply", [bad(uid)], create["revision"]))
        assert made["ok"]
        before = call(body=recipe("query", [GET, LIST]))
        result = call(UPGRADE, upgrade("apply", made["revision"]))
        assert result["error"]["code"] == code
        assert not result["events"] and not result["results"] and "plugin" not in result
        if code != "not_found":
            attempt = dict(upgrade("apply", made["revision"]), arguments=schedule(uid))
            assert call(PLACE, attempt)["error"]["code"] == code
        assert call(body=recipe("query", [GET, LIST])) == before


def test_file_round_trip_without_the_guest_then_reinstall_preserves_future_plugin_data(tmp_path):
    cli, _ = binaries()
    path = tmp_path / "raw.fm"
    seed = tmp_path / "seed.fm"
    upgraded = tmp_path / "upgrade.fm"
    independent = tmp_path / "standalone.fm"
    retired = tmp_path / "reinstalled.fm"
    owner = "independent.studio"
    ref = {"type_key": owner + ":project", "resource_id": "共享资源", "version": "2026"}
    blob = {"ref": ref, "data_base64": "AAH+/w==", "dependencies": []}
    alien = {"reserved": [None, True, 1.25, 15, -7], "_njb": 7, "groups": [{"id": "opaque"}]}
    result = execute_cli([cli, "run", "--output", seed], recipe("apply", SEED))
    uid, = result["events"][0]["changes"]["created"]
    data = schedule(uid)
    data.pop("anchor_mm")
    metadata = dict(header(8742, uid), resources=[ref])
    edits = [put(data), dict(put(alien, owner), schema={"to": metadata}),
             {"op": "put_resources", "plugin": owner, "items": [blob]}]
    execute_cli([cli, "run", "--open", seed, "--output", path], recipe("apply", edits))
    original = path.read_bytes()
    flags = ["--plugin", guest()]
    preview = execute_cli([cli, "run", "--open", path, *flags, "--command", UPGRADE], upgrade("preview"))
    migrated = execute_cli([cli, "run", "--open", path, *flags, "--command", UPGRADE, "--output", upgraded],
                           upgrade("apply"))
    assert preview["results"] == migrated["results"] and original == path.read_bytes()
    # Nothing is loaded for this edit. The foreign values include JSON fields
    # that can look like mesh storage, so check exact JSON scalar kinds too.
    edits = [{"op": "rename", "target": {"id": uid}, "name": "结构楼板"}]
    assert execute_cli([cli, "run", "--open", upgraded, "--output", independent], recipe("apply", edits))["ok"]
    checks = [GET, dict(GET, plugin=owner), {"op": "get_resource", "plugin": owner, "ref": ref}, LIST]
    observed = execute_cli([cli, "run", "--open", independent], recipe("query", checks))["results"]
    assert observed[0]["schema"] == header(1, uid) and observed[0]["value"] == data
    assert "anchor_mm" not in observed[0]["value"]
    assert type(observed[0]["value"]["levels"][0]["elevation_mm"]) is int
    assert observed[1]["schema"] == metadata and observed[1]["value"] == alien
    assert observed[2]["item"] == blob
    assert observed[3]["items"][0]["name"] == "结构楼板"
    workbench = Document(independent)
    try:
        # The in-memory adapter uses tuples for some arrays. Compare the
        # actual wire payload, preserving the types of every JSON scalar.
        live = apply(workbench, checks, action="query", access=False)["results"]
        assert json.dumps(live, sort_keys=True, allow_nan=False) == json.dumps(
            observed, sort_keys=True, allow_nan=False)
        igz.save_scene(workbench.scene, retired)
    finally:
        workbench.close()
    with connect(*flags, "--open", retired) as call:
        got = call(body=recipe("query", checks))
        assert got["results"] == observed
        assert call(UPGRADE, READ)["plugin"]["data"]["from"] == 1
        assert call(UPGRADE, upgrade("apply", got["revision"]))["error"]["code"] == "permission"
        assert call(body=recipe("query", checks)) == got


@pytest.mark.parametrize("phase", ["commit", "undo", "redo"])
def test_late_failure_does_not_publish_partial_schema_resource_or_geometry(document, monkeypatch, phase):
    doc = document
    uid = init(doc)
    edits = [schema(schedule(uid), 0, 1, objects=[{"id": uid}], resources=[icon(1)]), library(1),
             {"op": "instance", "target": {"id": uid}, "origin": [7000, 1000, 500]}]
    if phase != "commit":
        assert apply(doc, edits)["ok"]
    if phase == "redo":
        assert apply(doc, [], action="undo")["ok"]
    scene, history = doc.scene, doc.history
    state = (doc.revision, history.state, scene.version, scene.groups[:])
    snapshots = scene.plugin_data.copy()
    previous = copy.deepcopy(snapshots)
    stacks = history.undo_stack[:], history.redo_stack[:]
    observed = []

    def stop():
        observed.append((len(scene.groups), KEY + ":schema" in scene.plugin_data,
                         KEY + ":resources" in scene.plugin_data))
        raise RuntimeError("injected after publication")

    def attempt():
        return apply(doc, edits) if phase == "commit" else apply(doc, [], action=phase)

    with monkeypatch.context() as m:
        m.setattr(history, "_rebind_dimensions", stop)
        failure = attempt()
        assert failure["error"]["code"] == ("commit" if phase == "commit" else "document")
        assert not failure["events"] and not failure["results"]
    assert observed == [(1, False, False) if phase == "undo" else (2, True, True)]
    assert (doc.revision, history.state, scene.version, scene.groups) == state
    assert (history.undo_stack, history.redo_stack) == stacks
    assert scene.plugin_data == previous
    assert all(scene.plugin_data[k] is v for k, v in snapshots.items())
    assert attempt()["ok"]
    assert (KEY + ":schema" in scene.plugin_data) == (phase != "undo")


# A dedicated child never opens the user's workbench or its recovery directory.
# Force exit without teardown so a final flush or a Drop cannot mask a bad snapshot.
INTERRUPT = """
import os
from pathlib import Path
import sys

from tests.test_formo_record_versions import (
    apply, Document, icon, KEY, library, schedule, schema
)
source, folder = map(Path, sys.argv[1:3])
phase = sys.argv[3]
doc = Document(source)
uid = doc.scene.groups[0].uid

def save(name):
    data = doc.recovery_download()
    with (folder / name).open("xb") as stream:
        stream.write(data)
        stream.flush()
        os.fsync(stream.fileno())

save("previous.igz")
if phase == "publishing":
    def interrupt():
        assert doc.scene.plugin_data[KEY + ":schema"]["version"] == 1
        assert len(doc.scene.groups) == 2
        os._exit(73)
    doc.history._rebind_dimensions = interrupt

plan = [schema(schedule(uid), 0, 1, objects=[{"id": uid}], resources=[icon(1)]),
        library(1), {"op": "instance", "target": {"id": uid}, "origin": [5000, 0, 0]}]
assert apply(doc, plan)["ok"]
if phase == "latest":
    save("latest.igz")
os._exit(74)
"""


@pytest.mark.parametrize("phase", ["publishing", "before_checkpoint", "latest"])
def test_recovery_after_interruption_restores_only_a_completed_snapshot(tmp_path, phase):
    cli, _ = binaries()
    source = tmp_path / "source.fm"
    doc = Document()
    try:
        uid = init(doc)
        source.write_bytes(doc.download())
    finally:
        doc.close()
    original = source.read_bytes()
    task = subprocess.run([sys.executable, "-B", "-c", INTERRUPT, source, tmp_path, phase],
                          capture_output=True, timeout=45)
    assert task.returncode == (73 if phase == "publishing" else 74), task.stderr.decode(errors="replace")
    assert source.read_bytes() == original
    latest = tmp_path / "latest.igz"
    assert latest.exists() == (phase == "latest")
    for path in [tmp_path / "previous.igz", *([latest] if latest.exists() else [])]:
        snapshot = Document(path)
        try:
            saved = snapshot.scene.plugin_data
            assert saved[KEY] == schedule(uid)
            assert snapshot.scene.groups[0].uid == uid
            assert not snapshot.history.undo_stack
            if path == latest:
                assert len(snapshot.scene.groups) == 2
                assert snapshot.scene.groups[0].mesh is snapshot.scene.groups[1].mesh
                assert saved[KEY + ":schema"] == dict(header(1, uid), resources=[icon(1)])
                assert saved[KEY + ":resources"][0]["ref"] == icon(1)
            else:
                assert len(snapshot.scene.groups) == 1
                assert KEY + ":schema" not in saved and KEY + ":resources" not in saved
            recovered = tmp_path / (path.stem + ".fm")
            igz.save_scene(snapshot.scene, recovered)
        finally:
            snapshot.close()
        verify = [GET, {"op": "list_resources", "plugin": PLUGIN}, LIST]
        read = execute_cli([cli, "run", "--open", recovered], recipe("query", verify))
        row, resources, groups = read["results"]
        assert row["value"] == schedule(uid)
        assert ("schema" in row) == (path == latest)
        assert resources["total"] == int(path == latest)
        assert groups["total"] == 1 + int(path == latest)


@pytest.mark.parametrize("n", [8, 2 * 1024 * 1024 + 1])
def test_old_private_fields_survive_native_edits_but_remain_outside_the_sdk(document, tmp_path, n):
    cli, _ = binaries()
    uid, = apply(document, SEED)["events"][0]["changes"]["created"]
    private = {PLUGIN: {"edges": [[1.25, True, None]], "_njb": 3, "caption": "楼板"},
               "formo.plugin.v3/future": ["v3", {"match": False}],
               "legacy:resources": {"unknown": "R" * n}}
    document.scene.plugin_data.update(copy.deepcopy(private))
    path = tmp_path / "legacy.fm"
    edited = tmp_path / "edited.fm"
    igz.save_scene(document.scene, path)
    before = path.read_bytes()
    check = execute_cli([cli, "run", "--open", path, "--plugin", guest(),
                         "--command", "formo.levels.read"], READ)
    assert check["results"][0] == {"kind": "document_data", "plugin": PLUGIN, "value": None}
    edits = [{"op": "rename", "target": {"id": uid}, "name": "新楼板"},
             *[put(i, f"other{i}") for i in range(31)],
             schema(schedule(uid), None, 1, objects=[{"id": uid}])]
    result = execute_cli([cli, "run", "--open", path, "--output", edited], recipe("apply", edits))
    assert len(result["events"][0]["changes"]["document_data"]) == 32
    assert before == path.read_bytes()
    body = json.loads(edited.read_bytes())["scene"]["plugin_data"]
    assert {k: body[k] for k in private} == private
    assert body[KEY] == schedule(uid) and body[KEY + ":schema"] == header(1, uid)
    snapshot = Document(edited)
    try:
        assert snapshot.scene.groups[0].uid == uid and snapshot.scene.groups[0].name == "新楼板"
        assert snapshot.scene.plugin_data == body
        assert apply(snapshot, [put("overflow", "extra")])["error"]["code"] == "limit"
        assert apply(snapshot, [GET], action="query")["results"][0]["value"] == schedule(uid)
    finally:
        snapshot.close()
    with connect("--open", edited, "--plugin", guest()) as call:
        assert call(UPGRADE, READ)["plugin"]["data"]["from"] == 1
        assert call(body=recipe("query", [GET]))["results"][0]["value"] == schedule(uid)
