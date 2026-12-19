# SPDX-License-Identifier: GPL-3.0-or-later
"""Compare two native stdio binaries consecutively. Never open two clients."""
import argparse
from collections import Counter
import hashlib
import json
import math
import random

import agent
from instances import digest


def corpus():
    rng = random.Random(9091937)
    for i in range(2048):
        n = rng.choice([3, 4, 5, 8, 16, 32, 64, 128] + ([512] if i < 512 else []))
        size = rng.choice([0.009, 0.25, 25, 5000, 1000000])
        x = rng.choice([0., size, -size, 1500., -2500.])
        y = rng.choice([0., size, -size, -750.])
        def point(j):
            t = math.tau * j / n
            r = size * rng.uniform(.55, 1.)
            return [x + r * math.cos(t), y + r * math.sin(t)]

        ring = list(map(point, range(n)))
        kind = i % 8
        if kind == 1 and n >= 4:
            ring[1], ring[2] = ring[2], ring[1]
        elif kind == 2:
            ring.reverse()
        elif kind == 3:
            ring[1] = [ring[0][0]+rng.choice([.0000999, .0001, .0001001]), ring[0][1]]
        elif kind == 4:
            ring.append(ring[0])
        elif kind == 5:
            ring = [[a, round(b / size, 1) * size] for a, b in ring]
        elif kind == 6:
            rng.shuffle(ring)
        elif kind == 7:
            ring.insert(1, [(a+b)/2 for a, b in zip(ring[0],ring[1])])
        yield ring


def evaluate(cli, rings):
    agent.CLI = cli
    with agent.pipe(False) as (call, _):
        revision = call(agent.recipe())["revision"]
        seen = []
        for points in rings:
            steps = [{"op": "polygon", "vertices": points, "as": "f"},
                     {"op": "extrude", "target": {"ref": "f"}, "height": 1},
                     {"op": "measure", "target": {"ref": "f"}}]
            reply = call(dict(agent.recipe(steps, "preview", revision), unit="m"))
            assert not reply["events"] and revision == reply["revision"]
            if reply["ok"]:
                obj = reply["results"][0]["object"]
                seen.append(("ok", digest(reply["results"], [obj["id"]])))
            else:
                assert reply["results"] == []
                seen.append((reply["error"]["code"], reply["error"]["step"], reply["error"]["message"]))
        assert call(agent.recipe([{"op":"list"}]))["results"][0]["total"] == 0
    return seen


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("original")
    p.add_argument("candidate")
    args = p.parse_args()
    rings = list(corpus())
    a, b = evaluate(args.original, rings), evaluate(args.candidate, rings)
    diff = [i for i in range(len(a)) if a[i] != b[i]]
    output = {"total": len(a), "different": diff, "counts": Counter(r[0] for r in a),
              "results": [hashlib.sha256(agent.encode(x)).hexdigest() for x in [a, b]]}
    print(json.dumps(output))
    assert not diff, [(i,a[i],b[i]) for i in diff[:3]]
