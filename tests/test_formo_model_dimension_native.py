# SPDX-License-Identifier: GPL-3.0-or-later
"""Native FM snapshots must verify and carry workbench dimension endpoints."""

import json
import subprocess

import pytest

from core.dimension import Dimension
from core.scene import Scene
from formats import igz
from scripts.formo_workbench import Document
from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_component_height import family, resize
from tests.test_formo_model_component_topology import PRIVATE, change as modify, definition
from tests.test_formo_model_dimension_anchors import _assert_endpoints, _dimension
from tests.test_formo_model_dimension_files import coincident
from tests.test_formo_model_edit_topology import graph, results, split
from tests.test_formo_model_height import BOX, change
from tests.test_formo_model_linework import SQUARE
from tests.test_formo_model_member_edits import height
from tests.test_formo_model_menu import menu
from tests.test_formo_model_place_assembly import single
from tests.test_formo_model_rays import BOX as LOW
from tests.test_formo_model_topology import meshes
from tests.test_formo_native_save import connect


def identical(a, b):
    first, second = [json.loads(f.read_bytes()) for f in (a, b)]
    assert first["scene"]["dimensions"] == second["scene"]["dimensions"]
    assert first == second


def test_native_wasm_height_preserves_endpoints_and_grants(document, tmp_path):
    from tests.test_formo_model_height import TOOL, inspect

    cli, guest = binaries()
    results(document, [BOX])
    (group,) = document.scene.groups
    _dimension(document, group)
    target = {"id": group.uid}
    source = tmp_path / "measured.fm"
    igz.save_scene(document.scene, source)
    old = source.read_bytes()
    args = {"action": "apply", "arguments": {"ids": [group.uid], "height_mm": 3250}}
    steps = [change(target), *inspect(target)]
    expected = results(document, steps)
    live = tmp_path / "live.fm"
    igz.save_scene(document.scene, live)
    flags = ["--open", source, "--plugin", guest]
    path = tmp_path / "cli.fm"
    made = execute_cli([cli, "run", *flags, "--command", TOOL, "--output", path], args)
    assert made["ok"] and made["results"] == expected and len(made["events"]) == 1
    identical(live, path)
    with connect(*flags) as read:
        initial = read(body=recipe("query"))
        assert read(TOOL, dict(args, base=initial["revision"]))["error"]["code"] == "permission"
        assert read(body=recipe("query")) == initial
    dest = tmp_path / "mcp.fm"
    with connect(*flags, "--allow-modeling", "--allow-save", "--output", dest) as call:
        rev = call(body=recipe("query"))["revision"]
        preview = call(TOOL, dict(args, action="preview", base=rev))
        assert preview["ok"] and preview["results"] == expected and not preview["events"]
        applied = call(TOOL, dict(args, base=rev))
        assert applied["ok"] and applied["results"] == expected and len(applied["events"]) == 1
        assert call(TOOL, dict(args, base=rev))["error"]["code"] == "conflict"
        undo = call(body=recipe("undo", base=applied["revision"]))
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert undo["ok"] and redo["ok"]
        assert call("save_document", {"base": redo["revision"]})["saved"]
    identical(live, dest)
    assert source.read_bytes() == old


def run(document, tmp_path, ops, *, fmt="auto"):
    cli, _ = binaries()
    source, emitted = tmp_path / "source.fm", tmp_path / "native.fm"
    igz.save_scene(document.scene, source, fmt=fmt)
    old = source.read_bytes()
    preview = results(document, ops, "preview")
    assert execute_cli([cli, "run", "--open", source], recipe("preview", ops))["results"] == preview
    actual = results(document, ops)
    result = execute_cli([cli, "run", "--open", source, "--output", emitted], recipe("apply", ops))
    assert result["ok"] and result["results"] == actual
    assert source.read_bytes() == old
    expected = tmp_path / "workbench.fm"
    igz.save_scene(document.scene, expected, fmt=fmt)
    identical(expected, emitted)
    copied = tmp_path / "copied.fm"
    with connect("--open", emitted, "--allow-save", "--output", copied) as call:
        current = call(body=recipe("query"))["revision"]
        assert call("save_document", {"base": current})["saved"]
    identical(copied, emitted)
    return source, emitted


@pytest.mark.parametrize(
    "kind", ["instance", "sibling", "definition", "copy", "after_edit", "height", "order", "top_move"]
)
def test_topology_and_component_prototype_changes_keep_dimension_identity(document, tmp_path, kind):
    assert apply(document, family([BOX], decorate=False))["ok"]
    first, second, third = document.scene.groups
    annotation = _dimension(document, second, 10)
    annotation.text = "净高 <> m"
    annotation.axis = "z"
    selected = {"id": (first if kind in ("sibling", "order") else second).uid}
    handle, _ = graph(document, selected)
    private = {"op": "make_unique", "target": selected}
    if kind == "copy":
        ops = [private]
    elif kind == "height":
        ops = [resize(selected)]
    elif kind == "order":
        ops = [private, resize({"id": third.uid}, expected=2)]
    elif kind == "top_move":
        ops = [{"op": "translate", "target": selected, "delta": [-10000, 0, 0]}]
    else:
        shared = kind in ("definition", "after_edit")
        ops = [modify(selected, split(0), handle, definition(3) if shared else PRIVATE)]
        if kind == "after_edit":
            ops.append(private)
    source, emitted = run(document, tmp_path, ops)
    back = Scene()
    igz.load_into(back, emitted)
    measured = back.dimensions[0]
    _assert_endpoints(
        measured,
        back.groups[1],
        0 if kind == "top_move" else 10,
        3.25 if kind in ("height", "order") else 2,
    )
    assert measured.axis == "z" and measured.text == annotation.text and measured.layer == annotation.layer
    assert measured.offset.toTuple() == annotation.offset.toTuple()
    original = tmp_path / "back.fm"
    restored = tmp_path / "again.fm"
    with connect("--open", source, "--allow-modeling", "--allow-save", "--output", original) as call:
        base = call(body=recipe("query"))["revision"]
        made = call(body=recipe("apply", ops, base))
        assert made["ok"] and len(made["events"]) == 1
        undo = call(body=recipe("undo", base=made["revision"]))
        assert undo["ok"] and call("save_document", {"base": undo["revision"]})["saved"]
        identical(source, original)
    with connect("--open", source, "--allow-modeling", "--allow-save", "--output", restored) as call:
        state = call(body=recipe("query"))
        for action in ("apply", "undo", "redo"):
            state = call(body=recipe(action, ops if action == "apply" else [], state["revision"]))
            assert state["ok"] and len(state["events"]) == 1
        assert call("save_document", {"base": state["revision"]})["saved"]
        identical(emitted, restored)


@pytest.mark.parametrize("mirrored", [False, True])
def test_moving_parent_and_splitting_one_placement_only_moves_its_endpoint(document, tmp_path, mirrored):
    results(
        document,
        [
            LOW,
            {"op": "make_component", "target": {"ref": "p"}},
            dict(single({"ref": "p"}), origin=[7000, 0, 0]),
        ],
    )
    proto, root = document.scene.groups
    leaf = root.children[0]
    for x in (0, 7):
        menu(document, op="dimension_add", a=[x, 0, 0], b=[x, 0, 1], at=[x, -0.5, 0.5])
    target = {"root_id": root.uid, "path": [leaf.uid]}
    ops = [dict(height(document, target, 3000), scope=PRIVATE)]
    if mirrored:
        ops.append({"op": "mirror", "target": {"id": root.uid}, "axis": "x"})
    ops.extend(
        [
            {"op": "translate", "target": {"id": root.uid}, "delta": [3500, 373, 250]},
            meshes({"id": proto.uid}, target),
        ]
    )
    _, emitted = run(document, tmp_path, ops, fmt="json")
    back = Document(emitted)
    try:
        fixed, moved = back.scene.dimensions
        tower = back.scene.groups[1]
        assert fixed.value() == pytest.approx(1) and fixed.anchor_b.chain == (back.scene.groups[0],)
        assert moved.value() == pytest.approx(3) and moved.anchor_b.chain == (tower, tower.children[0])
        assert tower.children[0].mesh is not tower.children[1].children[0].mesh
    finally:
        back.close()


@pytest.mark.parametrize(
    "broken",
    [
        "path",
        "proto",
        "edge",
        "end",
        "proof",
        "version",
        "layer",
        "world",
        "local",
        "legacy",
        "unrecognized",
        "sibling",
        "signed_source",
        "signed_local_and_source",
        "huge_edge",
    ],
)
def test_unsupported_or_unverified_reference_never_creates_a_lossy_native_copy(document, tmp_path, broken):
    cli, _ = binaries()
    coincident(document)
    path = tmp_path / "source.fm"
    out = tmp_path / "result.fm"
    igz.save_scene(document.scene, path)
    data = json.loads(path.read_bytes())
    dim = data["scene"]["dimensions"][0]
    end = dim["anchors"]["b"]
    if broken == "path":
        end["path"] = []
    elif broken == "proto":
        end["proto"] = True
    elif broken == "edge":
        end["edge"] = 2000000
    elif broken == "end":
        end["end"] = True
    elif broken == "proof":
        end["proof"] = "obsolete"
    elif broken == "version":
        dim["anchors"]["version"] = 2
    elif broken == "layer":
        dim["layer"] = "missing"
    elif broken == "world":
        dim["b"][2] = 42.0
    elif broken == "local":
        end["local"][0] = 2.0
    elif broken == "legacy":
        dim.pop("anchors")
    elif broken == "unrecognized":
        dim["plugin_extension"] = {"data": 3}
    elif broken == "sibling":
        end["path"] = [data["scene"]["groups"][0]["uid"]]
    elif broken == "huge_edge":
        end["edge"] = 2**64 - 1
    elif broken.startswith("signed"):
        assert end["edge"] == 0 and end["end"] == 0 and end["local"][0] == 0
        data["scene"]["protos"][0]["edges"][0]["a"][0] = -0.0
        if broken == "signed_local_and_source":
            end["local"][0] = -0.0
    invalid = tmp_path / "unsupported.fm"
    encoded = json.dumps(data, ensure_ascii=False).encode()
    invalid.write_bytes(encoded)
    if broken.startswith("signed"):
        scene = Scene()
        igz.load_into(scene, invalid)
        assert scene.dimensions[0].anchor_b is None
    result = subprocess.run(
        [cli, "run", "--open", invalid, "--output", out],
        input=json.dumps(recipe("query")).encode(),
        capture_output=True,
        timeout=15,
    )
    assert result.returncode and b"Unsupported" in result.stderr
    assert not out.exists() and invalid.read_bytes() == encoded


@pytest.mark.parametrize("filled", [False, True])
def test_measured_profile_history_is_atomic_and_round_trips(document, tmp_path, filled):
    results(document, [{"op": "linework", "as": "loop", "points": SQUARE}])
    target = {"id": document.scene.groups[0].uid}
    op = {"op": "fill_profile", "target": target}
    if filled:
        results(document, [op])
        op = {"op": "extrude", "target": target, "height": 500}
    menu(document, op="dimension_add", a=[0, 0, 0], b=[1, 0, 0], at=[0, -0.5, 0])
    steps = [{"op": "rename", "target": target, "name": "tentative"}, op]
    source, expected = run(document, tmp_path, steps)
    saved = tmp_path / "from_mcp.fm"
    with connect("--open", source, "--allow-modeling", "--allow-save", "--output", saved) as call:
        initial = call(body=recipe("query", [meshes(target)]))
        for action in ("validate", "preview", "apply"):
            refused = call(
                body=recipe(
                    action,
                    steps + [op],
                    initial["revision"],
                )
            )
            assert refused["error"]["code"] == ("not_rectangle" if filled else "not_wire")
            assert not refused["events"] and not refused["results"]
            assert call(body=recipe("query", [meshes(target)])) == initial
        state = initial
        for action in ("validate", "preview", "apply", "undo", "redo"):
            batch = [] if action in ("undo", "redo") else steps
            reply = call(body=recipe(action, batch, state["revision"]))
            assert reply["ok"], reply.get("error")
            if action in ("validate", "preview"):
                assert not reply["events"] and call(body=recipe("query", [meshes(target)])) == initial
            else:
                assert len(reply["events"]) == 1
                state = reply
        assert call("save_document", {"base": state["revision"]})["saved"]
    identical(expected, saved)


def test_static_endpoint_stays_static_and_bindings_follow_height(document, tmp_path):
    from PySide6.QtGui import QVector3D

    results(document, [BOX])
    (group,) = document.scene.groups
    _dimension(document, group)
    # An explicitly unbound endpoint may coincide with real geometry.
    note = Dimension(QVector3D(0, 0, 0), QVector3D(0, 0, 2), QVector3D(0, -1, 0), text="Static")
    note._scene = document.scene
    document.scene.dimensions.append(note)
    target = {"id": group.uid}
    _, output = run(document, tmp_path, [change(target)])
    after = Document(output)
    try:
        active, static = after.scene.dimensions
        assert active.anchor_b.chain == (after.scene.groups[0],)
        assert active.value() == pytest.approx(3.25)
        assert static.value() == pytest.approx(2) and not static.anchor_a and not static.anchor_b
    finally:
        after.close()


def measure_all(doc, chain):
    from PySide6.QtGui import QVector3D as V
    from core.dimension import VertexAnchor

    mesh = chain[-1].mesh
    vertices = mesh.vertices
    for i in range(0, len(vertices), 2):
        a, b = (VertexAnchor(vertices[k % len(vertices)], mesh, chain) for k in (i, i + 1))
        dim = Dimension(a.position(), b.position(), V(-0.1, -0.7, 0.8))
        dim._scene = doc.scene
        dim._hold("a", a)
        dim._hold("b", b)
        doc.scene.dimensions.append(dim)


def test_verified_signed_zero_survives_a_loose_edge_translation(document, tmp_path):
    import math

    results(document, [{"op": "linework", "points": [[-0.0, 1, 0], [500, 1000, 0]]}])
    (group,) = document.scene.groups
    measure_all(document, [group])
    source, output = run(
        document, tmp_path, [{"op": "translate", "target": {"id": group.uid}, "delta": [200, 100, -500]}]
    )
    for path in (source, output):
        binding = json.loads(path.read_bytes())["scene"]["dimensions"][0]["anchors"]["a"]
        assert math.copysign(1, binding["local"][0]) == -1


def test_successor_and_former_owner_keep_distinct_vertex_maps_after_split(document, tmp_path):
    assert apply(document, family([BOX], decorate=False))["ok"]
    for g in document.scene.groups:
        measure_all(document, [g])
    owner, peer, last = document.scene.groups
    target = {"id": owner.uid}
    handle, _ = graph(document, target)
    split_all = modify(target, split(0), handle, definition(3))
    (staged,) = results(document, [split_all], "preview")
    steps = [
        split_all,
        {"op": "make_unique", "target": target},
        modify(target, split(0), staged["handle"], definition(1)),
        {"op": "translate", "target": {"id": peer.uid}, "delta": [0, 50, -29]},
        {"op": "rotate", "target": {"id": last.uid}, "axis": "x", "degrees": 90},
    ]
    _, emitted = run(document, tmp_path, steps)
    back = Scene()
    igz.load_into(back, emitted)
    assert len(back.dimensions) == 12
    for i, d in enumerate(back.dimensions):
        assert d.anchor_a.chain == d.anchor_b.chain == (back.groups[i // 4],)
        assert d.anchor_a.mesh is d.anchor_b.mesh is back.groups[i // 4].mesh
    assert back.groups[1].mesh is back.groups[2].mesh
    assert back.groups[0].mesh is not back.groups[1].mesh


@pytest.mark.parametrize("kind", ["tilted", "cylinder", "small", "long"])
def test_edge_order_and_numeric_identity_survive_file_and_transform(document, tmp_path, kind):
    from tests.test_formo_model_api import _cylinder
    from tests.test_formo_model_edit_topology import edit

    if kind == "small":
        shape = {
            "op": "build_mesh",
            "mesh": {
                "points": [
                    [0.011, 0.002, -0.004],
                    [500, 0.002, -0.004],
                    [500, 1500, -0.004],
                    [0.011, 1500, -0.004],
                ],
                "faces": [[[0, 1, 2, 3]]],
            },
        }
    elif kind == "cylinder":
        shape = dict(_cylinder(), segments=24)
    else:
        shape = BOX
    results(document, [shape])
    (g,) = document.scene.groups
    target = {"id": g.uid}
    measure_all(document, [g])
    steps = []
    if kind == "long":
        handle, _ = graph(document, target)
        steps.append(edit(target, split(0), handle))
        for _ in range(64):
            expected = results(document, steps, "preview")[-1]["handle"]
            steps.append(edit(target, {"kind": "reverse_faces", "faces": [0]}, expected))
    elif kind == "small":
        handle, _ = graph(document, target)
        steps.append(edit(target, split(1), handle))
    else:
        steps.append(change(target, 3333))
    steps.extend(
        [
            {"op": "rotate", "target": target, "axis": "y", "degrees": 90},
            {"op": "mirror", "target": target, "axis": "x"},
            {"op": "translate", "target": target, "delta": [2121.5, -1450.3, 3123.4]},
        ]
    )
    _, emitted = run(document, tmp_path, steps)
    back = Scene()
    igz.load_into(back, emitted)
    assert len(back.dimensions) == len(document.scene.dimensions) > 0
    for d in back.dimensions:
        assert d.anchor_a.chain == d.anchor_b.chain == (back.groups[0],)
        assert d.anchor_a.position() == d.a and d.anchor_b.position() == d.b


@pytest.mark.parametrize("member_first", [True, False])
@pytest.mark.parametrize("promote", [True, False])
def test_nested_and_top_splits_reindex_only_their_own_dimensions(
    document, tmp_path, member_first, promote
):
    from PySide6.QtGui import QVector3D as V
    from tests.test_formo_model_member_forks import arrange, handles

    tower, nodes, targets = arrange(document, tmp_path / "orig.fm", "last", face=BOX)
    for member in nodes[:2]:
        measure_all(document, [tower, tower.children[0], member])
    measure_all(document, [nodes[2]])
    if promote:
        results(document, [{"op": "instance", "target": targets[2], "origin": [9000, 0, 0]}])
        peer = document.scene.groups[-1]
        targets.append({"id": peer.uid})
        measure_all(document, [peer])
    before = handles(document, targets)
    order = [0, 2] if member_first else [2, 0]
    ops = [modify(targets[i], split(0), before[i]) for i in order]
    ops.append({"op": "translate", "target": {"id": tower.uid}, "delta": [250, 500, 750]})
    src, out = run(document, tmp_path, ops)
    initial = json.loads(src.read_bytes())["scene"]["dimensions"]
    changed = json.loads(out.read_bytes())["scene"]["dimensions"]
    assert len(initial) == len(changed) == 4 * len(targets)
    for n, (a, b) in enumerate(zip(initial, changed, strict=True)):
        for side in ("a", "b"):
            old, new = (item["anchors"][side] for item in (a, b))
            assert old["path"] == new["path"] and old["local"] == new["local"]
        if n < 8:
            assert tuple(b["a"]) == (V(*a["a"]) + V(0.25, 0.5, 0.75)).toTuple()
        else:
            assert a["a"] == b["a"] and a["b"] == b["b"]
    for action in ("undo", "redo"):
        dest = tmp_path / (action + ".fm")
        with connect("--open", src, "--allow-modeling", "--allow-save", "--output", dest) as call:
            state = call(body=recipe("query"))
            for step in ["apply", "undo"] if action == "undo" else ["apply", "undo", "redo"]:
                state = call(body=recipe(step, ops if step == "apply" else [], state["revision"]))
                assert state["ok"] and len(state["events"]) == 1
            assert call("save_document", {"base": state["revision"]})["saved"]
        identical(src if action == "undo" else out, dest)
