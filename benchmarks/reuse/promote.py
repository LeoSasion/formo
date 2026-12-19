# SPDX-License-Identifier: GPL-3.0-or-later
"""Convert a previously saved group and place copies through the public model API."""
from agent import recipe, report, routes
from instances import digest, TOOL
from profiles import courtyard
from samples import sample


def exercise(name, call, guest=False, report_child=None):
    rev = call(recipe())["revision"]

    def bench(label, run, verify):
        record = sample(name + "." + label, run, verify, lambda: rev)
        assert "digest" in record
        return record

    for label, shape, copies in [
            ("shared", {"op": "cylinder", "radius": 200, "height": 3000, "segments": 768}, 128),
            ("private", {"op": "cylinder", "radius": 200, "height": 3000, "segments": 96}, 8),
            ("lift", courtyard()[0], 32)]:
        private = label == "private"
        init = call(recipe([{"op": "define_layer", "name": "Unit"}, {"op": "activate_layer", "name": "Unit"},
                            dict(shape, **{"as": "src", "name": "Source"}),
                            {"op": "define_material", "name": "Clay", "rgb": [125, 80, 65]},
                            {"op": "paint", "target": {"ref": "src"}, "material": "Clay"}], "apply", rev))
        assert init["ok"], init.get("error")
        rev = init["revision"]
        uid, = init["events"][0]["changes"]["created"]
        t = {"id": uid}
        original = [{"op": "list"}, {"op": "measure", "target": t}]
        before = call(recipe(original))["results"]
        assert before[0]["total"] == 1 and before[0]["items"][0].get("prototype_id") is None
        origins = [[i % 16 * 14000, i // 16 * 10000, 5000] for i in range(copies)]
        steps = [{"op": "make_component", "target": t}]
        for i, v in enumerate(origins):
            steps.append({"op": "instance", "target": t, "origin": v, "as": f"copy{i}"})
            if private:
                steps.append({"op": "make_unique", "target": {"ref": f"copy{i}"}})
        if label == "lift":
            steps.insert(0, {"op": "extrude", "target": t, "height": 250})
            steps.append({"op": "make_unique", "target": t})
        assert call(recipe(steps, "validate", rev))["ok"]
        assert call(recipe(steps, "preview", rev))["ok"]
        assert call(recipe(original))["results"] == before

        def verify(reply):
            nonlocal rev
            assert reply["ok"] and len(reply["events"]) == 1, reply.get("error")
            changes = reply["events"][0]["changes"]
            created = changes["created"]
            ids = [uid, *created]
            assert changes["updated"] == [uid] and len(set(ids)) == len(ids) == copies + 1
            end = {"id": created[-1]}
            read = [{"op": "find_objects", "filter": {"instances_of": end}, "limit": 1},
                    {"op": "measure", "target": end}, {"op": "inspect", "target": end},
                    {"op": "inspect", "target": t}, {"op": "list", "limit": 1}]
            check = call(recipe(read))["results"]
            family, measure, last, source, first = check
            assert family["total"] == (1 if private else copies + (label == "shared"))
            owner = created[-1] if private else (created[0] if label == "lift" else uid)
            assert family["items"][0]["id"] == family["items"][0]["prototype_id"] == owner
            head = first["items"][0]
            assert head["id"] == head["prototype_id"] == uid
            assert head["material"] == "Clay" and head["layer"] == "Unit"
            assert measure["geometry"]["faces"] == {"shared": 770, "lift": 16, "private": 98}[label]
            assert last["topology"]["watertight"] and last["topology"] == source["topology"]
            undo = call(recipe(action="undo", base=reply["revision"]))
            assert undo["ok"] and call(recipe(original))["results"] == before
            redo = call(recipe(action="redo", base=undo["revision"]))
            assert redo["ok"] and redo["events"][0]["changes"] == changes
            assert call(recipe(read))["results"] == check
            reset = call(recipe(action="undo", base=redo["revision"]))
            assert reset["ok"] and call(recipe(original))["results"] == before
            rev = reset["revision"]
            return {"digest": digest([reply["results"], check], ids), "copies": copies}

        direct = bench(label, lambda base: call(recipe(steps, "apply", base)), verify)
        if guest and label != "lift":
            args = {"source_id": uid, "promote": True, "origins_mm": origins, "independent": private}
            wrapped = bench("plugin-" + label, lambda base: call(
                {"action": "apply", "base": base, "arguments": args}, TOOL), verify)
            assert direct == wrapped
        if label == "shared":
            bad = [*steps, steps[0]]

            def aborted(reply):
                assert not reply["ok"] and reply["revision"] == rev
                assert not reply["results"] and not reply["events"]
                assert reply["error"]["step"] == len(steps) and reply["error"]["code"] == "already_component"
                restored = call(recipe(original))["results"]
                assert restored == before
                return {"digest": digest(restored, [uid]), "copies": 0}

            bench("abort", lambda base: call(recipe(bad, "apply", base)), aborted)
        clear = call(recipe(action="undo", base=rev))
        assert clear["ok"] and call(recipe([{"op": "list"}]))["results"][0]["total"] == 0
        rev = clear["revision"]
    if report_child:
        report(report_child, "native", name)


if __name__ == "__main__":
    routes(exercise)
