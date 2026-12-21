# SPDX-License-Identifier: GPL-3.0-or-later
"""Scoped delivery against the same 64 mixed transactions with real document owners."""

from contextlib import nullcontext
from hashlib import sha256
import json
from pathlib import Path
from time import monotonic

from agent import CLI, ENV, encode, pipe, recipe, server
from bulk_edits import edit
from instances import digest
from samples import process_memory, sample
from sdk_events import NAME

OWNER = "org.paper"


def exercise(bound):
    mode = "bound" if bound else "native"
    label = ENV["FORMO_AUDIT_LABEL"]
    old = label.startswith("before")
    observer = label.startswith("observer")
    with server(heartbeat=True) if bound else nullcontext((None, None, None, lambda: None)) as bridge:
        _, backend, env, refresh = bridge
        with pipe(True, env, extra_plugins=[ENV["FORMO_INFO_WASM"]]) as (call, proc):
            tick = 0.0

            def pulse():
                nonlocal tick
                if monotonic() - tick > 1:
                    refresh()
                    tick = monotonic()

            start = call(recipe())["revision"]
            shape = [
                {"op": "box", "as": "part", "size": [100, 100, 200]},
                {"op": "make_component", "target": {"ref": "part"}},
                {
                    "op": "place_instances",
                    "target": {"ref": "part"},
                    "origins": [[1000 * i, 0, 0] for i in range(1, 129)],
                },
            ]
            result = call(recipe(shape, "apply", start))
            assert result["ok"], result.get("error")
            parent, *ids = result["events"][0]["changes"]["created"]
            assert len(ids) == 128
            move = edit([{"id": uid} for uid in ids])
            revisions = [result["revision"]]
            events = []
            for i in range(64):
                pulse()
                owner = OWNER if i % 16 == 0 else OWNER + ".aux"
                put = {"op": "set_document_data", "plugin": owner, "value": {"step": i}}
                ops = [move, put]
                if i % 4 == 1:
                    library = OWNER if i % 32 == 1 else OWNER + ".aux"
                    ops.append(
                        {
                            "op": "put_resources",
                            "plugin": library,
                            "items": [
                                {
                                    "ref": {"type_key": library + ":sample", "resource_id": str(i)},
                                    "data_base64": "AQ==",
                                }
                            ],
                        }
                    )
                r = call(recipe(ops, "apply", revisions[-1]))
                assert r["ok"], r.get("error")
                (event,) = r["events"]
                assert event["changes"]["updated"] == ids
                events.append(event)
                revisions.append(r["revision"])
            base, head = revisions[0], revisions[-1]
            for tag, keys, topics, indices in [
                ("record", {"document_data": [OWNER]}, ["document_data"], list(range(0, 64, 16))),
                ("library", {"resource_libraries": [OWNER]}, ["resources"], [1, 33]),
                (
                    "union",
                    {"document_data": [OWNER], "resource_libraries": [OWNER]},
                    ["document_data", "resources"],
                    [0, 1, 16, 32, 33, 48],
                ),
                ("miss", {"document_data": ["org.other"]}, ["document_data"], []),
            ]:
                expected = {
                    "kind": "changes",
                    "items": [events[i] for i in indices],
                    "next": head,
                    "more": False,
                }
                criteria = {"topics": topics} if old else {"affected": keys}
                args = {"since": base, "limit": 64, "filter": criteria}
                direct = recipe([{"op": "changes_since", **args}], base=head)
                observe = {"action": "query", "base": head, "arguments": args}

                def fetch(_):
                    reply = call(observe, NAME) if observer else call(direct)
                    (page,) = reply["results"]
                    if old:
                        kept = [
                            e
                            for e in page["items"]
                            if any(
                                owner in e["changes"].get(field, [])
                                for field, names in keys.items()
                                for owner in names
                            )
                        ]
                        page = dict(page, items=kept)
                    return reply, page

                def verify(pair):
                    reply, page = pair
                    assert reply["ok"] and not reply["events"] and reply["revision"] == head
                    assert page == expected
                    if observer and indices:
                        stats = reply["plugin"]["data"]
                        assert reply["plugin"]["source_revision"] == head
                        assert stats["transactions"] == len(indices) and stats["objects"] == len(ids)
                    else:
                        assert "plugin" not in reply
                    return {"matches": len(indices), "digest": digest(page, [parent, *ids, *revisions])}

                pulse()
                reply, page = fetch(None)
                verify((reply, page))
                name = f"{mode}.{tag}"
                print(json.dumps({"wire": name, "structured_bytes": len(encode(reply))}))
                answer = sample(name, fetch, verify, pulse, version=label)
                assert "error" not in answer
            assert call(recipe())["revision"] == head
            for role, process in [("client", proc), ("workbench", backend)]:
                if process is not None:
                    print(json.dumps({"process": process_memory(process), "series": mode + "." + role}))


def main():
    print(
        json.dumps(
            {
                Path(k).name: sha256(Path(k).read_bytes()).hexdigest()
                for k in [CLI, ENV["FORMO_INFO_WASM"], ENV["FORMO_WALL_WASM"]]
            }
        )
    )
    for bound in (False, True):
        exercise(bound)


if __name__ == "__main__":
    main()
