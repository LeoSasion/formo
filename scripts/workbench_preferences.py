# SPDX-License-Identifier: GPL-3.0-or-later
"""The shared Qt and workbench settings that affect document behavior."""
from core import general_settings


EDIT_MODES = ("normal", "fade", "hide")


def _on(value):
    return str(value).lower() not in ("0", "false")


def _whole(value, default, low, high):
    try:
        return min(high, max(low, int(value)))
    except (TypeError, ValueError, OverflowError):
        return default


def saving(store):
    def get(key, default):
        return general_settings.value(key, default, store)

    return {"auto_recovery": _on(get("autosave", "1")),
            "recovery_minutes": _whole(get("autosave_min", 5), 5, 1, 60),
            "backup_previous": _on(get("backup", "1")),
            "undo_steps": _whole(get("undo_steps", 200), 200, 0, 5000)}


def group_edit(store):
    mode = store.value("display/edit_rest_mode", "fade")
    try:
        fade = min(1.0, max(0.0, float(store.value("display/edit_rest_fade", 0.75))))
        strength = round(fade * 100)
    except (TypeError, ValueError, OverflowError):
        strength = 75
    return {"mode": mode if mode in EDIT_MODES else "fade", "fade_strength": strength,
            "hide_similar": _on(store.value("display/hide_similar_components", "0"))}


def validate(save, edit):
    if (not isinstance(save, dict) or save.keys() != {"auto_recovery", "recovery_minutes", "backup_previous", "undo_steps"}
            or any(type(save[key]) is not bool for key in ("auto_recovery", "backup_previous"))
            or type(save["recovery_minutes"]) is not int or not 1 <= save["recovery_minutes"] <= 60
            or type(save["undo_steps"]) is not int or not 0 <= save["undo_steps"] <= 5000):
        raise ValueError("Choose valid save and history preferences.")
    if (not isinstance(edit, dict) or edit.keys() != {"mode", "fade_strength", "hide_similar"}
            or edit["mode"] not in EDIT_MODES or type(edit["hide_similar"]) is not bool
            or type(edit["fade_strength"]) is not int or not 0 <= edit["fade_strength"] <= 100):
        raise ValueError("Choose valid group-edit display preferences.")


def store_values(store, save, edit):
    general_settings.set_value("autosave", "1" if save["auto_recovery"] else "0", store)
    general_settings.set_value("autosave_min", save["recovery_minutes"], store)
    general_settings.set_value("backup", "1" if save["backup_previous"] else "0", store)
    general_settings.set_value("undo_steps", save["undo_steps"], store)
    store.setValue("display/edit_rest_mode", edit["mode"])
    store.setValue("display/edit_rest_fade", edit["fade_strength"] / 100.0)
    store.setValue("display/hide_similar_components", "1" if edit["hide_similar"] else "0")
