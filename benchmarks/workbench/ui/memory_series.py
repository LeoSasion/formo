"""Measure frozen pre, v2 and optionally a candidate with fresh, sequential clients."""
import argparse
from pathlib import Path
import subprocess
import sys

from summarize_memory import combine
from memory_attribution import core_fingerprint,input_fingerprint
import json


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--pre-native", type=Path, required=True)
    parser.add_argument("--v2-native", type=Path, required=True)
    parser.add_argument("--pre-web", type=Path, required=True)
    parser.add_argument("--v2-web", type=Path, required=True)
    parser.add_argument("--pre-server", type=Path, required=True)
    parser.add_argument("--v2-server", type=Path)
    parser.add_argument("--candidate-native",type=Path)
    parser.add_argument("--candidate-web",type=Path)
    parser.add_argument("--candidate-server",type=Path)
    for version in ("pre","v2","candidate"):
        parser.add_argument("--"+version+"-core",type=Path,help="Optional core Python source overlay for "+version)
    parser.add_argument("--rounds",type=int,choices=(1,2,3),default=3)
    parser.add_argument("--client", choices=("native", "web", "both"), default="both")
    parser.add_argument("--output", type=Path, required=True, help="Keep this directory to resume a partial run")
    args = parser.parse_args()
    args.output.mkdir(exist_ok=True, parents=True)
    samples = []
    if bool(args.candidate_native)!=bool(args.candidate_web):
        parser.error("Supply both candidate client paths")
    orders=(("pre","v2"),("v2","pre"),("pre","v2"))
    if args.candidate_native:
        orders=(("pre","v2","candidate"),("v2","candidate","pre"),("candidate","pre","v2"))
    for round_index, versions in enumerate(orders[:args.rounds], 1):
        for client in (("native", "web") if args.client == "both" else (args.client,)):
            for version in versions:
                trial = args.output / f"r{round_index}-{version}-{client}"
                completed = next((p for p in sorted(args.output.glob(trial.name + "-*/memory.json"))), None)
                server = getattr(args, version + "_server")
                overlay=getattr(args,version+"_core")
                if completed is not None:
                    inputs = input_fingerprint(client,getattr(args,version+"_native"),getattr(args,version+"_web"),
                                               server or args.repo/"scripts/formo_workbench.py")
                    data=json.loads(completed.read_text(encoding="utf8"))
                    if (data.get("input_sha256")!=inputs or
                        data.get("server_runtime",{}).get("core_sources")!=core_fingerprint(args.repo,overlay)):
                        raise RuntimeError(f"Inputs changed since {completed}. Use a new output directory.")
                if completed is None:
                    run_index = len(list(args.output.glob(trial.name + "-*"))) + 1
                    run = trial.with_name(trial.name + f"-{run_index}")
                    argv = [sys.executable, Path(__file__).with_name("memory_attribution.py"),
                            "--repo", args.repo, "--client", client, "--variant", version,
                            "--native", getattr(args, version + "_native"),
                            "--native-path", run / "bin/formo_workbench.exe",
                            "--web-dir", getattr(args, version + "_web"), "--output", run]
                    if server:
                        argv.extend(("--server-source", server))
                    if overlay:
                        argv.extend(("--core-overlay",overlay))
                    subprocess.run(argv, check=True)
                    completed = run / "memory.json"
                samples.append(completed)
    result = combine(samples)
    (args.output / (args.client+"-summary.json")).write_text(json.dumps(result,separators=(",",":")),encoding="utf8")


if __name__ == "__main__":
    main()
