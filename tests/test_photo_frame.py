# SPDX-License-Identifier: GPL-3.0-or-later
"""Photo calibration with the document's image-space controls. No image loader."""
import math

import pytest

from core import photo_match as photo
from core._native import native
from scripts.workbench_photo import camera_state


@pytest.mark.parametrize("preset", list(photo.PRESETS))
@pytest.mark.parametrize("fixed", [False, True])
def test_repositioning_the_scale_does_not_change_the_lens_or_camera_axes(preset, fixed):
    pm = photo.PhotoMatch("sample", 1600, 900, exif_focal_35=28., use_exif_focal=fixed)
    pm.reset_lines(preset)
    pm.scale_point[0] += .02
    before = photo.solve_match(pm)
    reference = pm.copy()
    photo.snap_scale_to_axis(reference, photo.solve_match(reference))
    expected = photo.solve_match(reference)
    assert (before.right, before.up, before.back) == (expected.right, expected.up, expected.back)
    assert before.focal == expected.focal
    _, result = camera_state(pm, snap=True)
    assert result == camera_state(reference)[1]
    assert pm == reference
    assert photo.solve_match(pm) == expected


def test_bad_scale_is_read_after_the_handle_separation_test():
    pm = photo.PhotoMatch(scale_length=None)
    pm.scale_point = list(pm.origin)
    with pytest.raises(photo.CalibrationError, match="away from the origin") as exc:
        photo.solve(pm)
    assert exc.value.key == "scale"
    pm.reset_lines()
    with pytest.raises(TypeError):
        photo.solve(pm)
    pm.scale_length = "8.5"
    expected = photo.solve(pm)
    pm.scale_length = 8.5
    assert photo.solve(pm) == expected
    for value in (-1., math.inf, math.nan):
        pm.scale_length = value
        with pytest.raises(photo.CalibrationError, match="above the origin") as exc:
            photo.solve(pm)
        assert exc.value.key == "scale"


def test_orthogonalization_threshold_on_either_side():
    for dy in [1e-15, math.nextafter(1e-15, math.inf)]:
        axes = native.photo_frame((0., 0.), (0., dy), 1.)
        assert axes.place((0., 0.), (0., 0.), None) is None
    with pytest.raises(ValueError, match="same_point"):
        native.photo_frame((0., 0.), (0., math.nextafter(1e-15, 0.)), 1.)
    with pytest.raises(ValueError, match="focal"):
        native.photo_frame((0., 0.), (0., 1.), math.inf)


def test_signed_scale_is_valid_if_the_eye_is_in_front():
    pm = photo.PhotoMatch(scale_length=-1.)
    axes = native.photo_frame((2., 0.), (-2., 0.), 1.)
    right, up, back, eye, flipped = axes.place((0., 0.), (0., -1.), pm)
    assert eye is not None and not flipped
    pm.scale_length = 1.
    assert axes.place((0., 0.), (0., -1.), pm)[3] is None


@pytest.mark.parametrize("length", ["-1.25", -0., 1., float("inf")])
def test_packed_solution_preserves_scalar_order_and_missing_positions(length):
    axes = native.photo_frame((2., 0.), (-2., 0.), 1.)
    pm = photo.PhotoMatch(scale_length=length)
    origin, handle = (0., -0.), (0., -1.)
    # A missing scale handle must be rejected before reading the length.
    assert axes.place_coordinates(origin, origin, None) is None
    r, u, b, eye, flipped = axes.place(origin, handle, pm)
    row, flag = axes.place_coordinates(origin, handle, pm)
    assert flag is flipped
    if eye is None:
        assert row is None
    else:
        assert list(map(float.hex, row)) == list(map(float.hex, r + u + b + eye))


def test_line_validation_precedes_bad_origin_or_size():
    pm = photo.PhotoMatch()
    pm.x_lines[0] = [[1., 1.], [1., 1.]]
    pm.origin = None
    pm.scale_length = None
    with pytest.raises(photo.CalibrationError) as exc:
        photo.solve_match(pm)
    assert exc.value.key == "short"
