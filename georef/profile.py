# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""Longitudinal terrain profile (Track G, G4) — the Google-Earth parity.

Given a traced polyline (a road, a boundary, a pipeline) and a
:class:`~georef.dem.DEMSampler`, this samples the **terrain elevation** under
the trace at a regular chainage and returns a :class:`Profile`: station /
elevation pairs, total length and per-segment slopes. It's a headless action
(``build``-style, invariant #3) — the QPainter panel and the live-update wiring
sit on top; the maths here has no GUI.

Chainage is horizontal (XY) distance along the trace — the trace itself is flat
on the base map (Z=0); the profile is the ground *under* it, sampled from the
DEM. When the DEM tiles for the area aren't loaded yet, the affected samples
come back ``None`` and ``Profile.complete`` is ``False``; the caller re-runs
once the sampler emits ``changed``.
"""
from __future__ import annotations

import math
from dataclasses import dataclass, field

from PySide6.QtGui import QVector3D

from core._native import native


@dataclass
class ProfileSample:
    """One sampled point along the trace."""
    station: float                  # horizontal distance from the start (m)
    x: float                        # local scene metres
    y: float
    elevation: float | None         # terrain elevation (m), None if not loaded


@dataclass
class Profile:
    """A sampled terrain profile along a polyline."""
    samples: list[ProfileSample] = field(default_factory=list)
    length: float = 0.0
    complete: bool = True           # every sample has an elevation

    def elevations(self) -> list[float]:
        return [s.elevation for s in self.samples if s.elevation is not None]

    def min_elevation(self) -> float | None:
        es = self.elevations()
        return min(es) if es else None

    def max_elevation(self) -> float | None:
        es = self.elevations()
        return max(es) if es else None

    def total_gain(self) -> float:
        """Cumulative uphill elevation gain (m)."""
        gain = 0.0
        prev = None
        for s in self.samples:
            if s.elevation is None:
                continue
            if prev is not None and s.elevation > prev:
                gain += s.elevation - prev
            prev = s.elevation
        return gain

    def slopes(self) -> list[tuple[float, float]]:
        """``(station, slope_percent)`` between consecutive sampled points."""
        out = []
        for a, b in zip(self.samples, self.samples[1:]):
            if a.elevation is None or b.elevation is None:
                continue
            ds = b.station - a.station
            if ds > 1e-9:
                out.append((a.station, (b.elevation - a.elevation) / ds * 100.0))
        return out


# ---- Path source ---------------------------------------------------------------

def selected_geopath(scene):
    """The :class:`~georef.geopath.GeoPath` to profile from the scene, or None.

    Prefers a single selected path; falls back to the only path in the scene so
    the common "one traced road" case profiles without an explicit selection.
    """
    from georef.geopath import GeoPath
    sel = [p for p in scene.selection if isinstance(p, GeoPath)]
    if len(sel) == 1:
        return sel[0]
    if not sel and len(getattr(scene, "geo_paths", [])) == 1:
        return scene.geo_paths[0]
    return None


# ---- Geometry helpers ----------------------------------------------------------

def polyline_length(pts: list[QVector3D]) -> float:
    """Horizontal (XY) length of the polyline."""
    total = 0.0
    for a, b in zip(pts, pts[1:]):
        total += math.hypot(b.x() - a.x(), b.y() - a.y())
    return total


def point_at_station(pts: list[QVector3D], s: float) -> tuple[float, float]:
    """Interpolate the ``(x, y)`` at horizontal chainage ``s`` along ``pts``."""
    if not pts:
        return 0.0, 0.0
    if s <= 0:
        return pts[0].x(), pts[0].y()
    acc = 0.0
    for a, b in zip(pts, pts[1:]):
        seg = math.hypot(b.x() - a.x(), b.y() - a.y())
        if acc + seg >= s:
            offset = s - acc if seg > 1e-12 else 0.0
            return native.profile_point((a.x(), a.y()), (b.x(), b.y()), seg, offset)
        acc += seg
    return pts[-1].x(), pts[-1].y()


# ---- The action ----------------------------------------------------------------

def sample_survey_profile(pts, sampler, spacing=None):
    """Sample an already loaded survey whose local route stays fixed."""
    xy = [p.toTuple()[:2] for p in pts]
    lengths = [math.hypot(u - x, v - y) for (x, y), (u, v) in zip(xy, xy[1:])]
    total = 0.
    for segment in lengths:
        total += segment
    return _sample_profile(pts, sampler, spacing, total, (xy, lengths))


def _profile_samples(pts, sampler, plan, length, spacing, count):
    if plan is not None:
        xy, lengths = plan
        for start in range(0, count, 1024):
            stations = [min(length, i * spacing) for i in range(start, min(start + 1024, count))]
            positions = native.profile_stations(xy, lengths, stations)
            elevations = sampler._profile_elevations(positions)
            yield from zip(stations, positions, elevations)
    else:
        # Other samplers may mutate the trace as tiles arrive.
        for i in range(count):
            s = min(length, i * spacing)
            x, y = point_at_station(pts, s)
            yield s, (x, y), sampler.elevation_at_local(QVector3D(x, y, 0.0))


def sample_profile(polyline: list[QVector3D], sampler,
                   spacing: float | None = None) -> Profile:
    """Sample terrain elevation along ``polyline`` using ``sampler``.

    ``spacing`` is the chainage step in metres; when ``None`` it defaults to
    length/256 (clamped to ≥1 m), giving a bounded, smooth profile. Requests the
    DEM tiles covering the trace first (idempotent); samples that fall on
    not-yet-loaded tiles come back ``None`` (``complete=False``).
    """
    pts = list(polyline)
    return _sample_profile(pts, sampler, spacing, polyline_length(pts), None)


def _sample_profile(pts, sampler, spacing, length, plan):
    if len(pts) < 2 or length <= 1e-9:
        return Profile([], 0.0, True)
    if spacing is None:
        spacing = max(length / 256.0, 1.0)
    n = max(int(math.ceil(length / spacing)), 1)

    # Make sure the DEM covering the trace is (being) fetched.
    lats, lons = [], []
    for p in pts:
        la, lo, _ = sampler.datum.local_to_geodetic(p)
        lats.append(la)
        lons.append(lo)
    sampler.ensure_area(min(lats), min(lons), max(lats), max(lons))

    samples, complete = [], True
    for s, (x, y), elev in _profile_samples(pts, sampler, plan, length, spacing, n + 1):
        if elev is None:
            complete = False
        samples.append(ProfileSample(s, x, y, elev))
    return Profile(samples, length, complete)


#: What a stored elevation is measured against, spelled out for the file.
VERTICAL_NOTES = {
    "odm": ("photogrammetric survey (ODM); WGS84 ellipsoidal heights unless "
            "the processing used ground control points"),
    "dem": "global DEM (SRTM-derived, orthometric)",
    "survey": "survey elevations in the vertical reference of the source CSV",
    "local": "local reference: heights are relative, not absolute",
}


def profile_to_csv(profile: Profile, vertical: str = "local",
                   datum_alt: float | None = None) -> str:
    """Render the profile as CSV text (station, x, y, elevation).

    A leading comment names the vertical reference. A profile is a deliverable:
    it ends up in an expediente, gets emailed, gets opened a year later by
    somebody else. A column of elevations that does not say what it is measured
    from is a number nobody can defend, and the cheapest place to fix that is
    here, in the file itself.
    """
    note = VERTICAL_NOTES.get(vertical, VERTICAL_NOTES["local"])
    lines = [f"# elevation reference: {note}"]
    if datum_alt is not None:
        lines.append(f"# scene Z=0 is at {datum_alt:.3f} m in that reference")
    lines.append("station_m,x_m,y_m,elevation_m")
    for s in profile.samples:
        elev = "" if s.elevation is None else f"{s.elevation:.3f}"
        lines.append(f"{s.station:.3f},{s.x:.3f},{s.y:.3f},{elev}")
    return "\n".join(lines) + "\n"
