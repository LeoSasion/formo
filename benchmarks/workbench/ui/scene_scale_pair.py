"""Compare control and candidate scene probes in alternating cold process order."""

import argparse
import json
import os
from pathlib import Path
from types import SimpleNamespace

import scene_scale_run as bench
from scene_scale_fixture import CASES, write_fixture


def run_pairs(args):
    output = args.output.resolve()
    server = bench.ROOT / "scripts" / "formo_workbench.py"
    probes = {"base": args.base.resolve(strict=True), "prototype": args.candidate.resolve(strict=True)}
    assets = ["index.html", "formo_workbench.js", "formo_workbench_bg.wasm"]
    fingerprints = {
        edition: ({name: bench.fingerprint(probe / name) for name in assets}
                  if args.kind == "web" else {"native": bench.fingerprint(probe)})
        for edition, probe in probes.items()
    }

    isolate = getattr(args, "isolate_gpu_shared_faces", False)
    if isolate and (args.kind != "desktop" or args.case != "shared"
                    or fingerprints["base"] != fingerprints["prototype"]):
        raise ValueError("GPU face isolation requires one identical desktop probe and a shared fixture.")
    output.mkdir(parents=True)
    model = output / "fixture.igz"
    fixture = write_fixture(args.case, args.count, model)
    driver = bench.browser_driver(output) if args.kind == "web" else None
    os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
    manifest_path = output / "manifest.json"
    manifest = {
        "fixture": fixture,
        "kind": args.kind,
        "adapter": args.adapter,
        "server_sha256": bench.fingerprint(server),
        "formo_core_source_hash": args.expect_core_source_hash,
        "web_gpu_timestamps_requested": args.gpu_timestamps,
        "fingerprints": fingerprints,
        "pairs": [],
    }
    if isolate:
        manifest["gpu_shared_faces_probe"] = {"base": "off", "prototype": "default"}
    bench.write_json(manifest_path, manifest)

    for pair in range(1, args.pairs + 1):
        order = list(probes) if pair % 2 else list(reversed(probes))
        sizes = {}
        for edition in order:
            path = output / f"{pair:02d}-{edition}"
            options = SimpleNamespace(
                expect_core_source_hash=args.expect_core_source_hash, no_memory_sampler=False,
                web_gpu_timestamps=args.gpu_timestamps, timeout=args.timeout, server_source=server,
                adapter=args.adapter, native=probes[edition] if args.kind == "desktop" else None,
                web_dir=probes[edition] if args.kind == "web" else None,
                disable_gpu_shared_faces=isolate and edition == "base",
            )
            if bench.trial(options, args.kind, path, model, fixture, driver) != "ok":
                raise RuntimeError(f"{path}: trial did not complete. See result.json.")
            result = json.loads((path / "result.json").read_bytes())
            sizes[edition] = result["wire_session_response_bytes"]
            if isolate:
                hover = result["client_trace"]["result"]["hover"]
                expected = 0 if edition == "base" else hover["pointer_inputs"]
                if hover.get("shared_face_prepares") != expected:
                    raise RuntimeError(f"{path}: expected {expected} prepares using GPU shared faces.")
        if sizes["base"] != sizes["prototype"]:
            raise RuntimeError(f"Pair {pair}: session response sizes differ {sizes}. "
                               "Use the same protocol in both renderer probes.")
        manifest["pairs"].append({"pair": pair, "order": order, "wire_session_response_bytes": sizes["base"]})
        bench.write_json(manifest_path, manifest)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("case", choices=CASES)
    parser.add_argument("count", type=int)
    parser.add_argument("pairs", type=int)
    parser.add_argument("output", type=Path)
    parser.add_argument("--base", type=Path, required=True,
                        help="Control Web dist directory or desktop trace executable.")
    parser.add_argument("--candidate", type=Path, required=True,
                        help="Candidate Web dist directory or desktop trace executable.")
    parser.add_argument("--kind", choices=("web", "desktop"), default="web")
    parser.add_argument("--adapter", help="Desktop adapter name, e.g. Microsoft Basic Render Driver.")
    parser.add_argument("--gpu-timestamps", action="store_true")
    parser.add_argument("--isolate-gpu-shared-faces", action="store_true",
                        help="Use one desktop binary. Disable sharing only for the base trials.")
    parser.add_argument("--expect-core-source-hash", required=True)
    parser.add_argument("--timeout", type=int, default=120)
    args = parser.parse_args()
    if not 1 <= args.count <= 100_000 or args.pairs < 1 or args.timeout < 10:
        parser.error("Provide a valid tile count, at least one pair, and at least a 10-second timeout.")
    if args.gpu_timestamps and args.kind != "web":
        parser.error("--gpu-timestamps requires a Web client.")
    try:
        run_pairs(args)
    except (OSError, RuntimeError, ValueError) as error:
        parser.exit(status=1, message=f"{error}\n")


if __name__ == "__main__":
    main()
