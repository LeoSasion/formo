import copy

import pytest
from PySide6.QtCore import QSettings

from core.ndof import FREECAD_INVERSION, FREECAD_MAPPING, NdofSettings, from_hid, mapped_movements
from core.ndof_profiles import profile_to_dict
from scripts.workbench_ndof import preferences, save_preferences
from views.ndof_input import load_settings, save_settings


@pytest.fixture
def settings(tmp_path):
    return lambda: QSettings(str(tmp_path / "formo.ini"), QSettings.Format.IniFormat)


def test_legacy_inversion_and_freecad_match_qt_after_round_trip(settings):
    old = NdofSettings(invert_pan=True, invert_pan_x=True, invert_zoom=True,
                       invert_rotate=True, invert_tilt=True, sensitivity=1.25)
    save_settings(old, settings())
    payload = preferences(settings())
    assert payload["profile"]["inversion"] == dict(zip(
        ("right", "up", "forward", "tilt", "spin", "roll"),
        (False, True, True, False, True, False),
    ))
    save_preferences(settings(), payload)
    sample = from_hid(123, 234, -105, 93, -170, 29)
    assert mapped_movements(sample, load_settings(settings())) == mapped_movements(sample, old)
    payload.update(preset="freecad", profile=payload["freecad"])
    save_preferences(settings(), payload)
    assert preferences(settings())["profile"]["mapping"] == FREECAD_MAPPING
    assert preferences(settings())["profile"]["inversion"] == FREECAD_INVERSION


def test_named_profile_persists_and_invalid_draft_leaves_settings_unchanged(settings):
    profile = NdofSettings(mapping_preset="custom", sensitivity=1.75, deadzone=0.1)
    profile.axis_mapping["roll"] = "orbit_z"
    profile.axis_sensitivity["roll"] = 2.5
    payload = preferences(settings())
    wire = profile_to_dict(profile)
    payload.update(preset="custom", selected="工作室", profile=wire, named={"工作室": wire})
    assert save_preferences(settings(), payload) == preferences(settings())
    assert load_settings(settings()) == profile
    for name in ("Original", "自定义", " padded ", "a" * 81):
        invalid = copy.deepcopy(payload)
        invalid["named"][name] = wire
        with pytest.raises(ValueError):
            save_preferences(settings(), invalid)
    invalid = copy.deepcopy(payload)
    invalid["profile"]["mapping"].pop("roll")
    with pytest.raises(ValueError):
        save_preferences(settings(), invalid)
    assert preferences(settings())["named"] == {"工作室": wire}
