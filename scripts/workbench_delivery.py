# SPDX-License-Identifier: GPL-3.0-or-later
"""Desktop workbench access to the common IFC delivery workflow."""
from copy import copy, deepcopy
from datetime import date
import importlib.util
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
from time import monotonic, time
from uuid import uuid4

from core.bim import collect_objects
from core.delivery_workflow import evaluate, model_fingerprint, new_node, object_key, specification
from core.turkiye_delivery import (
    SetDeliveryInformationCommand, check_scene, metadata, property_values, rules,
)
from scripts import workbench_sheets


COMMANDS = {"delivery_project_set", "delivery_object_set"}


def settled_scene(doc):
    scene = copy(doc.scene)
    if doc.scene.edit_group is not None or doc.scene.dimensions:
        doc._settle_recovery_edit(scene)
    return scene


# Share the complete collection only within a single workbench request.
# A field check, document serializer or coordinate reader supplied by a
# plugin may change the result of the next collection.
def _report_readers():
    from core import bim, delivery_workflow, group, ifc_identity, turkiye_delivery
    from core.group import Group
    from core.mesh import Face
    from core.scene import Scene
    from formats import igz
    # A descriptor may support instance reads only. A reuse check must
    # compare the actual descriptors without invoking their __get__.
    slots = vars(Group)
    return (igz.save_scene, igz._read_document, vars(Scene).get("loose_mesh"),
            vars(Face).get("attrs"), slots.get("ifc"), slots.get("children"),
            slots.get("xform"), slots.get("mesh"),
            collect_objects, check_scene, evaluate, metadata, rules, object_key,
            ifc_identity.object_identity, group.world_mesh, bim._moved_faces,
            bim._placed_groups, bim._face_tags_in, bim._compose,
            bim.collect_objects, bim._measure_shell, bim._tagged_group_faces,
            delivery_workflow.evaluate, delivery_workflow.evaluate_objects,
            turkiye_delivery.field_report,
            delivery_workflow.model_fingerprint, delivery_workflow.geometry_checks,
            delivery_workflow.project_issues, turkiye_delivery.check_scene,
            turkiye_delivery.metadata, turkiye_delivery.object_issues)


_READERS = _report_readers()


def _plain_fields(value):
    """Project and IFC dictionaries may perform edits while reading a field."""
    pending = [value]
    seen = set()
    while pending:
        item = pending.pop()
        kind = type(item)
        if item is None or kind is str or kind is int or kind is float or kind is bool:
            continue
        if id(item) in seen:
            return False
        seen.add(id(item))
        if kind is dict and all(type(k) is str for k in item):
            pending.extend(item.values())
        elif kind is list or kind is tuple:
            pending.extend(item)
        else:
            return False
    return True


def _plain_tags(scene, objects):
    if not _plain_fields(scene.ifc_project):
        return False
    for obj in objects:
        group = obj.get("group")
        if group is not None:
            tag = group.ifc
        else:
            attrs = obj["faces"][0].attrs
            if type(attrs) is not dict or any(type(k) is not str for k in attrs):
                return False
            tag = attrs.get("ifc")
        if type(tag) is not dict or not _plain_fields(tag):
            return False
    return True


def _report_source(scene):
    from PySide6.QtGui import QMatrix4x4
    from core.group import Group
    from core.mesh import Mesh, standard_solid_reads
    from core.scene import Scene
    if (type(scene) is not Scene or Scene.__getattribute__ is not object.__getattribute__
            or Group.__getattribute__ is not object.__getattribute__
            or Mesh.__getattribute__ is not object.__getattribute__
            or not standard_solid_reads()
            or any(a is not b for a, b in zip(_READERS, _report_readers()))
            or type(scene.ifc_project) is not dict or type(scene.groups) is not list
            or type(scene.loose_mesh) is not Mesh or type(scene.loose_mesh.faces) is not list):
        return None
    model = scene.loose_mesh
    stamp = [(id(model), model._mut_serial)]
    seen = set()
    queue = list(scene.groups)
    while queue:
        group = queue.pop()
        if (type(group) is not Group or id(group) in seen
                or type(group.children) is not list
                or (group.xform is not None and (type(group.xform) is not QMatrix4x4
                                                  or group.xform.__dict__))
                or type(group.mesh) is not Mesh or type(group.mesh.faces) is not list
                or (group.ifc is not None and type(group.ifc) is not dict)):
            return None
        seen.add(id(group))
        queue.extend(group.children)
        stamp.append((id(group), id(group.mesh), group.mesh._mut_serial, id(group.ifc)))
    return scene.version, stamp


def _labels(scene, source):
    # Revision readers and model serialization can change tags even
    # without editing geometry. Read names, grouping and IDs here.
    if source is not None and source == _report_source(scene):
        from core.bim import delivery_labels
        return delivery_labels(scene)
    return collect_objects(scene)


def snapshot(doc):
    scene = settled_scene(doc)
    project = {key: value for key, value in scene.ifc_project.items() if key != "validator"}
    spec = specification()
    source = None
    space_ids = None
    stamp = _report_source(scene)
    if stamp is not None:
        from core import delivery_workflow, turkiye_delivery
        objects = collect_objects(scene)
        ordinary = delivery_workflow._plain_spaces(objects) and _plain_tags(scene, objects)
        fields = turkiye_delivery.field_report(scene.ifc_project, objects)
        if ordinary and stamp == _report_source(scene):
            space_ids = {}
            report = delivery_workflow.evaluate_objects(scene, fields, objects, _snapshot=True,
                                                        _space_ids=space_ids)
            source = stamp
        else:
            report = evaluate(scene, fields)
    else:
        report = check_scene(scene)
        if project.get("delivery_version") != 2:
            report = evaluate(scene, report)
    def label_id(item):
        if space_ids is not None and item["class"] == "IfcSpace":
            return object_key(scene, item, space_ids)
        return object_key(scene, item)

    return {
        "revision": doc.revision, "project": project, "report": report, "today": date.today().isoformat(),
        "forms": spec["forms"], "spatial": spec["spatial"], "quality": spec["quality"],
        "conditional_fields": spec["conditional_fields"], "roles": spec["roles"],
        "file_kinds": spec["file_kinds"], "file_types": spec["file_types"],
        "disciplines": list(rules()["disciplines"]), "nonce": uuid4().hex,
        "objects": [
            {"id": label_id(item), "name": item["name"] or item["class"],
             "class": item["class"],
             "spec": rules()["classes"].get(item["class"]), "data": metadata(item)}
            for item in _labels(scene, source)
        ],
        "sheets": len(scene.compositions),
        "dependencies": [name for name in ("ifcopenshell", "pypdf") if importlib.util.find_spec(name) is None],
    }


def _object(value):
    if not isinstance(value, dict):
        raise ValueError("Expected delivery field values.")
    return value


def _value(raw, typ, key):
    if raw is None or raw == "":
        return None
    if typ in ("bool", "boolean", "IfcBoolean"):
        if type(raw) is bool:
            return raw
    elif typ == "IfcLabelList":
        items = raw.split(";") if isinstance(raw, str) else raw
        if isinstance(items, list) and all(isinstance(item, str) for item in items):
            return [item.strip() for item in items if item.strip()] or None
    elif typ in ("text", "epsg", "discipline", "doctype", "kind", "role", "use",
                 "IfcLabel", "IfcIdentifier", "IfcText"):
        if isinstance(raw, str) and len(raw) <= 4000:
            return raw.strip() or None
    else:
        import math
        try:
            if type(raw) is bool:
                raise ValueError
            scalar = raw.replace(",", ".") if isinstance(raw, str) else raw
            if typ in ("int", "integer"):
                if type(scalar) is int or isinstance(scalar, str):
                    return int(scalar)
            elif math.isfinite(value := float(scalar)):
                return value
        except (ValueError, TypeError, OverflowError):
            pass
    raise ValueError(f"Invalid delivery value for {key}.")


def _fields(raw, types):
    raw = _object(raw)
    return {key: val for key, kind in types.items()
            if (val := _value(raw.get(key), kind, key)) is not None}


def _psets(raw, definitions):
    raw = _object(raw)
    return {key: cleaned for key, fields in definitions.items()
            if (cleaned := _fields(raw.get(key, {}), fields))}


def _nodes(data, spec):
    spatial = _object(data)
    ids = set()

    def clean(kind, value):
        node = _object(value)
        ident = _value(node.get("id"), "text", "id")
        if not ident or len(ident) > 80 or ident in ids:
            raise ValueError("Project spatial nodes require unique identifiers.")
        ids.add(ident)
        types = {key: "float" if key in ("elevation", "ref_elevation") else "text"
                 for key in spec["spatial"][kind]["attributes"]}
        types.update({"long_name": "text", "object_type": "text"})
        if kind == "storey":
            types.update(code="text", building_id="text")
        return {"id": ident, "kind": kind, "name": "", **_fields(node, types),
                "psets": _psets(node.get("psets", {}), spec["spatial"][kind]["psets"]),
                "exceptions": _fields(node.get("exceptions", {}),
                                      dict.fromkeys(spec["conditional_fields"], "text"))}

    result = {"site": clean("site", spatial.get("site") or new_node("site"))}
    for kind in ("building", "storey"):
        records = spatial.get(kind + "s", [])
        if not isinstance(records, list) or len(records) > 200:
            raise ValueError("The project can contain up to 200 buildings and 200 storeys.")
        result[kind + "s"] = [clean(kind, record) for record in records]
    return result


def _project(doc, raw, confirm):
    source = doc.scene.ifc_project
    updated = deepcopy(source)
    spec = specification()
    for section, fields in spec["forms"].items():
        types = {key: kind for key, _en, _tr, kind in fields}
        target = updated if section == "project" else updated.setdefault(section, {})
        stored = _fields(raw if section == "project" else raw.get(section, {}), types)
        for key in types:
            target.pop(key, None)
        target.update(stored)
    updated["spatial"] = _nodes(raw.get("spatial", {}), spec)
    updated["delivery_version"] = 2
    updated.setdefault("created_at", int(time()))
    review = _object(raw.get("review", {}))
    answers = _object(review.get("answers", {}))
    permitted = {row["key"] for family in spec["quality"].values() for row in family}
    current_review = {"reviewer": "", "date": "", **_fields(review, {"reviewer": "text", "date": "text"}),
                      "answers": {key: _fields(answer, {"answer": "text", "evidence": "text"})
                                  for key, answer in answers.items() if key in permitted}}
    for answer in current_review["answers"].values():
        if answer.get("answer", "") not in ("", "yes", "no", "na"):
            raise ValueError("Choose a supported review answer.")
    previous = source.get("review", {})
    old_fingerprint = previous.get("model_fingerprint")
    if old_fingerprint and all(previous.get(key) == value for key, value in current_review.items()):
        current_review["model_fingerprint"] = old_fingerprint
    updated["review"] = current_review
    if confirm:
        try:
            valid = date.fromisoformat(current_review["date"]) <= date.today()
        except ValueError:
            valid = False
        if not current_review["reviewer"] or not valid:
            raise ValueError("A reviewer and valid review date are required.")
        scene = settled_scene(doc)
        scene.ifc_project = updated
        current_review["model_fingerprint"] = model_fingerprint(scene)
    return updated


def command(doc, args):
    if args.get("expected") != doc.revision:
        raise ValueError("The project changed. Reopen the delivery workflow to continue.")
    if args["op"] == "delivery_project_set":
        project = _project(doc, _object(args.get("project")), args.get("confirm") is True)
        if doc.scene.ifc_project != project:
            doc._execute(SetDeliveryInformationCommand(doc.scene, project))
        return
    obj = next((item for item in collect_objects(doc.scene) if object_key(doc.scene, item) == args.get("id")), None)
    spec = rules()["classes"].get(obj["class"]) if obj else None
    if spec is None:
        raise ValueError("Choose a classified BIM object supported by the delivery profile.")
    raw = _object(args.get("data"))
    data = _fields(raw, dict.fromkeys(("discipline", "description", "separator", "predefined_type",
                                        "tag", "object_type", "material", "storey_id", "space_id",
                                        "room_number"), "text"))
    data["psets"] = _psets(raw.get("psets", {}), spec["psets"])
    if spec.get("layer_required"):
        data["layer"] = _fields(raw.get("layer", {}), {
            "thickness": "float", "offset": "float", "axis": "text", "sense": "text",
        })
        layers = raw.get("layers", [])
        if not isinstance(layers, list) or len(layers) > 100:
            raise ValueError("The object can contain up to 100 material layers.")
        if layers:
            data["layers"] = [_fields(layer, {"material": "text", "thickness": "float"}) for layer in layers]
    list(property_values(obj["class"], data))
    if data != metadata(obj):
        doc._execute(SetDeliveryInformationCommand(doc.scene, doc.scene.ifc_project, obj, data))


class DeliveryJob:
    def __init__(self, doc, args):
        if args.get("expected") != doc.revision:
            raise ValueError("The project changed. Reopen the delivery workflow to continue.")
        validator = args.get("validator")
        if not isinstance(validator, str) or not validator.strip():
            raise ValueError("Choose an installed veraPDF CLI JAR or executable.")
        validator = Path(validator)
        if not validator.is_absolute() or validator.suffix.lower() not in (".jar", ".exe") or not validator.is_file():
            raise ValueError("Choose an installed veraPDF CLI JAR or executable.")
        if validator.suffix.lower() == ".jar" and not shutil.which("java"):
            raise ValueError("Java is required for the selected veraPDF JAR.")
        self.revision = doc.revision
        self.folder = TemporaryDirectory(prefix="formo-workbench-delivery-")
        folder = Path(self.folder.name)
        source = folder / "source.igz"
        self.output = folder / "delivery.zip"
        self.log = folder / "worker.log"
        self.started = monotonic()
        try:
            source.write_bytes(doc.recovery_download())
            options = workbench_sheets._worker_options(False)
            options.pop("capture_output", None)
            options["env"].pop("FORMO_WORKBENCH_DESKTOP_TOKEN", None)
            language = "zh-CN" if args.get("language") == "zh-CN" else "en"
            with self.log.open("wb") as log:
                self.process = subprocess.Popen(
                    [sys.executable, "-m", "scripts.workbench_delivery", str(source),
                     str(self.output), str(validator), Path(doc.name).name, language],
                    stdout=log, stderr=subprocess.STDOUT, **options,
                )
        except Exception:
            self.folder.cleanup()
            raise

    def status(self):
        result = self.process.poll()
        if result is None and monotonic() - self.started > 900:
            self.process.kill()
            self.process.wait()
            return {"state": "error", "error": "The delivery validations took too long."}
        if result is None:
            return {"state": "working"}
        if result == 0 and self.output.is_file():
            return {"state": "ready"}
        return {"state": "error", "error": self.log.read_text(encoding="utf-8", errors="replace")[-14000:].strip()
                or "The verified delivery package could not be built."}

    def close(self):
        if self.process.poll() is None:
            self.process.kill()
            self.process.wait()
        self.folder.cleanup()


def export_archival_sheet(scene, name, comp, target):
    from views.composer import ComposerWindow
    renderer = workbench_sheets._renderer(scene, name, comp)
    ComposerWindow.export_pdf(renderer, str(target), archival=True)


def _build(source, output, validator, name, language):
    from PySide6.QtGui import QFontDatabase, QGuiApplication
    from core import _native, i18n
    from core.scene import Scene
    from formats import igz
    from formats.delivery_package import build_scene_package, validate_pdfa
    _native.require()
    app = QGuiApplication.instance() or QGuiApplication([])
    for font in ("Inter-Regular.ttf", "SourceHanSansCN-Regular.otf"):
        QFontDatabase.addApplicationFont(str(workbench_sheets.ROOT / "resources" / "fonts" / font))
    i18n.set_language(language if language in ("en", "zh-CN") else "en")
    scene = Scene()
    igz.load_into(scene, source, embedded_only=True)

    try:
        build_scene_package(scene, output, pdf_exporter=lambda comp, target:
                            export_archival_sheet(scene, name, comp, target),
                            pdf_validator=lambda path: validate_pdfa(path, validator))
    except ValueError:
        diagnostic = output.with_suffix(".checks.json")
        if diagnostic.is_file():
            import json
            checks = json.loads(diagnostic.read_text(encoding="utf-8"))["checks"]
            pending = [row["label"] for row in checks if row["status"] != "pass"]
            raise ValueError("Delivery blocked by these quality checks: " + ", ".join(pending)) from None
        raise
    finally:
        app.processEvents()


if __name__ == "__main__":
    try:
        _build(Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3]), sys.argv[4], sys.argv[5])
    except (OSError, ValueError, RuntimeError, subprocess.TimeoutExpired) as exc:
        print(str(exc), file=sys.stderr)
        sys.exit(1)
