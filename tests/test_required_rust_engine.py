# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""The required Rust engine loads and matches this checkout's sources."""
import pytest

from core import _native


def test_rust_is_required_even_when_legacy_override_is_set(monkeypatch):
    monkeypatch.setenv("INGETRAZO_RUST", "0")
    monkeypatch.delattr(_native, "native", raising=False)
    assert _native.native is _native.require()


def test_missing_rust_reports_how_to_rebuild(monkeypatch):
    monkeypatch.setattr(_native, "_module", None)
    with pytest.raises(ImportError, match="maturin develop --release"):
        _native.require()


def _source_hash(src):
    """build.rs's fingerprint of the sources (FNV-1a 64, CR dropped)."""
    files = ["Cargo.toml", "Cargo.lock", "src/model/builtin.pat", "../formo_api/Cargo.toml",
             "../THIRD_PARTY.txt", "../../LICENSE"]
    for directory in ("src", "../formo_api/src"):
        base = src / directory
        files.extend(f"{directory}/{p.relative_to(base).as_posix()}" for p in base.rglob("*.rs"))
    files.sort()
    h = 0xcbf29ce484222325
    for f in files:
        data = f.encode() + b"\0" + (src / f).read_bytes()
        for b in data.replace(b"\r", b""):
            h = ((h ^ b) * 0x100000001b3) & 0xFFFFFFFFFFFFFFFF
    return f"{h:016x}"


def test_the_installed_module_matches_its_sources():
    """A module built before the last change to rust/ measures yesterday's
    kernels: in a source checkout, it must have been built from these
    very sources."""
    from pathlib import Path
    mod = _native.require()
    src = Path(__file__).resolve().parents[1] / "rust" / "formo_core"
    if not src.is_dir():
        pytest.skip("not a source checkout")
    built = getattr(mod, "SOURCE_HASH", None)
    assert built == _source_hash(src), (
        "formo_core was built from other sources than rust/: "
        "run scripts/build_native.sh")


def test_modeling_notices_are_in_the_python_and_native_hosts():
    import os
    from pathlib import Path
    import subprocess

    root = Path(__file__).resolve().parents[1]
    notice = (root / "rust" / "THIRD_PARTY.txt").read_text(encoding="utf8")
    expected = notice + "\n" + (root / "LICENSE").read_text(encoding="utf8")
    assert _native.require().OPEN_SOURCE_NOTICES.replace("\r\n", "\n") == expected
    for line in ("sculta-core-0.4.8-dev", "meshbrep-0.4.0", "Mapbox Earcut", "ISC License",
                 "sha1_smol-1.0.1", "BSD 3-Clause License", "Koka El Kiwi",
                 "Copyright (c) The NeoSCAD contributors", "GNU GENERAL PUBLIC LICENSE"):
        assert line in expected
    cli = os.environ.get("FORMO_CLI")
    if cli:
        raw = subprocess.check_output([cli, "--licenses"], timeout=10)
        assert raw.decode("utf8").replace("\r\n", "\n") == expected
