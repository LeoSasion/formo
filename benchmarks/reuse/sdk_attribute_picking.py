# SPDX-License-Identifier: GPL-3.0-or-later
"""Keep a live undo history while repainting and picking the opposite occurrence."""

from agent import pipe, recipe, report
from sdk_attributes import setup
from samples import sample


def exercise(call):
    faces = 2048
    steps, attrs = setup(faces, 3 * faces + 1)
    attrs["edges"] = attrs["edges"][:1]
    attrs["faces"] = attrs["faces"][:1]
    init = call(recipe(steps, "apply", call(recipe())["revision"]))
    assert init["ok"], init.get("error")
    ids = init["events"][0]["changes"]["created"]
    assert len(set(ids)) == len(ids) == 64
    target = {"id": ids[0]}
    sibling = {"id": ids[-1]}
    revision = init["revision"]
    read = {"op": "read_meshes", "targets": [target], "with_attributes": True}
    probe = {
        "op": "cast_rays",
        "targets": [sibling],
        "rays": [
            {"origin": [100 * (faces - 1 - i) + 50, 63_100, 1_000], "direction": [0, 0, -1]}
            for i in range(16)
        ],
    }
    original, rays = call(recipe([read, probe], base=revision))["results"]
    handle = original["instances"][0]["handle"]
    for i, hit in enumerate(rays["items"]):
        assert (hit["id"], hit["face"], hit["distance_m"]) == (ids[-1], faces - 1 - i, 1)
    change = {
        "op": "edit_topology",
        "target": target,
        "scope": {"kind": "definition", "expected": len(ids)},
        "edit": {"kind": "set_attributes", "attributes": {"faces": [{"face": faces - 1}]}},
    }
    row = change["edit"]["attributes"]["faces"][0]

    def cycle(_):
        nonlocal revision, handle
        results = []
        for i in range(16):
            row["material"] = "Stone" if i % 2 else "Line"
            change["expected"] = handle
            reply = call(recipe([change], "apply", revision))
            revision = reply["revision"]
            handle = reply["results"][0]["handle"]
            results.append((reply, call(recipe([probe], base=revision))))
        return results

    def check(results):
        assert len(results) == 16
        stamps = set()
        for commit, pick in results:
            assert commit["ok"] and commit["revision"] == pick["revision"]
            assert len(commit["events"]) == 1 and set(commit["events"][0]["changes"]["updated"]) == set(
                ids
            )
            stamps.add(commit["results"][0]["handle"]["stamp"])
            assert pick["ok"] and not pick["events"] and pick["results"] == [rays]
        assert len(stamps) == 16
        now = call(recipe([read], base=revision))["results"][0]
        assert now["definitions"] == original["definitions"]
        assert now["attributes"] == [dict(attrs, faces=[*attrs["faces"], dict(row, material="Stone")])]
        assert now["instances"][0]["handle"] == handle
        return {"faces": faces, "shared": len(ids), "edits": len(results), "rays": len(results) * 16}

    assert sample("mcp.repeated_paint_and_pick", cycle, check)["rays"] == 256


def main():
    with pipe(True) as (call, proc):
        exercise(call)
        report(proc, "native", "repeated_paint_and_pick")


if __name__ == "__main__":
    main()
