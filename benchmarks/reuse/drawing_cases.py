# SPDX-License-Identifier: GPL-3.0-or-later
"""FORMO satellite, ezdxf and full import against pinned CAD files."""
from __future__ import annotations

import argparse
from collections import Counter
from hashlib import sha256
import json
import os
from pathlib import Path
import sys
import tempfile

import ezdxf
from ezdxf.lldxf.encoding import decode_dxf_unicode

from samples import sample

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
UPSTREAM = """
r2004_short_header_trailer.dwg
fixtures/dynamic-blocks/lookup.dwg
fixtures/associative/dimassoc-perpendicular.dwg
fixtures/issue177/annotative_2018.dwg
fixtures/legacy_escapes/ac1015_ansi_936_cif.dwg
fixtures/legacy_escapes/ac1015_ansi_936_mif.dwg
fixtures/proxy_r13_r14/oda_r13.dwg
fixtures/proxy_r13_r14/oda_r14.dwg
fixtures/viewport-status-flags/viewport-status-flags.dwg
fixtures/r12/cad-created/native-geometry.dxf
fixtures/viewports/reference-angle-units.dxf
issue260/escaped_ac1015.dxf
""".split()


def make_drawing(path, version):
    doc = ezdxf.new(version, setup=True)
    doc.units = 4  # mm
    doc.layers.add("结构", color=5)
    attrs = {"layer": "结构"}
    m = doc.modelspace()
    wall = doc.blocks.new("WallA")
    wall.add_lwpolyline([(0, 0), (4000, 0), (4000, 200), (0, 200)], close=True, dxfattribs=attrs)
    hatch = wall.add_hatch(color=1)
    hatch.paths.add_polyline_path([(0, 0), (4000, 0), (4000, 200), (0, 200)], is_closed=True)
    floor = doc.blocks.new("Floor1")
    floor.add_blockref("WallA", (0, 0))
    floor.add_blockref("WallA", (4000, 3600), dxfattribs={"xscale": -1.0})
    for i in range(4):
        m.add_blockref("Floor1", (6000*i, 0), dxfattribs={"rotation": 90 if i==3 else 0})
    m.add_line((0, 0), (4000, 0), dxfattribs=attrs)
    m.add_circle((2000, 1200), radius=450)
    m.add_text("方墨 测试 甲", height=220, dxfattribs=attrs).set_placement((0, 600))
    m.add_mtext("二层 平面", dxfattribs={"char_height": 200, "insert": (350, 2000)})
    m.add_linear_dim(base=(0, -660), p1=(0, 0), p2=(4000, 0), dimstyle="EZDXF").render()
    paper = doc.layouts.new("图纸 A")
    paper.add_line((0, 0), (210, 0))
    doc.saveas(path)


def setup(lab):
    from formats import dwg_bridge
    folder = lab / "fixtures/drawings"
    folder.mkdir(parents=True, exist_ok=True)
    sources = [lab / "src/acadrust/tests" / name for name in UPSTREAM]
    for name, version in (("cn_layout", "R2018"), ("cn_legacy", "R2000")):
        file = folder / (name + ".dxf")
        if not file.exists():
            make_drawing(file, version)
        sources.append(file)
    # Use a drawing with known geometry for the satellite round trip.
    source = folder / "cn_legacy.dxf"
    out = folder / "libre_legacy.dwg"
    if not out.exists():
        exe = dwg_bridge._find_tool("dxf2dwg")
        dwg_bridge._run([str(exe), "-y", "-o", str(out), str(source)], out)
    sources.append(out)
    bad = folder / "short_header.dwg"
    bad.write_bytes(out.read_bytes()[:48])
    sources.append(bad)
    manifest = {f.stem: {"path": f.relative_to(lab).as_posix(), "size": f.stat().st_size,
                         "sha256": sha256(f.read_bytes()).hexdigest()} for f in sources}
    (lab / "fixtures/drawings.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf8")
    print(len(sources), "files ·", sum(f.stat().st_size for f in sources), "bytes")


def metrics(doc):
    def decoded(e):
        if e.dxftype() == "MTEXT":
            return e.plain_text()
        return e.dxf.text

    m = doc.modelspace()
    inserts = [e for b in doc.blocks for e in b if e.dxftype() == "INSERT"]
    raw_texts = [decoded(e) for e in m if e.dxftype() in ("TEXT", "MTEXT")]
    texts = [decode_dxf_unicode(t) for t in raw_texts]
    return dict(units=doc.units, layers=len(doc.layers), cn_layer=any(decode_dxf_unicode(l.dxf.name)=="结构" for l in doc.layers),
                escaped=sum(x!=y for x,y in zip(raw_texts,texts)),
                layouts=sorted(map(decode_dxf_unicode, doc.layouts.names())), model=dict(Counter(e.dxftype() for e in m)),
                inserts=len(inserts), mirrored=sum(e.dxf.xscale * e.dxf.yscale * e.dxf.zscale < 0 for e in inserts),
                nested=sum(e.dxftype()=="INSERT" for e in doc.blocks.get("Floor1", [])),
                hatches=sum(e.dxftype()=="HATCH" for b in doc.blocks for e in b),
                cn_texts=sum(any("\u4e00"<=c<="\u9fff" for c in t) for t in texts),
                exact_texts=sum(t in ("方墨 测试 甲","二层 平面") for t in texts),
                model_texts=len(texts),
                lengths=sorted(round(e.dxf.end.distance(e.dxf.start), 6) for e in m if e.dxftype()=="LINE")[:6],
                radii=sorted(round(e.dxf.radius, 6) for e in m if e.dxftype()=="CIRCLE")[:6])


def run(lab, names, verify_only=False):
    from formats import dwg_bridge, dxf_in
    from core.scene import Scene
    sources = json.loads((lab / "fixtures/drawings.json").read_text(encoding="utf8"))
    for name, info in sorted(sources.items(), key=lambda kv: kv[1]["size"]):
        if names and name not in names:
            continue
        p = lab / info["path"]
        assert sha256(p.read_bytes()).hexdigest() == info["sha256"]
        is_dwg = p.suffix == ".dwg"
        if verify_only:
            for suffix in ("dxf","dwg"):
                path = lab / "results/acad" / f"{name}.{suffix}"
                if not path.is_file():
                    continue
                try:
                    f = path if suffix=="dxf" else dwg_bridge.dwg_to_dxf(path)
                    result = metrics(ezdxf.readfile(f))
                except Exception as e:
                    result = {"error":type(e).__name__}
                print(json.dumps({"case":name+"."+suffix,"values":result}, ensure_ascii=False),flush=True)
            continue

        def source():
            return dwg_bridge.dwg_to_dxf(p) if is_dwg else p

        def load(_):
            return dxf_in.load_dxf(Scene(), source(), scale=1., name=name)

        if is_dwg:
            sample(name+".convert", lambda _:source(), lambda f:{"bytes": f.stat().st_size})
        sample(name+".read",lambda _:ezdxf.readfile(source()),metrics)
        if name == "short_header":
            continue
        try:
            converted = source()
        except Exception:
            converted = None
        if converted and is_dwg:
            sample(name+".dxf_only",lambda _:ezdxf.readfile(converted),metrics)
        sample(name+".formo_load",load,lambda d:{k:d[k] for k in ("entities","edges","faces","groups","points","skipped")})


def layer_audit(lab):
    """Separate stored LAYER records from those supplied by the importer."""
    from formats import dwg_bridge
    from ezdxf.lldxf.tagger import ascii_tags_loader

    def inspect(path):
        doc = ezdxf.readfile(path)
        # Only standard ASCII identifiers are compared before text decoding.
        raw = []
        layer = False
        with path.open("rt", encoding="latin-1") as stream:
            for tag in ascii_tags_loader(stream):
                if tag.code == 0:
                    layer = tag.value.strip().upper() == "LAYER"
                elif layer and tag.code == 2:
                    raw.append(tag.value.strip().casefold())
                    layer = False
        names = sorted(decode_dxf_unicode(x.dxf.name).casefold() for x in doc.layers)
        return {"source_count": len(raw), "source_defpoints": "defpoints" in raw,
                "parsed_count": len(names), "parsed_defpoints": "defpoints" in names,
                "layer_digest": sha256(json.dumps(names, ensure_ascii=False).encode()).hexdigest()}

    sources = json.loads((lab / "fixtures/drawings.json").read_text("utf8"))
    for name, info in sorted(sources.items()):
        if name == "short_header":
            continue
        path = lab / info["path"]
        assert sha256(path.read_bytes()).hexdigest() == info["sha256"]
        a = inspect(dwg_bridge.dwg_to_dxf(path) if path.suffix == ".dwg" else path)
        b = inspect(lab / "results/acad" / (name + ".dxf"))
        print(json.dumps({"case": name, "input_dxf": a, "rust_dxf": b,
                          "same_names_after_read": a["layer_digest"] == b["layer_digest"]}))


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("lab",type=Path)
    parser.add_argument("action",choices=["prepare","run","verify","layers"])
    parser.add_argument("names",nargs="*")
    a=parser.parse_args()
    lab=a.lab.resolve()
    tools=lab / "tools/libredwg-0.15"
    os.environ["PATH"]=str(tools)+os.pathsep+os.environ["PATH"]
    tempfile.tempdir=str(lab / "scratch")
    from formats import dwg_bridge
    assert dwg_bridge.find_dwg2dxf().resolve().parent == tools.resolve()
    if a.action=="prepare":
        setup(lab)
    elif a.action=="layers":
        layer_audit(lab)
    else:
        run(lab,a.names,a.action=="verify")


if __name__=="__main__":
    main()
