# SPDX-License-Identifier: GPL-3.0-or-later
"""Run with the project Python and the required compiled formo_core."""
import argparse
import hashlib
from importlib import metadata
import json
import os
from pathlib import Path
import shutil
import sys

from samples import sample

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

# Parser contract regressions from tests/test_skp_*.py and upstream binary fixtures.
UPSTREAM = """
create_reference/nested create_reference/components create_reference/groups_only
create_reference/edge_flags create_reference/dimension_vectors create_reference/textures
nesting_2017 nesting_2021 instance_scale_term_v6 instance_scale_term_2021
annotation_layers_legacy annotation_layers_vff text_labels_2018 text_labels_2027
classic_face_text_anchors_2017 vff_face_text_anchors_2025
classic_scenes_2018 scene_without_camera_2021 sdk_saved_tag_line_styles_2019
sdk_scene_hidden_back_uv_2017 sdk_scene_hidden_back_uv_2021
sdk_colorized_textures_2018 sdk_colorized_textures_2021
sdk_saved_leaderless_text_edges_2020 zero_material_custom_layer_v18
coedge_orientation_regression
""".split()


def make_formo(path, count):
    from core.group import Group
    from core.layers import Layer, assign_layer
    from core.mesh import Mesh
    from core.scene import Scene
    from formats.skp_out import save_skp
    from PySide6.QtGui import QMatrix4x4, QVector3D as V
    scene = Scene()
    scene.layers.append(Layer("结构"))
    scene.mesh.add_edge(V(0, 0, 0), V(0, 0, 3))
    proto = Mesh()
    face = proto.add_face([V(0, 0, 0), V(3, 0, 0), V(3, 1, 0), V(0, 1, 0)])
    assign_layer(face, "结构")
    for i in range(count):
        g = Group(proto)
        g.name = f"柱 {i + 1}"
        m = QMatrix4x4()
        m.translate(5 * (i % 64), 2 * (i // 64), 0.0)
        if i % 2:
            m.scale(-1.0, 1.0, 1.0)
        g.xform = m
        scene.groups.append(g)
    scene.version += 1
    save_skp(scene, path)


def prepare(lab):
    d = lab / "fixtures" / "skp"
    d.mkdir(parents=True, exist_ok=True)
    paths = [lab / "src/openskp/packages/rust/tests/fixtures" / (n + ".skp") for n in UPSTREAM]
    test = d / "formo_export.skp"
    shutil.copyfile(ROOT / "tests/data/test_export.skp", test)
    paths.append(test)
    for n in (3, 4096):
        path = d / f"formo_mirror_{n}.skp"
        if not path.exists():
            make_formo(path, n)
        paths.append(path)
    partial = d / "truncated.skp"
    partial.write_bytes(test.read_bytes()[:128])
    paths.append(partial)
    cases = {}
    for p in paths:
        cases[p.stem] = {"path": p.relative_to(lab).as_posix(), "size": p.stat().st_size,
                         "sha256": hashlib.sha256(p.read_bytes()).hexdigest()}
    (d.parent / "skp.json").write_text(json.dumps(cases, indent=2) + "\n", encoding="utf8")
    print(len(cases), "files", sum(c["size"] for c in cases.values()), "bytes")


def summary(m):
    defs = [m.root, *m.definitions.values()]
    faces = [f for d in defs for f in d.faces.values()]
    holders = [i for d in defs for i in d.instances]
    mats = [m for m in m.materials if m.texture]
    use = [{edge for f in d.faces.values() for ring in f.loops for edge, _ in ring} for d in defs]
    def mirrored(i):
        x = i.matrix
        s = x[12] if len(x) > 12 and x[12] else 1.
        return s * (x[0]*(x[4]*x[8]-x[5]*x[7])-x[1]*(x[3]*x[8]-x[5]*x[6])+x[2]*(x[3]*x[7]-x[4]*x[6])) < 0
    def span(items):
        return [[round(min(v), 8),round(max(v),8)] for v in zip(*items)]
    return dict(definitions=len(defs)-1, groups=sum(bool(d.is_group) for d in defs[1:]),
                vertices=sum(len(d.vertices) for d in defs), faces=len(faces),
                local_inches=span((v.x,v.y,v.z) for d in defs for v in d.vertices.values()),
                origin_inches=span(tuple(n * (i.matrix[12] if len(i.matrix)>12 and i.matrix[12] else 1.)
                                         for n in i.matrix[9:12]) for i in holders),
                edges=sum(len(d.edges) for d in defs),
                loose=sum(sum(k not in used for k in d.edges) for d,used in zip(defs,use)),
                holes=sum(max(0,len(f.loops)-1) for f in faces),
                instances=len(holders), mirrored=sum(mirrored(i) for i in holders),
                hidden_instances=sum(i.hidden for i in holders),
                texts=sum(len(d.texts) for d in defs), dimensions=len(m.dimensions),
                owned_dimensions=sum(len(d.dimensions) for d in defs),
                tags=sorted(l.name for l in m.layers), hidden_tags=sum(l.hidden for l in m.layers),
                face_tags=sorted(set(f.layer or "" for f in faces)),
                materials=len(m.materials), textures=len(mats),
                texture_bytes=sum(len(mat.texture.data or b"") for mat in mats),
                pages=[p.name for p in m.pages], units=m.units,
                painted=sum(f.material_id is not None for f in faces),
                back_painted=sum(f.back_material_id is not None for f in faces),
                uv=sum(f.uv_transform is not None or f.uv_transform_back is not None for f in faces),
                soft=sum(e.soft for d in defs for e in d.edges.values()))


def bench(lab, selected, generated):
    import openskp
    from core.scene import Scene
    from formats import skp, skp_openskp as bridge, openskp_compat as compat
    compat.apply()
    cases = json.loads((lab / "fixtures/skp.json").read_text(encoding="utf8"))
    if generated:
        cases = {}
        for edition in ("classic", "vff"):
            for n in (3, 4096):
                path = lab / "results/skp" / f"new_{edition}_{n}.skp"
                cases[path.stem] = {"path": path.relative_to(lab).as_posix(),
                                    "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}
    for name, spec in cases.items():
        if selected and name not in selected:
            continue
        path = lab / spec["path"]
        assert hashlib.sha256(path.read_bytes()).hexdigest() == spec["sha256"]
        def parse(_):
            compat.reset_group_definitions()
            return bridge._parse_raw(openskp, compat, path)
        sample(name + ".read", parse, summary, package=metadata.version("openskp"),
               file_sha256=spec["sha256"])
        if name == "truncated":
            continue
        def load(_):
            scene = Scene()
            skp.load_skp(scene, path)
            return scene
        def counts(s):
            return dict(groups=len(s.groups), root_faces=len(s.mesh.faces), root_edges=len(s.mesh.edges),
                        layers=len(s.layers), prototypes=len({id(g.mesh) for g in s.groups}))
        sample(name + ".formo_load", load, counts)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("lab", type=Path)
    p.add_argument("action", choices=["prepare", "run", "generated"])
    p.add_argument("names", nargs="*")
    a = p.parse_args()
    lab = a.lab.resolve()
    os.environ["INGETRAZO_TEXTURE_CACHE"] = str(lab / "scratch" / "textures")
    if a.action == "prepare":
        prepare(lab)
    else:
        bench(lab, a.names, a.action == "generated")


if __name__ == "__main__":
    main()
