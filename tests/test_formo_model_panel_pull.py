# SPDX-License-Identifier: GPL-3.0-or-later
"""Select real regions of a divided sheet and keep editing after a file reopen."""
import math

import pytest

from tests.test_formo_model_api import apply, binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_attribute_plugin import ATTRS, SETUP
from tests.test_formo_model_attributes import read
from tests.test_formo_model_component_topology import PRIVATE, change, definition
from tests.test_formo_model_edit_topology import matches, resolve, results
from tests.test_formo_model_files import example, native_query
from tests.test_formo_model_local_pull import PULL, pulling, ray, sight
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import guest


CENTER = [1875, 1500]
LIFT = 223.6068
PAINT = ATTRS["faces"][0]


def painted():
    grid, = example("inclined-grid")
    return dict(grid, attributes={"faces": [PAINT, dict(PAINT, face=4)], "edges": ATTRS["edges"]})


def profile(table, instance, count):
    entry = table["instances"][instance]
    index = entry["definition"]
    mesh = table["definitions"][index]
    attrs = table["attributes"][index]
    assert [len(mesh[k]) for k in ("points", "edges", "faces")] == [20, 32, count]
    assert attrs["edges"] == ATTRS["edges"]
    return mesh, attrs


def test_select_lift_reload_and_retract_inside_a_colored_partition(tmp_path):
    cli, _ = binaries()
    plain, source, raised, saved = [tmp_path / f"{k}.fm" for k in ["九格", "锚点", "凸起", "再次推拉"]]
    ref = {"ref": "grid"}
    initial = execute_cli([cli, "run", "--output", plain],
                          recipe("apply", [*SETUP[:4], painted(), read(ref), sight(ref, CENTER)]))
    original, picked = initial["results"][-2:]
    handle, = picked["targets"]
    t = {"id": handle["path"][0]}
    area = picked["items"][0]["face"]
    mesh = original["definitions"][0]
    seam = [mesh["points"].index(p) for p in ([1.25, 1, .5], [2.5, 1, .5])]
    dimension = {"op": "add_dimension", "target": t, "offset": [0, -200, 0],
                 "binding": {"kind": "vertices", "vertices": seam, "expected": handle}}
    execute_cli([cli, "run", "--open", plain, "--output", source], recipe("apply", [dimension]))
    refs = resolve(t, handle, ("face", area), ("edge", 0), *[("vertex", v) for v in seam])
    view = [read(t), refs, {"op": "list_dimensions", "limit": 3},
            sight(t, CENTER, [625, 500], [3750, 1500], [1250, 1000])]
    begin = native_query(cli, source, view)
    base_dim, = begin[2]["items"]
    args = dict(handle=handle, ray_mm=ray(CENTER), distance_mm=LIFT)
    flags = ["--plugin", guest()]
    with connect("--open", source, *flags) as call:
        denied = call(PULL, dict(action="apply", arguments=args))
        assert denied["error"]["code"] == "permission" and not denied["events"]
    expected = begin
    for i, (path, dest, delta) in enumerate([(source, raised, LIFT), (raised, saved, -LIFT/2)]):
        old = expected
        current, = old[3]["targets"]
        command = pulling(t, current, old[3]["items"][0]["face"], delta)
        native = tmp_path / f"direct-{i}.fm"
        direct = execute_cli([cli, "run", "--open", path, "--output", native],
                             recipe("apply", [command]))
        expected = native_query(cli, native, view)
        mesh, attrs = profile(expected[0], 0, 13)
        assert attrs["faces"][:2] == [PAINT, dict(PAINT, face=area)]
        assert attrs["faces"][2:] == [dict(face=n, material="砂岩") for n in range(9, 13)]
        assert matches(expected[1]) == [("unique", [v]) for v in [area, 0, *seam]]
        label, = expected[2]["items"]
        assert label["length_m"] == 1.25 and label["anchors_m"] == base_dim["anchors_m"]
        hits = expected[3]["items"]
        assert hits[0]["face"] == area
        for hit, projection in zip(hits[:3], [LIFT/(i+1), 0, 0], strict=True):
            _, y, z = hit["point"]
            assert (2*z-y)*1000/math.sqrt(5) == pytest.approx(projection, abs=.001)
        if i:
            assert mesh["edges"] == old[0]["definitions"][0]["edges"]
            assert mesh["faces"] == old[0]["definitions"][0]["faces"]
            assert expected[0]["attributes"] == old[0]["attributes"]
        params = dict(args, handle=current, distance_mm=delta)
        with connect("--open", path, *flags, "--allow-modeling", "--allow-save", "--output", dest) as call:
            start = call(body=recipe("query", view))
            assert start["results"] == old
            base = start["revision"]
            aborted = call(body=recipe("apply", [command, command], base))
            assert aborted["error"]["code"] == "conflict" and not aborted["events"]
            if not i:
                on_edge = dict(params, ray_mm=ray([1250, 1500]))
                denied = call(PULL, dict(action="apply", arguments=on_edge, base=base))
                assert denied["error"]["code"] == "ambiguous" and not denied["events"]
            else:
                for bad, code in [(dict(params, keep_base=True), "pull_scope"),
                                  (dict(params, distance_mm=-LIFT), "pull_depth")]:
                    denied = call(PULL, dict(action="apply", arguments=bad, base=base))
                    assert denied["error"]["code"] == code and not denied["events"]
            dry = call(PULL, dict(action="preview", arguments=params))
            assert dry["results"] == direct["results"] and not dry["events"]
            assert call(body=recipe("query", view)) == start
            made = call(PULL, dict(action="apply", arguments=params, base=base))
            assert made["results"] == dry["results"] and len(made["events"]) == 1
            assert call(body=recipe("query", view))["results"] == expected
            stale = call(PULL, dict(action="apply", arguments=params, base=made["revision"]))
            assert stale["error"]["code"] == "conflict" and not stale["events"]
            undo = call(body=recipe("undo", base=made["revision"]))
            assert call(body=recipe("query", view))["results"] == old
            redo = call(body=recipe("redo", base=undo["revision"]))
            assert call("save_document", {"base": redo["revision"]})["saved"]
        assert dest.read_bytes() == native.read_bytes()

@pytest.mark.parametrize("whole", [False, True])
@pytest.mark.parametrize("distance", [-300, 300])
def test_mirrored_corner_keeps_the_base_seam_and_respects_layer_and_scope(document, tmp_path,
                                                                        whole, distance):
    from formats import igz

    cli, _ = binaries()
    raw = painted()
    setup = [*SETUP[:4], dict(SETUP[4], mesh=raw["mesh"], attributes=raw["attributes"]),
             *SETUP[5:8]]
    results(document, setup)
    a, b = document.scene.groups
    targets = [{"id": item.uid} for item in (a, b)]
    look = [read(*targets)]
    original, = results(document, look, "query")
    h = original["instances"][1]["handle"]
    scope = definition(2) if whole else PRIVATE
    command = change(targets[1], dict(kind="pull_face", face=0, distance=distance), h, scope)
    for layer in ("面板", "轮廓"):
        for state in (dict(visible=False), dict(locked=True)):
            denied = apply(document, [dict(op="set_layer_state", name=layer, **state), command])
            assert not denied["events"] and denied["error"]["code"] == "layer"
            assert results(document, look, "query") == [original]
    seed, model, wasm = [tmp_path / f"{name}.fm" for name in ("起点", "镜像", "按射线推拉")]
    igz.save_scene(document.scene, seed)
    refs = resolve(targets[1], h, ("face", 0), ("face", 4), ("edge", 0), ("vertex", 0))
    stages = [command, *look, refs]
    dry = results(document, stages, "preview")
    assert results(document, stages) == dry
    assert (a.mesh is b.mesh) == whole
    assert matches(dry[2]) == [("ambiguous", [0, 9]), ("unique", [4]),
                                ("unique", [0]), ("unique", [0])]
    shell, attrs = profile(dry[1], 1, 14)
    if not whole:
        assert dry[1]["definitions"][0] == original["definitions"][0]
        assert dry[1]["attributes"][0] == original["attributes"][0]
    assert shell["faces"][1:9] == original["definitions"][0]["faces"][1:]
    assert attrs["faces"][:3] == [
        dict(PAINT, material="深蓝", back_material="砂岩") if distance > 0 else PAINT,
        dict(PAINT, face=4), dict(PAINT, face=9)]
    assert document.history.undo() and a.mesh is b.mesh
    assert results(document, look, "query") == [original]
    assert document.history.redo() and results(document, look, "query") == [dry[1]]
    direct = execute_cli([cli, "run", "--open", seed, "--output", model], recipe("apply", stages))
    assert direct["results"] == dry and native_query(cli, model, look) == [dry[1]]
    args = dict(handle=h, scope=scope, ray_mm=ray([4375, 500]), distance_mm=distance)
    by_ray = execute_cli([cli, "run", "--open", seed, "--output", wasm, "--plugin", guest(),
                          "--command", PULL], dict(action="apply", arguments=args))
    assert by_ray["plugin"]["data"]["face"] == 0 and len(by_ray["events"]) == 1
    assert native_query(cli, wasm, look) == [dry[1]]
