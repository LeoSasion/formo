"""Verify the UI and accepted ACKs from both --instances clients."""
import argparse
import json
from pathlib import Path


def verify(data):
    assert data["error"] is None
    assert data["commands"] == ["component_place", "component_place", "move", "rotate", "scale", "undo", "redo"]
    assert len(data["acks"]) == 8, data["acks"]
    assert len(data["states"]) == 8
    for ack in data["acks"][3:]:
        assert ack["placement_only"] and not ack["splices"]
        assert ack["returned_primitives"] == [0, 0] and ack["targets"] == [data["near"]]

    def bounds(step):
        return {obj["id"]: obj["bounds"] for obj in data["states"][step]["benches"]}

    near = data["near"]
    start = bounds(2)
    assert len(start) == 2 and near in start
    far = next(key for key in start if key != near)
    assert all(bounds(step)[far] == start[far] for step in range(2, 8))
    assert all(state["error"] is None for state in data["states"])

    moved = [[a + b for a, b in zip(side, [1, 2, 0.5])] for side in start[near]]
    low, high = moved
    rotated = [[-high[1], low[0], low[2]], [-low[1], high[0], high[2]]]
    low, high = rotated
    mirrored = [[-high[0], low[1], low[2]], [-low[0], high[1], high[2]]]
    errors = []
    for step, expected in enumerate((moved, rotated, mirrored, rotated, mirrored), 3):
        actual = bounds(step)[near]
        errors.append(max(abs(a - b) for v, w in zip(expected, actual) for a, b in zip(v, w)))
    assert max(errors) < 5e-5, errors
    assert data["states"][6]["can_redo"] and not data["states"][7]["can_redo"]
    return max(errors)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("results", type=Path)
    args = parser.parse_args()
    lines = (args.results / "native.log").read_text(encoding="utf8").splitlines()
    line = next(line for line in lines if line.startswith("FORMO_TRACE_RESULT "))
    native = json.loads(line.removeprefix("FORMO_TRACE_RESULT "))
    web = json.loads((args.results / "web-trace.json").read_text(encoding="utf8"))["result"]
    for label, data in (("native", native), ("web", web)):
        print(label, "max bounds error (m)", verify(data))
