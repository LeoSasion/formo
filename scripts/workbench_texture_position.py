"""Shared face texture placement for the desktop and Web workbench."""
import math

from PySide6.QtGui import QVector3D

from core.mesh import Face
from tools.texture_position import TextureMap, TexturePositionTool


def sides(face):
    return [TexturePositionTool.side_texture(face, side) is not None
            for side in ("front", "back")]


def _values(raw, length):
    if (not isinstance(raw, list) or len(raw) != length
            or any(type(value) not in (int, float) or not -1e8 <= value <= 1e8 for value in raw)):
        raise ValueError("Choose a finite texture placement.")
    return raw


def _surface(document, args):
    if not isinstance(args, dict) or args.get("side") not in ("front", "back"):
        raise ValueError("Choose a textured face side.")
    face = document._entity(args.get("id"))
    side = args["side"]
    tex = TexturePositionTool.side_texture(face, side) if isinstance(face, Face) else None
    if tex is None:
        raise ValueError("Choose a face with a texture on the visible side.")
    return face, side, tex


def read(document, args):
    face, side, tex = _surface(document, args)
    raw = args.get("point")
    at = QVector3D(*_values(raw, 3)) if raw is not None else None
    tile = TextureMap.from_face(face, tex, at)
    if tile is None:
        raise ValueError("This texture map cannot be positioned.")
    paint = face.attrs if side == "front" else face.attrs["back"]
    return {"id": args["id"], "side": side, "anchor": tile.R.toTuple(), "uv": tile.uv,
            "u": tile.e_u.toTuple(), "v": tile.e_v.toTuple(), "normal": face.normal().toTuple(),
            "material": paint.get("mat"), "revision": document.revision}


def apply(document, args):
    face, side, tex = _surface(document, args)
    if args.get("revision") != document.revision:
        raise ValueError("The face changed. Open texture position again.")
    transform = args.get("map")
    if not isinstance(transform, dict):
        raise ValueError("Choose a finite texture placement.")
    anchor = QVector3D(*_values(transform.get("anchor"), 3))
    uv = _values(transform.get("uv"), 2)
    u = QVector3D(*_values(transform.get("u"), 3))
    v = QVector3D(*_values(transform.get("v"), 3))
    normal = face.normal().normalized()
    if (abs(QVector3D.dotProduct(u, normal)) > u.length() * 1e-4
            or abs(QVector3D.dotProduct(v, normal)) > v.length() * 1e-4):
        raise ValueError("Keep the texture axes on the face.")
    uvw = TextureMap(anchor, uv, u, v).uvw()
    if uvw is None or not all(math.isfinite(value) for value in uvw):
        raise ValueError("The texture axes must span an area.")
    previous = TextureMap.from_face(face, tex)
    if previous is not None and all(abs(a - b) < 1e-7 for a, b in zip(previous.uvw(), uvw)):
        return
    result = {key: value for key, value in tex.items() if key != "rot"}
    result["uvw"] = uvw
    document._execute(TexturePositionTool.side_command(face, side, result))
    document.scene.select([face])
