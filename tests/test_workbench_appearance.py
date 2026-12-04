# SPDX-License-Identifier: GPL-3.0-or-later
"""Workbench styles, solar shadows and fog use the existing document rules."""
import json
from threading import Thread
from urllib.error import HTTPError
from urllib.parse import urlencode
from urllib.request import Request, urlopen

import pytest
from PySide6.QtCore import QBuffer, QIODevice, QSettings
from PySide6.QtGui import QColor, QImage, QMatrix4x4, QVector3D

from core.group import Group
from core.scene import Scene
from core.style import Style, user_styles
from core.sun import scene_sun_direction
from formats import igz
from scripts import formo_workbench
from scripts.workbench_appearance import catalog
from tests.test_formo_workbench import request_workbench  # noqa: F401 - pytest fixture
from views.watermarks import watermark_image


def test_appearance_history_and_saved_scene_render_use_real_igz(request_workbench, tmp_path):
    request = request_workbench
    opening = request("/api/session", {"kind": "demo"})
    route = "/api/session/" + opening["session"]

    def command(op, **value):
        return request(route + "/command", {"op": op, **value})

    presets = request(route + "/appearance")["styles"]
    assert {item["name"] for item in presets} >= {"Default", "Wireframe", "X-ray", "Architectural"}
    styled = command("style_apply", name="Hidden line")
    assert styled["appearance"]["name"] == "Hidden line"
    assert styled["mesh"]["appearance"]["face_mode"] == "hidden_line"
    assert command("undo")["appearance"] == opening["appearance"]
    assert command("redo")["appearance"] == styled["appearance"]

    background = [0.3, 0.44, 0.52]
    morning = command("appearance_set",
                      style={"axes": True, "background": background, "edges": False},
                      fog={"enabled": True, "distance": 8.0, "thickness": 14.0,
                           "color": [0.6, 0.72, 0.8], "use_background": True},
                      shadow={"enabled": True, "month": 12, "day": 2, "hour": 9, "minute": 30,
                              "darkness": 0.35})
    drawn = morning["mesh"]["appearance"]
    assert drawn["axes"] and not drawn["edges"] and drawn["fog_enabled"]
    assert drawn["fog_color"] == background == drawn["background"]
    assert (drawn["fog_start"], drawn["fog_end"]) == (8.0, 22.0)
    assert drawn["shadow_vector"][2] > 0.0
    assert drawn["shadow_darkness"] == pytest.approx(0.35)
    camera = opening["views"][0]["camera"]
    scene_id = command("scene_add", name="Appearance study", camera=camera)["current_view"]

    later = command("appearance_set", shadow={"hour": 14, "minute": 30},
                    fog={"enabled": False}, style={"axes": False})
    assert later["mesh"]["appearance"]["shadow_vector"] != drawn["shadow_vector"]
    assert not later["mesh"]["appearance"]["fog_enabled"]
    scene_render = request(route + "/render-scene?view=" + scene_id)["mesh"]["appearance"]
    assert scene_render == drawn
    assert request(route)["mesh"]["appearance"] == later["mesh"]["appearance"]
    recalled = command("scene_show", id=scene_id)
    assert recalled["mesh"]["appearance"] == drawn

    path = tmp_path / "Courtyard appearance copy.igz"
    path.write_bytes(request(route + "/download"))
    model = Scene()
    igz.load_into(model, path)
    assert model.show_axes and model.display_style.face_mode == "hidden_line"
    assert model.display_style.fog_enabled and model.display_style.fog_use_background
    assert model.shadows.to_dict()["hour"] == 9
    assert scene_sun_direction(model) == pytest.approx(drawn["shadow_vector"])
    assert model.saved_views[-1].style["fog_enabled"] and model.saved_views[-1].shadows["enabled"]
    reopened = request("/api/session/open?name=Courtyard%20appearance%20copy.igz",
                       path.read_bytes(), "application/octet-stream")
    assert reopened["mesh"]["appearance"] == drawn


def test_shadows_disable_at_night_and_bad_edits_are_atomic(request_workbench):
    request = request_workbench
    opening = request("/api/session", {"kind": "demo"})
    route = "/api/session/" + opening["session"]
    dark = request(route + "/command", {"op": "appearance_set", "shadow": {"enabled": True,
                                      "hour": 0, "minute": 0}})
    assert dark["appearance"]["shadow"]["enabled"]
    assert dark["mesh"]["appearance"]["shadow_vector"] is None
    with pytest.raises(HTTPError, match="400"):
        request(route + "/command", {"op": "appearance_set", "shadow": {"month": 2, "day": 30},
                                      "fog": {"enabled": True}})
    assert request(route)["appearance"] == dark["appearance"]
    assert request(route + "/command", {"op": "undo"})["appearance"] == opening["appearance"]


def test_style_library_reads_supported_qt_recipes(tmp_path):
    settings = QSettings(str(tmp_path / "style.ini"), QSettings.Format.IniFormat)
    style = Style(name="Paper study", face_mode="wireframe", sky=False, edges=True)
    unsupported = Style(name="AO study", ambient_occlusion=True)
    settings.setValue("styles/user", json.dumps([style.to_dict(), unsupported.to_dict()]))
    listed = {item["name"]: item for item in catalog(settings)}
    assert listed["Paper study"]["face_mode"] == "wireframe"
    assert listed["Paper study"]["collection"] == "user"
    assert listed["Paper study"]["edge_color"] == style.edge_color
    assert listed["Architectural"]["collection"] == "builtin"
    assert listed["Architectural"]["background"] == (1.0, 1.0, 1.0)
    assert listed["Architectural"]["sky"] is False
    assert "AO study" not in listed


def test_edge_style_validates_and_round_trips_through_history_scene_and_library(tmp_path, monkeypatch):
    settings = QSettings(str(tmp_path / "styles.ini"), QSettings.Format.IniFormat)
    monkeypatch.setattr(formo_workbench, "workbench_preferences", lambda: settings)
    doc = formo_workbench.Document()
    appearance = formo_workbench.workbench_appearance
    camera = {"target": [0, 0, 0], "distance": 10, "yaw": 0, "pitch": 0,
              "fov_deg": 45, "perspective": False}
    defaults = doc.snapshot("edges")["appearance"]
    assert defaults["style"]["profiles"] and defaults["style"]["profile_width"] == 1
    edge_style = {"edges": False, "profiles": True, "profile_width": 9, "profile_cap": "round_extended",
                  "depth_cue": True, "depth_cue_width": 20, "extensions": True, "extension_length": -50,
                  "endpoints": True, "endpoint_length": 7, "endpoint_type": "triangle", "endpoint_size": 50}
    doc.command({"op": "appearance_set", "style": edge_style})
    styled = doc.snapshot("edges")
    for key, value in edge_style.items():
        assert styled["appearance"]["style"][key] == styled["mesh"]["appearance"][key] == value
    for key, invalid in [("profiles", 1), ("profile_width", 21), ("profile_cap", "flat"),
                         ("depth_cue_width", 4.0), ("extension_length", -51), ("endpoint_length", 0),
                         ("endpoint_type", []), ("endpoint_size", 51)]:
        with pytest.raises(ValueError):
            doc.command({"op": "appearance_set", "style": {"edges": True, key: invalid}})
        assert doc.snapshot("edges")["appearance"] == styled["appearance"]
    doc.command({"op": "undo"})
    assert doc.snapshot("edges")["appearance"] == defaults
    doc.command({"op": "redo"})
    assert doc.snapshot("edges")["appearance"] == styled["appearance"]

    doc.command({"op": "scene_add", "name": "Drafting", "camera": camera})
    saved = doc.snapshot("edges")["current_view"]
    appearance.update_library(doc.scene, {"op": "style_save", "name": "Drafting ink"}, settings)
    [library_style] = user_styles(settings)
    assert all(getattr(library_style, key) == value for key, value in edge_style.items())
    preset = next(item for item in catalog(settings) if item["name"] == library_style.name)
    assert all(preset[key] == value for key, value in edge_style.items())

    doc.command({"op": "style_apply", "name": "Architectural", "collection": "builtin"})
    architectural = doc.snapshot("edges")["appearance"]
    doc.command({"op": "style_mix", "category": "edges", "name": "Drafting ink", "collection": "user"})
    assert doc.snapshot("edges")["appearance"] == {
        **architectural, "style": {**architectural["style"], **edge_style,
                                    "edge_color": styled["appearance"]["style"]["edge_color"]}}

    doc.command({"op": "scene_show", "id": saved})
    path = tmp_path / "Drafting.igz"
    path.write_bytes(doc.download(camera))
    reopened = formo_workbench.Document(path).snapshot("edges")
    assert reopened["appearance"] == styled["appearance"]
    assert reopened["mesh"]["appearance"] == styled["mesh"]["appearance"]


def test_profile_edges_use_world_normals_and_remain_non_editable():
    doc = formo_workbench.Document()
    parent = Group(name="Parent")
    child = Group(name="Fold")
    parent.adopt([child])
    doc.scene.groups.append(parent)
    parent.xform = QMatrix4x4()
    parent.xform.translate(1, 3, 2)
    child.xform = QMatrix4x4()
    child.xform.scale(-2, 3, 4)
    child.xform.rotate(35, 1, 0, 0)

    a, b, c, d = [QVector3D(*p) for p in [(0, 0, 0), (2, 0, 0), (0, 2, 0), (0, 0, 2)]]
    child.mesh.add_face([a, b, c])
    second = child.mesh.add_face([a, b, d])
    other = Group(child.mesh, name="Second placement")
    other.xform = QMatrix4x4()
    other.xform.translate(10, 0, 0)
    doc.scene.groups.append(other)
    seam = next(edge for edge in child.mesh.edges if len(edge.faces) == 2)
    seam.soft = True
    hidden = next(edge for edge in child.mesh.edges if edge is not seam)
    hidden.hidden = True
    matrix = parent.xform * child.xform
    world_a, world_b, world_c, world_d = [matrix.map(p) for p in (a, b, c, d)]
    screen_edge = world_b - world_a
    unstyled = doc.snapshot("edges")["mesh"]["edges"]
    assert len(unstyled) == 6 and not any("normals" in edge for edge in unstyled)
    doc.command({"op": "appearance_set", "style": {"edges": False}})

    def rendered_seam():
        edges = doc.snapshot("edges")["mesh"]["edges"]
        assert len(edges) == 8
        [joint, other_joint] = [edge for edge in edges if edge.get("soft")]
        assert other_joint["object"] == other.uid
        assert other_joint["normals"] == ((0, 0, 1), (0, 1, 0))
        assert set(joint["points"]) == {world_a.toTuple(), world_b.toTuple()}
        assert joint["object"] == parent.uid and "id" not in joint
        assert not joint.get("boundary", False)
        return joint["normals"]

    first_normal, second_normal = rendered_seam()
    # A mirror reverses the first triangle's winding. The second face winds
    # along the seam in the same direction and needs the opposite sign.
    expected = [-QVector3D.crossProduct(screen_edge, world_c - world_a),
                QVector3D.crossProduct(screen_edge, world_d - world_a)]
    for normal, target in zip((first_normal, second_normal), expected):
        assert QVector3D(*normal).normalized().toTuple() == pytest.approx(target.normalized().toTuple())
    second.loop.reverse()
    assert rendered_seam() == (first_normal, second_normal)
    doc.command({"op": "undo"})
    assert doc.snapshot("edges")["mesh"]["edges"] == unstyled


def test_legacy_style_edit_and_category_mix_round_trip(request_workbench):
    request = request_workbench
    opening = request("/api/session", {"kind": "new"})
    route = "/api/session/" + opening["session"]

    def command(op, **values):
        return request(route + "/command", {"op": op, **values})

    legacy = opening["appearance"]["style"]
    assert opening["mesh"]["appearance"] is None
    assert legacy["background"] == [244 / 255, 244 / 255, 242 / 255]
    assert legacy["ground_grid"] and not legacy["axes"] and not legacy["sky"]
    assert legacy["xray_opacity"] == 60
    edited = command("appearance_set", style={"axes": True, "xray": True, "xray_opacity": 38,
                                             "front_color": [0.1, 0.2, 0.3]},
                     shadow={"hour": 9})
    assert edited["appearance"]["style"]["front_color"] == [0.1, 0.2, 0.3]
    assert edited["mesh"]["appearance"]["background"] == legacy["background"]
    assert edited["mesh"]["appearance"]["xray_opacity"] == 38
    with pytest.raises(HTTPError, match="400"):
        command("appearance_set", style={"xray_opacity": 81, "ground_grid": False})
    assert request(route)["appearance"] == edited["appearance"]

    mixed = command("style_mix", category="background", collection="builtin", name="Architectural")
    assert mixed["appearance"]["name"] == edited["appearance"]["name"]
    assert mixed["appearance"]["shadow"] == edited["appearance"]["shadow"]
    assert mixed["appearance"]["style"] == {
        **edited["appearance"]["style"], "background": [1.0, 1.0, 1.0], "ground_grid": False,
        "horizon_color_effective": [1.0, 1.0, 1.0],
    }
    assert command("style_mix", category="watermarks", collection="builtin", name="Architectural") == mixed
    with pytest.raises(HTTPError, match="400"):
        command("style_mix", category="unknown", collection="builtin", name="Architectural")
    assert command("undo")["appearance"] == edited["appearance"]
    assert command("undo")["appearance"] == opening["appearance"]
    assert command("redo")["appearance"] == edited["appearance"]
    assert command("redo")["appearance"] == mixed["appearance"]

    reopened = request("/api/session/open?name=Mixed.igz", request(route + "/download"),
                       "application/octet-stream")
    assert reopened["appearance"] == mixed["appearance"]
    assert reopened["mesh"]["appearance"] == mixed["mesh"]["appearance"]


def test_style_library_mutations_share_qt_settings_and_refresh_catalog(tmp_path, monkeypatch):
    path = str(tmp_path / "style.ini")

    def settings():
        return QSettings(path, QSettings.Format.IniFormat)

    monkeypatch.setattr(formo_workbench, "workbench_preferences", settings)
    with formo_workbench.WorkbenchServer(0, None) as server:
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            def request(path, body=None, **headers):
                data = json.dumps(body).encode() if body is not None else None
                headers["Content-Type"] = "application/json"
                with urlopen(Request(server.origin + path, data, headers), timeout=10) as response:
                    return json.load(response)

            opening = request("/api/session", {"kind": "new"})
            route = "/api/session/" + opening["session"]
            library = route + "/appearance"
            command = route + "/command"
            save = {"op": "style_save", "name": "  Paper library  "}
            with pytest.raises(HTTPError, match="403"):
                request(library, save, Origin="https://example.com")
            saved = request(library, save)
            assert saved == request(library)
            added = next(item for item in saved["styles"] if item["collection"] == "user")
            assert added["name"] == "Paper library"
            assert added["background"] == opening["appearance"]["style"]["background"]
            assert added["ground_grid"] and not added["axes"]
            assert user_styles(settings())[0].name == added["name"]
            assert not request(route)["can_undo"]
            with pytest.raises(HTTPError, match="400"):
                request(library, save)
            with pytest.raises(HTTPError, match="400"):
                request(library, {"op": "style_save", "name": "Default"})
            with pytest.raises(HTTPError, match="400"):
                request(command, {"op": "style_apply", "collection": "builtin", "name": added["name"]})
            applied = request(command, {"op": "style_apply", "collection": "user", "name": added["name"]})
            assert applied["appearance"]["name"] == added["name"]
            assert applied["mesh"]["appearance"]["background"] == added["background"]
            with pytest.raises(HTTPError, match="400"):
                request(library, {"op": "style_delete", "collection": "user", "name": "Default"})
            deleted = request(library, {"op": "style_delete", "collection": "user", "name": added["name"]})
            assert not any(item["collection"] == "user" for item in deleted["styles"])
            assert user_styles(settings()) == []
            assert request(command, {"op": "undo"})["appearance"] == opening["appearance"]
            assert request(command, {"op": "redo"})["appearance"] == applied["appearance"]

            data = _watermark_bytes(QColor(36, 125, 200, 160))
            upload = Request(server.origin + route + "/watermark-import?name=Accent.png", data,
                             {"Content-Type": "application/octet-stream"})
            with urlopen(upload, timeout=10) as response:
                [mark] = json.load(response)["appearance"]["watermarks"]
            request(library, {"op": "style_save", "name": "Design identity"})
            request(command, {"op": "style_apply", "collection": "builtin", "name": "Default"})
            thumbnail_url = server.origin + route + "/watermark-image?"
            with pytest.raises(HTTPError, match="404"):
                urlopen(thumbnail_url + urlencode({"id": mark["id"]}), timeout=10)
            with urlopen(thumbnail_url + urlencode({"style": "Design identity", "id": mark["id"]}), timeout=10) as response:
                assert QImage.fromData(response.read()).pixelColor(3, 2) == QColor(36, 125, 200, 160)
        finally:
            server.shutdown()
            thread.join()


def _watermark_bytes(color, fmt="PNG"):
    image = QImage(10, 6, QImage.Format.Format_RGBA8888)
    image.fill(color)
    buffer = QBuffer()
    assert buffer.open(QIODevice.OpenModeFlag.WriteOnly)
    assert image.save(buffer, fmt)
    return bytes(buffer.data())


@pytest.mark.parametrize(("fmt", "suffix"), [("PNG", "PNG"), ("JPEG", "jpeg"),
                                              ("BMP", "bmp"), ("WEBP", "webp")])
def test_watermark_upload_embeds_qt_png_and_serves_thumbnail(request_workbench, fmt, suffix):
    opening = request_workbench("/api/session", {"kind": "new"})
    route = "/api/session/" + opening["session"]
    query = urlencode({"name": f"C:\\assets\\Studio sample.{suffix}"})
    rgba = QColor(60, 125, 230, 109)
    body = _watermark_bytes(rgba, fmt)
    result = request_workbench(route + "/watermark-import?" + query, body, "application/octet-stream")
    [meta] = result["appearance"]["watermarks"]
    [rendered] = result["mesh"]["watermarks"]
    assert meta == {"id": rendered["id"], "name": "Studio sample", "image_key": meta["image_key"],
                    "layer": "foreground", "placement": "positioned", "anchor": 8, "scale": 25,
                    "opacity": 100, "visible": True, "keep_aspect": True, "create_mask": False}
    assert len(meta["image_key"]) == 64 and result["appearance"]["watermarks_visible"]
    image = watermark_image(rendered["image"])
    assert (image.width(), image.height()) == (10, 6)
    thumbnail = request_workbench(route + "/watermark-image?id=" + meta["id"])
    assert QImage.fromData(thumbnail).pixelColor(3, 2) == image.pixelColor(3, 2)
    pixel = image.pixelColor(3, 2)
    assert pixel.getRgb()[:3] == pytest.approx(rgba.getRgb()[:3], abs=5)
    assert pixel.alpha() == (rgba.alpha() if fmt in ("PNG", "WEBP") else 255)
    with pytest.raises(HTTPError, match="400"):
        request_workbench(route + "/watermark-import?" + query, b"not an image", "application/octet-stream")
    assert request_workbench(route)["appearance"] == result["appearance"]
    assert request_workbench(route + "/command", {"op": "undo"})["appearance"] == opening["appearance"]


def test_confirmed_group_updates_reuse_only_unchanged_watermark_stacks(request_workbench, tmp_path):
    request = request_workbench
    scene = Scene()
    for z in (0, 3):
        group = Group(name=f"Plate {z}")
        group.mesh.add_face([QVector3D(x, y, z) for x, y in [(0, 0), (2, 0), (2, 2), (0, 2)]])
        scene.groups.append(group)
    path = tmp_path / "Plates.igz"
    igz.save_scene(scene, path)
    current = request("/api/session/open?sync=1", path.read_bytes(), "application/octet-stream")
    route = "/api/session/" + current["session"]
    groups = [obj["id"] for obj in current["objects"]]

    def command(op, **args):
        nonlocal current
        current = request(route + "/command?base=" + current["revision"], {"op": op, **args})
        return current

    # The entire draw buffer changes and nothing can be reused.
    assert "group_splices" not in command("move", ids=groups, delta=[1, 0, 0])
    for slot, color in ((0, "red"), (1, "blue")):
        current = request(route + f"/watermark-import?sync=1&pane={slot}&name={color}.png",
                          _watermark_bytes(QColor(color)), "application/octet-stream")
    main = current["mesh"]["watermarks"]
    pane = current["pane_appearance"]["0"]["watermarks"]
    pose = {"target": [0, 0, 0], "distance": 12, "yaw": 1, "pitch": 0.5,
            "fov_deg": 37, "perspective": True}
    saved = command("scene_add", name="With watermark", camera=pose)
    assert "mesh" not in saved and "pane_appearance" not in saved
    moved = command("move", ids=groups, delta=[0, 1, 0])
    assert "group_splices" in moved
    assert "watermarks" not in moved["mesh"] and "pane_appearance" not in moved
    full = request(route + "?sync=1")
    assert main == full["mesh"]["watermarks"] and pane == full["pane_appearance"]["0"]["watermarks"]
    hidden = command("watermark_update", id=main[0]["id"], watermark={"visible": False})
    assert "watermarks" not in hidden["mesh"] and hidden["pane_appearance"]["0"]["watermarks"] == pane
    restored = command("scene_show", id=saved["current_view"])
    assert restored["mesh"]["watermarks"] == main
    assert restored["pane_appearance"]["0"]["watermarks"] == pane


def test_watermark_stack_edits_round_trip_through_history_and_saved_views(request_workbench):
    opening = request_workbench("/api/session", {"kind": "demo"})
    route = "/api/session/" + opening["session"]

    def command(op, **values):
        return request_workbench(route + "/command", {"op": op, **values})

    def upload(name):
        options = urlencode({"name": name + ".png"})
        result = request_workbench(route + "/watermark-import?" + options,
                                   _watermark_bytes(QColor(name)), "application/octet-stream")
        return result["appearance"]["watermarks"][0]["id"]

    red, blue = upload("red"), upload("blue")
    sorted_rows = command("watermark_move", id=blue, delta=1)
    assert [mark["id"] for mark in sorted_rows["appearance"]["watermarks"]] == [red, blue]
    split = command("watermark_move", id=None, delta=-1)
    assert [mark["layer"] for mark in split["appearance"]["watermarks"]] == ["foreground", "background"]
    assert command("undo")["appearance"] == sorted_rows["appearance"]
    assert command("redo")["appearance"] == split["appearance"]
    attrs = {"name": "blue stamp", "placement": "tiled", "anchor": 0, "scale": 91,
             "opacity": 46, "keep_aspect": False, "create_mask": True}
    edited = command("watermark_update", id=blue, watermark=attrs)
    assert edited["mesh"]["watermarks"][1] == {**split["mesh"]["watermarks"][1], **attrs}
    assert edited["appearance"]["watermarks"][1] == {**split["appearance"]["watermarks"][1], **attrs}
    with pytest.raises(HTTPError, match="400"):
        command("watermark_update", id=blue, watermark={"visible": False, "scale": 0})
    assert request_workbench(route)["appearance"] == edited["appearance"]

    saved = command("scene_add", name="Branded view", camera=opening["views"][0]["camera"])
    view_id = saved["current_view"]
    suppressed = command("watermark_update", id=red, watermark={"opacity": 0, "layer": "background"})
    assert [mark["id"] for mark in suppressed["mesh"]["watermarks"]] == [blue]
    hidden = command("watermark_update", id=blue, watermark={"visible": False})
    assert not hidden["mesh"].get("watermarks") and len(hidden["appearance"]["watermarks"]) == 2
    assert request_workbench(route + "/watermark-image?id=" + blue).startswith(b"\x89PNG")
    assert command("undo")["appearance"] == suppressed["appearance"]
    disabled = command("appearance_set", style={"watermarks_visible": False})
    assert not disabled["mesh"].get("watermarks") and not disabled["appearance"]["watermarks_visible"]
    assert command("undo")["appearance"] == suppressed["appearance"]
    assert command("redo")["appearance"] == disabled["appearance"]
    deleted = command("watermark_delete", id=blue)
    assert len(deleted["appearance"]["watermarks"]) == 1
    with pytest.raises(HTTPError, match="404"):
        request_workbench(route + "/watermark-image?id=" + blue)

    isolated = request_workbench(route + "/render-scene?view=" + view_id)
    assert isolated["mesh"]["watermarks"] == edited["mesh"]["watermarks"]
    assert command("scene_show", id=view_id)["appearance"] == edited["appearance"]
    reopened = request_workbench("/api/session/open?name=Branded.igz", request_workbench(route + "/download"),
                                 "application/octet-stream")
    assert reopened["appearance"] == edited["appearance"]
    assert reopened["mesh"]["watermarks"] == edited["mesh"]["watermarks"]


def test_reopen_selects_watermarked_scene_at_shared_camera(tmp_path):
    doc = formo_workbench.Document()
    camera = {"target": [0, 0, 0], "distance": 10, "yaw": 0, "pitch": 0,
              "fov_deg": 45, "perspective": False}
    doc.command({"op": "scene_add", "name": "Clean", "camera": camera})
    doc.command({"op": "appearance_set", "style": {"watermarks_visible": False}})
    doc.command({"op": "scene_add", "name": "Watermarks hidden", "camera": camera})
    path = tmp_path / "same-camera.igz"
    path.write_bytes(doc.download(camera))
    assert formo_workbench.Document(path).current_view.name == "Watermarks hidden"


def test_watermark_user_styles_save_apply_and_mix_in_shared_qt_library(tmp_path, monkeypatch):
    settings = QSettings(str(tmp_path / "styles.ini"), QSettings.Format.IniFormat)
    monkeypatch.setattr(formo_workbench, "workbench_preferences", lambda: settings)
    doc = formo_workbench.Document()
    appearance = formo_workbench.workbench_appearance
    appearance.import_watermark(doc, "License.png", _watermark_bytes(QColor("white")))
    original = doc.scene.display_style.watermarks[0]
    doc.command({"op": "appearance_set", "style": {"watermarks_visible": False, "axes": True}})
    appearance.update_library(doc.scene, {"op": "style_save", "name": "Branded"}, settings)
    [library_style] = user_styles(settings)
    assert library_style.watermarks == [original] and not library_style.watermarks_visible
    preset = next(preset for preset in catalog(settings) if preset["name"] == "Branded")
    assert preset["watermarks"][0]["id"] == original.id and "image" not in preset["watermarks"][0]

    doc.command({"op": "style_apply", "name": "Architectural", "collection": "builtin"})
    assert not doc.scene.display_style.watermarks and doc.scene.display_style.watermarks_visible
    scene_style = doc.scene.display_style.copy()
    doc.command({"op": "style_mix", "name": "Branded", "collection": "user", "category": "watermarks"})
    mixed = doc.scene.display_style
    assert mixed.watermarks == [original] and not mixed.watermarks_visible
    assert mixed.name == scene_style.name and mixed.background == scene_style.background
    doc.command({"op": "style_apply", "name": "Branded", "collection": "user"})
    assert doc.scene.display_style == library_style and doc.scene.show_axes


def test_legacy_canvas_uses_document_back_color():
    doc = formo_workbench.Document()
    legacy_snapshot = doc.snapshot("legacy")
    picked = (0.2, 0.3, 0.4)
    doc.scene.back_face_color = picked
    appearance = doc.snapshot("legacy")
    assert appearance["mesh"]["appearance"]["back_color"] == picked
    assert appearance["mesh"]["appearance"]["background"] == legacy_snapshot["appearance"]["style"]["background"]
    assert appearance["appearance"]["style"]["back_color_auto"]
    assert appearance["appearance"]["style"]["back_color"] == picked
