import io
import json
import struct
from zipfile import ZipFile

import pytest
from PySide6.QtCore import QSettings
from PySide6.QtGui import QImage

from core.group import placement_points
from core.scene import Scene
from formats import dae, obj
from scripts import workbench_exchange, workbench_imports
from scripts.formo_workbench import DEMO, Document


def _bundle(name, data):
    header = json.dumps([{"name": name, "size": len(data)}]).encode()
    return len(header).to_bytes(4, "little") + header + data


def _settings(tmp_path):
    return QSettings(str(tmp_path / "exchange.ini"), QSettings.Format.IniFormat)


def test_stl_and_embedded_glb_imports_use_transaction_history_and_igz(tmp_path):
    settings = _settings(tmp_path)
    source = Document(DEMO)
    _, stl = workbench_exchange.export(source, {"format": "stl", "unit": "mm"}, settings)
    glb = source.export_glb({})
    for kind, data in (("stl", stl), ("glb", glb)):
        created = Document()
        initial = created.history.state
        pending = workbench_imports.PendingImport(kind, _bundle(f"Pavilion.{kind}", data), settings)
        try:
            args = pending.info()
            if kind == "stl":
                assert args["unit"] == "mm" and args["simplify_mode"] == "principal"
                args = {**args, "simplify_mode": "none"}
            pending.apply(created, args, settings)
        finally:
            pending.close()
        assert len(created.history.undo_stack) == 1
        for actual, original in zip(created.scene.bounds(), source.scene.bounds()):
            assert actual.toTuple() == pytest.approx(original.toTuple(), abs=1e-5)
        created.command({"op": "undo"})
        assert created.history.state == initial
        assert not created.scene.groups and not created.scene.faces
        created.command({"op": "redo"})
        saved = tmp_path / f"Pavilion-{kind}.igz"
        saved.write_bytes(created.recovery_download())
        reopened = Document(saved, embedded_only=True).scene
        for actual, original in zip(reopened.bounds(), source.scene.bounds()):
            assert actual.toTuple() == pytest.approx(original.toTuple(), abs=1e-5)
    assert settings.value("import/stl_simplify_mode") == "none"


def test_desktop_exchange_bundles_textures_for_a_real_selected_group(tmp_path):
    source = Document(DEMO)
    canopy = next(group for group in source.scene.groups if group.name == "Canopy")
    texture = tmp_path / "workbench-exchange.png"
    picture = QImage(4, 4, QImage.Format.Format_ARGB32)
    picture.fill(0xFF47372D)
    assert picture.save(str(texture))
    canopy.mesh.faces[0].attrs["texture"] = {"path": str(texture), "sw": 1.0, "sh": 1.0}
    initial = source.history.state
    source.scene.select([canopy])
    positions = placement_points(canopy)
    bounds = (positions.min(axis=0), positions.max(axis=0))
    for kind, loader in (("obj", obj.load_obj), ("dae", dae.load_dae)):
        mime, data = workbench_exchange.export(
            source, {"format": kind, "ids": [canopy.uid]}, _settings(tmp_path))
        assert mime == "application/zip"
        out = tmp_path / kind
        with ZipFile(io.BytesIO(data)) as bundle:
            assert f"model.{kind}" in bundle.namelist() and texture.name in bundle.namelist()
            if kind == "obj":
                assert "model.mtl" in bundle.namelist()
            bundle.extractall(out)
        model = Scene()
        loader(model, out / f"model.{kind}")
        for actual, original in zip(model.bounds(), bounds):
            assert actual.toTuple() == pytest.approx(original, abs=1e-5)
    assert source.history.state == initial and source.scene.selection == {canopy}


@pytest.mark.parametrize("section", ["buffers", "images"])
def test_glb_refuses_unselected_external_assets_without_changing_document(tmp_path, section):
    settings = _settings(tmp_path)
    model = Document(DEMO)
    initial = model.history.state
    text = json.dumps({"asset": {"version": "2.0"}, section: [{"uri": "second-input.bin"}]}).encode()
    text += b" " * (-len(text) % 4)
    glb = struct.pack("<4sIIII", b"glTF", 2, len(text) + 20, len(text), 0x4E4F534A) + text
    pending = workbench_imports.PendingImport("glb", _bundle("external.glb", glb), settings)
    try:
        with pytest.raises(ValueError, match="external assets"):
            pending.apply(model, pending.info(), settings)
    finally:
        pending.close()
    assert model.history.state == initial
    assert [group.name for group in model.scene.groups] == ["Base", "Walls", "Glazing", "Canopy"]
