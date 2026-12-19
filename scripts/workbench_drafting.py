# SPDX-License-Identifier: GPL-3.0-or-later
"""Layer drawing settings using the same document fields and patterns as Qt."""
from copy import copy
from functools import lru_cache
import json
from math import isfinite
from struct import pack

from core import hatches, layers
from core.history import Command
from core.paths import app_root


MAX_PATTERN_FILE = 4 * 1024 * 1024
SWATCHES = ("diagonal", "crosshatch", "brick")
SWATCH_RING = ((0, 0), (20, 0), (20, 12), (0, 12))
LINE_LABELS = {
    "continuous": ("Continuous", "连续"), "dashed": ("Dashed", "虚线"),
    "dashed_short": ("Short dashes", "短虚线"), "dashed_long": ("Long dashes", "长虚线"),
    "dotted": ("Dotted", "点线"), "dashdot": ("Dash-dot", "点划线"),
    "dashdotdot": ("Dash-dot-dot", "双点划线"), "center": ("Centre line", "中心线"),
    "phantom": ("Phantom", "双点长划线"), "border": ("Border", "边界线"),
}


@lru_cache(maxsize=len(SWATCHES))
def _swatch(key):
    return hatches.hatch_lines(key, [SWATCH_RING])


def _preview(pattern, form, previews):
    # The swatch always uses the same ring and paper scale, without a
    # cut mode. Only the pattern, size and angle affect a plain swatch.
    # Keep the cache local to one snapshot. A change to the pattern
    # library must be visible even when the layer itself hasn't changed.
    if (previews is None or not form or form["offset"] is not None
            or form["families"] is not None):
        return hatches.hatch_lines(pattern, [SWATCH_RING], form)[:800]
    key = pattern, pack("=dd", form["angle"], form["scale"])
    preview = previews.get(key)
    if preview is None:
        preview = previews[key] = hatches.hatch_lines(pattern, [SWATCH_RING], form)[:800]
    # Each reply owns its list. The enclosed segments are immutable tuples.
    return preview.copy()


def layer_snapshot(layer, forms, previews=None):
    pattern = layer.hatch
    lines = _preview(pattern, forms.get(layer.name), previews) if pattern else []
    return {"name": layer.name, "visible": layer.visible, "locked": layer.locked,
            "rgba": [round(c * 255) for c in layers.layer_rgba(layer)],
            "custom_color": layer.color is not None,
            "drafting": {"linetype": layer.linetype, "lineweight": layer.lineweight,
                         "hatch": pattern, "hatch_angle": layer.hatch_angle,
                         "hatch_scale": layer.hatch_scale, "hatch_preview": lines}}


def layer_snapshots(scene):
    forms = layers.cut_hatch_forms(scene)
    previews = {}
    return [layer_snapshot(layer, forms, previews) for layer in scene.layers]


@lru_cache(maxsize=1)
def _translated_hatches():
    try:
        catalog = json.loads((app_root() / "i18n" / "zh-CN.json").read_text(encoding="utf-8"))
    except (OSError, ValueError):
        catalog = {}
    return [{"key": key, "label": name, "chinese": catalog.get(name, name)}
            for key in hatches.HATCH_ORDER if (name := hatches.HATCH_LABELS.get(key))]


def library(scene):
    line_types = [{"key": key, "label": LINE_LABELS[key][0], "chinese": LINE_LABELS[key][1],
                   "pattern": pattern}
                  for key, pattern in layers.LINETYPES.items()]
    line_types.extend({"key": layers.CUSTOM_LINETYPE + name, "label": name,
                       "pattern": layers.linetype_pattern(layers.CUSTOM_LINETYPE + name, scene),
                       "pieces": entry["pattern"]}
                      for name, entry in sorted(scene.line_types.items()))
    hatch_types = list(_translated_hatches())
    hatch_types.extend({"key": hatches.IMPORTED + name, "label": name}
                       for name in sorted(scene.hatch_patterns))
    return {"lines": line_types, "hatches": hatch_types,
            "swatches": {key: _swatch(key) for key in SWATCHES}}


class DraftingCommand(Command):
    keeps_paint = True
    keeps_groups = True

    def __init__(self, layer, settings, definitions):
        self.layer, self.settings, self.definitions = layer, settings, definitions

    def do(self, scene):
        self.before = {key: getattr(self.layer, key) for key in self.settings}
        self.previous = {key: getattr(scene, key) for key in self.definitions}
        for key, value in self.settings.items():
            setattr(self.layer, key, value)
        for key, value in self.definitions.items():
            setattr(scene, key, value)
        scene.version += 1

    def undo(self, scene):
        for key, value in self.before.items():
            setattr(self.layer, key, value)
        for key, value in self.previous.items():
            setattr(scene, key, value)
        scene.version += 1


def number(value, minimum, maximum, label):
    if (type(value) not in (int, float) or not minimum <= value <= maximum
            or not isfinite(value)):
        raise ValueError(f"{label} must be between {minimum} and {maximum}.")
    return float(value)


def layer_command(scene, args):
    name = args.get("layer")
    layer = scene.layer(name) if isinstance(name, str) else None
    if layer is None:
        raise ValueError("Choose a layer.")
    update = {}
    definitions = {}
    if "line_definition" in args:
        raw = args["line_definition"]
        key = raw.get("name") if isinstance(raw, dict) else None
        if not isinstance(key, str) or not key.strip() or len(key.strip()) > 64:
            raise ValueError("Enter a line type name up to 64 characters.")
        key = key.strip()
        pattern = layers.clean_pattern(raw.get("pieces"))
        if pattern is None:
            raise ValueError("Enter positive dashes, negative gaps, and zero for a dot.")
        target = copy(scene)
        entry = {**scene.line_types.get(key, {}), "label": key, "pattern": pattern}
        # Paper pieces from an imported curve no longer apply after editing its sequence.
        entry.pop("pieces", None)
        layers.load_line_types(target, {key: entry})
        definitions["line_types"] = target.line_types
        update["linetype"] = layers.CUSTOM_LINETYPE + key
    elif "linetype" in args:
        key = args["linetype"]
        if not isinstance(key, str) or not (key in layers.LINETYPES or
                key.startswith(layers.CUSTOM_LINETYPE) and
                key[len(layers.CUSTOM_LINETYPE):] in scene.line_types):
            raise ValueError("Choose a line type in this document.")
        update["linetype"] = key
    if "lineweight" in args:
        value = args["lineweight"]
        update["lineweight"] = None if value is None else number(value, 0.05, 5, "Paper line width")
    if "hatch" in args:
        key = args["hatch"]
        if key is not None and (not isinstance(key, str) or not (key in hatches.HATCH_LABELS or
                key.startswith(hatches.IMPORTED) and key[len(hatches.IMPORTED):] in scene.hatch_patterns)):
            raise ValueError("Choose a hatch in this document.")
        update["hatch"] = key
    if "hatch_angle" in args:
        update["hatch_angle"] = number(args["hatch_angle"], -360, 360, "Hatch angle") % 360
    if "hatch_scale" in args:
        update["hatch_scale"] = number(args["hatch_scale"], 0.05, 20, "Hatch scale")
    update = {key: value for key, value in update.items() if value != getattr(layer, key)}
    definitions = {key: value for key, value in definitions.items() if value != getattr(scene, key)}
    return DraftingCommand(layer, update, definitions) if update or definitions else None


def import_patterns(scene, kind, data):
    try:
        source = data.decode("utf-8-sig")
    except UnicodeDecodeError:
        source = data.decode("latin-1")
    if kind == "lin":
        found, skipped = layers.parse_lin(source)
        if not found:
            detail = ", ".join(skipped[:8])
            raise ValueError(f"No supported LIN line types were found.{(' Skipped: ' + detail) if detail else ''}")
        target = copy(scene)
        count = layers.load_line_types(target, found)
        key, value = "line_types", target.line_types
    elif kind == "pat":
        found = hatches.parse_pat(source)
        if not found:
            raise ValueError("No supported PAT hatch patterns were found.")
        count, skipped = len(found), []
        key, value = "hatch_patterns", {**scene.hatch_patterns, **found}
    else:
        raise ValueError("Choose a LIN or PAT pattern file.")
    command = DraftingCommand(None, {}, {key: value}) if value != getattr(scene, key) else None
    return command, {"kind": kind, "count": count, "skipped": skipped[:20]}
