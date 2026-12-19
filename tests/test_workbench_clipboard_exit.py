# SPDX-License-Identifier: GPL-3.0-or-later
"""The offscreen text backend must not acquire a lazy model clipboard."""
import os
from pathlib import Path
import subprocess
import sys


def _copy_after_text():
    from PySide6.QtWidgets import QApplication
    from scripts import formo_workbench as wb, workbench_solid_text as text
    from scripts.workbench_components import paste_preview

    assert QApplication.instance() is None
    with wb.WorkbenchServer(0, None) as server:
        doc = server.sessions["one"] = wb.Document()
        other = server.sessions["two"] = wb.Document()
        fonts = text.options(doc, None, desktop=False)["fonts"]
        font = next(f for f in fonts if f.startswith("Source Han Sans"))
        draft = text.preview(doc, dict(text="庭院", font=font, bold=True, italic=False,
                                       height="250 mm", depth="30 mm"), desktop=False)
        assert len(draft["edges"]) > 50
        app = QApplication.instance()
        assert app.platformName() == "offscreen"
        before = app.clipboard().mimeData()

        def edit(op, **kwargs):
            doc.command(dict(op=op, **kwargs))
            return doc.snapshot("one")

        face = edit("rectangle", start=[0, 0], end=[2, 3])["selected"]
        for op, count in (("copy", 2), ("cut", 1)):
            assert edit(op, ids=[face])["can_paste"]
            assert app.clipboard().mimeData() is before
            assert other.clipboard is None
            assert len(paste_preview(doc.scene, doc.clipboard)["mesh"]["edges"]) == 4
            assert len(edit("paste", point=[6, 3, 0])["mesh"]["triangles"]) == count * 2
            assert len(edit("undo")["mesh"]["triangles"]) == (count - 1) * 2
            assert len(edit("redo")["mesh"]["triangles"]) == count * 2
            edit("undo")
    assert app.clipboard().mimeData() is before


def test_offscreen_workbench_exits_normally_after_text_copy_and_cut():
    # conftest's normal cleanup would hide a failure during interpreter shutdown.
    result = subprocess.run(
        [sys.executable, "-m", "tests.test_workbench_clipboard_exit"],
        cwd=Path(__file__).resolve().parents[1],
        env={**os.environ, "QT_QPA_PLATFORM": "offscreen"},
        capture_output=True, timeout=45,
    )
    assert result.returncode == 0, result.stderr.decode("utf-8", "replace")


def test_windowed_host_keeps_the_existing_copy_offer(monkeypatch):
    from types import SimpleNamespace
    from formats import clip
    from scripts import formo_workbench as wb

    # Keep this test independent of the user's actual clipboard.
    offers = []
    host = SimpleNamespace(platformName=lambda: "windows")
    monkeypatch.setattr(wb, "QGuiApplication", SimpleNamespace(instance=lambda: host))
    monkeypatch.setattr(clip, "publish", offers.append)
    doc = wb.Document()
    try:
        doc.command(dict(op="rectangle", start=[0, 0], end=[2, 3]))
        doc.command(dict(op="copy", ids=[doc.snapshot("s")["selected"]]))
        assert len(offers) == 1 and offers[0] is doc.clipboard
    finally:
        doc.close()


if __name__ == "__main__":
    _copy_after_text()
