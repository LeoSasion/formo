# SPDX-License-Identifier: GPL-3.0-or-later
"""Regenerate the notices for the Rust workspace, formo_core and optional desktop.
Use Python 3.11+ after cargo fetch --locked for both Cargo.toml files.
"""
from __future__ import annotations

import argparse
from collections import defaultdict
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tarfile
import tomllib
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parents[1]
LOCKS = ("rust/Cargo.lock", "rust/formo_core/Cargo.lock")
OUTPUT = ROOT / "rust/THIRD_PARTY.txt"
# Packages omitting the permission text from the published archive.
# Verify repository revision from the crate and the exact Git blob.
REFERENCES = {
    "emilk/egui": [
        "44cdd653e2317d300fb8a6c9c36b03f23991e803",
        "LICENSE-MIT",
        "673ea5f0505d6fa65c6a2b6a753c93b8e19d11b9"
    ],
    "AccessKit/accesskit": [
        "5801c4a49ff9b2c9ec3f77b3c31272d0da4c5cd3",
        "LICENSE-APACHE",
        "1b5ec8b78e237b5c3b3d812a7c0a6589d0f7161d"
    ],
    "aclysma/profiling": [
        "8271551172eb6fa4cba47369aedd93790c623df9",
        "LICENSE-MIT",
        "6a84e059ad8b43e03c2b06bc2af4dc1d8442808d"
    ],
    "DoumanAsh/clipboard-win": [
        "ed27008ae5d1f10cfbb266de039f0fb35fd05a56",
        "LICENSE",
        "36b7cd93cdfbac762f5be4c6ce276df2ea6305c2"
    ],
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
    # accesskit and accesskit_winit ship from different revisions with the same license blob.
    if repo == "AccessKit/accesskit" and commit == "0b6901a8c8e6fb1cb5a2dc7c19dc7bee1cc5ad09":
        ref = commit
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


def notice(cargo, name, checksum, directory, *, desktop=False):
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
        labels = [p for p in ("COPYRIGHT", "COPYING", "LICENSE-UNICODE", "NOTICES.md") if p in names]
        # sha1_smol's BSD notice names the copyright holders in this file.
        if pkg["name"] == "sha1_smol":
            labels.append("AUTHORS")
        primary_names = ("LICENSE-MIT", "license-mit", "LICENSE-MIT0", "LICENSE.MIT", "LICENSE", "LICENSE.txt")
        if desktop:
            primary_names = ("LICENSE-MIT.md", "LICENSE-MIT.txt", "LICENSE.md", *primary_names)
            labels.extend(p for p in ("NOTICE", "AUTHORS", "LICENSE-LIBM-MIT", "src/spin/LICENSE") if p in names)
            if name == "hexf-parse-0.2.1" and spdx == "CC0-1.0":
                return spdx, pkg["repository"], "CC0 1.0 Universal\nhttps://creativecommons.org/publicdomain/zero/1.0/legalcode.en"
        if not desktop:
            primary_names += ("LICENSE.md",)
        primary = next((f for f in primary_names if f in names), None)
        if primary:
            return spdx, pkg.get("repository", ""), "\n\n".join(
                text(raw(rel)) for rel in [*labels, primary])
        url, content = extra(pkg, json.loads(raw(".cargo_vcs_info.json"))["git"]["sha1"], directory)
        if desktop and pkg["name"] == "epaint_default_fonts":
            for font, label in (
                ("emoji-icon-font", "emoji-icon-font-mit-license"),
                ("Hack-Regular", "Hack-Regular"),
                ("NotoEmoji-Regular, Copyright 2013 Google Inc.", "OFL"),
                ("Ubuntu-Light, Copyright 2011 Canonical Ltd.", "UFL"),
            ):
                content += f"\n\n{font}\n" + text(raw(f"fonts/{label}.txt"))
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


DESKTOP = ROOT / "rust/formo_workbench"


def generate_desktop(directory):
    """Only add packages missing from the two lock files covered by the main notice."""
    cargo = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    target = "x86_64-pc-windows-gnu"
    tree = subprocess.check_output([
        "cargo", "tree", "--locked", "--offline", "--target", target, "--features", "standalone",
        "--edges", "normal,build", "--prefix", "none", "--format", "{p}",
    ], cwd=DESKTOP, encoding="utf8")
    active = {tuple(line.split()[:2]) for line in tree.splitlines()}
    covered = {(p["name"], p["version"], p.get("source")) for lock in LOCKS
               for p in tomllib.loads((ROOT / lock).read_text(encoding="utf8"))["package"]}
    groups = defaultdict(list)
    for p in tomllib.loads((DESKTOP / "Cargo.lock").read_text(encoding="utf8"))["package"]:
        name, version, source = p["name"], p["version"], p.get("source")
        if (name, "v" + version) not in active or (name, version, source) in covered or name == "formo_workbench":
            continue
        if source != "registry+https://github.com/rust-lang/crates.io-index":
            raise ValueError("Review additional package " + name)
        key = name + "-" + version
        spdx, url, words = notice(cargo, key, p["checksum"], directory, desktop=True)
        groups[words].append(f"{key} | {spdx} | {url}".rstrip(" |"))
    out = ["FORMO standalone desktop | " + target,
           "Generated by scripts/rust_notices.py --desktop from rust/formo_workbench/Cargo.lock.",
           "Supplement to rust/THIRD_PARTY.txt for the Windows standalone build and its build tools.",
           "For alternative licenses the permission text selected here applies.",
           "The additional application fonts have separate OFL notices."]
    for words, lines in groups.items():
        out.extend(["", "-" * 72, *lines, "", words])
    return "\n".join(out) + "\n"


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--desktop", action="store_true", help="Windows GNU desktop supplement")
    parser.add_argument("--reference-dir", type=Path,
                        help="Use already fetched upstream <repository>.txt files, without network access")
    args = parser.parse_args()
    output = DESKTOP / "THIRD_PARTY.txt" if args.desktop else OUTPUT
    contents = (generate_desktop if args.desktop else generate)(args.reference_dir)
    if args.check:
        if output.read_text(encoding="utf8") != contents:
            raise SystemExit("Refresh " + output.relative_to(ROOT).as_posix())
    else:
        output.write_text(contents, encoding="utf8", newline="\n")
