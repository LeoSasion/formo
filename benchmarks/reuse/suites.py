# SPDX-License-Identifier: GPL-3.0-or-later
"""Collect complete Cargo test outcomes including failures and diagnostic reruns."""
from __future__ import annotations

import argparse
import re
from pathlib import Path

from audit import PROJECTS, save


COUNTS = re.compile(r"test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out")
EXTRA = {
    "sawhorse-fma": "tessellation and inference with target-feature=+fma",
    "sawhorse-bvh-recheck": "isolated keyed sort with backtrace",
    "manifold-rust-win-cc": "before fetching the pinned C++ reference models",
    "sculta-path-diagnostic": "only the four /tmp literals in the root-path test changed to .",
    "sculta-fuzz": "invariant stress rerun with --nocapture",
}


def collect(path: Path):
    lines = path.read_text(encoding="utf8", errors="replace").splitlines()
    groups = []
    names = []
    summary = [0] * 5
    details = []
    target = None
    crate = ""
    for i, line in enumerate(lines):
        name = re.match(r"\s*Running (.+?) \((.+?)\)$", line)
        if name:
            target = name[1].replace("\\", "/")
            crate = re.split(r"[-.][0-9a-f]{16}\.exe", re.split(r"[\\/]", name[2])[-1])[0]
        elif re.match(r"\s*Doc-tests ", line):
            target = line.strip()
            crate = line.split()[-1]
        elif line.startswith("test ") and re.search(r" \.\.\. (ok|FAILED|ignored)\b", line):
            names.append(line[5:])
        elif (m := COUNTS.match(line)):
            counts = list(map(int, m.groups()))
            for j, n in enumerate(counts):
                summary[j] += n
            groups.append(dict(target=target, binary=crate, counts=counts, summary=line))
            target = None
        elif " panicked at " in line:
            snippet = []
            for msg in lines[i:i+12]:
                if msg == "" or msg.startswith(("stack backtrace", "note: run with")):
                    break
                snippet.append(re.sub(r"(?i)[a-z]:[\\/]users[\\/][^/\\\s]+", "<profile>", msg))
            details.append(snippet)
        elif "HONEST CURVED-TOOL FUZZ PASS:" in line:
            # The upstream log includes its own average. Only record invariant counts.
            details.append([line.split(" in ")[0]])
    if not groups or target is not None or any("could not compile" in line or "process didn't exit successfully" in line
                                              for line in lines):
        raise ValueError(f"Check unfinished or abnormal test process in {path.name}")
    assert sum(" ... FAILED" in n for n in names) == summary[1], path.name
    return {"counts": summary, "groups": groups, "diagnostic_output": details,
            "failed": [n.split(" ... ")[0] for n in names if " ... FAILED" in n],
            "ignored": [n for n in names if " ... ignored" in n]}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("lab", type=Path)
    parser.add_argument("--sculta-logs", type=Path)
    parser.add_argument("--diagnostics", action="store_true")
    args = parser.parse_args()
    lab = args.lab.resolve()
    logs = lab / "log"
    sc = args.sculta_logs or logs
    chosen = {"sculta": sc / ("upstream.log" if args.sculta_logs else "sculta.log"),
              "BIMCraft": logs / "BIMCraft-win-cc.log",
              "solidcraft-wasm": logs / "solidcraft-wasm-win-cc.log",
              "manifold-rust": logs / "manifold-rust-reference.log"}
    inputs = {"order": ["passed", "failed", "ignored", "measured", "filtered"], "primary": {}, "reruns": {}}
    for name, spec in PROJECTS.items():
        for suite in spec["suites"]:
            key = name + suite["suffix"]
            src = chosen.get(key, logs / f"{key}.log")
            data = collect(src if src.exists() else logs / f"{key}.log")
            inputs["primary"][key] = dict(args=suite["args"], **data)
            print(key, data["counts"])
    if args.diagnostics:
        for key, change in EXTRA.items():
            path = {"sculta-path-diagnostic": sc / "portable.log",
                    "sculta-fuzz": sc / "upstream-fuzz.log"}.get(key, logs / f"{key}.log")
            inputs["reruns"][key] = dict(change=change, **collect(path))
    save(lab / "results/upstream.json", inputs)


if __name__ == "__main__":
    main()
