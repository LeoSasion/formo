# SPDX-License-Identifier: GPL-3.0-or-later
"""One straight division passes through existing junctions without a new point."""
import pytest

from tests.test_formo_model_api import binaries, document, execute_cli, recipe  # noqa: F401
from tests.test_formo_model_attributes import read
from tests.test_formo_model_attribute_plugin import SETUP
from tests.test_formo_model_edit_topology import edit, matches, resolve, results
from tests.test_formo_model_files import native_query
from tests.test_formo_model_local_pull import PULL, ray, sight, pulling
from tests.test_formo_model_panel_pull import painted
from tests.test_formo_model_span import DIVIDE
from tests.test_formo_native_save import connect
from tests.test_formo_rust_sdk import guest


def verify(old, table):
    mesh, = table["definitions"]
    graph, = old["definitions"]
    assert mesh["points"] == graph["points"]
    assert mesh["edges"][:24] == graph["edges"] and len(mesh["edges"]) == 27
    assert len(mesh["faces"]) == 12
    assert sum(len(f[0]) == 3 for f in mesh["faces"]) == 6
    for xyz in [[1.25, 1, .5], [2.5, 2, 1]]:
        v = mesh["points"].index(xyz)
        assert sum(v in e for e in mesh["edges"]) == sum(v in f[0] for f in mesh["faces"]) == 6
    for i in [1, 2, 3, 5, 6, 7]:
        assert mesh["faces"][i] == graph["faces"][i]
    attrs, = table["attributes"]
    assert attrs["edges"] == old["attributes"][0]["edges"]
    assert attrs["faces"][:2] == old["attributes"][0]["faces"]
    assert len(attrs["faces"]) == 4


@pytest.mark.parametrize("reverse", [False, True])
def test_junction_has_one_vertex_per_crossing_and_keeps_the_other_panels_and_witnesses(tmp_path, reverse):
    cli, _ = binaries()
    plain, source, changed, sdk, raised = [tmp_path / f"{name}.fm" for name in
                                          ("原板", "尺寸", "命令分割", "接合", "续推")]
    initial = execute_cli([cli, "run", "--output", plain],
                          recipe("apply", [*SETUP[:4], painted(), read({"ref": "grid"})]))
    original = initial["results"][-1]
    mesh, = original["definitions"]
    handle = original["instances"][0]["handle"]
    target = {"id": handle["path"][0]}
    corners = [mesh["points"].index(xyz) for xyz in [[1.25, 1, .5], [2.5, 2, 1]]]
    dim = {"op": "add_dimension", "target": target, "offset": [0, 0, 150],
           "binding": {"kind": "vertices", "vertices": corners, "expected": handle}}
    execute_cli([cli, "run", "--open", plain, "--output", source], recipe("apply", [dim]))
    axis = [[0, 0, 0], [5000, 4000, 2000]]
    probes = [[625, 500], [1875, 1500], [3750, 3000]]
    if reverse:
        axis.reverse()
        probes.reverse()
    trail, = native_query(cli, source, [sight(target, *probes)])
    path = [p["face"] for p in trail["items"]]
    args = dict(handle=handle, face=path[0], across=path[1:], points_mm=axis, join_crossings=True)
    refs = resolve(target, handle, ("face", path[1]), ("face", 1),
                   ("edge", 0), *[("vertex", v) for v in corners])
    follow = [read(target), refs, dict(op="list_dimensions", limit=4), sight(target, [2100, 1300])]
    flags = ["--plugin", guest(), "--open", source]
    with connect(*flags, "--allow-modeling", "--allow-save", "--output", sdk) as call:
        start = call(body=recipe("query", follow))
        before, base = start["results"], start["revision"]
        for across in [[path[2]], [1, path[1], path[2]]]:
            denied = call(DIVIDE, dict(action="apply", arguments=dict(args, across=across), base=base))
            assert not denied["ok"] and not denied["events"]
        prep = call(DIVIDE, dict(action="preview", arguments=args))
        assert prep["ok"] and not prep["events"], prep
        ends = prep["plugin"]["data"]["ends"]
        command = edit(target, dict(kind="cut_across", faces=path, ends=ends, join_crossings=True), handle)
        invalid = call(body=recipe("apply", [command, command], base))
        assert invalid["error"]["step"] == 1 and not invalid["events"]
        assert call(body=recipe("query", follow)) == start
        reply = call(DIVIDE, dict(action="apply", arguments=args, base=base))
        assert reply["results"] == prep["results"] and len(reply["events"]) == 1
        after = call(body=recipe("query", follow))["results"]
        verify(before[0], after[0])
        assert matches(after[1]) == [("ambiguous", [path[1], 10]), ("unique", [1]),
                                      ("unique", [0]), *[("unique", [v]) for v in corners]]
        assert before[2]["items"][0]["anchors_m"] == [mesh["points"][v] for v in corners]
        assert before[2]["items"][0]["anchors_m"] == after[2]["items"][0]["anchors_m"]
        undo = call(body=recipe("undo", base=reply["revision"]))
        assert call(body=recipe("query", follow))["results"] == before
        redo = call(body=recipe("redo", base=undo["revision"]))
        assert call("save_document", {"base": redo["revision"]})["saved"]
    execute_cli([cli, "run", "--open", source, "--output", changed], recipe("apply", [command]))
    assert changed.read_bytes() == sdk.read_bytes()
    assert native_query(cli, sdk, follow) == after
    hit = after[3]["items"][0]
    cap, = after[3]["targets"]
    pull = dict(handle=cap, ray_mm=ray([2100, 1300]), distance_mm=223.6068)
    lifted = execute_cli([cli, "run", "--open", sdk, "--plugin", guest(), "--command", PULL,
                          "--output", raised], dict(action="apply", arguments=pull))
    assert len(lifted["events"]) == 1 and lifted["plugin"]["data"]["face"] == hit["face"]
    table, _, labels, _ = native_query(cli, raised, follow)
    assert labels["items"][0]["anchors_m"] == before[2]["items"][0]["anchors_m"]
    assert [len(table["definitions"][0][k]) for k in ("points", "edges", "faces")] == [19, 33, 15]


def test_same_junction_edit_in_the_transition_host(document):
    ref = {"ref": "grid"}
    setup = [*SETUP[:4], painted(), read(ref)]
    first = results(document, setup, "preview")[-1]
    mesh, = first["definitions"]

    def end(face, xyz):
        n = mesh["points"].index(xyz)
        ring = mesh["faces"][face][0]
        i, pair = next((i, e) for i, e in enumerate(mesh["edges"]) if n in e and set(e) <= set(ring))
        return {"edge": i, "parameter": pair.index(n)}

    ends = [end(0, [0, 0, 0]), end(8, [5, 4, 2])]
    diagonal = edit(ref, dict(kind="cut_across", faces=[0, 4, 8], ends=ends, join_crossings=True))
    batch = [*setup, diagonal, read(ref), sight(ref, [2100, 1300])]
    dry = results(document, batch, "preview")
    verify(first, dry[-2])
    face = dry[-1]["items"][0]["face"]
    final = results(document, [*batch, pulling(ref, None, face, 223.6068), read(ref)])
    verify(first, final[-4])
    assert len(final[-1]["definitions"][0]["faces"]) == 15
    assert document.history.undo() and not document.scene.groups and document.history.redo()
