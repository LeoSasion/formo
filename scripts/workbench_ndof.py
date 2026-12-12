"""Qt-compatible app settings and portable profiles for the native workbench."""
from dataclasses import replace
import json

from core.ndof import NdofSettings, effective_axis_inversion, effective_axis_mapping
from core.ndof_profiles import profile_from_dict, profile_to_dict
from views.ndof_input import load_settings, save_settings


PRESETS = ("original", "freecad", "custom")
RESERVED = {"Original", "FreeCAD-style", "Custom", "原始设置", "FreeCAD 风格", "自定义"}


def validate_name(name):
    if (not isinstance(name, str) or name != name.strip() or not 1 <= len(name) <= 80
            or name in RESERVED or any(ord(char) < 32 for char in name)):
        raise ValueError("Choose a different profile name (1–80 characters).")
    return name


def effective_profile(settings):
    return profile_to_dict(replace(
        settings,
        axis_mapping=effective_axis_mapping(settings),
        axis_inversion=effective_axis_inversion(settings),
        **({} if settings.mapping_preset == "custom" else
           {"axis_sensitivity": NdofSettings().axis_sensitivity}),
    ))


def preferences(store):
    settings = load_settings(store)
    named = {}
    try:
        raw_named = json.loads(str(store.value("ndof/named_profiles", "{}")))
    except (TypeError, ValueError):
        raw_named = {}
    if isinstance(raw_named, dict):
        for name, profile in raw_named.items():
            try:
                named[validate_name(name)] = profile_to_dict(profile_from_dict(profile))
            except (ValueError, OverflowError):
                continue
    selected = str(store.value("ndof/selected_profile", ""))
    return {
        "enabled": settings.enabled,
        "lock_rotation": settings.lock_rotation,
        "preset": settings.mapping_preset,
        "profile": effective_profile(settings),
        "selected": selected if selected in named and settings.mapping_preset == "custom" else "",
        "named": named,
        "original": effective_profile(NdofSettings()),
        "freecad": effective_profile(NdofSettings(mapping_preset="freecad")),
    }


def save_preferences(store, raw):
    if not isinstance(raw, dict) or any(type(raw.get(key)) is not bool
                                       for key in ("enabled", "lock_rotation")):
        raise ValueError("Expected SpaceMouse navigation settings.")
    profile = profile_from_dict(raw.get("profile"))
    preset, selected, named = raw.get("preset"), raw.get("selected"), raw.get("named")
    if preset not in PRESETS or not isinstance(selected, str) or not isinstance(named, dict):
        raise ValueError("Expected a SpaceMouse preset and named profiles.")
    named = {validate_name(name): profile_to_dict(profile_from_dict(value))
             for name, value in named.items()}
    if selected and (preset != "custom" or named.get(selected) != profile_to_dict(profile)):
        raise ValueError("The selected SpaceMouse profile must match a named profile.")
    profile.enabled = raw["enabled"]
    profile.lock_rotation = raw["lock_rotation"]
    profile.mapping_preset = preset
    if preset == "original":
        (profile.invert_pan_x, profile.invert_pan_y, profile.invert_zoom,
         profile.invert_tilt, profile.invert_spin) = (
            profile.axis_inversion[key] for key in ("right", "up", "forward", "tilt", "spin"))
    if effective_profile(profile) != profile_to_dict(profile):
        raise ValueError("Use the custom preset to change the axis mapping.")
    store.setValue("ndof/named_profiles", json.dumps(named, ensure_ascii=False))
    store.setValue("ndof/selected_profile", selected)
    save_settings(profile, store)
    if store.status() != store.Status.NoError:
        raise ValueError("Could not save SpaceMouse preferences.")
    return preferences(store)
