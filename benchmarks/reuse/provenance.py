# SPDX-License-Identifier: GPL-3.0-or-later
"""Verify actual registry inputs against pinned trees. No source or artwork copied."""
from __future__ import annotations

import argparse
from hashlib import sha256
import importlib.util
import json
import os
from pathlib import Path
import tarfile
import tomllib

from audit import PROJECTS, HERE, digest, run, save, verify

V14 = "c0bbeaa62191d776ea25e979555c5d6c464d54fa"
VERSIONS = {"manifold-rust": ["0.16.0", "0.19.8"], "clipper2-rust": ["1.3.0", "2.0.2"],
            "meshbrep": ["0.4.0"]}


def tar_inputs(root, package, checksum):
    # Cargo's cached archives are immutable inputs. Do not trust a writable
    # directory with the same version or an unauthenticated mirror.
    crates = (root / "registry/cache").glob("*/" + package + ".crate")
    crate = next(c for c in crates if digest(c) == checksum)
    with tarfile.open(crate) as arc:
        files = {}
        for item in arc:
            name = item.name.removeprefix(package + "/")
            if item.isfile() and (name.startswith("src/") and name.endswith(".rs")
                                  or name == ".cargo_vcs_info.json"):
                files[name] = arc.extractfile(item).read()
        return json.loads(files.pop(".cargo_vcs_info.json"))["git"]["sha1"], files


def registry(lab):
    home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    locks = [HERE.parent / "sculta/native/Cargo.lock", HERE.parents[1] / "rust/Cargo.lock"]
    checksums = {(p["name"], p["version"]): p["checksum"]
                 for lock in locks for p in tomllib.loads(lock.read_text(encoding="utf8"))["package"]
                 if "checksum" in p}
    for name, versions in VERSIONS.items():
        for version in versions:
            label = f"{name}-{version}"
            checksum = checksums[name, version]
            commit, files = tar_inputs(home, label, checksum)
            item = dict(package=label, vcs=commit, sha256=checksum, source_files=len(files))
            if version == versions[-1]:
                checkout = lab / "src" / name
                verify(checkout, PROJECTS[name])
                item["checkout"] = PROJECTS[name]["commit"]
                assert {f.relative_to(checkout).as_posix() for f in
                        (checkout / "src").rglob("*.rs")} == files.keys()
                changed = []
                for filename, source in files.items():
                    actual = (checkout / filename).read_bytes()
                    if actual != source:
                        assert label == "manifold-rust-0.19.8" and filename == "src/lib.rs"
                        assert actual.replace(b"\n#![forbid(unsafe_code)]\n", b"") == source
                        changed.append({"file": filename, "only_checkout": "#![forbid(unsafe_code)]"})
                item["changed"] = changed
            yield item


def python_package(lab):
    repo = lab / "src/openskp_py14"
    verify(repo, {"commit": V14})
    src = repo / "packages/python/src/openskp"
    checked = Path(importlib.util.find_spec("openskp").origin).parent
    files = [p.relative_to(src) for p in src.rglob("*.py")]
    assert len(files) == 59
    assert set(files) == {p.relative_to(checked) for p in checked.rglob("*.py")}
    for f in files:
        assert (src / f).read_bytes().replace(b"\r\n", b"\n") == (
            checked / f).read_bytes().replace(b"\r\n", b"\n"), f
    return dict(commit=V14, matched=len(files))


def main():
    p = argparse.ArgumentParser()
    p.add_argument("lab", type=Path)
    lab = p.parse_args().lab.resolve()
    manifold = lab / "src/manifold-rust"
    ref = "cpp-reference/manifold"
    gitlink = run(["git", "rev-parse", "HEAD:" + ref], manifold)
    verify(manifold / ref, {"commit": gitlink})
    save(lab / "results/provenance.json", {
        "registry": list(registry(lab)), "python_openskp": python_package(lab),
        "manifold_test_data": gitlink,
        "fixtures": {n: digest(lab / "fixtures" / (n + ".json")) for n in ("formo", "drawings", "skp")},
    })


if __name__ == "__main__":
    main()
