# SPDX-License-Identifier: GPL-3.0-or-later
"""Hidden-line vector output from the active workbench or a saved scene."""

from PySide6.QtGui import QVector3D

from core.camera import OrbitCamera
from core import hlr, progress
from core.hlr import (KIND_CUT, KIND_PROFILE, hlr_drawing, hlr_perspective,
                      scene_cut_planes)
from core.layers import cut_hatches, line_styles
from core.scene import default_visibility
from core.vista_caras import _Parallel, _Perspective, view_faces, view_rect
from formats.dxf_out import dxf_bytes
from formats.dxf_view import dxf_cut_layers, dxf_groups_by_layer, grain_layers
from formats.svg_out import svg_text
from views.svg_export import SvgBuilder, widened
from scripts.workbench_drafting import number


def _camera(pose, width, height):
    cam = OrbitCamera()
    cam.target = QVector3D(*pose["target"])
    for field in ("distance", "yaw", "pitch", "fov_deg", "perspective"):
        setattr(cam, field, pose[field])
    cam.two_point = pose.get("two_point", False)
    cam.apply_lens(pose)
    cam.aspect = width / height
    return cam


def _parallel(scene, camera, *, fills=False):
    """Tag lines and cut rings in one drawing when their row order agrees."""
    tagged = len(scene.layers) > 1
    # A listener may cancel the second walk or edit the scene. Keep its
    # sequence of notifications. A single-layer line view has no tags.
    reuse = fills and progress._report is None and default_visibility(scene)
    geometry = None
    if reuse:
        fills = bool(cut_hatches(scene) and scene_cut_planes(scene))
        if fills and not tagged:
            # Plain lines and tagged fills may chain different rings.
            # Share only their source, before any row reordering.
            geometry = hlr.collect_geometry(scene, layers=True, arrays=True)
    share = tagged and fills and reuse
    drawing = hlr_drawing(scene, camera, geometry=geometry, layers=tagged,
                          depth_layers=grain_layers(scene) if share else None)
    if tagged:
        drawing.styles = line_styles(scene, True)
        groups = dxf_groups_by_layer(drawing, "VIEW", hidden_lines=False)
    else:
        kind = drawing.kinds
        groups = [("VIEW", drawing.segs[(kind != KIND_CUT) & (kind != KIND_PROFILE)]),
                  ("VIEW-PERFIL", drawing.segs[kind == KIND_PROFILE]),
                  ("VIEW-CORTE", drawing.segs[kind == KIND_CUT])]
    solids = []
    if fills:
        if geometry is not None and drawing.loops and progress._report is None:
            # With a single triangle tag the stable layer ordering is
            # already the input order. Chaining the same chords applies
            # that tag to every ring. Grain still needs its depth pass.
            tags = geometry[4]
            if (len(tags) and type(tag := tags[0]) is str
                    and all(type(t) is str and t == tag for t in tags)
                    and tag not in grain_layers(scene)):
                drawing.loop_layers = [tag] * len(drawing.loops)
                share = True
        lines, solids = dxf_cut_layers(scene, camera, geometry=geometry,
                                       drawing=drawing if share else None, packed=True)
        groups.extend(lines)
    return groups, solids


def _lines(scene, camera, axes=False):
    if camera.perspective:
        groups = [("VIEW", hlr_perspective(scene, camera))]
    else:
        groups, _ = _parallel(scene, camera)
    if axes:
        p = _Perspective(camera) if camera.perspective else _Parallel(camera)
        # Draw short model axes in the same projection as the hidden lines.
        import numpy as np
        lo, hi = scene.bounds()
        if lo is not None:
            radius = max(0.1, (hi - lo).length() * 0.3)
            for axis, label, color in zip(np.eye(3), "XYZ",
                                          ((.65, .2, .17), (.2, .5, .17), (.17, .38, .65))):
                projected = [p.point(point) for point in (np.zeros(3), axis * radius)]
                if all(point is not None for point in projected):
                    groups.append((f"Axis {label}", [(*projected[0], *projected[1])], "CONTINUOUS", color))
    return groups


def export(doc, args, checked_pose):
    if not isinstance(args, dict) or args.get("format") not in ("svg", "dxf"):
        raise ValueError("Choose SVG or DXF.")
    scene = doc.scene
    if args.get("view") is not None:
        rendered, pose = doc._rendered_view(args["view"])
        scene = rendered.scene
    else:
        pose = checked_pose(args.get("camera"))
        if pose is None:
            raise ValueError("Choose a usable active viewport.")
    width = number(args.get("width", 1200), 64, 8192, "Viewport width")
    height = number(args.get("height", 800), 64, 8192, "Viewport height")
    camera = _camera(pose, width, height)
    if args["format"] == "dxf":
        if camera.perspective:
            groups, solids = _lines(scene, camera), []
        else:
            groups, solids = _parallel(scene, camera, fills=True)
        return dxf_bytes(groups, solids)
    mode = args.get("faces", "lines")
    if mode not in ("lines", "materials", "unpainted"):
        raise ValueError("Choose a vector face style.")
    for key in ("axes", "shade", "shadows"):
        if key in args and type(args[key]) is not bool:
            raise ValueError("Choose a valid SVG option.")
    scale = number(args.get("scale", 100), 1, 10000, "Paper scale")
    paper = args.get("paper", "fit")
    if isinstance(paper, list) and len(paper) == 2:
        paper = tuple(number(value, 10, 5000, "Paper size") for value in paper)
    elif paper == "fit":
        paper = None
    elif paper != "screen":
        raise ValueError("Choose the viewport size, scale or a paper size.")
    builder = SvgBuilder(
        lambda fast=True: _lines(scene, camera, args.get("axes", False)),
        lambda **opts: view_faces(scene, camera, **opts),
        scale_n=scale, window=lambda: view_rect(camera),
        screen_mm=(width * 25.4 / 96, height * 25.4 / 96),
        widen=lambda aspect: widened(camera, aspect),
    )
    faces = None if mode == "lines" else {
        "materials": mode == "materials", "textures": mode == "materials",
        "as_view": args.get("shade", True), "shadows": args.get("shadows", False),
    }
    if isinstance(paper, tuple):
        with widened(camera, paper[0] / paper[1]):
            x0, y0, x1, y1 = view_rect(camera)
            x, y = (x0 + x1) / 2, (y0 + y1) / 2
            dx, dy = (value * scale / 2000 for value in paper)
            svg, _ = svg_text(
                _lines(scene, camera, args.get("axes", False)), scale_n=scale,
                faces=view_faces(scene, camera, **faces) if faces else None,
                line_colours=mode != "unpainted", paper=paper,
                window=(x - dx, y - dy, x + dx, y + dy), margin=0,
            )
        return svg.encode("utf-8")
    svg, _ = builder.build(faces, {"area": "model" if paper is None else "view", "size": paper})
    return svg.encode("utf-8")
