# SPDX-License-Identifier: GPL-3.0-or-later
"""Whole live elapsed time to publish, draw or edit a transaction on existing groups."""
import argparse
from lift import lift
from agent import recipe
from samples import sample
from profiles import courtyard, grid, outline
from live_cases import load_adapter, proof
from scripts.formo_workbench import Document, _snapshot_json


def trial(api, version, label, count, shape, mode, repeats):
    def setup():
        doc = Document()
        doc.snapshot("audit")
        steps = [dict(shape, **{"as": f"f{i}"}, origin=[0, 0, i * 1000]) for i in range(count)]
        r = api.execute(doc, recipe(steps, "apply", doc.revision), allow_edit=True)
        assert r["ok"]
        groups = doc.scene.groups
        previous = [g.mesh for g in groups]
        commands = recipe(lift([g.uid for g in groups]), "apply", doc.revision)
        return doc, commands, previous

    def run(state):
        doc, commands, previous = state
        try:
            reply = api.execute(doc, commands, allow_edit=True)
            assert reply["ok"], reply.get("error")
            wire = None
            if mode == "editable":
                for group in doc.scene.groups:
                    assert len(group.mesh.faces) > 1
            if mode == "draw":
                wire = _snapshot_json(doc.snapshot("audit", prototypes=True))
            return doc, reply, wire, previous
        except Exception:
            doc.close()
            raise

    def verify(state):
        doc, reply, wire, previous = state
        try:
            assert len(doc.scene.groups) == len(previous) == count
            assert all(group.mesh is not p for group, p in zip(doc.scene.groups, previous))
            assert all(row["topology"]["watertight"] for row in reply["results"][2::3])
            return proof(doc, reply, wire, previous=previous)
        finally:
            doc.close()

    result = sample(f"{label}.{mode}", run, verify, setup, count=repeats, version=version)
    assert "graph" in result


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("version")
    p.add_argument("--verify-only", action="store_true")
    p.add_argument("--reverse", action="store_true")
    options = p.parse_args()
    api = load_adapter(None)
    cases = [("many", 32, courtyard()[0]), ("one", 1, courtyard()[0]),
             ("grid", 1, grid(8, 4)[0]), ("dense", 1, outline(512)[0]),
             ("small", 8, courtyard()[0])]
    for case in reversed(cases) if options.reverse else cases:
        for mode in ("apply", "editable", "draw"):
            trial(api, options.version, *case, mode, 1 if options.verify_only else 9)
