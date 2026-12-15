# SPDX-License-Identifier: GPL-3.0-or-later
"""Review hashing must see exactly the JSON values and errors of a saved IGZ."""
import gc
import json
import sys
from enum import IntEnum

import numpy as np
import pytest

from core import _native
from core.delivery_workflow import model_fingerprint
from formats import igz
from tests.test_delivery_document_digest import _stored
from tests.test_turkiye_delivery import example


ready = _native.require().igz_review_ready


class HookList(list):
    def __iter__(self):
        raise AssertionError("preflight called custom iteration")


class HookDict(dict):
    def items(self):
        raise AssertionError("preflight called custom items")


class HookText(str):
    def encode(self, *args, **kwargs):
        raise AssertionError("preflight called custom encoding")


class State(IntEnum):
    OK = 2


@pytest.mark.parametrize("value", [
    State.OK, np.float64(.5), np.int32(1), object(), HookList([1]), HookDict(k=True),
    pytest.param(HookText("key"), id="custom-text"), {HookText("key"): True}, {True: 1}, {2: "number"}, {None: 1},
    {"\ud800": 2}, {"\ud83d\ude00": 1, "😀": 2}, float("nan"), float("inf"),
    -float("inf"), 2**63, -(2**63)-1, b"data", {1.5}, bytearray(),
])
def test_preflight_avoids_conversion_and_rejects_nonstandard_readers(value):
    assert ready({"x": [value]}) is False


def test_normal_tree_and_depth_boundary():
    values = [None, False, True, -0., sys.float_info.max, 5.e-324, 2**63 - 1,
              -2**63, "é", "\ud800", "\udc00", "\ud83d\ude00", (), {}, [], {"$num": "NaN"}]
    assert ready({"zero\0\n😀": tuple(values)}) is True
    for v in [lambda n: (n,), lambda n: {"k": n}, lambda n: [n]]:
        a = False
        for i in range(32):
            a = v(a)
        assert ready(a) is True
        assert ready(v(a)) is False
    recursive = []
    recursive.append({"self": recursive})
    assert ready(recursive) is False


@pytest.mark.parametrize("extra", [
    {"names": {"a": "mañana", "日本語": ["\udabc", "\udcba", "\ud83d\ude00"]}},
    {"mixed": {2: 0, "2": 1, True: "b", None: "n"}},
    {"paired": {"\ud83d\ude00": "written first", "😀": "last"}},
    {"float": np.float64(-0.), "tag": State.OK, "position": (.125, -0., 1.e+25)},
    {"wide": 2**180, "negative": -(2**200)},
])
def test_actual_saved_document_is_the_reference(extra, tmp_path):
    scene = example()
    scene.ifc_project.update(extra, review={"a": 3}, documents=[extra], validator={"b": 2})
    before = json.dumps(scene.ifc_project)
    expected, _, members = _stored(scene, tmp_path / "source.igz")
    assert not members
    assert model_fingerprint(scene) == expected
    assert json.dumps(scene.ifc_project) == before


def test_live_hooks_run_once_and_gc_is_restored(tmp_path):
    scene = example()
    state = gc.isenabled()
    order = []

    class Changes(dict):
        def items(self):
            order.append(gc.isenabled())
            return super().items()

    scene.ifc_project["review"] = Changes(value="ignored but validated")
    expected, _, _ = _stored(scene, tmp_path / "source.igz")
    actual = order[:]
    order.clear()
    assert model_fingerprint(scene) == expected
    assert actual and order == actual
    assert gc.isenabled() == state


def test_plain_review_uses_raw_tree_and_does_not_alias_project(tmp_path):
    scene = example()
    scene.ifc_project.update(review={"note": "keep"}, nested={"a": [1, 2]})
    events = []

    def encode(data):
        events.append(gc.isenabled())
        return b"captured"

    path = tmp_path / "model.igz"
    with igz._review_document(scene, path, encode=encode) as (raw, z):
        assert raw == b"captured" and z is None
    assert events == [False]
    expected, _, _ = _stored(scene, tmp_path / "control.igz")
    assert model_fingerprint(scene) == expected
    assert scene.ifc_project["review"] == {"note": "keep"}


def test_dynamic_compositions_are_read_after_data_is_fixed(tmp_path):
    scene = example()
    events = []

    class Sheets(list):
        def __iter__(self):
            events.append(1)
            scene.ifc_project["nested"]["name"] = "after"
            return super().__iter__()

    scene.ifc_project["nested"] = {"name": "before"}
    expected, _, _ = _stored(scene, tmp_path / "source.igz")
    scene.compositions = Sheets()
    assert model_fingerprint(scene) == expected
    assert events == [1]
    assert scene.ifc_project["nested"]["name"] == "after"
