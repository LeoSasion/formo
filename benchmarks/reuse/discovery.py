# SPDX-License-Identifier: GPL-3.0-or-later
"""Whole local discovery exchanges, including JSON transfer and decoding."""
from hashlib import sha256
import json
import os
import subprocess

from agent import CLI, ENV, WASM, encode, encode_sorted, recipe, report
from samples import sample


OP = "summarize_assembly"
TOOL = "formo.inspect.totals"


def single(op, model):
    schema = model["inputSchema"]
    defs = schema["$defs"]
    step, = [s for s in defs["Step"]["oneOf"] if s["properties"]["op"]["const"] == op]
    found = {}

    def collect(value):
        if isinstance(value, dict):
            if "$ref" in value:
                assert value["$ref"].startswith("#/$defs/")
                key = value["$ref"][len("#/$defs/"):]
                if key not in found:
                    found[key] = defs[key]
                    collect(found[key])
            for nested in value.values():
                collect(nested)
        if isinstance(value, list):
            for nested in value:
                collect(nested)

    collect(step)
    result = {"$schema": schema["$schema"], **step}
    if found:
        result["$defs"] = found
    return {"version": 1, "op": op, "inputSchema": result}


def packet(method, params):
    return encode({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}) + b"\n"


def call(name, arguments):
    return packet("tools/call", {"name": name, "arguments": arguments})


def exercise(plugins, compact):
    label = ("plugins" if plugins else "bare") + (".compact" if compact else ".full")
    flags = [part for path in plugins for part in ("--plugin", path)]
    original = json.loads(subprocess.check_output([CLI, "schema", *flags], env=ENV))
    tools = {s["name"]: s for s in original["tools"]}
    model = tools["formo_model"]
    codes = [s["properties"]["op"]["const"] for s in model["inputSchema"]["$defs"]["Step"]["oneOf"]]
    operations = {"step": single(OP, model), "tree": single("place_assembly", model)}
    if plugins:
        operations["plugin"] = tools[TOOL]
    args = [CLI, "mcp", "--allow-modeling", *flags]
    if compact:
        args.append("--compact")
    with subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=ENV) as proc:
        def exchange(requests):
            replies = []
            for data in requests:
                proc.stdin.write(data)
                proc.stdin.flush()
                line = proc.stdout.readline()
                replies.append((len(line), json.loads(line)["result"]))
            return replies

        def run(key, parts):
            requests = []
            for part in parts:
                if part == "list":
                    requests.append(packet("tools/list", {}))
                else:
                    selector = {"command": TOOL} if part == "plugin" else {"op": operations[part]["op"]}
                    requests.append(call("formo_describe", selector))

            def check(replies):
                values = []
                for part, (_, answer) in zip(parts, replies, strict=True):
                    if part == "list":
                        if compact:
                            names = {t["name"]: t for t in answer["tools"]}
                            assert set(names) == set(tools) | {"formo_describe"}
                            short = names["formo_model"]["inputSchema"]
                            assert short["$defs"]["Step"]["properties"]["op"]["enum"] == codes
                            for name in tools.keys() - {"formo_model"}:
                                assert names[name]["_meta"] == tools[name]["_meta"]
                                assert (names[name]["inputSchema"]["properties"]["action"] ==
                                        tools[name]["inputSchema"]["properties"]["action"])
                        else:
                            assert answer == original
                        values.append(answer)
                    else:
                        assert not answer["isError"] and answer["structuredContent"] == operations[part]
                        assert json.loads(answer["content"][0]["text"]) == operations[part]
                        values.append(operations[part])
                return {"request_bytes": sum(map(len, requests)), "response_bytes": sum(n for n, _ in replies),
                        "calls": len(parts), "tools": len(tools), "steps": len(codes),
                        "digest": sha256(encode_sorted(values)).hexdigest(),
                        "full": sha256(encode_sorted(original)).hexdigest()}

            measured = sample(label + "." + key, lambda _: exchange(requests), check)
            assert "digest" in measured

        try:
            status = [call("formo_model", recipe())]
            before = exchange(status)[0][1]["structuredContent"]
            assert before["ok"]
            run("list", ["list"])
            if compact:
                run("intent", ["list", "step"] + (["plugin"] if plugins else []))
                for part in operations:
                    run(part, [part])
            assert exchange(status)[0][1]["structuredContent"] == before
            report(proc, "mcp", label)
        finally:
            proc.stdin.close()
            assert proc.wait(15) == 0


if __name__ == "__main__":
    for registrations in [[], [WASM, os.environ["FORMO_INSPECTOR_WASM"], os.environ["FORMO_LEVELS_WASM"]]]:
        for mode in (False, True):
            exercise(registrations, mode)
