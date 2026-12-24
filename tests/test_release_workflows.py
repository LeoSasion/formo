# SPDX-License-Identifier: GPL-3.0-or-later
"""A manual candidate build may target a tag without publishing its outputs."""
from pathlib import Path
import re

import pytest


@pytest.mark.parametrize("workflow,expected", [
    ("build-windows.yml", 1),
    ("release-flatpak.yml", 1),
    ("release-macos.yml", 1),
    ("release.yml", 3),
])
def test_only_tag_pushes_publish_builds(workflow, expected):
    source = (Path(__file__).resolve().parents[1] / ".github/workflows" / workflow).read_text(
        encoding="utf-8")
    # workflow_dispatch can itself carry refs/tags/v*. Check each publishing
    # step independently, including the separate Snap Store upload.
    steps = re.split(r"^      - ", source, flags=re.MULTILINE)
    publishers = [step for step in steps if any(command in step for command in (
        "softprops/action-gh-release@", "gh release upload ", "snapcraft upload "))]
    assert len(publishers) == expected
    for step in publishers:
        assert re.findall(r"^        if: (.*)$", step, re.MULTILINE) == [
            "github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')"]
