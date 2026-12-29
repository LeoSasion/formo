"""The workbench's picker uploads augment one current document transaction."""
import base64
import json
from pathlib import Path
from threading import Thread
from urllib.error import HTTPError
from urllib.request import Request, urlopen

import pytest
from PySide6.QtCore import QSettings

from core.scene import Scene
from core import texture
from formats import igz
from scripts import formo_workbench
from tests.test_dxf_import import _doc, _save
from tests.test_obj_parts import _cube


PNG = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAIAAAD8GO2jAAAACXBIWXMAAA9hAAAPYQGoP6dp"
                       "AAAARklEQVRIiWNcXOjJQEvARFPTh4UFLGICXDS1YOgHEe3j4NWHbzS1YOgH0Wg+GAEWjOaD"
                       "gbdgNB8MvAWj+WDgLRjNBwNvAQAPQgrb4KB87AAAAABJRU5ErkJggg==")
VIEWS = {"layout": "four", "columns": .57, "rows": [.42, .61]}


@pytest.fixture
def imported(tmp_path, monkeypatch):
    def settings():
        return QSettings(str(tmp_path / "settings.ini"), QSettings.Format.IniFormat)

    monkeypatch.setattr(formo_workbench, "workbench_preferences", settings)
    monkeypatch.setattr(texture, "texture_cache_root", lambda: tmp_path / "cache")
    with formo_workbench.WorkbenchServer(0, None) as server:
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            def api(path, data=None):
                mime = "application/octet-stream"
                if isinstance(data, dict):
                    data, mime = json.dumps(data).encode(), "application/json"
                with urlopen(Request(server.origin + path, data, {"Content-Type": mime}),
                             timeout=15) as response:
                    return json.load(response) if response.headers.get_content_type() == "application/json" else response.read()

            opening = api("/api/session/open?name=Courtyard.igz", formo_workbench.DEMO.read_bytes())
            route = "/api/session/" + opening["session"]
            document = server.sessions[opening["session"]]
            document.scene.views_home = VIEWS.copy()
            yield api, route, opening, document, settings
        finally:
            server.shutdown()
            thread.join()


def _pack(files):
    header = json.dumps([{"name": name, "size": len(data)} for name, data in files]).encode()
    return len(header).to_bytes(4, "little") + header + b"".join(data for _, data in files)


def _prep(api, route, kind, *files, discover=False):
    return api(route + f"/import-prepare?kind={kind}&discover={int(discover)}", _pack(files))


def _apply(api, route, preparation, unit=None, faces=None):
    return api(route + "/import-model", {"id": preparation["id"],
               "unit": unit or preparation["unit"],
               "make_faces": preparation["make_faces"] if faces is None else faces})


def _target(group, name):
    return next(item for item in group if item.name == name)


def _obj():
    return ("mtllib library/set.mtl\ng Seat\nusemtl fabric\n"
            + _cube(0, 1, 0) + "\ng Support\nusemtl base\n" + _cube(0, 0, 8)).replace(
                "v 1 ", "v 1200 ").encode()


def test_general_preferences_share_navigation_keys_and_preserve_document_units(imported):
    api, route, opening, _, settings = imported
    legacy_path = "/api/import-preferences"
    combined_path = legacy_path + "?general=1"
    navigation_path = "/api/navigation-preferences"
    store = settings()
    store.setValue("language", "zh_CN")
    store.setValue("nav/middle_drag_pans", True)
    store.sync()

    draft = api(combined_path)
    assert draft["navigation"] == {
        "chinese": True, "invert_wheel": False, "invert_orbit_y": False, "middle_drag_pans": True,
        "sidebar_labels": False, "selection_outline": None,
    }
    draft["obj_unit"] = "cm"
    draft["navigation"].update(invert_wheel=True, chinese=False, sidebar_labels=True,
                               selection_outline="visible_contours")
    assert api(combined_path, draft) == draft
    assert api(navigation_path) == draft["navigation"]
    assert api(legacy_path) == {key: value for key, value in draft.items() if key != "navigation"}
    assert settings().value("language") == "zh_CN"
    assert settings().value("nav/invert_wheel") == "1"
    assert settings().value("workbench/sidebar_labels") == "1"
    assert settings().value("workbench/selection_outline") == "visible_contours"
    legacy_draft = {**draft, "navigation": {key: value for key, value in draft["navigation"].items()
                                           if key not in ("sidebar_labels", "selection_outline")}}
    assert api(combined_path, legacy_draft) == draft

    invalid = {**draft, "obj_unit": "mm", "navigation": {**draft["navigation"], "invert_wheel": 0}}
    with pytest.raises(HTTPError, match="400"):
        api(combined_path, invalid)
    with pytest.raises(HTTPError, match="400"):
        api(combined_path, {**draft, "navigation": {**draft["navigation"], "selection_outline": "invalid"}})
    with pytest.raises(HTTPError, match="400"):
        api(combined_path, {**draft, "navigation": {**draft["navigation"], "sidebar_labels": 1}})
    assert api(combined_path) == draft
    assert api(route)["units"] == opening["units"]


def test_workbench_appearance_is_independent_of_qt_and_survives_legacy_requests(imported):
    api, _, _, _, settings = imported
    path = "/api/import-preferences?general=1"
    store = settings()
    store.setValue("General/accent", "green")
    store.setValue("General/window_temperature_kelvin", 5000)
    store.sync()
    legacy = api(path)
    for key in ("interface_theme", "accent", "window_temperature_kelvin"):
        assert key not in legacy["navigation"]
    draft = api(path + "&document=1")
    draft["navigation"].update(interface_theme="dark", window_temperature_kelvin=3500)
    for accent in ("orange", "blue", "green", "red", "purple", "yellow", "white", "light_grey", "system"):
        draft["navigation"]["accent"] = accent
        assert api(path + "&document=1", draft) == draft
    draft["navigation"]["window_temperature_kelvin"] = 8500
    assert api(path + "&document=1", draft) == draft
    assert api(path, legacy)["navigation"] == draft["navigation"]
    assert api("/api/navigation-preferences") == draft["navigation"]
    store.sync()
    assert store.value("workbench/accent") == "system"
    assert store.value("workbench/window_temperature_kelvin", type=int) == 8500
    assert store.value("General/accent") == "green"
    assert store.value("General/window_temperature_kelvin", type=int) == 5000

    for key, invalid in (("interface_theme", ["unknown"]), ("accent", ["grey", None, []]),
                         ("window_temperature_kelvin", [3499, 8501, True, 6000.5, "6000", None])):
        for value in invalid:
            navigation = {**draft["navigation"], key: value, "sidebar_labels": True}
            with pytest.raises(HTTPError, match="400"):
                api(path, {**legacy, "obj_unit": "cm", "navigation": navigation})
    assert api(path + "&document=1") == draft


def test_workbench_appearance_reads_ini_temperature_and_ignores_invalid_values(tmp_path):
    store = QSettings(str(tmp_path / "appearance.ini"), QSettings.Format.IniFormat)
    store.setValue("workbench/window_temperature_kelvin", "6213")
    store.setValue("workbench/accent", "unknown")
    values = formo_workbench.navigation_preferences(store)
    assert values["window_temperature_kelvin"] == 6213
    assert "accent" not in values
    for value in ("6000.5", "invalid", "3499", 8501, 6500.5):
        store.setValue("workbench/window_temperature_kelvin", value)
        assert "window_temperature_kelvin" not in formo_workbench.navigation_preferences(store)


def test_obj_selected_nested_assets_and_history_survive_igz(imported, tmp_path):
    api, route, opening, document, settings = imported
    prefs = api("/api/import-preferences")
    assert prefs == {"obj_unit": "m", "dxf_unit": "mm", "dxf_make_faces": False}
    api("/api/import-preferences", {"obj_unit": "ft"})
    assert settings().value("import/obj_unit") == "ft"
    assert api(route)["units"] == opening["units"]
    prepare = _prep(api, route, "obj", ("bench.obj", _obj()), discover=True)
    assert prepare["reason"] == "geometry" and prepare["unit"] == "cm"
    assert prepare["companions"] == [{"owner": "bench.obj", "reference": "library/set.mtl", "kind": "mtl"}]
    base = route + "/import-companions?id=" + prepare["id"]
    prepare = api(base, _pack([("library/set.mtl", b"newmtl fabric\nmap_Kd ../grain.png\n"
                               b"newmtl base\nKd 0.1 0.2 0.3\n")]))
    assert prepare["companions"][0]["reference"] == "../grain.png"
    prepare = api(base, _pack([("grain.png", PNG)]))
    assert not prepare["companions"]
    folder = Path(document.pending_import._temp.name)
    result = _apply(api, route, prepare, "mm")
    assert not folder.exists()
    assert result["document"]["views_home"]["layout"] == "four"
    bench = _target(document.scene.groups, "bench")
    assert [g.name for g in bench.children] == ["Seat", "Support"]
    path = Path(bench.children[0].mesh.faces[0].attrs["texture"]["path"])
    assert path.read_bytes() == PNG
    assert bench.children[1].mesh.faces[0].attrs["color"] == [0.1, 0.2, 0.3]
    after_undo = api(route + "/command", {"op": "undo"})
    assert not after_undo["can_undo"] and after_undo["can_redo"]
    assert bench not in document.scene.groups
    api(route + "/command", {"op": "redo"})
    assert bench in document.scene.groups
    target = tmp_path / "reopen.igz"
    target.write_bytes(api(route + "/download"))
    path.unlink()
    restored = Scene()
    igz.load_into(restored, target, embedded_only=True)
    restored_path = _target(restored.groups, "bench").children[0].mesh.faces[0].attrs["texture"]["path"]
    assert Path(restored_path).read_bytes() == PNG
    assert restored.views_home == VIEWS
    assert {g.name for g in restored.groups} >= {"Canopy", "Base", "bench"}


def test_unselected_assets_are_never_read(imported, tmp_path):
    api, route, _, document, _ = imported
    host_image = tmp_path / "unselected.png"
    host_image.write_bytes(PNG)
    mtl = f"newmtl fabric\nKd 0.1 0.2 0.3\nmap_Kd {host_image.as_posix()}\n".encode()
    args = _prep(api, route, "obj", ("bench.obj", _obj()), ("set.mtl", mtl))
    _apply(api, route, args, "mm")
    seat = _target(document.scene.groups, "bench").children[0]
    assert all("texture" not in face.attrs for face in seat.mesh.faces)
    assert seat.mesh.faces[0].attrs["color"] == [0.1, 0.2, 0.3]
    with pytest.raises(HTTPError, match="400"):
        _prep(api, route, "obj", ("../bench.obj", _obj()))


def test_empty_obj_and_unreadable_dxf_preserve_document_and_history(imported):
    api, route, _, document, _ = imported
    existing = _target(document.scene.groups, "Canopy")
    document.scene.selection.add(existing)
    baseline = api(route)
    prepared = _prep(api, route, "obj", ("empty.obj", b"v 0 0 0\n"))
    with pytest.raises(HTTPError, match="400") as empty_obj:
        _apply(api, route, prepared)
    assert "has no geometry" in json.load(empty_obj.value)["error"]

    with pytest.raises(HTTPError, match="400") as broken_dxf:
        _prep(api, route, "dxf", ("broken.dxf", b"not a DXF document"))
    assert "Could not read broken.dxf" in json.load(broken_dxf.value)["error"]

    after = api(route)
    assert after["objects"] == baseline["objects"]
    assert not after["can_undo"] and not after["can_redo"]
    assert document.scene.selection == {existing}
    assert document.pending_import is None


@pytest.mark.parametrize("make_faces", [False, True])
def test_dxf_prepare_failure_cancel_and_single_undo(imported, tmp_path, make_faces):
    api, route, opening, document, settings = imported
    cad = _doc(4)
    msp = cad.modelspace()
    msp.add_lwpolyline([(0, 0), (1200, 0), (1200, 800), (0, 800)],
                       close=True, dxfattribs={"layer": "Paving"})
    msp.add_line((0, 0), (1200, 0), dxfattribs={"layer": "Datum"})
    data = _save(cad, tmp_path).read_bytes()
    first = _prep(api, route, "dxf", ("site.dxf", data))
    assert first["unit"] == "mm" and first["reason"] == "header" and not first["make_faces"]
    folder = Path(document.pending_import._temp.name)
    api(route + "/import-cancel", {"id": first["id"]})
    assert not folder.exists()
    assert api(route)["objects"] == opening["objects"]
    assert settings().value("import/dxf_unit") is None
    second = _prep(api, route, "dxf", ("site.dxf", data))
    api(route + "/import-cancel", {"id": first["id"]})
    result = _apply(api, route, second, faces=make_faces)
    assert result["imported"]["edges"] == 5
    assert result["imported"]["outline_faces"] == int(make_faces)
    assert {layer.name for layer in document.scene.layers[-2:]} == {"Paving", "Datum"}
    assert not api(route + "/command", {"op": "undo"})["can_undo"]
    catalog = api("/api/import-preferences")
    assert catalog["dxf_make_faces"] is make_faces
    annotations = _doc(0)
    annotations.modelspace().add_text("Only a note")
    third = _prep(api, route, "dxf", ("notes.dxf", _save(annotations, tmp_path).read_bytes()))
    assert third["make_faces"] is make_faces
    with pytest.raises(HTTPError, match="400") as exc:
        _apply(api, route, third)
    assert "TEXT ×1" in json.load(exc.value)["error"]
    failed = api(route)
    assert failed["objects"] == opening["objects"] and not failed["can_undo"] and failed["can_redo"]
    assert document.pending_import is None
    assert api(route + "/command", {"op": "redo"})["can_undo"]
