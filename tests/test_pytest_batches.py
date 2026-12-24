# SPDX-License-Identifier: GPL-3.0-or-later
"""A failed pytest process must fail the aggregate, even without a summary."""
import subprocess
import sys

import pytest

from scripts import pytest_batches


@pytest.mark.parametrize(("status", "log", "expected", "summary"), [
    (1, "1 failed in 0.1s\nplugin finished\n", 1, "FAILED: batch 1"),
    (1, "", 1, "FAILED: batch 1"),
    (1, "1 failed in 0.1s\n", 1, "1 failed"),
    (5, "1 deselected in 0.1s\n", 0, "1 deselected"),
    (0, "1 passed in 0.1s\n", 0, "2 passed"),
])
def test_batch_status_survives_later_success(tmp_path, monkeypatch, capsys,
                                             status, log, expected, summary):
    for name in ("test_a.py", "test_b.py"):
        (tmp_path / name).touch()
    monkeypatch.setattr(sys, "argv", ["pytest_batches.py", "--batches", "2", str(tmp_path)])
    results = iter([(status, log), (0, "1 passed in 0.1s\n")])

    def run(cmd, **kwargs):
        code, output = next(results)
        return subprocess.CompletedProcess(cmd, code, output, "")

    monkeypatch.setattr(subprocess, "run", run)
    assert pytest_batches.main() == expected
    report = capsys.readouterr().out
    assert summary in report
    assert "(2 batches)" in report
