# SPDX-License-Identifier: GPL-3.0-or-later
"""The saved camera and component preview APIs return the original compact JSON."""
from email.message import Message
from types import SimpleNamespace

import pytest

from scripts import formo_workbench as wb


def _request(reply, nested=True, base=wb.WorkbenchHandler, events=None):
    class Handler(base):
        def _bytes(self, status, mime, data, **headers):
            assert (status, mime, headers) == (200, "application/json", {})
            self.body = data

    def view(session, name):
        if events is not None:
            events.append("project")
        assert (session, name) == ("test", "View 2")
        return reply

    def shape(session, source, name):
        assert (session, source, name) == ("test", "document", "Shape 1")
        return reply

    d = SimpleNamespace(render_scene=view, component_preview=shape)
    h = object.__new__(Handler)
    h.server = SimpleNamespace(public_origin=None, sessions={"test": d}, web_session_deadlines={})
    h.command = "GET"
    h.headers = Message()
    h.headers["X-Formo-Client"] = "desktop"
    h.headers["X-Formo-Sync"] = "3"
    h.headers["X-Formo-Geometry"] = "prototypes-v1"
    action, query = (("render-scene", "view=View+2") if nested else
                     ("component-preview", "source=document&id=Shape+1"))
    path = ["api", "session", "test", action]
    h.path = "/" + "/".join(path) + "?" + query
    h._api(path, query)
    return h.body


def _payload(n, nested=True):
    p = (0., -0., 1.23456789012345e-21)
    q = (1e20, .25, -325.)
    line = {"object": '边 " \\ \n\ud800', "points": [p, q], "id": "🪵"}
    mesh = {"triangles": [{"points": [p, q, q], "front": [1, False, None]}],
            "edges": [line] * n, "frames": {"☀": [p, q]}, "face_outlines": [(p, p)]}
    return {"mesh": mesh, "camera": {"target": p}} if nested else mesh


@pytest.mark.parametrize("nested", [True, False])
@pytest.mark.parametrize("n", [0, 1, 254, 255, 256, 1024])
def test_the_wire_keeps_key_order_signed_zero_and_string_escapes(n, nested):
    reply = _payload(n, nested)
    expected = wb._compact_json(reply).encode()
    assert _request(reply, nested) == expected
    assert wb._compact_json(reply).encode() == expected


def test_an_overridden_json_handler_receives_the_original_object():
    reply = _payload(1000)

    class Hook(wb.WorkbenchHandler):
        def _json(self, data):
            assert data is reply
            self.body = b"custom"

    assert _request(reply, base=Hook) == b"custom"


@pytest.mark.parametrize("value", [float("nan"), float("inf"), b"abc", {1: {1, 2}}])
def test_original_error_and_context_are_kept_for_dynamic_fields(value):
    reply = _payload(300)
    reply["camera"]["custom"] = value
    with pytest.raises((ValueError, TypeError)) as original:
        wb._compact_json(reply)
    with pytest.raises(type(original.value)) as sent:
        _request(reply)
    assert sent.value.args == original.value.args
    assert getattr(sent.value, "__notes__", []) == getattr(original.value, "__notes__", [])


def test_custom_container_keeps_one_visit_with_late_mutation():
    seen = []
    reply = _payload(350)

    class Points(list):
        def __iter__(self):
            seen.append(1)
            reply["camera"]["changed"] = True
            return super().__iter__()

    item = reply["mesh"]["triangles"][0]
    item["points"] = Points(item["points"])
    payload = _request(reply)
    assert seen == [1]
    assert payload == wb._compact_json(reply).encode()
    assert seen == [1, 1]


def test_mixed_keys_deep_trees_and_cycles_keep_standard_json_semantics():
    reply = _payload(300)
    deep = [3.125]
    for _ in range(45):
        deep = [deep]
    reply["mesh"]["frames"] = {1: ["a"], None: "b", "😎": deep}
    assert _request(reply) == wb._compact_json(reply).encode()
    deep.append(deep)
    with pytest.raises(ValueError, match="Circular reference detected"):
        _request(reply)


@pytest.mark.parametrize("nested", [True, False])
def test_large_plain_reply_enters_the_native_encoder_once(monkeypatch, nested):
    expected = _payload(500, nested)
    seen = []
    fn = wb._native.native.workbench_preview_json

    def capture(data, *args):
        seen.append(data)
        return fn(data, *args)

    monkeypatch.setattr(wb._native.native, "workbench_preview_json", capture)
    assert _request(expected, nested) == wb._compact_json(expected).encode()
    assert len(seen) == 1 and seen[0] is expected


@pytest.mark.parametrize("hook", ["quote", "dumps", "compact"])
def test_custom_serialization_hooks_are_preserved(monkeypatch, hook):
    reply = _payload(300)
    body = wb._compact_json(reply).encode()
    seen = []

    def callback(*args, **kwargs):
        seen.append(args[0])
        return '"intercepted"'

    if hook == "quote":
        # The original handler only uses json.dumps for these replies.
        monkeypatch.setattr(wb, "encode_basestring_ascii", callback)
        assert _request(reply) == body
        assert not seen
    else:
        if hook == "dumps":
            monkeypatch.setattr(wb.json, "dumps", callback)
        else:
            monkeypatch.setattr(wb, "_compact_json", callback)
        assert _request(reply) == b'"intercepted"'
        assert seen == [reply]


def test_custom_handler_binds_before_projection():
    events = []

    class InstanceOnly:
        def __get__(self, obj, cls):
            assert obj is not None
            events.append("lookup")

            def send(data):
                events.append("send")
                obj.body = data
            return send

    class Hook(wb.WorkbenchHandler):
        _json = InstanceOnly()

    reply = _payload(300)
    assert _request(reply, base=Hook, events=events) is reply
    assert events == ["lookup", "project", "send"]


@pytest.mark.parametrize("method", ["encode", "iterencode"])
def test_overridden_standard_encoder_keeps_the_whole_reply(monkeypatch, method):
    reply = _payload(300)
    seen = []
    original = getattr(wb.json.JSONEncoder, method)

    def callback(encoder, data, *args, **kwargs):
        seen.append(data)
        return original(encoder, data, *args, **kwargs)

    body = wb._compact_json(reply).encode()
    monkeypatch.setattr(wb.json.JSONEncoder, method, callback)
    assert _request(reply) == body
    assert len(seen) == 1 and seen[0] is reply


def test_numeric_subclasses_and_a_late_cycle_keep_the_json_protocol():
    class Number(float):
        def __repr__(self):
            raise AssertionError("overridden repr")

    reply = _payload(300)
    reply["camera"]["values"] = [Number(-.125), 2**66, float(1e-190), "\udfff"]
    assert _request(reply) == wb._compact_json(reply).encode()
    reply["camera"]["next"] = reply
    with pytest.raises(ValueError, match="Circular reference detected"):
        _request(reply)


@pytest.mark.parametrize("depth", [31, 32])
def test_cached_point_respects_depth_when_it_enters_the_native_encoder(depth):
    point = (1., -0., 1.e-200)
    nested = point
    for _ in range(depth - 1):
        nested = [nested]
    data = [point, nested]
    body = wb._native.native.workbench_preview_json(data, wb.encode_basestring_ascii, wb._compact_json)
    assert body == (wb._compact_json(data).encode() if depth == 31 else None)


def test_rejected_fields_never_trigger_partial_serialization_when_it_enters_the_native_encoder():
    seen = []

    class Special(str):
        def __str__(self):
            seen.append(self)
            return super().__str__()

    def unexpected(value):
        raise AssertionError("an exceptional field was encoded in isolation")

    reply = _payload(300)
    for value in (2**70, Special("q"), {Special("late"): None}, b"late", float("nan"), [reply]):
        reply["camera"]["late"] = value
        assert wb._native.native.workbench_preview_json(
            reply, wb.encode_basestring_ascii, unexpected) is None
    assert not seen


def test_projection_deduplicates_only_equal_ieee_float_triplets():
    base = [(0., -.0, 1.e-305), (-.0, .0, 1.e-305), (1., -0., 1.e-200), (0., 0., 5.e-324)]
    points = [tuple(list(p)) for _ in range(77) for p in base]
    points.extend((float(i), -0., 0.) for i in range(4200))
    points += [tuple(list(p)) for p in base]
    assert points[0] is not points[4]
    encode = wb._native.native.workbench_preview_json
    assert encode(points, wb.encode_basestring_ascii, wb._compact_json) == wb._compact_json(points).encode()
    for bad in ((0., .0, float("inf")), (0., float("nan"), 0.), (-0., 0., 1 << 97)):
        assert encode(points + [bad], wb.encode_basestring_ascii, wb._compact_json) is None
