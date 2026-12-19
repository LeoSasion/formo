# SPDX-License-Identifier: GPL-3.0-or-later
"""Regenerate the notice for the headless Rust workspace and formo_core.
Use Python 3.11+ after cargo fetch --locked for both Cargo.toml files.
"""
from __future__ import annotations

import argparse
from collections import defaultdict
import hashlib
import json
import os
from pathlib import Path
import tarfile
import tomllib
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parents[1]
LOCKS = ("rust/Cargo.lock", "rust/formo_core/Cargo.lock")
OUTPUT = ROOT / "rust/THIRD_PARTY.txt"
# Packages omitting the permission text from the published archive.
# Verify repository revision from the crate and the exact Git blob.
REFERENCES = {
    "Stranger6667/jsonschema": [
        "0399b89fe0145d6be90492f513d6319b44d479bf",
        "LICENSE",
        "20c070f6401feda6f47be1b158f4f5a4a9d14062"
    ],
    "Nugine/simd": [
        "d74c030d9dc4f3cae02146d1f497ff62726ef09a",
        "LICENSE",
        "2c7eabb59093ea117d73b20effdd0414f87b2af2"
    ],
    "mapbox/earcut": [
        "5fe0c616e296afd6bf31709fef5ecaf02328a701",
        "LICENSE",
        "e8c743021ce8b1d66e518740be16ec6647589192"
    ],
    "iShape-Rust/iKeySort": [
        "688424e09b7758d04e62e350160d164c7384f54b",
        "LICENSE",
        "5f21cc740b01ba7c80f95e9f71c857379f355ed8"
    ],
    "iShape-Rust/iOverlay": [
        "117637e3a65804973da2bfd7c59f42773f4dcc0d",
        "LICENSE-MIT",
        "f1bb3ddc723a156fb96bf6e9c5e9e01201e63bae"
    ],
    "wasmi-labs/wasmi": [
        "73043945031ca07ab283bcad9d0d45c0c01cb4c7",
        "LICENSE-MIT",
        "1399b075915d94e530b1aa7de1938139d713ab31"
    ],
    "bytecodealliance/wasm-tools": [
        "e66235859a6ec0502bf6f9dcc358953eda4cafcc",
        "LICENSE-MIT",
        "31aa79387f27e730e33d871925e152e35e428031"
    ],
    "r-efi/r-efi": [
        "c0371abfefa6e779867c378f62f750747e320ca9",
        "AUTHORS",
        "d4a0956a0facf1a4ea7f8df94b0910c0a983fc68"
    ]
}


def text(data):
    return "\n".join(line.rstrip() for line in data.decode("utf-8-sig").strip().splitlines())


def extra(pkg, commit, directory):
    repo = "/".join(pkg["repository"].split("/")[3:5])
    ref, name, blob = REFERENCES[repo]
    if commit != ref:
        raise ValueError("Review missing upstream notice again for " + repo)
    if directory:
        data = (directory / (repo.split("/")[1] + ".txt")).read_bytes()
    else:
        url = f"https://raw.githubusercontent.com/{repo}/{ref}/{name}"
        with urlopen(url, timeout=30) as reply:
            data = reply.read(1 << 20)
    if hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest() != blob:
        raise ValueError("Unexpected upstream notice " + repo)
    return f"https://github.com/{repo}/blob/{ref}/{name}", text(data)


def notice(cargo, name, checksum, directory):
    files = list((cargo / "registry/cache").glob(f"index.crates.io-*/{name}.crate"))
    path = next((p for p in files if hashlib.sha256(p.read_bytes()).hexdigest() == checksum), None)
    if path is None:
        raise ValueError(f"Fetch the pinned crate {name} first")
    with tarfile.open(path) as archive:
        prefix = name + "/"

        def raw(rel):
            return archive.extractfile(prefix + rel).read()

        pkg = tomllib.loads(raw("Cargo.toml").decode())["package"]
        spdx = pkg["license"]
        names = {p.removeprefix(prefix) for p in archive.getnames()}
        labels = [p for p in ("COPYRIGHT", "COPYING", "LICENSE-UNICODE") if p in names]
        # sha1_smol's BSD notice names the copyright holders in this file.
        if pkg["name"] == "sha1_smol":
            labels.append("AUTHORS")
        primary = next((f for f in ("LICENSE-MIT", "license-mit", "LICENSE-MIT0", "LICENSE.MIT", "LICENSE", "LICENSE.txt") if f in names), None)
        if primary:
            return spdx, pkg.get("repository", ""), "\n\n".join(
                text(raw(rel)) for rel in [*labels, primary])
        url, content = extra(pkg, json.loads(raw(".cargo_vcs_info.json"))["git"]["sha1"], directory)
        return spdx, url, content


def generate(directory):
    cargo = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    registry, git = {}, set()
    for lock in LOCKS:
        for package in tomllib.loads((ROOT / lock).read_text(encoding="utf8"))["package"]:
            origin = package.get("source")
            name = package["name"] + "-" + package["version"]
            if origin is None:
                continue
            if origin.startswith("registry+https://github.com/rust-lang/crates.io-index"):
                registry[name] = package["checksum"]
            elif package["name"] == "sculta-core" and origin.startswith("git+https://github.com/wrong-nebula/sculta.git?"):
                git.add(name + " | GPL-3.0-or-later | https://github.com/wrong-nebula/sculta/tree/" + origin.split("#")[-1])
            else:
                raise ValueError("Review external package " + name)
    groups = defaultdict(list)
    # The existing in-tree Earcut port is outside Cargo's package graph.
    repo = "mapbox/earcut"
    source, words = extra({"repository": "https://github.com/" + repo}, REFERENCES[repo][0], directory)
    groups[words].append("Mapbox Earcut (adapted in rust/formo_core/src/earcut.rs) | ISC | " + source)
    for name, checksum in sorted(registry.items()):
        spdx, source, words = notice(cargo, name, checksum, directory)
        groups[words].append(f"{name} | {spdx} | {source}".rstrip(" |"))
    out = ["FORMO modeling engine and headless tools",
           "Generated by scripts/rust_notices.py from " + " and ".join(LOCKS) + ".",
           "This scope includes target-specific and build dependencies. A particular",
           "artifact can use a subset. The separate desktop client has its own lock.",
           "For alternative licenses the permission text selected here applies.",
           "The GNU GPL version 3 is supplied with FORMO. The Sculta Cargo dependency is unmodified.",
           "FORMO adapts the Sculta contributors' closest_pt_on_tri (GPL-3.0-or-later) in",
           "rust/formo_core/src/model/analysis/picking/nearest.rs, using cached edge vectors",
           "and a direct plane projection. Source and revision are given in that file.",
           "FORMO adapts the Sculta contributors' point_inside_triangles (GPL-3.0-or-later)",
           "in rust/formo_core/src/model/analysis/picking/containment.rs with a local origin,",
           "compensated summation, boundary and uncertainty checks. See that file for source.",
           "", *sorted(git)]
    for words, lines in groups.items():
        out.extend(["", "-" * 72, *lines, "", words])
    return "\n".join(out) + "\n"


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--reference-dir", type=Path,
                        help="Use already fetched upstream <repository>.txt files, without network access")
    args = parser.parse_args()
    contents = generate(args.reference_dir)
    if args.check:
        if OUTPUT.read_text(encoding="utf8") != contents:
            raise SystemExit("Refresh rust/THIRD_PARTY.txt")
    else:
        OUTPUT.write_text(contents, encoding="utf8", newline="\n")
