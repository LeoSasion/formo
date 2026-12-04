"""Compare the real workbench cache after every Move/Undo/Redo to fresh full snapshots."""
import argparse
from contextlib import ExitStack
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from measure_group_moves import fixture, load_server, run_client, serving


def capture(server, mode, client, demo, executable, web, output):
    acks = []
    requests = []
    send = server.WorkbenchHandler._bytes

    def inspect(handler, status, mime, body, **headers):
        if "/command?" in handler.path:
            wire = json.loads(body)
            acks.append({"status": int(status), "bytes": len(body), "keys": sorted(wire),
                         "revision": wire.get("revision"), "base_revision": wire.get("base_revision"),
                         "translation": wire.get("translation")})
        return send(handler, status, mime, body, **headers)

    with ExitStack() as contexts:
        if mode == "full":
            # The previously accepted handler executes the identical document commands.
            # Suppress its optional incremental responses so every step rebuilds authority.
            contexts.enter_context(patch.object(server.WorkbenchHandler, "_sync_version",
                                                lambda self, options: "2"))
            contexts.enter_context(patch.object(server.Document, "transformed_groups",
                                                lambda self, cmd, **kwargs: None))
        contexts.enter_context(patch.object(server.WorkbenchHandler, "_bytes", inspect))
        with TemporaryDirectory() as tmp:
            with serving(server, demo, web, requests) as endpoint:
                result = run_client(client, endpoint, executable, Path(tmp), os.environ.copy())
    output.write_text(json.dumps({"result": result, "acks": acks, "requests": requests}, separators=(",", ":")),
                      encoding="utf8")
    assert result["error"] is None and len(result["states"]) == 14 and len(acks) == 13
    assert all(r["status"] == 200 for r in acks)
    assert not any(r["method"] == "GET" and r["route"].startswith("/api/session/")
                   and r["route"].count("/") == 3 for r in requests), "Unexpected full resync"
    assert all(s["geometry"]["triangle_count"] == 11940 and s["geometry"]["edge_count"] == 11744
               for s in result["states"])
    if mode == "full":
        assert all("mesh" in r["keys"] and "objects" in r["keys"] for r in acks)
        assert all("group_splices" not in r["keys"] for r in acks)
    else:
        compact = {0, 3, 5, 8, 11, 12}
        envelope = {"session", "document_id", "base_revision", "revision",
                    "can_undo", "can_redo", "translation"}
        for i, ack in enumerate(acks):
            if i in compact:
                assert set(ack["keys"]) == envelope and set(ack["translation"]) == {"ids", "delta"}
                assert len(set(ack["translation"]["ids"])) == len(ack["translation"]["ids"]) == 68
                if i:
                    assert ack["base_revision"] == acks[i - 1]["revision"]
            else:
                assert "mesh" in ack["keys"]
    return result


def compare(reference, actual):
    assert reference["commands"] == actual["commands"]
    for i, (expected, observed) in enumerate(zip(reference["states"], actual["states"], strict=True)):
        for key in expected["geometry"]:
            assert expected["geometry"][key] == observed["geometry"][key], (i, key)
        for key in ("objects", "can_undo", "can_redo", "dirty", "selected"):
            assert expected[key] == observed[key], (i, key)
    assert actual["states"][1]["geometry"] != actual["states"][0]["geometry"]
    # f32 movement can change low coordinate bits even under the inverse edit.
    # Each history state above is compared with an independent full rebuild.
    assert actual["states"][2]["can_redo"] and not actual["states"][3]["can_redo"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("native", "web-dir", "baseline-server", "server", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--client", choices=("desktop", "web"), required=True)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory() as tmp:
        demo = Path(tmp) / "Pavilion.igz"
        demo.write_bytes(fixture(64))
        states = []
        for mode, source in (("full", args.baseline_server), ("incremental", args.server)):
            out = args.output / f"{args.client}-{mode}.json"
            states.append(capture(load_server(source), mode, args.client, demo, args.native.resolve(),
                                  args.web_dir.resolve(), out))
        compare(*states)
    print(args.client, "14 complete states match, including 3 undo/redo pairs and the pointer displacement")


if __name__ == "__main__":
    main()
