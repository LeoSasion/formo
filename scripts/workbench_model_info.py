# SPDX-License-Identifier: GPL-3.0-or-later
"""Format one model takeoff for the workbench or its bound MCP client."""

from core.units import fmt_area, fmt_volume
from core.history import SetLocationCommand
from core.model_info import _location_anchored, collect_stats, material_rows, materials_csv


def snapshot(scene, *, for_mcp=False):
    stats = collect_stats(scene)
    rows = material_rows(stats)
    for row in rows:
        row["area_label"] = fmt_area(row["area"])
    for item in stats["bim_objects"]:
        item["area_label"] = fmt_area(item["area"])
        volume = item["volume"]
        item["volume_label"] = fmt_volume(volume) if volume is not None else None
    result = {
        "geometry": {key: stats[key] for key in (
            "total_faces", "total_edges", "total_verts", "tri_count", "loose_faces",
            "loose_edges", "loose_verts", "classic_groups", "instances", "group_verts",
            "group_edges", "group_faces", "dims_count", "text_count", "guides_count",
            "saved_views_count", "geo_paths_count", "bbox")},
        "materials": rows,
        "layers": stats["layers"],
        "bim": stats["bim_objects"],
    }
    if not for_mcp:
        result.update(location=stats["location"], location_anchored=_location_anchored(scene),
                      materials_csv=materials_csv(stats, rows=rows))
    return result


def clear_location(doc):
    if _location_anchored(doc.scene):
        raise ValueError("The project location anchors survey data. Use the Site panel.")
    if doc.scene.georef is not None:
        doc._execute(SetLocationCommand())
