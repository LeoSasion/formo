# SPDX-License-Identifier: GPL-3.0-or-later
"""Commit through one route and wake a public Rust observer over stdio."""
from contextlib import nullcontext

from agent import ENV, recipe, report, server
from samples import sample
from tests.test_formo_model_notifications import BOX, NOTICE, URI, client
from tests.test_formo_model_observers import NAME, info, read as activity


def measure(scope):
    bound = scope != "local"
    with (server(heartbeat=True) if bound else nullcontext(None)) as bridge:
        flags, env = ["--plugin", info(), "--compact"], ENV.copy()
        if bridge:
            write, pid, grant, refresh = bridge
            flags.append("--workbench")
            if scope == "agent":
                flags.append("--allow-modeling")
            env.update(grant)
        else:
            flags.append("--allow-modeling")
        with client(*flags, env=env) as (rpc, model, read, queue):
            assert rpc("resources/subscribe", URI) == {}
            cursor = read()["revision"]
            if scope != "workbench":
                write = model

            def setup():
                if bridge:
                    refresh()
                assert queue.empty()
                return recipe([BOX, dict(BOX, origin=[500, 0, 0])], "apply", cursor)

            def run(body):
                result = write(body)
                notice = queue.get(timeout=5)
                replay = rpc("tools/call", {"name": NAME, "arguments": activity(cursor)})
                return result, notice, replay["structuredContent"]

            def verify(values):
                nonlocal cursor
                result, notice, replay = values
                assert result["ok"] and len(result["events"]) == 1 and notice == NOTICE
                cursor = result["revision"]
                assert replay["results"] == [{"kind": "changes", "items": result["events"],
                                              "next": cursor, "more": False}]
                assert replay["plugin"]["source_revision"] == cursor
                data = replay["plugin"]["data"]
                assert data["transactions"] == 1 and data["net_objects"] == 2
                return data

            result = sample(scope + ".commit_notice_observe", run, verify, setup)
            assert "error" not in result and read()["revision"] == cursor
            assert rpc("resources/unsubscribe", URI) == {}
            if bridge:
                report(pid, "server", scope)


if __name__ == "__main__":
    for route in ("agent", "workbench", "local"):
        measure(route)
