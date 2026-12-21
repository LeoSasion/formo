# SPDX-License-Identifier: GPL-3.0-or-later
"""A stroke crosses original face partitions in one occurrence and transaction."""
import pytest

from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_attribute_plugin import ATTRS, SETUP
from tests.test_formo_model_attributes import read
from tests.test_formo_model_component_topology import PRIVATE, change, definition
from tests.test_formo_model_connected import edges
from tests.test_formo_model_edit_topology import edit, matches, resolve, results
from tests.test_formo_model_files import example, native_query
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import guest


DIVIDE = "formo.solid.divide"
POINTS = [[0, 1500, 750], [6000, 1500, 750]]


def painted():
    panel, = example("span-panels")
    attrs = {
        "edges": [dict(v, edge=i) for i, v in zip([8, 9], ATTRS["edges"])],
        "faces": [ATTRS["faces"][0], dict(ATTRS["faces"][0], face=1, material="深蓝",
                                         back_material="砂岩"), {"face": 2, "material": "砂岩"}],
    }
    return dict(panel, attributes=attrs)


def across():
    return {"kind": "cut_across", "faces": [0, 1, 2],
            "ends": [{"edge": e, "parameter": .5} for e in (7, 3)], "join_crossings": True}


def verify(graph):
    mesh, attrs = graph["definitions"][-1], graph["attributes"][-1]
    assert [len(mesh[k]) for k in ("points", "edges", "faces")] == [12, 17, 6]
    old = painted()["attributes"]
    assert attrs["faces"] == old["faces"] + [dict(f, face=i+3) for i, f in enumerate(old["faces"])]
    assert attrs["edges"] == old["edges"] + [dict(e, edge=i+12) for i, e in enumerate(old["edges"])]
    for x in (2., 4.):
        v = mesh["points"].index([x, 1.5, .75])
        assert sum(v in e for e in mesh["edges"]) == sum(v in f[0] for f in mesh["faces"]) == 4


def test_stroke_preserves_edge_paint_vertex_dimensions_and_original_references(tmp_path):
    cli, _ = binaries()
    source, direct, plugin, via = [tmp_path / f"{s}.fm" for s in ["标注", "命令", "插件", "保存"]]
    ref = {"ref": "line"}
    args = [*SETUP[:4], painted(), read(ref)]
    seed = tmp_path / "三分区.fm"
    original = execute_cli([cli, "run", "--output", seed], recipe("apply", args))
    handle = original["results"][-1]["instances"][0]["handle"]
    t = {"id": handle["path"][0]}
    add = {"op": "add_dimension", "target": t, "offset": [-250, 0, 0],
           "binding": {"kind": "vertices", "vertices": [1, 6], "expected": handle}}
    execute_cli([cli, "run", "--open", seed, "--output", source], recipe("apply", [add]))
    refs = resolve(t, handle, ("face", 0), ("face", 1), ("face", 2),
                   ("edge", 8), ("edge", 9), ("vertex", 1), ("vertex", 6))
    look = [read(t), refs, {"op": "list_dimensions", "limit": 4}, edges(t, [2000, 1500, 750])]
    observation = native_query(cli, source, look)
    command = edit(t, across(), handle)
    made = execute_cli([cli, "run", "--open", source, "--output", direct], recipe("apply", [command]))
    after = native_query(cli, direct, look)
    verify(after[0])
    assert [state for state, _ in matches(after[1])] == ["ambiguous"] * 5 + ["unique"] * 2
    width, = after[2]["items"]
    assert width["length_m"] == pytest.approx(3 * 1.25 ** .5)
    assert width["anchors_m"] == observation[2]["items"][0]["anchors_m"]
    assert after[3]["items"][0]["multiple_edges"]
    params = {"handle": handle, "face": 0, "across": [1, 2],
              "points_mm": POINTS, "join_crossings": True}
    flags = ["--open", source, "--plugin", guest()]
    via_sdk = execute_cli([cli, "run", *flags, "--command", DIVIDE, "--output", plugin],
                          dict(action="apply", arguments=params))
    assert via_sdk["plugin"]["data"]["ends"] == across()["ends"]
    assert via_sdk["results"] == made["results"] and plugin.read_bytes() == direct.read_bytes()
    with connect(*flags) as call:
        base = call(body=recipe("query"))["revision"]
        denied = call(DIVIDE, dict(action="apply", arguments=params, base=base))
        assert not denied["ok"] and not denied["events"]
    with connect(*flags, "--allow-modeling", "--allow-save", "--output", via) as call:
        start = call(body=recipe("query", look))
        base = start["revision"]
        for path in [[], [2], [1, 0, 2]]:
            bad = call(DIVIDE, dict(action="apply", arguments=dict(params, across=path), base=base))
            assert not bad["ok"] and not bad["events"]
        bad = call(body=recipe("apply", [command, command], base))
        assert bad["error"]["code"] == "conflict" and bad["error"]["step"] == 1
        dry = call(DIVIDE, dict(action="preview", arguments=params))
        assert not dry["events"] and dry["results"] == made["results"]
        assert call(body=recipe("query", look)) == start
        done = call(DIVIDE, dict(action="apply", arguments=params, base=base))
        assert done["results"] == dry["results"] and len(done["events"]) == 1
        assert call(body=recipe("query", look))["results"] == after
        stale = call(DIVIDE, dict(action="apply", arguments=params, base=done["revision"]))
        assert stale["error"]["code"] == "conflict" and not stale["events"]
        back = call(body=recipe("undo", base=done["revision"]))
        assert call(body=recipe("query", look))["results"] == observation
        redo = call(body=recipe("redo", base=back["revision"]))
        assert call(body=recipe("query", look))["results"] == after
        assert call("save_document", {"base": redo["revision"]})["saved"]
    assert via.read_bytes() == direct.read_bytes()


@pytest.mark.parametrize("whole", [True, False])
def test_mirrored_shared_stroke_respects_scope_layers_and_undo(document, tmp_path, whole):
    from formats import igz

    cli, _ = binaries()
    raw = painted()
    setup = [*SETUP[:4], dict(SETUP[4], mesh=raw["mesh"], attributes=raw["attributes"]), *SETUP[5:8]]
    results(document, setup)
    a, b = document.scene.groups
    targets = [{"id": item.uid} for item in (a, b)]
    query = [read(*targets)]
    original, = results(document, query, "query")
    saved, final = [tmp_path / f"{k}.fm" for k in ["镜像", "分割"]]
    igz.save_scene(document.scene, saved)
    command = change(targets[1], across(), original["instances"][1]["handle"], definition(2) if whole else PRIVATE)
    for layer in ["面板", "轮廓"]:
        for state in [dict(visible=False), dict(locked=True)]:
            invalid = apply(document, [dict(op="set_layer_state", name=layer, **state), command])
            assert not invalid["events"] and invalid["error"]["code"] == "layer"
            assert results(document, query, "query") == [original]
    steps = [command, *query]
    dry = results(document, steps, "preview")
    assert results(document, steps) == dry
    assert (a.mesh is b.mesh) == whole
    verify(dry[-1])
    if not whole:
        assert dry[-1]["definitions"][0] == original["definitions"][0]
        assert dry[-1]["attributes"][0] == original["attributes"][0]
    assert document.history.undo() and a.mesh is b.mesh
    assert results(document, query, "query") == [original]
    assert document.history.redo() and results(document, query, "query") == dry[1:]
    expected = execute_cli([cli, "run", "--open", saved, "--output", final], recipe("apply", steps))
    assert expected["results"] == dry and native_query(cli, final, query) == dry[1:]
