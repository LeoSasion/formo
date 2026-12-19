# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Minimal DXF writer for composer view exports (C4).

Writes an ASCII DXF R12 with LINE entities (and SOLID ones for filled
areas) — the least common denominator
every CAD opens, IngeCAD included (the bridge the ecosystem plan calls
for: FORMO · 方墨 produces the 2D view, IngeCAD signs and prints it).
Coordinates go out in MODEL units (metres): the drawing is the true-size
orthographic view, not paper.
"""
from __future__ import annotations

from contextlib import nullcontext
import io
import os
from pathlib import Path


def _layer_name(name: str) -> str:
    return (name or "VISTA").strip().upper().replace(" ", "_") or "VISTA"


#: The line types a view export may declare: description and pattern in
#: drawing units (dash > 0, gap < 0, dot 0).
_LTYPES = {
    "DASHED": ("__ __ __ __", (0.5, -0.25)),
    "HIDDEN": ("_ _ _ _ _ _", (0.25, -0.125)),
    "DASHEDX2": ("____  ____  ____", (1.0, -0.5)),
    "DOT": (". . . . . .", (0.0, -0.25)),
    "DASHDOT": ("__ . __ . __", (0.5, -0.25, 0.0, -0.25)),
    "DIVIDE": ("__ . . __ . . __", (0.5, -0.25, 0.0, -0.25, 0.0, -0.25)),
    "CENTER": ("____ _ ____ _ ____", (1.25, -0.25, 0.25, -0.25)),
    "PHANTOM": ("____ _ _ ____ _ _", (1.25, -0.25, 0.25, -0.25, 0.25, -0.25)),
    "BORDER": ("__ __ . __ __ .", (0.5, -0.25, 0.5, -0.25, 0.0, -0.25)),
}


def _nearest_aci(rgb) -> int:
    """The standard palette colour (1–255, 7 excluded) closest to ``rgb``
    (0–1 floats)."""
    try:
        from ezdxf.colors import DXF_DEFAULT_COLORS, int2rgb
    except ImportError:                       # pragma: no cover
        return 7
    r, g, b = (float(c) * 255.0 for c in rgb[:3])
    best, best_d = 7, float("inf")
    for aci in range(1, 256):
        if aci == 7:
            continue
        cr, cg, cb = int2rgb(DXF_DEFAULT_COLORS[aci])
        d = (cr - r) ** 2 + (cg - g) ** 2 + (cb - b) ** 2
        if d < best_d:
            best, best_d = aci, d
    return best


def _write_block(stream, name, rows, shape, crlf):
    """Write complete numeric rows in bounded blocks, or leave a live reader alone."""
    import numpy as np
    from core._native import native

    if (type(rows) is not np.ndarray or type(name) is not str
            or rows.shape[1:] != shape or rows.dtype != np.float64
            or not rows.flags.c_contiguous or not rows.flags.aligned
            or type(stream) is not io.TextIOWrapper):
        return False
    # Replace non-ASCII exactly as the file does, after layer grouping.
    # Includes lone surrogates which do not fit into a Rust str.
    if not name.isascii():
        name = name.encode("ascii", "replace").decode("ascii")
    # Only the workbench's own write-through buffer accepts bytes directly.
    # The public writer keeps its stream's encoding and newline semantics.
    binary = stream.write_through and type(stream.buffer) is io.BytesIO
    write = stream.buffer.write if binary else stream.write
    size = max(1, 1048576 // (len(name) + 256))
    for start in range(0, len(rows), size):
        chunk = rows[start:start+size]
        write(native.dxf_entities(name, chunk.reshape(len(chunk), -1), crlf=crlf, binary=binary))
    return True


def save_dxf_lines(path: str | Path, segments, layer: str = "VISTA") -> int:
    """Write ``segments`` — an iterable of (x0, y0, x1, y1) in metres —
    as LINE entities on ``layer``. Returns the number of lines written."""
    return save_dxf_layers(path, [(layer, segments)])


def save_dxf_layers(path: str | Path, groups, solids=(), texts=()) -> int:
    """Write several ``(layer, segments)`` groups into one DXF — the
    composer's line classes (edges / profiles / section cut) each on its
    own layer, so the CAD's pen table gives them their weights. Empty
    groups still declare their layer. Returns the number of lines written.

    R12 ASCII needs no HEADER section; readers default sensibly, and
    omitting it sidesteps every version-variable there is.

    A group may carry a third element, its linetype: ``"DASHED"`` for the
    hidden lines (issue #81), ``"DASHDOT"`` or ``"DOT"`` for a model layer
    inked that way — declared in an LTYPE table so any CAD draws that layer
    so on its own. A fourth, an RGB colour (0–1), colours the layer with
    the nearest colour of the standard palette (R12 has no true colour). A
    fifth, a dash pattern in drawing units, declares a line type of its own
    by the third's name (a document's custom line type).

    ``solids`` — ``(layer, quads, rgb)`` groups, each quad four corners
    (bottom left, bottom right, top left, top right) — go out as SOLID
    entities on their layer, first, so the lines are drawn over them: the
    filled cuts and the grounds under the hatches. ``texts`` — ``(layer, x,
    y, height, degrees, text)`` — go out as TEXT entities centred on their
    point: the words a line type writes along its lines."""
    return _write_layers(lambda: open(path, "w", encoding="ascii", errors="replace"),
                         groups, solids, texts)


def dxf_bytes(groups, solids=(), texts=()) -> bytes:
    """Encode a workbench reply with the file writer's exact newline and ASCII rules."""
    # The core can emit CRLF with the group codes, avoiding another
    # full scan and copy of millions of numeric lines on Windows.
    with io.BytesIO() as buf, io.TextIOWrapper(
            buf, encoding="ascii", errors="replace", newline="", write_through=True) as stream:
        _write_layers(lambda: nullcontext(stream), groups, solids, texts, crlf=os.linesep == "\r\n")
        stream.flush()
        return buf.getvalue()


def _write_layers(destination, groups, solids, texts, *, crlf=False):
    # A file is opened only after validating the layer and line type tables.
    names: dict = {}
    colors: dict = {}
    own: dict = {}
    for layer, _quads, rgb in solids:
        name = _layer_name(layer)
        names.setdefault(name, "CONTINUOUS")
        if rgb is not None:
            colors.setdefault(name, _nearest_aci(rgb))
    for group in groups:
        if len(group) > 4 and group[2] and group[4]:
            own.setdefault(group[2], ("".join("_" if v > 0 else " "
                                              if v < 0 else "."
                                              for v in group[4]),
                                      tuple(group[4])))
        name = _layer_name(group[0])
        ltype = group[2] if len(group) > 2 and group[2] else "CONTINUOUS"
        names.setdefault(name, ltype)
        if len(group) > 3 and group[3] is not None:
            colors.setdefault(name, _nearest_aci(group[3]))
    table = dict(_LTYPES)
    table.update(own)
    used = [lt for lt in table if lt in names.values()]
    n = 0
    with destination() as f:
        def w(text):
            return f.write(text.replace("\n", "\r\n"))

        if not crlf:
            w = f.write
        w("0\nSECTION\n2\nTABLES\n")
        if used:
            # In drawing units (metres at 1:1; the CAD's LTSCALE adapts
            # them to the plot scale).
            w(f"0\nTABLE\n2\nLTYPE\n70\n{len(used)}\n")
            for lt in used:
                desc, pattern = table[lt]
                total = sum(abs(d) for d in pattern)
                w(f"0\nLTYPE\n2\n{lt}\n70\n0\n3\n{desc}\n72\n65\n"
                  f"73\n{len(pattern)}\n40\n{total:g}\n")
                for d in pattern:
                    w(f"49\n{d:g}\n")
            w("0\nENDTAB\n")
        w(f"0\nTABLE\n2\nLAYER\n70\n{len(names)}\n")
        for name, ltype in names.items():
            w(f"0\nLAYER\n2\n{name}\n70\n0\n62\n{colors.get(name, 7)}\n"
              f"6\n{ltype}\n")
        w("0\nENDTAB\n0\nENDSEC\n")
        w("0\nSECTION\n2\nENTITIES\n")
        from core._native import native
        solid_record = native.dxf_format(True).format
        for layer, quads, _rgb in solids:
            name = _layer_name(layer)
            if _write_block(f, name, quads, (4, 2), crlf):
                continue
            # A generator can raise, mutate the following row or expose
            # values with a custom __format__. Preserve each unpack/write.
            for (ax, ay), (bx, by), (cx, cy), (dx, dy) in quads:
                w(solid_record(name, ax, ay, bx, by, cx, cy, dx, dy))
        for layer, x, y, height, angle, words in texts:
            name = _layer_name(layer)
            words = str(words).replace("\n", " ")
            w(f"0\nTEXT\n8\n{name}\n10\n{x:.9g}\n20\n{y:.9g}\n30\n0\n"
              f"40\n{height:.9g}\n1\n{words}\n50\n{angle:.6g}\n"
              f"72\n1\n11\n{x:.9g}\n21\n{y:.9g}\n31\n0\n73\n2\n")
        line_record = native.dxf_format(False).format
        for group in groups:
            layer, segments = group[0], group[1]
            name = _layer_name(layer)
            if _write_block(f, name, segments, (4,), crlf):
                n += len(segments)
                continue
            for x0, y0, x1, y1 in segments:
                w(line_record(name, x0, y0, x1, y1))
                n += 1
        w("0\nENDSEC\n0\nEOF\n")
    return n
