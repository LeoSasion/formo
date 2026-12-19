# SPDX-License-Identifier: GPL-3.0-or-later
"""Repeated real placements. All checks and the workbench heartbeat are outside timing."""
from time import monotonic
from agent import recipe, report, routes
from instances import digest, TOOL
from samples import sample

GRID = {"origin": [4000, 0, 0], "counts": [25, 20, 10], "spacing": [4000, -4000, 3000]}


def exercise(name, call, guest=False, report_child=None, refresh=None):
    touched = 0.

    def begin():
        nonlocal touched
        if refresh and monotonic() - touched > 3:
            refresh()
            touched = monotonic()
        return rev

    rev = None
    begin()
    rev = call(recipe())["revision"]
    made = call(recipe([
        {"op": "cylinder", "radius": 200, "height": 2800, "segments": 768, "name": "Column", "as": "src"},
        {"op": "make_component", "target": {"ref": "src"}},
        {"op": "define_layer", "name": "East"}, {"op": "activate_layer", "name": "East"},
    ], "apply", rev))
    assert made["ok"]
    rev = made["revision"]
    uid, = made["events"][0]["changes"]["created"]
    t = {"id": uid}
    points = [[4000*(i % 25+1), -4000*(i//25 % 20), 3000*(i//500)] for i in range(5000)]
    base = {"op": "place_instances", "target": t}
    one = {"op": "instance", "target": t}
    all_rows = recipe([{"op": "list"}])
    before = call(all_rows)["results"]

    def bench(label, invoke, check):
        rec = sample(name + "." + label, invoke, check, begin)
        assert "digest" in rec
        return rec

    proofs = {}
    for case, count, steps, arguments in [
            ("individual", 128, [dict(one, origin=p) for p in points[:128]], None),
            ("compact", 128, [dict(base, origins=points[:128])],
             {"source_id": uid, "origins_mm": points[:128], "compact": True}),
            ("grid", 5000, [dict(base, grid=GRID)], {"source_id": uid, "grid_mm": GRID}),
            ("explicit", 5000, [dict(base, origins=points)], None)]:
        check = call(recipe(steps, "validate", begin()))
        assert check["ok"] and check["revision"] == rev
        dry = call(recipe(steps, "preview", rev))
        assert dry["ok"] and dry["revision"] == rev and not dry["events"]
        assert call(all_rows)["results"] == before

        def verify(r):
            nonlocal rev
            assert r["ok"] and len(r["events"]) == 1, r.get("error")
            changes = r["events"][0]["changes"]
            ids = changes["created"]
            assert len(set(ids)) == len(ids) == count and not changes["updated"]
            if case == "individual":
                assert [x["object"]["id"] for x in r["results"]] == ids
                assert all(o["object"]["prototype_id"] == uid for o in r["results"])
            else:
                assert r["results"] == [{"kind": "placements", "start": 0, "count": count,
                                         "prototype_id": uid, "first_id": ids[0], "last_id": ids[-1]}]
            last = {"id": ids[-1]}
            read = recipe([{"op": "find_objects", "filter": {"instances_of": last},
                            "offset": count, "limit": 1},
                           {"op": "get", "target": {"id": ids[0]}}, {"op": "measure", "target": last}])
            observed = call(read)["results"]
            page, first, measure = observed
            end, = page["items"]
            assert page["total"] == count + 1 and end["id"] == ids[-1]
            assert tuple(end["translation"]) == tuple(v / 1000 for v in points[count-1])
            assert first["object"]["id"] == ids[0] and tuple(first["object"]["translation"]) == (4., 0., 0.)
            assert end["layer"] == first["object"]["layer"] == "East"
            assert end["prototype_id"] == first["object"]["prototype_id"] == uid
            assert measure["geometry"]["faces"] == 770
            undo = call(recipe(action="undo", base=r["revision"]))
            assert undo["events"][0]["changes"]["removed"] == ids and call(all_rows)["results"] == before
            redo = call(recipe(action="redo", base=undo["revision"]))
            assert redo["events"][0]["changes"] == changes and call(read)["results"] == observed
            reset = call(recipe(action="undo", base=redo["revision"]))
            assert reset["ok"] and call(all_rows)["results"] == before
            rev = reset["revision"]
            return {"copies": count, "digest": digest([observed, changes], [uid, *ids])}

        direct = bench(case, lambda at: call(recipe(steps, "apply", at)), verify)
        assert proofs.setdefault(count, direct) == direct
        if guest and arguments:
            other = bench("plugin-" + case, lambda at: call(
                {"action": "apply", "base": at, "arguments": arguments}, TOOL), verify)
            assert other == direct

    broken = [dict(base, origins=[*points[:-1], [0, 0, 1e16]])]

    def aborted(r):
        assert not r["ok"] and not r["events"] and not r["results"] and r["revision"] == rev
        assert (r["error"]["code"], r["error"]["step"], r["error"]["item"]) == ("range", 0, 4999)
        restored = call(all_rows)["results"]
        assert restored == before
        return {"digest": digest([restored, r["error"]], [uid]), "copies": 0}

    bench("abort", lambda at: call(recipe(broken, "apply", at)), aborted)
    assert call(recipe(action="undo", base=rev))["ok"]
    assert call(all_rows)["results"][0]["total"] == 0
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise, heartbeat=True)
