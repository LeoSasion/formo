# SPDX-License-Identifier: GPL-3.0-or-later
"""Pin upstream trees, inventory crate boundaries and run isolated release tests.

Usage examples are in README.md. Use a separate, initially empty --lab.
Never modifies FORMO dependencies, installs plugins or opens graphical clients.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
PROJECTS = json.loads((HERE / "projects.json").read_text(encoding="utf8"))
EVIDENCE = HERE.parents[1] / "benchmarks" / "results" / "reuse"
CARGO_ENV = {"CARGO_PROFILE_RELEASE_OPT_LEVEL": "3", "CARGO_PROFILE_RELEASE_LTO": "false",
             "CARGO_PROFILE_RELEASE_CODEGEN_UNITS": "16", "CARGO_PROFILE_RELEASE_DEBUG": "0",
             "CARGO_TERM_COLOR": "never", "RAYON_NUM_THREADS": "1"}


def run(cmd, cwd, *, log=None):
    if log is None:
        return subprocess.check_output(cmd, cwd=cwd).decode("utf8").strip()
    with log.open("wb") as stream:
        return subprocess.run(cmd, cwd=cwd, stdout=stream, stderr=subprocess.STDOUT).returncode


def digest(file):
    return hashlib.sha256(file.read_bytes()).hexdigest()


def save(path, data):
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf8", newline="\n")


def fetch(lab, name, spec):
    repo = lab / "src" / name
    if not repo.exists():
        repo.mkdir()
        run(["git", "init", "-q"], repo)
        run(["git", "remote", "add", "origin", "https://github.com/" + spec["origin"] + ".git"], repo)
        run(["git", "-c", "core.longpaths=true", "fetch", "--depth=1", "--no-tags",
             "origin", spec["commit"]], repo)
        run(["git", "-c", "core.longpaths=true", "-c", "core.autocrlf=false",
             "checkout", "--detach", "-q", spec["commit"]], repo)
    verify(repo, spec)
    if name == "manifold-rust":
        # The integration and regression meshes are tracked in this gitlink.
        sub = "cpp-reference/manifold"
        run(["git", "-c", "core.autocrlf=false", "submodule", "update", "--init",
             "--depth", "1", "--", sub], repo)
        verify(repo / sub, {"commit": run(["git", "rev-parse", "HEAD:" + sub], repo)})
    return repo


def verify(repo, spec):
    if run(["git", "rev-parse", "HEAD"], repo) != spec["commit"]:
        raise RuntimeError(f"Unexpected source in {repo}. Select the pinned checkout.")
    if run(["git", "status", "--porcelain", "--untracked-files=no"], repo):
        raise RuntimeError(f"Modified tracked upstream files in {repo}")


def prepare_lock(path, lock):
    target = path / "Cargo.lock"
    if not target.is_file():
        if lock.is_file():
            shutil.copyfile(lock, target)
        else:
            run(["cargo", "generate-lockfile"], path)
    if lock.is_file() and lock.read_bytes().replace(b"\r", b"") != target.read_bytes().replace(b"\r", b""):
        raise RuntimeError(f"Unmatched lock for {path}")


def inventory(lab, name, spec, repo=None):
    repo = repo or lab / "src" / name
    verify(repo, spec)
    path = repo / spec["directory"]
    lock = path / "Cargo.lock"
    prepare_lock(path, EVIDENCE / "locks" / f"{name}.lock")
    metadata = json.loads(run(["cargo", "metadata", "--locked", "--format-version", "1", "--no-deps"], path))
    files = run(["git", "ls-files", "-z"], repo).strip("\0").split("\0")
    roots = {}
    for p in metadata["packages"]:
        package = Path(p["manifest_path"]).resolve().parent.relative_to(repo.resolve())
        deps = [f"{d['name']} {d['req']}" for d in p["dependencies"]
                if d.get("kind") != "dev" and d.get("source")]
        roots[package] = {"name": p["name"], "dir": package.as_posix(), "version": p["version"],
                          "license": p["license"], "external_direct": sorted(deps),
                          "internal_direct": sorted({d["name"] for d in p["dependencies"]
                                                     if d.get("kind") != "dev" and d.get("path")}),
                          "rs": 0, "lines": 0, "test_attributes": 0}
    outside = {"rs": 0, "lines": 0, "test_attributes": 0}
    notices = {}
    for filename in files:
        rel = Path(filename)
        if rel.suffix != ".rs" and re.match(r"(?i)(licen[cs]e|copying|notice|third.party|copyright)", rel.name):
            if (repo / rel).is_file():
                notices[filename] = digest(repo / rel)
        if rel.suffix != ".rs":
            continue
        info = next((roots[p] for p in rel.parents if p in roots), outside)
        data = (repo / rel).read_bytes()
        info["rs"] += 1
        info["lines"] += len(data.splitlines())
        info["test_attributes"] += data.count(b"#[test]")
    save(lab / "results" / f"{name}.inventory.json", {
        "project": spec["origin"], "commit": spec["commit"],
        "date": run(["git", "log", "-1", "--format=%cI"], repo),
        "lock_sha256": digest(lock), "notice_sha256": notices,
        "packages": sorted(roots.values(), key=lambda v: v["name"]),
        "outside_workspace": outside})
    print(name, "workspace packages", len(roots), "tracked Rust files",
          sum(x["rs"] for x in roots.values()) + outside["rs"])


def suites(lab, name, spec):
    path = lab / "src" / name / spec["directory"]
    verify(lab / "src" / name, spec)
    prepare_lock(path, EVIDENCE / "locks" / f"{name}.lock")
    failures = 0
    for s in spec["suites"]:
        args = ["cargo", "test", "--release", "--locked", "--no-fail-fast", *s["args"].split(),
                "--", "--test-threads=1"]
        label = name + s["suffix"]
        code = run(args, path, log=lab / "log" / (label + ".log"))
        print(label, code, flush=True)
        failures += bool(code)
    return failures


def runner(lab, name, spec, build):
    project = lab / "runners" / name
    binary = Path(os.environ["CARGO_TARGET_DIR"]) / "release" / (f"audit-{name.lower()}" +
                                                              (".exe" if os.name == "nt" else ""))
    if build:
        source = HERE / (name + ".rs")
        verify(lab / "src" / name, spec)
        project.mkdir(parents=True, exist_ok=True)
        manifest = ('[package]\nname="audit-' + name.lower() + '"\nversion="0.1.0"\n'
                    'edition="2024"\npublish=false\n[[bin]]\nname="audit-' + name.lower() +
                    '"\npath="main.rs"\n[dependencies]\nserde_json={version="1",features=["float_roundtrip"]}\n' +
                    "\n".join(spec["deps"]) + "\n")
        (project / "Cargo.toml").write_text(manifest, encoding="utf8", newline="\n")
        shutil.copyfile(HERE / "common.rs", project / "common.rs")
        shutil.copyfile(source, project / "main.rs")
        prepare_lock(project, EVIDENCE / "locks" / f"probe-{name}.lock")
        code = run(["cargo", "build", "--locked", "--release"], project, log=lab / "log" / f"probe-{name}.log")
        print(name, "build", code, flush=True)
        return code
    if not binary.is_file():
        raise FileNotFoundError(binary)
    target = lab / "results" / (name + ".jsonl")
    with target.open("wb") as out, (lab / "log" / f"probe-{name}-run.log").open("wb") as err:
        result = subprocess.run([binary], cwd=lab, stdout=out, stderr=err)
    count = 0
    for line in target.read_text(encoding="utf8").splitlines():
        row = json.loads(line)
        if "samples" in row:
            trials = [v["ns"] for v in row["samples"] if v["stable"] and v["ns"] > 0]
            print(name, row["case"], len(trials), min(trials, default=None))
            count += 1
    return result.returncode or int(count == 0)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--lab", type=Path, required=True)
    parser.add_argument("action", choices=["fetch", "inventory", "tests", "build", "run"])
    parser.add_argument("names", nargs="*")
    args = parser.parse_args()
    lab = args.lab.resolve()
    for d in ("src", "log", "scratch", "results", "runners", "fixtures"):
        (lab / d).mkdir(exist_ok=True, parents=True)
    os.environ.update(CARGO_ENV, CARGO_TARGET_DIR=os.environ.get("FORMO_AUDIT_TARGET", str(lab / "target")),
                      TMP=str(lab / "scratch"), TEMP=str(lab / "scratch"))
    names = args.names or list(PROJECTS)
    failures = 0
    if args.action == "fetch" and "manifold-rust" in names:
        fetch(lab, "clipper2-rust", PROJECTS["clipper2-rust"])
    for name in names:
        spec = PROJECTS[name]
        if args.action == "fetch":
            fetch(lab, name, spec)
        elif not spec["suites"]:
            continue
        elif args.action == "inventory":
            inventory(lab, name, spec)
        elif args.action == "tests":
            if name == "sculta":
                os.environ.update(CARGO_PROFILE_RELEASE_LTO="thin", CARGO_PROFILE_RELEASE_CODEGEN_UNITS="1")
            failures += suites(lab, name, spec)
            os.environ.update(CARGO_ENV)
        elif spec.get("deps"):
            failures += bool(runner(lab, name, spec, args.action == "build"))
    return int(failures != 0)


if __name__ == "__main__":
    sys.exit(main())
