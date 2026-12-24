# SPDX-License-Identifier: GPL-3.0-or-later
"""The projection and visibility passes must agree on face slots and small areas."""
import numpy as np
import pytest

from core import _native


def projection():
    return dict(
        coords=np.array([[0., 0., 0.], [.05, 0., 0.], [.05, .05, 0.], [0., .05, 0.]]),
        ring_off=np.array([0, 4], dtype=np.int64),
        face_off=np.array([0, 1], dtype=np.int64),
        xf_index=np.array([-1], dtype=np.int64),
        xforms=np.empty((0, 16)),
        perspective=False,
        cam=[-5e6, -5e6, 1., 1., 0., 0., 0., 1., 0., 0., 0., -1.],
    )


def visible():
    data = projection()
    return dict(coords=data["coords"][:, :2], ring_off=data["ring_off"],
                face_off=data["face_off"], near=np.zeros((1, 3)),
                opaque=np.ones(1, dtype=bool), min_area=1e-8)


def test_projected_small_face_survives_survey_offset_and_empty_neighbors():
    native = _native.require()
    result = native.faces_view(**projection())
    assert result[0].tolist() == [2]
    points, rings, faces = native.visible_parts(
        result[8], result[10], np.array([0, 0, 1, 1], dtype=np.int64),
        np.repeat(result[3], 3, axis=0), np.ones(3, dtype=bool), 1e-8)
    assert faces.tolist() == [0, 0, 1, 1]
    assert rings.tolist() == [0, 4]
    assert np.ptp(points, axis=0) == pytest.approx([.05, .05], abs=1e-8)


@pytest.mark.parametrize("field, bad", [
    ("ring_off", []), ("ring_off", [1, 4]), ("ring_off", [0, 5]),
    ("face_off", [0, 2]), ("face_off", [0, -1]),
])
def test_invalid_offsets_rejected_by_both_passes(field, bad):
    native = _native.require()
    for call, data in [(native.visible_parts, visible()), (native.faces_view, projection())]:
        data[field] = np.array(bad, dtype=np.int64)
        with pytest.raises(ValueError):
            call(**data)


@pytest.mark.parametrize("field, bad", [
    ("coords", np.zeros((4, 2))), ("xf_index", np.array([0], dtype=np.int64)),
    ("xf_index", np.array([-2], dtype=np.int64)), ("xf_index", np.array([], dtype=np.int64)),
    ("xforms", np.zeros((1, 15))), ("cam", [1., 2.]), ("section", [1., 2., 3.]),
])
def test_invalid_placement_or_projection(field, bad):
    data = projection()
    data[field] = bad
    with pytest.raises(ValueError):
        _native.require().faces_view(**data)


@pytest.mark.parametrize("field, bad", [
    ("coords", np.zeros((4, 1))), ("near", np.zeros((0, 3))),
    ("opaque", np.array([], dtype=bool)), ("grid", 0.), ("min_area", np.nan),
])
def test_invalid_visibility_input(field, bad):
    data = visible()
    data[field] = bad
    with pytest.raises(ValueError):
        _native.require().visible_parts(**data)
