# SPDX-License-Identifier: GPL-3.0-or-later
"""Observe a retained creation and undo, with a ping as a completion barrier."""

from itertools import count
import json
import os
import subprocess
from time import sleep

from agent import CLI, ENV, MODEL, recipe, report
from samples import sample
from sdk_cancellation import GRID, frame
from sdk_events import NAME


def exercise(delay):
    sequence = count(1)
    args = [CLI, "mcp", "--allow-modeling", "--plugin", os.environ["FORMO_INFO_WASM"]]
    with subprocess.Popen(args, env=ENV, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:

        def send(data):
            proc.stdin.write(data)
            proc.stdin.flush()

        def request(args, command=MODEL):
            serial = next(sequence)
            send(frame("tools/call", {"name": command, "arguments": args}, serial))
            reply = json.loads(proc.stdout.readline())
            assert reply["id"] == serial
            result = reply["result"]["structuredContent"]
            assert result["ok"], result.get("error")
            return result

        try:
            start = request(recipe())["revision"]
            first = request(recipe(GRID, "apply", start))
            back = request(recipe([], "undo", first["revision"]))
            events = first["events"] + back["events"]
            assert len(events) == 2
            ids = events[0]["changes"]["created"]
            assert len(ids) == len(set(ids)) == 8192 and events[1]["changes"]["removed"] == ids
            revision = back["revision"]
            body = {"action": "query", "base": revision, "arguments": {"since": start, "limit": 2}}
            expected = request(body, NAME)
            (page,) = expected["results"]
            assert page["items"] == events and page["next"] == revision and not page["more"]
            assert expected["plugin"]["data"]["objects"] == 8192
            assert expected["plugin"]["data"]["transactions"] == 2

            def setup():
                tool, ping = next(sequence), next(sequence)
                invoke = frame("tools/call", {"name": NAME, "arguments": body}, tool)
                stop = frame("notifications/cancelled", {"requestId": tool}) if delay else b""
                return tool, ping, invoke, stop + frame("ping", {}, ping)

            def run(state):
                tool, ping, invoke, last = state
                if delay:
                    send(invoke)
                    sleep(delay / 1000)
                    send(last)
                else:
                    send(invoke + last)
                first = json.loads(proc.stdout.readline())
                replied = first["id"] == tool
                barrier = json.loads(proc.stdout.readline()) if replied else first
                assert barrier == {"jsonrpc": "2.0", "id": ping, "result": {}}
                return first["result"]["structuredContent"] if replied else None

            def verify(result):
                assert request(recipe())["revision"] == revision
                if result is not None:
                    assert result == expected
                return {"cancelled": result is None, "transactions": 2, "references": 16384}

            name = "full" if not delay else f"cancel_after_{delay}ms"
            stats = sample(f"mcp.observer.{name}", run, verify, setup)
            assert stats["cancelled"] == bool(delay)
            assert request(body, NAME) == expected
            assert request(recipe([{"op": "list"}]))["results"][0]["total"] == 0
            report(proc, "native", name)
        finally:
            proc.stdin.close()
            assert proc.wait(timeout=10) == 0


def main():
    exercise(0)
    exercise(4)


if __name__ == "__main__":
    main()
