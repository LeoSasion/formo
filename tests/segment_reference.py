# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Independent pre-migration reference for the drawing and snap tests."""
from typing import Optional

from PySide6.QtGui import QVector3D

_SPLIT_TOLERANCE = 1e-4


def segment_intersection(
    p1: QVector3D,
    p2: QVector3D,
    p3: QVector3D,
    p4: QVector3D,
    tol: float = _SPLIT_TOLERANCE,
) -> Optional[QVector3D]:
    """Where segment ``p1-p2`` meets segment ``p3-p4`` in 3D, or ``None``.

    Uses the closest-points-between-two-lines solution and accepts the hit
    only when (a) the lines are not parallel, (b) their closest approach is
    within ``tol`` (so genuinely skew segments that merely *look* crossed in
    a 2D projection are rejected), and (c) both parameters land on their
    segment (endpoints included). The returned point is the midpoint of the
    closest approach, so an X-crossing yields one shared vertex for both
    edges. Collinear overlaps return ``None`` — those are a merge problem,
    handled separately, not a crossing.
    """
    d1 = p2 - p1
    d2 = p4 - p3
    len1 = d1.length()
    len2 = d2.length()
    if len1 < tol or len2 < tol:
        return None

    # Solve with unit directions. Guide lines are represented as segments of
    # +/- 10 km; using the raw vectors makes ``a*c - b*b`` subtract values
    # around 1e17 in float32 and loses the determinant for ordinary crossings.
    # Keeping the direction products near one avoids that cancellation while
    # preserving the segment parameters below in world units.
    components = lambda vector: (float(vector.x()), float(vector.y()),
                                 float(vector.z()))
    d1c = components(d1)
    d2c = components(d2)
    u1 = tuple(component / len1 for component in d1c)
    u2 = tuple(component / len2 for component in d2c)
    dot = lambda left, right: sum(left[i] * right[i] for i in range(3))
    a = dot(u1, u1)
    b = dot(u1, u2)
    c = dot(u2, u2)
    w0 = p1 - p3
    w = components(w0)
    d = dot(u1, w)
    e = dot(u2, w)
    denom = a * c - b * b
    if denom < 1e-12:
        return None  # parallel or collinear

    s = (b * e - c * d) / denom
    t = (a * e - b * d) / denom

    # Allow a hair past the endpoints (proportional to length) so a touch
    # exactly at a vertex still registers; same_position decides interior
    # vs endpoint later.
    margin1 = tol / len1
    margin2 = tol / len2
    if not (-margin1 <= s / len1 <= 1.0 + margin1):
        return None
    if not (-margin2 <= t / len2 <= 1.0 + margin2):
        return None

    p1c = components(p1)
    p3c = components(p3)
    point_on_1 = tuple(p1c[i] + u1[i] * s for i in range(3))
    point_on_2 = tuple(p3c[i] + u2[i] * t for i in range(3))
    gap = sum((point_on_1[i] - point_on_2[i]) ** 2 for i in range(3)) ** 0.5
    # QVector3D stores endpoints as float32. Long guide segments therefore
    # carry a small, length-dependent rounding error after normalization.
    distance_tol = max(tol, 1.0e-7 * max(len1, len2))
    if gap > distance_tol:
        return None  # skew: lines pass without meeting
    return QVector3D(*((point_on_1[i] + point_on_2[i]) * 0.5
                       for i in range(3)))
