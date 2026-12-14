# SPDX-License-Identifier: GPL-3.0-or-later
"""Read and edit the real entity-specific properties used by Entity Info."""
from core import layers, openings
from core.curve_segments import MAX_SEGMENTS, ResegmentCurveCommand, read_curve
from core.edits import soften_targets
from core.history import SoftenEdgesCommand
from core.mesh import Edge


def selected_curve(doc, targets):
    if not targets or not all(isinstance(obj, Edge) for obj in targets):
        return None
    curve_id = targets[0].curve
    if curve_id is None or any(edge.curve != curve_id for edge in targets):
        return None
    shape = read_curve(doc.scene.mesh, targets[0])
    return shape if shape is not None and set(shape.edges) == set(targets) else None


def snapshot(doc, args):
    if not isinstance(args, dict):
        raise ValueError("Expected a selection of editable entities.")
    targets, _ = doc._targets(args)
    curve = selected_curve(doc, targets)
    edges = soften_targets(doc.scene.mesh, targets)
    openings_targets = openings.cutting_targets(doc.scene, targets)
    return {"curve": {"segments": curve.segments, "minimum": curve.minimum, "maximum": MAX_SEGMENTS,
                      "closed": curve.closed, "flat": curve.flat, "radius": curve.radius,
                      "layers": sorted({layers.layer_of(edge) for edge in curve.edges})} if curve else None,
            "soften": any(not edge.soft for edge in edges),
            "harden": any(edge.soft for edge in edges),
            "opening": {"all": all(openings.wants_opening(obj) for obj in openings_targets),
                        "any": any(openings.wants_opening(obj) for obj in openings_targets),
                        "cut": sum(bool((openings.made(obj) or {}).get("a")) for obj in openings_targets)}
                       if openings_targets else None}


def command(doc, args):
    targets, _ = doc._targets(args)
    op = args["op"]
    if op == "curve_segments":
        curve = selected_curve(doc, targets)
        if curve is None or not curve.flat:
            raise ValueError("Choose one complete circle, arc or polygon on a flat plane.")
        count = args.get("count")
        if type(count) is not int or not curve.minimum <= count <= MAX_SEGMENTS:
            raise ValueError(f"Choose between {curve.minimum} and {MAX_SEGMENTS} segments.")
        if count != curve.segments:
            doc._execute(ResegmentCurveCommand(targets[0], count, _validated=(doc.scene.mesh, curve)))
    elif op == "edge_soften":
        soft = args.get("soft")
        if type(soft) is not bool:
            raise ValueError("Choose whether to soften or harden the edges.")
        edges = [edge for edge in soften_targets(doc.scene.mesh, targets) if bool(edge.soft) != soft]
        if not edges:
            raise ValueError("Choose editable edges or the faces on both sides of a seam.")
        doc._execute(SoftenEdgesCommand(edges, soft=soft))
    else:
        enabled = args.get("enabled")
        groups = openings.cutting_targets(doc.scene, targets)
        if type(enabled) is not bool or not groups:
            raise ValueError("Choose groups or components that can cut an opening.")
        if any(openings.wants_opening(group) != enabled for group in groups):
            doc._execute(openings.SetCutOpeningCommand(groups, enabled))
