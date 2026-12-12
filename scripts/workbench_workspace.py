# SPDX-License-Identifier: GPL-3.0-or-later
"""Workspace and initial-unit preferences for the native workbench."""
import json

from PySide6.QtCore import QSettings

from core import units
from views.units_start_dialog import ASK_KEY
from views.workspace_profiles import PROFILES


_CURRENT = "workspace_profiles/current"
_LAYOUTS = {
    "foldline": ("structure", None), "original": ("structure", None),
    "cad": ("layers", True), "bim": ("bim", True), "simple": ("structure", False),
}
_PANELS = {"structure", "layers", "scenes", "display", "styles", "components",
           "parts", "annotations", "drawing", "bim", "terrain", "solid_inspector", "photo_match",
           "ai_assistant", "blender"}


def _key(profile):
    return f"workspace_profiles/{profile}/workbench_inspector"


def _sync(store):
    store.sync()
    if store.status() != QSettings.Status.NoError:
        raise ValueError("Could not save workspace preferences.")


def _profile(value):
    if not isinstance(value, str) or value not in PROFILES:
        raise ValueError("Choose a workspace profile.")
    return value


def _layout(raw):
    if (not isinstance(raw, dict) or not isinstance(raw.get("panel"), str)
            or raw["panel"] not in _PANELS
            or (raw.get("visible") is not None and type(raw["visible"]) is not bool)):
        raise ValueError("Choose a supported inspector layout.")
    return {"panel": raw["panel"], "visible": raw.get("visible")}


def apply_startup_units(store, profile, ask=None):
    if not isinstance(profile, str) or profile not in (*units.PROFILES, "custom"):
        raise ValueError("Choose a new-document unit preset.")
    if ask is not None and type(ask) is not bool:
        raise ValueError("Choose whether to ask about units on startup.")
    if profile != "custom":
        preferred = units.with_profile(units.new_document_units(store), profile)
        units.remember_new_document_units(preferred, store)
    if ask is not None:
        store.setValue(ASK_KEY, "1" if ask else "0")
    _sync(store)


def read(store):
    profile = str(store.value(_CURRENT, "foldline"))
    if profile not in PROFILES:
        profile = "foldline"
    panel, visible = _LAYOUTS[profile]
    try:
        layout = _layout(json.loads(str(store.value(_key(profile), "null"))))
    except (ValueError, TypeError):
        layout = {"panel": panel, "visible": visible}
    # People with a saved default already chose their units, including Qt upgrades.
    ask = str(store.value(ASK_KEY, "0" if store.contains(units.NEW_DOCUMENT_KEY) else "1")) != "0"
    return {"profile": profile, "layout": layout, "ask_units": ask,
            "unit_profile": units.profile_of(units.new_document_units(store))}


def write(store, options):
    if not isinstance(options, dict):
        raise ValueError("Choose workspace preferences.")
    profile = _profile(options.get("profile"))
    if options.get("operation") == "remember":
        store.setValue(_key(profile), json.dumps(_layout(options.get("layout"))))
        _sync(store)
        return read(store)
    reset = options.get("reset", False)
    if type(reset) is not bool or type(options.get("ask_units")) is not bool:
        raise ValueError("Choose workspace and startup settings.")
    apply_startup_units(store, options.get("unit_profile"), options["ask_units"])
    store.setValue(_CURRENT, profile)
    if reset:
        store.remove(_key(profile))
    _sync(store)
    return read(store)
