# SPDX-License-Identifier: GPL-3.0-or-later
"""One live document at a time. Compare counts, ordered totals and complete reports."""
from hashlib import sha256
from time import monotonic

from agent import encode_sorted, pipe, recipe, report, server
from samples import sample


def workload(case):
    specs = {
        "slab": ({"op": "polygon", "vertices": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]],
                  "holes": [[[2000, 1000], [2000, 3000], [4000, 3000], [4000, 1000]]]}, 1, 1),
        "boxes": ({"op": "box", "size": [1000, 1500, 3000]}, 30, 30),
        "columns": ({"op": "cylinder", "radius": 500, "height": 3000, "segments": 128}, 10, 10),
        "wires": ({"op": "linework", "points": [[i*4, i % 2 * 20, i*3] for i in range(257)]}, 8, 8),
    }
    shape, nx, ny = specs[case]
    base = {"ref": "unit"}
    steps = [{"op": "define_material", "name": "梁,一层", "rgb": [213, 88, 66]},
             {"op": "define_layer", "name": "统计"}, {"op": "activate_layer", "name": "统计"},
             dict(shape, **{"as": "unit"})]
    if case == "slab":
        return steps + [{"op": "extrude", "target": base, "height": 250},
                        {"op": "paint", "target": base, "material": "梁,一层"}]
    selection = {"filter": {"layer": "统计"}, "expected": 1+nx*ny}
    steps += [{"op": "make_component", "target": base},
              {"op": "place_instances", "target": base, "grid": {
                  "origin": [2000, 0, 0], "counts": [nx, ny, 1], "spacing": [2000, 2000, 0]}}]
    if case != "wires":
        steps.append({"op": "edit_objects", "targets": selection,
                      "edit": {"op": "paint", "material": "梁,一层"}})
    return steps


CASES = ("slab", "boxes", "columns", "wires")
FIELDS = ("geometry", "materials", "layers", "bim")


def exercise(entry, call, info, refresh=None):
    last = 0.

    def setup():
        nonlocal last
        if refresh and monotonic() - last > .6:
            refresh()
            last = monotonic()

    for case in CASES:
        setup()
        created = call(recipe(workload(case), "apply", call(recipe())["revision"]))
        assert created["ok"], created.get("error")
        rev = created["revision"]
        ids = created["events"][0]["changes"]["created"]
        count = {"slab": 1, "boxes": 901, "columns": 101, "wires": 65}[case]
        assert len(set(ids)) == count

        def check(full):
            value = {key: full[key] for key in FIELDS}
            g = value["geometry"]
            assert (g["classic_groups"], g["instances"]) == ((1, 0) if case == "slab" else (0, count))
            assert g["total_faces"] == g["group_faces"] == {
                "slab": 10, "boxes": 6, "columns": 130, "wires": 0}[case]*count
            assert g["total_edges"] == g["group_edges"] == {
                "slab": 24, "boxes": 12, "columns": 384, "wires": 256}[case]*count
            assert g["total_verts"] == g["group_verts"] == {
                "slab": 16, "boxes": 8, "columns": 256, "wires": 257}[case]*count
            assert g["tri_count"] == {"slab": 20, "boxes": 12, "columns": 508, "wires": 0}[case]*count
            assert [layer["name"] for layer in value["layers"]] == ["Layer 0", "统计"]
            assert not value["bim"]
            if case == "wires":
                assert not value["materials"]
            else:
                row, = value["materials"]
                assert row["faces"] == g["total_faces"] and row["label"] == "梁,一层"
                if case == "boxes":
                    assert row["area"] == count * 18
                if case == "slab":
                    assert row["area"] == 47.
            assert (set(full) == set(FIELDS)) == (entry == "bound")
            return {"placements": count, "digest": sha256(encode_sorted(value)).hexdigest(),
                    "full": sha256(encode_sorted(full)).hexdigest()}

        result = sample(entry + "." + case, lambda _: info(), check, setup)
        assert "digest" in result
        setup()
        assert call(recipe())["revision"] == rev
        undo = call(recipe([], "undo", rev))
        assert undo["ok"] and undo["events"][0]["changes"]["removed"] == ids
        assert not call(recipe([{"op": "list"}]))["results"][0]["items"]


def run():
    from scripts import workbench_model_api, workbench_model_info
    from scripts.formo_workbench import Document

    doc = Document()
    try:
        exercise("live", lambda body: workbench_model_api.execute(doc, body, allow_edit=True),
                 lambda: workbench_model_info.snapshot(doc.scene))
    finally:
        doc.close()
    with server(heartbeat=True) as (http, backend, env, refresh):
        exercise("http", http, lambda: http(None, "model-info"), refresh)
        report(backend, "server", "http")
        with pipe(True, env) as (remote, proc):
            exercise("bound", remote, lambda: remote({}, "query_model"), refresh)
            report(proc, "native", "bound")
        report(backend, "server", "bound")


if __name__ == "__main__":
    run()
