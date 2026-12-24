# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Opening a document must let the previous one go.

The first release check (0.5.3, 25-09-2026) found the viewport's chunk
caches — keyed by id() of groups and meshes — never emptied: every New /
Open kept the old document's chunks and, through their pick arrays, its
faces. Five reopenings of the Plaza Yanque took 0.5.2 from 610 to 1440 MB."""
from __future__ import annotations

import gc
import os
from pathlib import Path

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

DOC = (Path(__file__).resolve().parents[1] / "examples"
       / "banca-pergola-yanque.igz")


def _build_chunks(vp):
    faces = set()
    for group in vp._placements():
        vp._group_chunk(group)
        faces.update(map(id, group.mesh.faces))
    assert faces and vp._group_chunks
    return len(vp._group_chunks), faces


def test_reopening_a_document_keeps_no_chunk_or_face_of_the_old_one():
    from PySide6.QtCore import QCoreApplication, QEvent
    from core.mesh import Face
    from views.main_window import MainWindow
    win = MainWindow()
    try:
        counts = []
        for _ in range(3):
            assert win.open_path(DOC)
            doc = win._doc
            assert doc.same_file(DOC)
            chunks, faces = _build_chunks(win.viewport)
            counts.append((chunks, len(faces)))
            # Opening the same path with its tab still open only activates it.
            assert win.close_document(doc)
            assert doc not in win._documents and doc.viewport is None
            del doc
            QCoreApplication.processEvents()
            QCoreApplication.sendPostedEvents(None, QEvent.DeferredDelete)
            # Collect the viewport first. Its destruction can leave cycles
            # in the now unreachable mesh until the next collection.
            gc.collect()
            gc.collect()
            assert not any(id(o) in faces for o in gc.get_objects()
                           if type(o) is Face)
        assert counts[0] == counts[1] == counts[2]
    finally:
        win._saved_version = win.viewport.scene.version
        win.close()
