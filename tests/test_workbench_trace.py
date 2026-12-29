"""The isolated benchmark checkout must contain the workbench's compile-time inputs."""
from pathlib import Path
import subprocess
import sys


def test_prepare_trace_copies_document_identity_sources(tmp_path):
    repo = Path(__file__).resolve().parents[1]
    prepare = repo / "benchmarks/workbench/ui/prepare_trace.py"
    subprocess.run([sys.executable, prepare, repo, tmp_path], check=True)
    for source in ("core/branding.py", "core/version.py", "rust/standalone-version.txt"):
        assert (tmp_path / source).read_bytes() == (repo / source).read_bytes()
