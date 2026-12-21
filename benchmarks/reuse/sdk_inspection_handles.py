# SPDX-License-Identifier: GPL-3.0-or-later
"""MCP plugin inspection followed by a verified alignment proposal, with no mutations."""

import json
from contextlib import nullcontext
from hashlib import sha256
from pathlib import Path

from agent import CLI, ENV, encode_sorted, recipe, pipe, server
from samples import process_memory, sample


def run(bound, copies, faces):
    old = ENV["FORMO_AUDIT_LABEL"].startswith("before")
    mode = "bound" if bound else "native"
    plugin = ENV["FORMO_SOLIDS_WASM"]
    mesh = {
        "points": [[100 * x, y, 0] for x in range(faces + 1) for y in [0, 100]],
        "faces": [[[i, i + 2, i + 3, i + 1]] for i in range(0, 2 * faces, 2)],
    }
    mesh["faces"][-1][0].reverse()
    ops = [{"op": "build_mesh", "origin": [0, i * 200, 0], "mesh": mesh} for i in range(copies)]
    with server(heartbeat=True) if bound else nullcontext((None, None, None, lambda: None)) as bridge:
        _, backend, env, refresh = bridge
        with pipe(True, env, extra_plugins=[plugin]) as (call, proc):
            made = call(recipe(ops, "apply", call(recipe())["revision"]))
            assert made["ok"], made.get("error")
            head = made["revision"]
            ids = made["events"][0]["changes"]["created"]
            assert len(ids) == copies
            targets = [{"id": i} for i in ids]
            lookup = recipe([{"op": "inspect_skin", "targets": targets}], base=head)
            check = {"action": "query", "base": head, "arguments": {"targets": targets}}
            if not old:
                check["arguments"]["with_handles"] = True

            def execute(_):
                report = call(check, "formo.solid.inspect")
                additional = call(lookup) if old else None
                rows = (additional["results"][0] if old else report["plugin"]["data"])["instances"]
                seeds = [{"handle": item["handle"], "face": 0} for item in rows]
                result = call(
                    {"action": "query", "base": head, "arguments": {"seeds": seeds}}, "formo.solid.align"
                )
                return report, additional, seeds, result

            def verify(value):
                report, additional, seeds, result = value
                for reply in (report, result):
                    assert reply["ok"] and not reply["events"] and not reply["results"], reply.get(
                        "error"
                    )
                    assert reply["revision"] == reply["plugin"]["source_revision"] == head
                data = report["plugin"]["data"]
                if old:
                    assert (
                        additional["ok"] and additional["revision"] == head and not additional["events"]
                    )
                    assert data["definitions"] == additional["results"][0]["definitions"]
                assert len(data["definitions"]) == len(seeds) == copies
                assert [r["id"] for r in data["instances"]] == ids
                assert all(r["editable"] for r in data["instances"])
                assert [r["definition"] for r in data["instances"]] == list(range(copies))
                assert all(
                    d["faces"] == faces
                    and d["edges"] == 3 * faces + 1
                    and len(d["same_direction"]) == 1
                    and len(d["boundary"]) == 2 * faces + 2
                    and not d["loose"]
                    and not d["non_manifold"]
                    for d in data["definitions"]
                )
                assert [s["handle"]["path"] for s in seeds] == [[uid] for uid in ids]
                patches = result["plugin"]["data"]["patches"]
                assert patches == [
                    {"id": uid, "reference": 0, "reverse": [faces - 1], "connected": faces} for uid in ids
                ]
                digest = sha256(
                    encode_sorted([data["definitions"], [s["handle"]["stamp"] for s in seeds]])
                ).hexdigest()
                return {"digest": digest, "patches": copies, "reverse": [faces - 1]}

            name = f"{mode}.{copies}x{faces}"
            answer = sample(
                name, execute, verify, refresh, version=ENV["FORMO_AUDIT_LABEL"], requests=3 if old else 2
            )
            assert "error" not in answer
            assert call(recipe())["revision"] == head
            for label, p in [("client", proc), ("workbench", backend)]:
                if p is not None:
                    print(
                        json.dumps(
                            {"process": process_memory(p), "series": name + "." + label, "faces": faces}
                        )
                    )


def main():
    print(
        json.dumps(
            {
                Path(k).name: sha256(Path(k).read_bytes()).hexdigest()
                for k in [CLI, ENV["FORMO_SOLIDS_WASM"], ENV["FORMO_WALL_WASM"]]
            }
        )
    )
    for bound in [False, True]:
        for size in [(1, 2), (32, 2), (1, 512)]:
            run(bound, *size)


if __name__ == "__main__":
    main()
