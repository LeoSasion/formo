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
    files = ["Cargo.toml", "Cargo.lock", "../formo_api/Cargo.toml"]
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
