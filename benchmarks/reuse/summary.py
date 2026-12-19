# SPDX-License-Identifier: GPL-3.0-or-later
"""Summarize the checked-in run without rerunning any CAD software.

Only positive stable whole observations are eligible for a minimum. A stable
diagnostic such as a rejected file is still a rejection. Classification of
geometry and behavior is kept separate from the timing index.
"""
from __future__ import annotations

import argparse
from collections import Counter
import csv
import json
import math
from pathlib import Path

ENGINES = ("formo", "sculta", "mr16", "mr19")
STAGES = ("project", "convert", "difference", "checked_kernel", "rebuild", "command", "wire")


def jsonl(path):
    for row in path.read_text("utf8").splitlines():
        if row.strip():
            yield json.loads(row)


def read(path):
    return {r["case"]: r for r in jsonl(path) if "case" in r}


def tsv(dest, headers, rows):
    with dest.open("w", newline="", encoding="utf8") as stream:
        writer = csv.writer(stream, dialect="excel-tab", lineterminator="\n")
        writer.writerow(headers.split())
        for row in rows:
            assert len(row) == len(headers.split())
            writer.writerow([*row[:-1], row[-1] if row[-1] not in ("", None) else "-"])


def fastest(row):
    samples = row["samples"]
    assert len(samples) == 9, row["case"]
    value = row.get("values")
    if isinstance(value, dict) and value.get("rejected"):
        return None, None, 0
    valid = [(v["ns"], i + 1) for i, v in enumerate(samples)
             if v["stable"] and isinstance(v["ns"], int) and v["ns"] > 0]
    return (*min(valid, default=(None, None)), len(valid))


def index(folder, dest):
    table = []
    for path in sorted(folder.rglob("*.jsonl")):
        if "excluded" in path.relative_to(folder).parts or path.name.startswith("probe-"):
            continue
        for r in jsonl(path):
            if "samples" not in r:
                continue
            ns, at, valid = fastest(r)
            rss = r.get("after") or {}
            value = r["values"]
            error = (value.get("error") or value.get("failure") or value.get("rejected")) if isinstance(value, dict) else None
            series = path.relative_to(folder).with_suffix("").as_posix()
            table.append([series, r.get("version"), r["case"], r["calls"], valid, at, ns,
                          rss.get("rss"), rss.get("peak_rss"), error])
    tsv(dest / "series.tsv", "series version case calls stable_positive sample_1_based ns rss_B peak_rss_B explicit_error", table)
    print("Series", len(table), "with exclusions", sum(r[4] != 9 for r in table))


def equal_shape(value, ref):
    return (value and ref and value["geometry_and_attrs"] == ref["geometry_and_attrs"]
            and all(value[k] == ref[k] for k in ("solid", "closed", "faces", "edges", "vertices", "holes"))
            and math.isclose(value["volume"], ref["volume"], rel_tol=1e-12, abs_tol=1e-12))


def model(row, ref):
    """Require every reconstruction, history and wire result to retain the baseline."""
    if "wire_error" in ref:
        return ("rejected_same" if all(row.get(k) == ref[k] for k in ("wire_error", "command_error", "error"))
                else "rejected_different")
    if any(key in row for key in ("error", "wire_error", "command_error")):
        return "unexpected_error"
    if not all(equal_shape(row[k], ref["wire_shape"]) for k in ("shape", "command_shape", "wire_shape")):
        return "geometry_or_attributes"
    if not row["wire_shape"]["solid"] or not row["wire_shape"]["closed"]:
        return "invalid_solid"
    for src in (row.get("source_checked", {}), row.get("source", {})):
        if any(n["approximate"] for n in src.get("nudges", [])):
            return "approximate"
        if src.get("missing_source") or src.get("lineage_mismatch"):
            return "provenance"
    if "roundtrip" in row["wire_shape"]:
        saved = row["wire_shape"]["roundtrip"]
        if not (saved["uid"] and saved["resources"] and saved["sibling"]
                and equal_shape(saved["shape"], row["wire_shape"])):
            return "file_roundtrip"
    return "exact"


def booleans(folder, dest):
    files = sorted((folder / "boolean-v2").glob("*.json"))
    if not files:
        files = sorted((folder / "boolean").glob("*.json"))
    records = {}
    for file in files:
        r = json.loads(file.read_text("utf8"))
        key = r["case"], r["engine"]
        assert len(r["samples"]) == 9 and key not in records, key
        records[key] = r
    assert len(records) == 68
    table = []
    flags = {e: Counter() for e in ENGINES}
    for name, engine in sorted(records):
        r = records[name, engine]
        ref = records[name, "formo"]["warm"]
        reference = ref.get("wire_shape", {})
        statuses = [model(row, ref) for row in [r["warm"], *r["samples"]]]
        status = statuses[0] if len(set(statuses)) == 1 else "unstable"
        flags[engine][status] += 1
        target = r["warm"]
        shape = target.get("wire_shape", {})
        error = target.get("wire_error", target.get("error"))
        delta = abs(shape["volume"] - reference["volume"]) if shape and reference else None
        if reference:
            assert all(equal_shape(ref[k], reference) for k in ("shape", "command_shape"))
        # Retain diagnostic times for non-equivalent results but never assign
        # them a speedup. Each column refers to an independent measurement.
        times = []
        for stage in STAGES:
            whole = [v[stage] for v in r["samples"] if v.get(stage, 0) > 0]
            times.append(min(whole) if len(whole) == 9 else None)
        table.append([name, engine, status, error, statuses.count("exact") - int(statuses[0] == "exact"),
                      sum("wire_error" in row for row in r["samples"]),
                      shape.get("faces"), shape.get("holes"), shape.get("volume"), delta,
                      r["after"]["peak_rss"], *times])
    tsv(dest / "boolean.tsv", "case engine status error exact_samples command_failures faces holes volume_m3 "
        "abs_delta_from_formo_m3 peak_rss_B " + " ".join(k + "_ns" for k in STAGES), table)
    for eng, values in flags.items():
        print(eng, dict(values))


def file_diff(folder, dest):
    legacy = read(folder / "skp-python.jsonl")
    native = read(folder / "openskp.jsonl")
    table = []
    def compare(a, b):
        if "error" in a or "error" in b:
            return f"{a.get('error','ok')} / {b.get('error','ok')}"
        return ", ".join(k for k in sorted(a.keys() | b.keys()) if k != "unread_root" and a.get(k) != b.get(k))
    for key in sorted(legacy):
        if not key.endswith(".read"):
            continue
        base = key.removesuffix(".read")
        a, b = legacy[key]["values"], native[key]["values"]
        w = native.get(base + ".roundtrip", {}).get("values", {})
        fields = compare(a, b)
        change = compare(b, w["readback"]) if "readback" in w else w.get("error", "skipped")
        table.append([base, fields, change, w.get("warnings"), fastest(legacy[key])[0], fastest(native[key])[0]])
    tsv(dest / "skp.tsv", "case read_differences reencode_differences warnings python_read_ns rust_read_ns", table)
    print("SKP", len(table), "read matches", sum(not r[1] for r in table),
          "reencode matches", sum(not r[2] for r in table))

    native = read(folder / "acadrust.jsonl")
    legacy = read(folder / "drawing-python.jsonl")
    external = read(folder / "drawing-verify.jsonl")
    layers = read(folder / "drawing-layers.jsonl")
    table = []
    def common(doc):
        out = dict(doc)
        # ezdxf reports a common entity class for all subtypes.
        model = Counter()
        for k, count in doc.get("model", {}).items():
            model["DIMENSION" if k.startswith("DIMENSION_") else k] += count
        out["model"] = dict(model)
        for k in ("escaped", "unknown", "proxy_graphics"):
            out.pop(k, None)
        return out

    for key in sorted(legacy):
        if not key.endswith(".read"):
            continue
        base = key.removesuffix(".read")
        a = legacy[key]["values"]
        b = native[key]["values"]
        b = b.get("document", b)
        fields = compare(common(a), common(b))
        adjusted = common(b)
        if base in layers and "error" not in b:
            check = layers[base]
            assert check["same_names_after_read"]
            seen = check["rust_dxf"]
            assert a["layers"] == seen["parsed_count"] == check["input_dxf"]["parsed_count"]
            # Permit the one standard layer added by ezdxf only when
            # independently observed in the underlying DXF group codes.
            if (seen["source_count"] == b["layers"] and not seen["source_defpoints"]
                    and seen["parsed_defpoints"] and a["layers"] == b["layers"] + 1):
                adjusted["layers"] += 1
        normalized = compare(common(a), adjusted)
        results = []
        for fmt in ("dxf", "dwg"):
            decoded = native.get(base + ".roundtrip_" + fmt, {}).get("values")
            check = external.get(base + "." + fmt, {}).get("values")
            results.extend([compare(b, decoded.get("document", decoded)) if decoded else "skipped",
                            compare(common(b), common(check)) if check else "skipped"])
        table.append([base, fields, normalized, *results, fastest(legacy[key])[0], fastest(native[key])[0]])
    tsv(dest / "drawing.tsv", "case read_differences after_defpoints dxf_self dxf_independent dwg_self dwg_independent "
        "python_path_ns rust_read_ns", table)
    print("Drawing", len(table), "shared-field matches", sum(not r[1] for r in table),
          "after Defpoints", sum(not r[2] for r in table))


def batch(folder, dest):
    records = read(folder / "batch.jsonl")
    assert len(records) == 40
    table = []
    for name, row in sorted(records.items()):
        case, order, engine = name.split(".")
        data = row["values"]
        ref = records[f"{case}.{order}.formo"]["values"]
        rev = records[f"{case}.{'reverse' if order == 'forward' else 'forward'}.{engine}"]["values"]
        geom = data.get("shape", {})
        src = data.get("source", {})
        digest = geom.get("geometry_and_attrs")
        def matches(other):
            return bool(digest and digest == other.get("shape", {}).get("geometry_and_attrs"))
        table.append([case, order, engine, matches(ref), matches(rev),
                      geom.get("solid"), geom.get("holes"), geom.get("volume"),
                      src.get("lineage_mismatch"), src.get("missing_source"), geom.get("error") or data.get("error"),
                      fastest(row)[0]])
    tsv(dest / "cutters.tsv", "case order engine same_as_formo same_as_reversed solid holes volume_m3 "
        "lineage_mismatch missing_source error ns", table)


def api(folder):
    agents = read(folder / "agent.jsonl")
    scopes = ("stdio", "live", "mcp", "http", "bound")
    for kind in ("walls.1", "walls.8", "walls.32", "inspection", "render", "step", "named", "preview.32", "rollback.32"):
        rows = [agents[f"{s}.{kind}"] for s in scopes]
        assert all(fastest(r)[2] == 9 and r["values"] == rows[0]["values"] for r in rows), kind
        if "32" in kind and not kind.startswith("walls"):
            assert rows[0]["values"]["intact"]
    for key in ("mcp.wasm.wall", "bound.wasm.wall", "cli.cold", "cli.wasm.cold"):
        assert agents[key]["values"] == agents["live.walls.1"]["values"], key
    for key in ("mcp.wasm.named", "bound.wasm.named"):
        assert agents[key]["values"] == agents["live.named"]["values"], key
    checks = read(folder / "occt.jsonl")
    assert len(checks) == 17 and sum(k.startswith("api_") for k in checks) == 7
    for row in checks.values():
        assert row["values"]["valid"] and row["values"]["solids"] == 1, row["case"]
        assert row["relative_error"] <= 1e-7, row["case"]
    print("FORMO cross-entry checks passed")


def shared(folder, dest):
    folder = folder / "shared-1"
    agents = read(folder / "agents.jsonl")
    native = read(folder / "native.jsonl")
    assert len(agents) == 27 and len(native) == 7
    for row in (*agents.values(), *native.values()):
        assert fastest(row)[2] == 9 and "error" not in row["values"]
    for op in ("create", "inspect", "move", "place", "abort"):
        expected = agents[f"stdio.{op}"]["values"]
        for entry in ("live", "http", "mcp", "bound"):
            assert agents[f"{entry}.{op}"]["values"] == expected, (entry, op)
    for entry in ("mcp", "bound"):
        assert agents[f"{entry}.guest"]["values"] == agents["stdio.place"]["values"]
    assert agents["stdio.abort"]["values"] == {"step": 33, "intact": True}
    created = native["shared.create"]["values"]
    assert created == native["shared.encode"]["values"]
    assert created["prototypes"] == 1 and created["placements"] == 5000 and created["faces"] == 770
    assert native["shared.reopen"]["values"] == {"exact": True, "bytes": created["bytes"]}
    print("Shared definitions and placements verified")


def layers(folder, dest):
    verify_routes(folder / "layers-1", ("preview", "create", "edit", "abort", "wall"), "wall",
                  {"step": 4, "intact": True, "code": "missing_layer"})


def turns(folder, dest):
    verify_routes(folder / "turns-1", ("create", "turn", "inspect", "abort", "place"), "place",
                  {"step": 3, "intact": True})


def forks(folder, dest):
    previous = None
    for path in sorted(folder.glob("forks-?")):
        rows = verify_routes(path, ("first", "sibling", "abort", "place"), "place", {"intact": True})
        assert rows["stdio.first"]["values"]["updated"] == 128
        assert rows["stdio.sibling"]["values"]["updated"] == 1
        assert rows["stdio.place"]["values"]["definitions"] == 8
        values = {k: r["values"] for k, r in rows.items()}
        if previous is not None:
            assert values == previous
        previous = values
    assert previous is not None


def verify_routes(folder, operations, reference, failure):
    agents = read(folder / "agents.jsonl")
    assert len(agents) == 5 * len(operations) + 2
    for row in agents.values():
        assert fastest(row)[2] == 9 and "error" not in row["values"]
    for op in operations:
        expected = agents[f"stdio.{op}"]["values"]
        for entry in ("live", "http", "mcp", "bound"):
            assert agents[f"{entry}.{op}"]["values"] == expected, (entry, op)
    for entry in ("mcp", "bound"):
        assert agents[f"{entry}.guest"]["values"] == agents[f"stdio.{reference}"]["values"]
    values = agents["stdio.abort"]["values"]
    if "digest" in values:
        assert len(values["digest"]) == 64
        values = {k: v for k, v in values.items() if k != "digest"}
    assert values == failure
    print(folder.name, "transactions verified")
    return agents


def providers(folder, dest):
    path = folder / "providers-1"
    before, after, both = (read(path / f"{name}.jsonl") for name in ("previous", "single", "pair"))
    assert len(before) == len(after) == 3 and len(both) == 11
    assert before.keys() == after.keys()
    for rows in (before, after, both):
        for item in rows.values():
            assert fastest(item)[2] == 9 and "digest" in item["values"]
        for key in before:
            assert rows[key]["values"] == before["cold.wall"]["values"]
    for op, expected in (("solids", 64), ("gaps", 31)):
        ref = both[f"mcp.{op}.direct"]["values"]
        assert ref["results"] == expected
        for entry in ("mcp", "bound"):
            for path in ("guest", "direct"):
                assert both[f"{entry}.{op}.{path}"]["values"] == ref
    print("Both guests, both hosts and single-plugin control verified")


def profiles(folder, dest):
    path = folder / "profiles-1"
    checks = json.loads((path / "cases-api27.json").read_text(encoding="utf8"))
    assert checks["total"] == sum(checks["counts"].values()) == 2048
    assert not checks["different"] and len(set(checks["results"])) == 1
    first = None
    entries = ("stdio", "mcp", "live", "http", "bound")
    cases = ("courtyard", "grid", "corners512", "abort", "inspect", "step")
    table = []
    for file in ("agents", "published", "sweep", "bounds"):
        agents = read(path / (file + ".jsonl"))
        assert len(agents) == len(entries) * len(cases) + 2
        values = {key: row["values"] for key, row in agents.items()}
        if first is None:
            first = values
        else:
            assert first == values
        for key, row in agents.items():
            ns, trial, stable = fastest(row)
            assert stable == 9 and len(row["values"]["digest"]) == 64
            entry, case = key.split(".")
            assert entry in entries and (case in cases or case == "wasm" and entry in ("mcp", "bound"))
            direct = "inspect" if case == "wasm" else case
            assert values[key] == values[f"stdio.{direct}"]
            table.append([file, key, ns, trial, row["after"]["peak_rss"], row["values"]["digest"]])
        assert values["live.courtyard"]["faces"] == 16 and values["live.grid"]["holes"] == 32
    tsv(dest / "profiles.tsv", "version entry.case ns trial peak_rss_B digest", table)
    upstream = read(path / "core.jsonl")
    versions = [read(path / f"core-{stage}.jsonl") for stage in ("sweep", "bounds")]
    assert len(upstream) == 24 and all(d.keys() == upstream.keys() for d in versions)
    for name, row in upstream.items():
        for staged in versions:
            other = staged[name]
            assert fastest(row)[2] == fastest(other)[2] == 9
            assert row["values"] == other["values"]
        if name.startswith("sculta."):
            v = row["values"]
            assert v["valid"] and v["watertight"] and v["abs_error_m3"] < 1e-7
    print("Profiles, checked diagnostics and both inspection guests verified")


def check_edits(folder, dest, files, cases, plugin_cases, field):
    expected = {f"{entry}.{case}": case
                for entry in ("stdio", "mcp", "live", "http", "bound") for case in cases}
    expected.update({f"{entry}.plugin-{case}": case
                     for entry in ("mcp", "bound") for case in plugin_cases})
    first, table = None, []
    for file in files:
        agents = read(folder / (file + ".jsonl"))
        assert agents.keys() == expected.keys()
        values = {key: row["values"] for key, row in agents.items()}
        if first is None:
            first = values
        assert first == values
        for key, row in agents.items():
            ns, trial, stable = fastest(row)
            direct = expected[key]
            value = values[key]
            assert stable == 9 and len(value["digest"]) == 64
            assert value[field] == cases[direct] and value == values[f"stdio.{direct}"]
            table.append([file, key, ns, trial, row["after"]["peak_rss"], value["digest"]])
    tsv(dest, "version entry.case ns trial peak_rss_B digest", table)


def lift(folder, dest):
    check_edits(folder / "lift-1", dest / "lift.tsv", ("agents", "agents-plans", "agents-borrow"),
                {"slab": 1, "grid": 1, "dense": 1, "many": 32, "abort": 0},
                ("slab", "grid", "dense", "many"), "edits")
    print("Existing profile edits, rollback and both plugin transports verified")


def promote(folder, dest):
    check_edits(folder / "promote-1", dest / "promote.tsv", ("agents",),
                {"shared": 128, "private": 8, "lift": 32, "abort": 0},
                ("shared", "private"), "copies")
    print("Promotion, stable placements, staged splits and rollback verified")


def events(folder, dest):
    check_edits(folder / "events-1", dest / "events.tsv", ("read",),
                {"idle": 0, "latest": 1, "page": 16, "bulk": 1, "all": 20,
                 "refresh": 1, "list": 5001, "gap": 0},
                ("idle", "latest", "page", "bulk", "all"), "count")
    print("Event continuity, plugin pages, gaps and object refreshes verified")


HISTORY_VERSIONS = ("record", "shared", "inverse", "selection")


ORIGIN_VERSIONS = ("projection", "once", "extensions", "axes")


BOUNDS_VERSIONS = ("pages", "pose", "tags")


def bounds(folder, dest):
    check_edits(folder / "bounds-1", dest / "bounds.tsv", BOUNDS_VERSIONS,
                {"point": 1, "floor": 500, "shift": 1, "ambiguous": 0, "inspect": 1, "raise": 500},
                ("inspect", "raise"), "count")
    print("Closed bounds with rotated prototypes, paged floors and edit overlays verified")


OPEN_VERSIONS = ("checked", "borrowed")


def workbench_open(folder, dest):
    path = folder / "workbench-open-1"
    if not path.exists():
        return
    fixtures = {row["fixture"]: row for row in jsonl(path / "fixtures.jsonl")}
    counts = {"wall": 1, "courtyard": 1, "shared-columns": 3, "cylinder": 1,
              "column-grid": 5001, "column-grid-plain": 5001}
    assert fixtures.keys() == counts.keys()
    table = []
    for version in OPEN_VERSIONS:
        data = read(path / (version + ".jsonl"))
        assert len(data) == len(fixtures) * 4
        for name, proof in fixtures.items():
            assert proof["verified"] and proof["previous"] == "unsupported_document" and proof["exit"]
            times = []
            for stage in ("open", "file_query", "cli", "live"):
                series = data[f"{name}.{stage}"]
                assert series["file_sha256"] == proof["sha256"]
                assert series["reference_sha256"] == proof["encoded"]
                ns, _, valid = fastest(series)
                assert series["calls"] == 1 and valid == 9
                times.append(ns)
            query = data[name + ".file_query"]["values"]
            pure = data[name + ".open"]["values"]
            assert pure["exact_reference"] and pure["bytes"] == proof["bytes"]
            assert {key: query[key] for key in pure} == pure
            cli = data[name + ".cli"]["values"]
            assert cli == data[name + ".live"]["values"]
            assert cli["objects"] == query["objects"] == counts[name] and cli["materials"] == query["materials"]
            assert cli["first"] == f"{2:032x}"
            table.append([version, name, proof["bytes"], pure["encoded"], counts[name], *times])
    tsv(dest / "workbench-open.tsv", "version file bytes checked_bytes placements open_ns "
        "file_query_ns cli_ns live_ns", table)
    print("Verified workbench files", len(table))


MIRRORS_VERSIONS = ("whole", "transforms")


def mirrors(folder, dest):
    check_edits(folder / "mirror-1", dest / "mirrors.tsv", MIRRORS_VERSIONS,
                {"single": 128, "explicit": 128, "floor": 500, "all": 5000, "mixed": 500, "abort": 0},
                ("floor", "all"), "count")
    for version in MIRRORS_VERSIONS:
        entries = read(folder / "mirror-1" / f"{version}.jsonl")
        assert entries["stdio.single"]["values"] == entries["stdio.explicit"]["values"]
    print("Mirrored placement history, metadata, permissions, rollback and readback verified")


LAYER_STATE_VERSIONS = ("controls", "flags", "compact", "block")


def layer_state(folder, dest):
    check_edits(folder / "layer-state-1", dest / "layer-state.tsv", LAYER_STATE_VERSIONS,
                {"hide": 1, "select": 1, "lock": 64, "abort": 0},
                ("lock", "abort"), "count")
    print("Checked staged layers, editability filters, rollbacks and guest calls")


PALETTE_VERSIONS = ("separate", "shared", "lazy")


def palette(folder, dest):
    check_edits(folder / "palette-1", dest / "palette.tsv", PALETTE_VERSIONS,
                {"one": 1, "many": 20, "abort": 0},
                ("many", "abort"), "count")
    print("Checked palette changes, unchanged references, late failure and WASM parity")


def file_stages(data, tag, proof, objects, materials, first):
    values, ns = {}, []
    for stage in ("save", "open", "file_query", "cli", "live"):
        series = data[tag + "." + stage]
        assert series["file_sha256"] == proof["sha256"] and series["reference_sha256"] == proof["encoded"]
        t, _, eligible = fastest(series)
        assert eligible == 9 and series["calls"] == 1
        values[stage] = series["values"]
        ns.append(t)
    assert values["open"] == values["save"]
    assert values["save"]["bytes"] == proof["bytes"] and values["save"]["exact_reference"]
    assert values["cli"] == values["live"] == dict(objects=objects, materials=materials, first=first)
    assert values["file_query"] == {**values["save"], "objects": objects, "materials": materials}
    return values["save"]["encoded"], ns


MIXED_FILES_VERSIONS = ("links", "direct")


def mixed_files(folder, dest):
    path = folder / "mixed-files-1"
    if not path.is_dir():
        return
    fixtures = {row["fixture"]: row for row in jsonl(path / "fixtures.jsonl")}
    counts = {"small": 3, "nested": 3, "visible": 3, "many": 501}
    assert counts.keys() == fixtures.keys()
    rows = []
    for label in MIXED_FILES_VERSIONS:
        data = read(path / (label + ".jsonl"))
        assert len(data) == len(fixtures) * 5
        for tag, proof in fixtures.items():
            assert proof["verified"] and proof["previous"] == "unsupported_document" and proof["exit"]
            first = "0100000000000001" if tag == "nested" else "0400000000000001"
            size, ns = file_stages(data, tag, proof, counts[tag], 1, first)
            rows.append([label, tag, proof["bytes"], size, counts[tag], *ns])
    tsv(dest / "mixed-files.tsv", "version file bytes checked_bytes roots save_ns open_ns "
        "file_query_ns cli_ns live_ns", rows)
    print("Verified cross-scope FM files, mesh sharing and queries", len(rows))


PALETTE_FILES_VERSIONS = ("linear", "ordered", "channel")


def palette_files(folder, dest):
    path = folder / "palette-files-1"
    if not path.is_dir():
        return
    fixtures = {row["fixture"]: row for row in jsonl(path / "fixtures.jsonl")}
    counts = {"single": 1, "facade": 20, "catalog": 1000}
    assert counts.keys() == fixtures.keys()
    rows = []
    for label in PALETTE_FILES_VERSIONS:
        data = read(path / (label + ".jsonl"))
        assert len(data) == 15
        for tag, proof in fixtures.items():
            assert proof["verified"] and proof["bytes"] > 2 * 1024**2
            size, ns = file_stages(data, tag, proof, 5001, counts[tag], f"{2:032x}")
            rows.append([label, tag, proof["bytes"], size, counts[tag], *ns])
    tsv(dest / "palette-files.tsv", "version file bytes checked_bytes materials save_ns open_ns "
        "file_query_ns cli_ns live_ns", rows)
    print("Verified palette FM files and all checked placements", len(rows))


PREVIEWS_VERSIONS = ("first", "reserved")


def previews(folder, dest):
    check_edits(folder / "previews-1", dest / "previews.tsv", PREVIEWS_VERSIONS,
                {"pair": 2, "iso": 64, "top": 64, "abort": 0},
                ("iso", "abort"), "count")
    print("Checked seven paths for selection images, IDs and count mismatches")


CLEARANCES_VERSIONS = ("scan", "bounds", "repeated", "rows", "cost")


def clearances(folder, dest):
    check_edits(folder / "clearances-1", dest / "clearances.tsv", CLEARANCES_VERSIONS,
                {"pair": 1, "grid": 112, "tail": 112, "none": 0, "all": 2016, "abort": 0},
                ("grid", "all", "abort"), "hits")
    path = folder / "clearances-1"
    for tag, calls in (("repeated", 65), ("rows", 1)):
        small, large = jsonl(path / f"calls-{tag}.jsonl")
        assert small["groups"] == 65 and large["groups"] == 129
        assert small["calls"]["object"] == calls and small["calls"]["_row"] == 65 + calls
        assert large["calls"]["object"] == 65 and large["calls"]["candidates"] == 1
        assert small["calls"]["surface"] == large["calls"]["surface"] == 1
        assert small["digest"] == read(path / f"{tag}.jsonl")["live.grid"]["values"]["digest"]
        if tag == "repeated":
            before = large
        else:
            assert before == large
    print("Batched gap checks, ordered pages, scalar geometry, budgets and read-only guests verified")


LINEWORK_VERSIONS = ("checked", "ordered", "compact")


def linework(folder, dest):
    check_edits(folder / "linework-1", dest / "linework.tsv", LINEWORK_VERSIONS,
                {"single": 1, "grid": 256, "dense": 4095, "abort": 0},
                ("grid",), "edges")
    print("Ordered free edges, station grids, history and rollback verified")


EDGE_PAGES_VERSIONS = ("rows", "borrow", "names")


def edge_pages(folder, dest):
    check_edits(folder / "edge-pages-1", dest / "edge-pages.tsv", EDGE_PAGES_VERSIONS,
                {"box": 12, "tail": 100, "pages": 1000, "path": 50, "abort": 0},
                ("tail", "path"), "edges")
    print("Directed endpoint pages, mirrored ordinals, curve roles and bounds verified")


FILL_PROFILES_VERSIONS = ("cycle", "indices")


def fill_profiles(folder, dest):
    check_edits(folder / "fill-1", dest / "fill.tsv", FILL_PROFILES_VERSIONS,
                {"slab": 1, "grid": 1, "dense": 1, "many": 32, "abort": 0},
                ("slab", "grid", "dense", "many"), "edits")
    print("Profile creation from existing wire cycles, holes, atomic extrusion and history verified")


BUNDLES_VERSIONS = ("catalog", "checked")


def bundles(folder, dest):
    check_edits(folder / "bundles-1", dest / "bundles.tsv", BUNDLES_VERSIONS,
                {"inspect": 96, "import": 96, "skip": 96, "export": 96, "abort": 0},
                ("inspect", "import", "export"), "resources")
    print("Bundle metadata, dependency closure, installation, skip and transaction rollback verified")


RAYS_VERSIONS = ("linear", "tree", "blocks", "scratch")


def rays(folder, dest):
    check_edits(folder / "rays-1", dest / "rays.tsv", RAYS_VERSIONS,
                {"single": 1, "dense": 256, "hole": 4, "array": 64, "abort": 0},
                ("dense", "hole", "array", "abort"), "rays")
    print("Ray queries, face ordinals, clipped holes, shared instances and invalid directions verified")



def native_save(folder, dest):
    path = folder / "native-save-1"
    if not path.is_dir():
        return
    rows = []
    earlier = {}
    for version in ("staged", "streamed", "blocks"):
        data = read(path / f"{version}.jsonl")
        assert len(data) == 4
        for name, count in [("plugin_wall", 1), ("column_grid", 5001)]:
            call, total = [data[f"{name}.{key}"] for key in ("save", "start_apply_save")]
            proof = call["values"]
            assert proof == total["values"] == earlier.setdefault(name, proof)
            assert proof["objects"] == count and proof["reopened"] and proof["definitions"] == 1
            assert len(proof["digest"]) == 64 and 0 < proof["bytes"] <= 64 * 1024 ** 2
            for a, b in zip(call["samples"], total["samples"], strict=True):
                assert 0 < a["ns"] < b["ns"] and a["host"] == b["host"]
                assert len(a["file_sha256"]) == 64 and a["file_sha256"] == b["file_sha256"]
        reject, = read(path / f"limit-{version}.jsonl").values()
        assert reject["values"] == {"error": "limit", "objects": 192, "segments": 2048, "published": False}
        for series in [*data.values(), reject]:
            ns, idx, valid = fastest(series)
            assert valid == 9 and series["calls"] == 1 and series["version"] == version
            trial = series["samples"][idx-1]
            proof = series["values"]
            rows.append([version, series["case"], proof["objects"], proof.get("bytes", 0),
                         idx, ns, (trial.get("before") or {}).get("peak_rss"),
                         (trial.get("host") or {}).get("peak_rss"), proof.get("error")])
    tsv(dest / "native-save.tsv", "version case objects bytes sample ns before_peak_B host_peak_B error", rows)
    print("Verified native saves and size rejections", len(rows))


def axis_step(folder, dest):
    records = read(folder / "axis-step" / "readback.jsonl")
    targets = {f"{axis}_{angle}_{sign}_{mode}"
               for axis, angle in (("x", 0), ("x", 90), ("x", 180), ("x", 270),
                                   ("y", 90), ("y", -90))
               for sign in (1, -1) for mode in ("analytic_cylinder", "planar")}
    assert records.keys() == targets | {"panel", "opposite"}
    output = []
    for key, row in records.items():
        ns, trial, valid = fastest(row)
        result = row["values"]
        assert valid == 9 and result["valid"] and result["solids"] == 1
        assert len(row["sha256"]) == 64 and row["bytes"] > 0
        surfaces = {"GeomAbs_Plane": 10}
        if key.endswith("_analytic_cylinder"):
            surfaces = {"GeomAbs_Plane": 2, "GeomAbs_Cylinder": 1}
        elif key.endswith("_planar"):
            surfaces = {"GeomAbs_Plane": 98}
        assert result["surfaces"] == surfaces
        assert 0 <= result["center_error_mm"] < 1e-5 and 0 <= result["bounds_error_mm"] < 1e-5
        assert 0 <= result["volume_relative_error"] < 1e-7
        output.append([key, row["reader"], ns, trial, row["bytes"], result["center_error_mm"],
                       result["bounds_error_mm"], result["volume_relative_error"], row["sha256"]])
    tsv(dest / "axis-step.tsv",
        "case reader ns trial bytes center_error_mm bounds_error_mm volume_relative_error sha256", output)
    print("OCCT solids, surfaces, centers, bounds and volumes verified")


AXES_VERSIONS = ("frame", "shared")


def axes(folder, dest):
    check_edits(folder / "axes-1", dest / "axes.tsv", AXES_VERSIONS,
                {"single": 128, "explicit": 128, "floor": 500, "all": 5000, "mixed": 500, "abort": 0},
                ("floor", "all"), "count")
    axis_step(folder, dest)
    for version in AXES_VERSIONS:
        data = read(folder / "axes-1" / f"{version}.jsonl")
        assert data["stdio.single"]["values"] == data["stdio.explicit"]["values"]
    print("Three-axis rotation and shared placement edits verified")


HEIGHTS_VERSIONS = ("checked", "shape", "adjacency", "reference")


def heights(folder, dest):
    check_edits(folder / "height-1", dest / "heights.tsv", HEIGHTS_VERSIONS,
                {"slab": 1, "grid": 1, "dense": 1, "many": 32, "boxes": 64, "columns": 8, "abort": 0},
                ("slab", "grid", "dense", "many", "boxes", "columns"), "edits")
    print("Verified independent height edits, repeated inspections, rollback and replay")


SNAPS_VERSIONS = ("direct", "tree", "region")


def snaps(folder, dest):
    check_edits(folder / "snap-1", dest / "snaps.tsv", SNAPS_VERSIONS,
                {"single": 1, "dense": 256, "hole": 5, "wires": 64, "array": 64, "abort": 0},
                ("dense", "hole", "wires", "array", "abort"), "probes")
    print("Verified world graph snaps across all direct and plugin entry points")


TAKEOFF_VERSIONS = ("prior", "rows", "faces", "ordered")


def takeoff(folder, dest):
    base, table = None, []
    counts = {"slab": 1, "boxes": 901, "columns": 101, "wires": 65}
    for version in TAKEOFF_VERSIONS:
        rows = read(folder / "takeoff-1" / (version + ".jsonl"))
        assert rows.keys() == {entry+"."+case for entry in ("live", "http", "bound") for case in counts}
        values = {k: row["values"] for k, row in rows.items()}
        if base is None:
            base = values
        assert values == base
        for key, row in rows.items():
            entry, case = key.split(".")
            metrics = values[key]
            assert metrics["placements"] == counts[case]
            assert metrics["digest"] == values["live."+case]["digest"]
            if entry == "bound":
                assert metrics["full"] == metrics["digest"]
            else:
                assert metrics["full"] == values["live."+case]["full"]
            ns, trial, valid = fastest(row)
            assert valid == 9 and len(row["samples"]) == 9
            table.append([version, key, ns, trial, row["after"]["peak_rss"],
                          metrics["digest"], metrics["full"]])
    tsv(dest / "takeoff.tsv", "version entry.case ns trial peak_rss_B public_digest full_digest", table)
    print("Verified ordered model quantities, public MCP projection and complete reports")


TOTALS_VERSIONS = ("direct", "pages")


def totals(folder, dest):
    check_edits(folder / "totals-1", dest / "totals.tsv", TOTALS_VERSIONS,
                {"single": 1, "walls": 64, "mixed": 4, "columns": 5000, "abort": 0},
                ("single", "walls", "mixed", "columns", "abort"), "placements")
    print("Object summaries, open geometry, count limits and guest parity verified")


DEFINITIONS_VERSIONS = ("staged", "members")


def definitions(folder, dest):
    check_edits(folder / "definition-1", dest / "definitions.tsv", DEFINITIONS_VERSIONS,
                {"single": 1, "slabs": 64, "columns": 5001, "abort": 0},
                ("single", "slabs", "columns"), "edits")
    print("Complete definition changes, rollback, history and guest results verified")


OBJECT_FLAGS_VERSIONS = ("flags", "delta", "fields", "borrow")


def object_flags(folder, dest):
    check_edits(folder / "object-state-1", dest / "object-state.tsv", OBJECT_FLAGS_VERSIONS,
                {"single": 1, "explicit": 128, "floor": 500, "lock": 5000, "unlock": 5000, "abort": 0},
                ("single", "explicit", "floor", "lock", "unlock"), "count")
    print("Object flags, filtered scope, history and guest checks verified")


HIERARCHY_VERSIONS = ("nodes", "packed")


def hierarchy(folder, dest):
    inputs = [next(iter(jsonl(folder / "hierarchy-1" / (label + ".jsonl")))) for label in HIERARCHY_VERSIONS]
    assert inputs[0]["file_bytes"] > 0 and len(inputs[0]["sha256"]) == 64
    assert all(item == inputs[0] for item in inputs)
    check_edits(folder / "hierarchy-1", dest / "hierarchy.tsv", HIERARCHY_VERSIONS,
                {"tower": 50, "single": 1, "level": 100, "report": 1000, "leaf": 0, "abort": 0},
                ("tower", "single", "level", "leaf"), "count")
    print("Nested placements, paths and world frames verified")


ASSEMBLY_MOVES_VERSIONS = ("group", "mesh", "keys")


def assembly_moves(folder, dest):
    assets = [[item for item in jsonl(folder / "assembly-move-1" / (label + ".jsonl")) if "columns" in item]
              for label in ASSEMBLY_MOVES_VERSIONS]
    assert [row["columns"] for row in assets[0]] == [6, 5000] and all(items == assets[0] for items in assets)
    check_edits(folder / "assembly-move-1", dest / "assembly-move.tsv", ASSEMBLY_MOVES_VERSIONS,
                {"small-turn": 6, "turn": 5000, "mirror": 5000, "move": 5000, "recipe": 5000, "measure": 5000, "abort": 0},
                ("small-turn", "turn", "mirror"), "count")
    print("Assembly movement and nested measurements verified")


ASSEMBLY_CREATE_VERSIONS = ("tree", "series", "borrowed")


def assembly_create(folder, dest):
    check_edits(folder / "assembly-create-1", dest / "assembly-create.tsv", ASSEMBLY_CREATE_VERSIONS,
                {"small": 6, "create": 5000, "abort": 0},
                ("small", "create"), "count")
    print("Construction of nested assemblies verified")


MEMBER_PATHS_VERSIONS = ("path", "index", "root", "validated")


def member_paths(folder, dest):
    inputs = [next(iter(jsonl(folder / "member-path-1" / (label + ".jsonl")))) for label in MEMBER_PATHS_VERSIONS]
    assert inputs[0]["file_bytes"] > 0 and len(inputs[0]["sha256"]) == len(inputs[0]["members"]) == 64
    assert all(item == inputs[0] for item in inputs)
    check_edits(folder / "member-path-1", dest / "member-path.tsv", MEMBER_PATHS_VERSIONS,
                {"leaf": 1, "batch": 32, "totals": 100, "edge": 12, "floor": 100, "abort": 0},
                ("leaf", "batch", "totals", "edge"), "count")
    print("Nested member paths verified")


ASSEMBLY_TOTALS_VERSIONS = ("tree", "source", "tuple")


def assembly_totals(folder, dest):
    for label in ASSEMBLY_TOTALS_VERSIONS:
        rows = list(jsonl(folder / "assembly-totals-1" / (label + ".jsonl")))
        assert rows[0] == next(iter(jsonl(folder / "member-path-1" / "path.jsonl")))
        operations = {item["case"]: item["values"] for item in rows if "case" in item}
        assert operations["stdio.explicit"] == operations["stdio.floor"]
    check_edits(folder / "assembly-totals-1", dest / "assembly-totals.tsv", ASSEMBLY_TOTALS_VERSIONS,
                {"explicit": 100, "floor": 100, "tower": 5000, "abort": 0},
                ("explicit", "floor", "tower"), "count")
    print("Whole building inspection, explicit and implicit floor totals verified")


ASSEMBLY_PREVIEW_VERSIONS = ("views", "pair")


def assembly_preview(folder, dest):
    for label, reads in (("views", 10102), ("pair", 5051)):
        root = folder / "assembly-preview-1"
        assert next(jsonl(root / (label + ".jsonl"))) == next(jsonl(folder / "assembly-totals-1/tree.jsonl"))
        rows = read(root / (label + ".jsonl"))
        pair, changed = jsonl(root / f"walk-{label}.jsonl")
        assert pair == {"steps": 2, "reads": reads, "image": rows["live.tower"]["values"]["image"]}
        assert changed["steps"] == 3 and changed["reads"] == 15153 and changed["image"] != pair["image"]
        assert changed == list(jsonl(root / "walk-views.jsonl"))[1]
    check_edits(folder / "assembly-preview-1", dest / "assembly-preview.tsv", ASSEMBLY_PREVIEW_VERSIONS,
                {"floor": 100, "tower": 5000, "pair": 5000, "abort": 0},
                ("floor", "tower"), "count")
    print("Assembly previews matched by ordered IDs, PNG and world geometry")


DATA_VERSIONS = ("json", "owned", "snapshot")


def assembly_menu(folder, dest):
    """Match the actual trees, effects and history on either side of menu adoption."""
    path = folder / "assembly-menu-1"
    cases = {"small.move": 6, "small.turn": 6, "large.move": 5000, "large.turn": 5000}
    rows = []
    for version in ("prior", "checked"):
        source = path / f"{version}.jsonl"
        metadata = [r for r in jsonl(source) if "case" not in r]
        data = read(source)
        assert [r["columns"] for r in metadata] == [6, 5000] and data.keys() == cases.keys()
        assert all(len(r["sha256"]) == len(r["path_ids"]) == 64 for r in metadata)
        if version == "prior":
            files = metadata
            baseline = data
        assert files == metadata
        for case, count in cases.items():
            row = data[case]
            assert row["calls"] == 1 and row["values"]["count"] == count
            assert row["values"] == baseline[case]["values"] and len(row["values"]["digest"]) == 64
            ns, at, valid = fastest(row)
            assert valid == 9
            rows.append([version, case, version == "checked", at, ns, row["after"]["peak_rss"]])
    tsv(dest / "assembly-menu.tsv", "version case events_checked sample_1_based ns peak_rss_B", rows)
    print("Assembly menu transforms, matched files and history", len(rows))


DISCOVERY_VERSIONS = ("initial", "schema", "owned", "registry")


def discovery(folder, dest):
    """Review tools/list and timed multi-request workflows without combining stage minima."""
    path = folder / "discovery-1"
    rows = []
    for version in DISCOVERY_VERSIONS:
        source = path / (version + ".jsonl")
        data = read(source)
        peaks = {r["series"]: r["after"]["peak_rss"] for r in jsonl(source) if "process" in r}
        assert len(peaks) == 4 and len(data) == 11
        if version == "initial":
            baseline = data
        assert data.keys() == baseline.keys()
        for group, count in (("bare", 1), ("plugins", 30)):
            full = data[group + ".full.list"]["values"]
            parts = ["list", "step"] + (["plugin"] if count > 1 else [])
            compact = [data[group + ".compact." + part]["values"] for part in parts]
            intent = data[group + ".compact.intent"]["values"]
            assert intent["calls"] == len(parts)
            for key in ("request_bytes", "response_bytes"):
                assert intent[key] == sum(part[key] for part in compact)
            assert intent["response_bytes"] < full["response_bytes"]
            for case, row in data.items():
                if not case.startswith(group + "."):
                    continue
                values = row["values"]
                assert values == baseline[case]["values"] and values["tools"] == count
                assert values["steps"] == 57 and values["full"] == full["full"]
                assert row["calls"] == 1 and len(values["digest"]) == 64
                ns, at, valid = fastest(row)
                assert valid == 9
                rows.append([version, case, values["calls"], values["request_bytes"], values["response_bytes"],
                             at, ns, peaks[case.rsplit(".", 1)[0]]])
    tsv(dest / "discovery.tsv", "version case rpcs request_B response_B sample_1_based ns mcp_session_peak_B", rows)
    print("MCP discovery, 57 operations with and without three plugins", len(rows))


def components(folder, dest):
    path = folder / "sdk-components-1"
    rows = []
    primary = "mcp.bound.8.5000.all.plugin"
    baseline = None
    shapes = {}
    for label in ("checked", "shared", "members", "pairs"):
        entries = read(path / f"{label}.jsonl")
        memory = {(v["process"], v["series"]): v["after"]["peak_rss"]
                  for v in jsonl(path / f"{label}.jsonl") if "process" in v}
        assert len(entries) == 48 and len(memory) == 9
        for size, count in ((8, 3), (32, 64), (8, 5000)):
            for mode in ("one", "first", "all", "wrong_count"):
                for host in ("native", "bound"):
                    for endpoint in ("command", "plugin"):
                        key = f"mcp.{host}.{size}.{count}.{mode}.{endpoint}"
                        row = entries[key]
                        assert row["version"] == label and row["calls"] == 1
                        assert (row["faces"], row["flips"], row["placements"]) == (size**2, size**2//2, count)
                        shape = (row["source"], row["input_bytes"], row["values"])
                        assert shapes.setdefault((size, count, mode), shape) == shape
                        v = row["values"]
                        if mode == "wrong_count":
                            assert v == {"error": "count_mismatch", "digest": row["source"]}
                        else:
                            assert v["updated"] == (1 if mode == "one" else count)
                            assert v["graphs"] == (1 if mode == "all" else 2)
                            assert v["matches"] == min(size**2//2, 256)
                        ns, at, valid = fastest(row)
                        assert valid == 9 and at
                        status, saved = "-", "-"
                        if key == primary:
                            if baseline is not None:
                                status, gain = latest_decision(baseline, ns, ns <= baseline)
                                saved = round(gain, 4)
                            baseline = min(ns, baseline or ns)
                        series = key.rsplit(".", 2)[0]
                        rows.append([label, key, count, row["faces"], at, ns, memory["mcp", series],
                                     memory.get(("workbench", series), "-"), v.get("error", "-"), status, saved])
    tsv(dest / "sdk-components.tsv",
        "version case placements faces sample_1_based ns mcp_series_peak_B workbench_series_peak_B error primary round_pct",
        rows)
    print("Scoped edits, private forks, definition counts, guest results and rollback verified")


def records(folder, dest):
    check_edits(folder / "document-data-1", dest / "document-data.tsv", DATA_VERSIONS,
                {"place": 128, "read": 128, "large": 60627, "abort": 0},
                ("place", "read", "abort"), "count")
    if (folder / "sdk-records-1").is_dir():
        check_edits(folder / "sdk-records-1", dest / "sdk-records.tsv", ("checked",),
                    {"upgrade": 128, "place": 128, "read": 128, "large": 60627, "abort": 0},
                    ("upgrade", "place", "read", "abort"), "count")
    print("Plugin data, instance placements, restored schedules and both plugin transports verified")


EDIT_VERSIONS = ("ordered", "slots", "transfer", "rows")


def edits(folder, dest):
    path = folder / "edits-1"
    check_edits(path, dest / "edits.tsv", EDIT_VERSIONS,
                {"single": 128, "explicit": 128, "floor": 500, "all": 5000, "mixed": 500, "abort": 0},
                ("floor", "all"), "count")
    for v in EDIT_VERSIONS:
        entries = read(path / f"{v}.jsonl")
        assert entries["stdio.single"]["values"] == entries["stdio.explicit"]["values"]
    print("Ordered targets, counted edits, plugin results, late rollback and ID order verified")


def origins(folder, dest):
    check_edits(folder / "origins-1", dest / "origins.tsv", ORIGIN_VERSIONS,
                {"point": 1, "floor": 500, "shift": 1, "ambiguous": 0, "inspect": 1},
                ("inspect",), "count")
    print("World origins, inclusive floors, re-query, ambiguity and WASM inspection verified")


def history(folder, dest):
    check_edits(folder / "history-1", dest / "history.tsv", HISTORY_VERSIONS,
                {"one": 1, "array": 5000, "resources": 128}, (), "refs")
    print("Matched history replies, original IDs, resources and event cursors verified")


PLACEMENT_VERSIONS = ("agents", "publish1", "publish2")


def placements(folder, dest):
    path = folder / "placements-1"
    files = [prefix + file for file in PLACEMENT_VERSIONS for prefix in ("", "replay-")]
    check_edits(path, dest / "placements.tsv", files,
                {"individual": 128, "compact": 128, "grid": 5000, "explicit": 5000, "abort": 0},
                ("compact", "grid"), "copies")
    # The 128- and 5000-item pairs are distinct request and response shapes.
    # Check final ordered state, without comparing their protocol costs as an optimization.
    for file in files:
        data = read(path / (file + ".jsonl"))
        for left, right in [("individual", "compact"), ("grid", "explicit")]:
            assert data[f"stdio.{left}"]["values"] == data[f"stdio.{right}"]["values"]
    expected = {f"{kind}.{stage}" for kind in ("grid", "explicit")
                for stage in ("decode", "encode", "typed", "command")}
    reference = None
    for file in PLACEMENT_VERSIONS[1:]:
        data = read(path / ("native-" + file + ".jsonl"))
        assert data.keys() == expected
        assert all(fastest(row)[2] == 9 and row["calls"] == 1 for row in data.values())
        values = {k: v["values"] for k, v in data.items()}
        assert all(values[key] == values["grid.command"] for key in expected if key.endswith((".command", ".typed")))
        assert values["grid.command"]["prototypes"] == 1 and values["grid.command"]["faces"] == 770
        assert values["grid.encode"] == values["explicit.encode"]
        if reference is None:
            reference = values
        assert values == reference
    cases = json.loads((path / "api37.json").read_text("utf8"))
    assert len(cases) == 23
    for case in cases:
        n = case["n"]
        allowed = 8192 if "grid" in case else 512
        assert case["ok"] == (n <= allowed)
        if not case["ok"]:
            assert case["error"]["code"] in ("limit", "plugin_budget")
    print("Ordered placements, compact responses, undo, rollback and plugin limits verified")


def menus(folder, dest):
    """The earlier menu did not emit events. Compare the common effects separately."""
    rows = []
    for path, size, versions in [
        ("layer-menu-1", 9, ("prior", "shared")),
        ("group-menu-1", 9, ("prior", "shared", "resources", "rows")),
        ("paint-menu-1", 3, ("prior", "shared", "layers")),
        ("move-menu-1", 3, ("prior", "shared", "rows")),
        ("rotate-menu-1", 3, ("prior", "shared", "columns")),
        ("tilt-menu-1", 6, ("prior", "shared")),
        ("flags-menu-1", 12, ("prior", "shared", "access")),
    ]:
        source = folder / path
        if not source.exists():
            continue
        baseline = read(source / "prior.jsonl")
        assert len(baseline) == size
        if path == "tilt-menu-1":
            proof, = jsonl(source / "check-shared.jsonl")
            assert proof == {"seed": 4061145, "x": {
                "exact_transaction": 137, "general_transform": 247}, "y": {
                "exact_transaction": 136, "general_transform": 248}}
        if path == "rotate-menu-1":
            for tag in versions[1:]:
                proof, = jsonl(source / f"check-{tag}.jsonl")
                assert proof == {"seed": 4061145, "turns": {
                    "exact_transaction": 134, "general_transform": 250}}
        for version in versions:
            if path == "flags-menu-1":
                proof = list(jsonl(source / f"check-{version}.jsonl"))
                assert proof == [{"action": op, "model": version != "prior", "capture": int(version == "prior"),
                                  "edges": 5000, "targets": 32} for op in ("hide", "show", "lock", "unlock")]
            observed = read(source / f"{version}.jsonl")
            assert baseline.keys() == observed.keys()
            for key, row in sorted(observed.items()):
                assert row["journal"] is (version != "prior") and row["version"] == version
                assert row["calls"] == 1 and row["values"] == baseline[key]["values"]
                assert row["values"]["undo"] and row["values"]["redo"]
                ns, at, valid = fastest(row)
                assert valid == 9
                rows.append([path, version, key, row["journal"], at, ns, row["after"]["peak_rss"]])
    assert rows
    tsv(dest / "menus.tsv", "source version case events_checked sample_1_based ns peak_rss_B", rows)
    print("Menu effects, history and per-version event coverage", len(rows))


def matched_replays(path, version, size):
    """Two complete, equally sized series. Keep the fastest observed whole row."""
    a, b = (read(path / f"{prefix}{version}.jsonl") for prefix in ("", "replay-"))
    assert len(a) == size and a.keys() == b.keys()
    for key, row in a.items():
        assert row["values"] == b[key]["values"] and row["calls"] == b[key]["calls"]
        assert fastest(row)[2] == fastest(b[key])[2] == 9
    return {key: dict(min((row, b[key]), key=lambda r: fastest(r)[0]), version=version)
            for key, row in a.items()}


def contour_runs(path):
    reports = {}
    rejections = None
    for label in ("prior", "walk"):
        for prefix in ("", "replay-"):
            lines = list(jsonl(path / (prefix + label + ".jsonl")))
            failures = [r for r in lines if "rejected" in r]
            assert len(lines) == 53 and len(failures) == 5
            assert {r["rejected"] for r in failures} == {
                "touch", "identical", "non_manifold", "free_edge", "open_input"}
            if rejections is not None:
                assert failures == rejections
            rejections = failures
        rows = matched_replays(path, label, 48)
        reports[label] = {k: dict(r, version="contour-" + label) for k, r in rows.items()}
    return reports


def contours(folder, dest):
    path = folder / "contours-1"
    if not path.exists():
        return
    runs = contour_runs(path)
    stages = ("fuse", "rebuild", "command", "wire")
    table = []
    for case in sorted({key.split(".")[0] for key in runs["prior"]}):
        keys = [case + "." + stage for stage in stages]
        for k in keys:
            assert runs["prior"][k]["values"] == runs["walk"][k]["values"]
        regions, shape, command, wire = (runs["walk"][k]["values"] for k in keys)
        assert len(shape["order"]) == len(regions["order"]) == 64
        assert command == wire == {k: v for k, v in shape.items() if k != "order"}
        assert shape["solid"] and shape["closed"]
        times = [fastest(runs[version][k])[0] for k in keys for version in runs]
        table.append([case, regions["regions"], shape["faces"], shape["holes"],
                      *times, regions["order"], shape["order"], shape["geometry_and_attrs"]])
    assert len(table) == 12
    cols = " ".join(f"{stage}_{version}_ns" for stage in stages for version in runs)
    tsv(dest / "contours.tsv", "case regions faces holes " + cols +
        " ordered_loops ordered_mesh geometry_and_attrs", table)


def latest_decision(before, candidate, accepted):
    """Apply AGENTS.md to one primary whole observation pair, before rounding."""
    if before <= 0 or candidate <= 0:
        raise ValueError("Repeat the invalid series before counting a round.")
    if not accepted:
        return "rejected_stop", 0.
    if candidate > before:
        raise ValueError("A slower primary observation cannot replace the baseline.")
    saved = 100 * (before - candidate)
    return ("accepted_stop" if saved < 15 * before else "accepted"), saved / before


def optimization(folder, dest):
    """Verify the raw evidence and compute a matched comparison for each round."""
    rows = []

    def compare(a, b, primary):
        # Release decisions are determined by the whole matched workload,
        # including time until editable, not by a single internal stage.
        decisions = {
            "fm1": "accepted",
            "fm2": "accepted_stop",
            "live1": "pilot_not_deployed",
            "large1": "accepted",
            "large2": "accepted",
            "large3": "rejected_stop",
            "lookup1": "pilot_not_deployed",
            "lookupS": "accepted",
            "lookup2": "accepted",
            "lookup3": "rejected_stop",
            "native1": "pilot_not_deployed",
            "nativeS": "accepted",
            "report1": "accepted",
            "report2": "accepted_stop",
            "rpc1": "accepted",
            "rpc2": "accepted_stop",
            "graph1": "accepted",
            "graph2": "accepted_stop",
            "registry": "accepted_stop",
            "api25": "accepted",
            "api27": "accepted",
            "api28": "accepted_stop",
            "plans": "accepted",
            "borrow": "rejected_stop",
            "menu1": "accepted",
            "menu2": "accepted_stop",
            "publish1": "accepted",
            "publish2": "accepted_stop",
            "history-shared": "accepted",
            "history-inverse": "accepted",
            "history-selection": "accepted_stop",
            "origin-once": "accepted",
            "origin-extensions": "accepted",
            "origin-axes": "rejected_stop",
            "edits-slots": "accepted",
            "edits-transfer": "accepted",
            "edits-rows": "accepted_stop",
            "bounds-pose": "accepted",
            "bounds-tags": "accepted_stop",
            "open-borrowed": "accepted_stop",
            "mirror-transforms": "accepted_stop",
            "state-flags": "accepted",
            "state-compact": "accepted",
            "state-block": "rejected_stop",
            "palette-shared": "accepted",
            "palette-lazy": "accepted_stop",
            "fm-paints-ordered": "accepted",
            "fm-paints-channel": "rejected_stop",
            "mixed-direct": "accepted_stop",
            "contour-walk": "accepted_stop",
            "preview-reserved": "accepted_stop",
            "gap-bounds": "accepted",
            "gap-repeated": "accepted",
            "gap-rows": "accepted",
            "gap-cost": "accepted_stop",
            "wire-ordered": "accepted",
            "wire-compact": "accepted_stop",
            "edges-borrow": "accepted",
            "edges-names": "accepted_stop",
            "fill-indices": "rejected_stop",
            "bundles-checked": "accepted_stop",
            "rays-tree": "accepted",
            "rays-blocks": "accepted",
            "rays-scratch": "accepted_stop",
            "axes-shared": "accepted_stop",
            "save-streamed": "accepted",
            "save-blocks": "rejected_stop",
            "heights-shape": "accepted",
            "heights-adjacency": "accepted",
            "heights-reference": "accepted_stop",
            "snaps-tree": "accepted",
            "snaps-region": "accepted_stop",
            "takeoff-rows": "accepted",
            "takeoff-faces": "accepted",
            "takeoff-ordered": "accepted_stop",
            "totals-pages": "accepted_stop",
            "definitions-members": "accepted_stop",
            "object-flags-delta": "accepted",
            "object-flags-fields": "accepted",
            "object-flags-borrow": "accepted_stop",
            "nested-packed": "accepted_stop",
            "assembly-mesh": "accepted",
            "assembly-keys": "accepted_stop",
            "build-series": "accepted",
            "build-borrowed": "accepted_stop",
            "member-index": "accepted",
            "member-root": "accepted",
            "member-validated": "accepted_stop",
            "sumtree-source": "accepted",
            "sumtree-tuple": "accepted_stop",
            "tree-menu-checked": "accepted_stop",
            "discovery-schema": "accepted",
            "discovery-owned": "accepted",
            "discovery-registry": "rejected_stop",
            "preview-tree-pair": "accepted_stop",
            "tool-events": "accepted",
            "tool-sparse": "accepted_stop",
            "transfer-postcard": "accepted",
            "transfer-hashed": "accepted_stop",
            "loader-recipe": "accepted",
            "loader-plain": "accepted_stop",
            "ifc-ids-native": "accepted",
            "ifc-ids-encoder": "rejected_stop",
            "records-owned": "accepted",
            "records-snapshot": "accepted_stop",
            "menu-layer-resources": "accepted",
            "menu-layer-rows": "accepted_stop",
            "menu-many-resources": "accepted",
            "menu-many-rows": "accepted_stop",
            "paint-menu-layers": "accepted_stop",
            "move-menu-rows": "accepted_stop",
            "flags-menu-access": "accepted_stop",
            "rotate-menu-columns": "rejected_stop",
        }
        decision = decisions[b[primary]["version"]]
        assert a.keys() == b.keys() and primary in a
        for key in sorted(a):
            baseline, candidate = a[key], b[key]
            assert baseline["values"] == candidate["values"], key
            assert baseline["calls"] == candidate["calls"], key
            ns0, _, valid0 = fastest(baseline)
            ns1, _, valid1 = fastest(candidate)
            assert valid0 == valid1 == 9, (key, valid0, valid1)
            accepted_savings = "-"
            if key == primary and decision != "pilot_not_deployed":
                verdict, savings = latest_decision(ns0, ns1, decision.startswith("accepted"))
                assert verdict == decision, (key, candidate["version"], verdict, decision)
                accepted_savings = f"{savings:.3f}"
            rows.append([baseline["version"], candidate["version"], key, int(key == primary),
                         ns0, ns1, f"{100*(ns0-ns1)/ns0:.3f}",
                         (baseline.get("after") or {}).get("peak_rss"), (candidate.get("after") or {}).get("peak_rss"),
                         decision, accepted_savings])
            if key == primary:
                print(key, *rows[-1][:2], ns0, ns1, rows[-1][6])

    if (path := folder / "native-save-1").exists():
        matched = []
        for label in ("staged", "streamed", "blocks"):
            data = read(path / f"{label}.jsonl")
            assert len(data) == 4
            matched.append({k: dict(v, version=f"save-{label}") for k, v in data.items()})
        for old, new in zip(matched, matched[1:]):
            compare(old, new, "column_grid.save")
    for file in sorted(folder.glob("check-fm*-fm*.jsonl")):
        _, v0, v1 = file.stem.split("-")
        data = list(jsonl(file))
        versions = {}
        for v in (v0, v1):
            records = [r for r in data if r["version"] == v]
            proof = {r["fixture"]: {k: value for k, value in r.items() if k != "version"}
                     for r in records if "fixture" in r}
            timed = {r["case"]: r for r in records if "case" in r}
            assert len(records) == 12 and len(proof) == len(timed) == 6, file
            for f, fixture in proof.items():
                assert fixture["bytes"] == timed["save." + f]["values"]["bytes"]
            versions[v] = proof, timed
        assert versions[v0][0] == versions[v1][0]
        compare(versions[v0][1], versions[v1][1], "save.regular")

    live = sorted(folder.glob("live[0-9].jsonl"))
    for before, after in zip(live, live[1:]):
        a, b = read(before), read(after)
        assert len(a) == len(b) == 21
        compare(a, b, "cylinder768.apply")
    for sub in sorted(folder.iterdir()):
        if not sub.is_dir() or not sub.name.startswith("large"):
            continue
        old, new = ("live0", "large1") if sub.name == "large-scope" else sub.name.split("-")
        a, b = read(sub / f"{old}.jsonl"), read(sub / f"{new}.jsonl")
        assert len(a) == len(b) == 21
        compare(a, b, "cylinder768.apply")
    for name, old, new in (("0-1", "0", "1"), ("scope", "0", "S"), ("S-2", "S", "2"), ("2-3", "2", "3")):
        sub = folder / f"lookup-{name}"
        if not sub.exists():
            continue
        a, b = (read(sub / f"lookup{v}.jsonl") for v in (old, new))
        assert len(a) == len(b) == 21
        compare(a, b, "5000.name")
        if old == "0":
            native = []
            for v in (old, new):
                data = read(sub / f"native-lookup{v}.jsonl")
                assert len(data) == 7
                native.append({k: dict(r, version=f"native{v}") for k, r in data.items()})
            compare(*native, "shared.find")
        if name != "0-1":
            for v, timed in ((old, a), (new, b)):
                counts = read(sub / f"profile-lookup{v}.jsonl")
                assert len(counts) == 5
                assert all(r["values"] == timed[k]["values"] for k, r in counts.items())
    for sub in sorted(folder.glob("report?-report?")):
        a, b = sub.name.split("-")
        left, right = read(sub / f"{a}.jsonl"), read(sub / f"{b}.jsonl")
        assert len(left) == len(right) == 10
        compare(left, right, "rooms-26")
        for version, timed in ((a, left), (b, right)):
            profile = read(sub / f"profile-{version}.jsonl")
            assert profile.keys() == timed.keys()
            for case, item in profile.items():
                assert item["values"] == timed[case]["values"]
                assert item["calls"]["model_fingerprint"] == 1
                if case == "rooms-26":
                    assert item["calls"]["_measure_shell"] == (1352 if version == "report0" else 676)
                    assert item["calls"]["bounds"] == (0 if version == "report2" else 676)
    if (sub := folder / "ifc-ids-1").exists():
        previous = None
        for version in ("prior", "native", "encoder"):
            timed = {k: dict(row, version="ifc-ids-" + version)
                     for k, row in read(sub / f"{version}.jsonl").items()}
            profile = read(sub / f"{version}.profile.jsonl")
            assert len(timed) == 12 and len(profile) == 4
            for case, item in profile.items():
                assert item["values"] == timed["snapshot." + case]["values"]
                n = item["values"]["items"]
                if case.startswith(("rooms-", "placed-")):
                    calls = item["calls"]
                    assert calls["object_key"] == calls["object_identity"] == n * 2
                    assert calls["stable_guid"] == n * (2 if version == "prior" else 1)
            if previous:
                compare(previous, timed, "write.rooms-26")
            previous = timed
    for sub in sorted(folder.glob("transport-?")):
        version = int(sub.name.split("-")[-1])
        left = "python" if version == 1 else "previous"
        direct = read(sub / "agents.jsonl")
        assert len(direct) == 15

        def arm(label, name):
            return {case.split(".", 1)[1]: dict(r, version=name) for case, r in direct.items()
                    if case.startswith(label + ".")}

        before = arm(left, "bound_python" if version == 1 else f"rpc{version-1}")
        after = arm("native", f"rpc{version}")
        assert len(before) == len(after) == 6
        for key, item in arm("http", "http").items():
            assert after[key]["values"] == item["values"] and fastest(item)[2] == 9
        compare(before, after, "corner")
        if version != 1:
            continue
        # A distinct reversed run instruments server work. Read all segments
        # from the same trial as the fastest whole request, never stage minima.
        diagnostic = read(sub / "trace.jsonl")
        assert diagnostic.keys() == direct.keys()
        segments = iter(jsonl(sub / "segments.jsonl"))
        rows_by_call = []
        for key, timed in diagnostic.items():
            assert timed["values"] == direct[key]["values"]
            ns, at, valid = fastest(timed)
            assert valid == 9
            if key.split(".", 1)[1] not in {"corner", "layers", "walls80"}:
                continue
            series = [next(segments) for _ in range(10)]  # warmup, then nine calls
            for times in series:
                assert all(isinstance(v, int) and v > 0 for v in times.values())
                assert times["server_ns"] >= sum(times[k] for k in ("body_ns", "execute_ns", "send_ns"))
            m = series[at]
            rows_by_call.append([key, at, ns, m["server_ns"], m["body_ns"], m["execute_ns"], m["send_ns"]])
        assert next(segments, None) is None and len(rows_by_call) == 9
        tsv(dest / "transport.tsv", "case sample_1_based ns server_ns body_ns execute_ns send_ns", rows_by_call)
    for sub in sorted(folder.glob("graph?-graph?")):
        a, b = sub.name.split("-")
        left, right = read(sub / f"{a}.jsonl"), read(sub / f"{b}.jsonl")
        assert len(left) == len(right) == 9
        compare(left, right, "cylinder96.sibling")
    if (path := folder / "providers-1").exists():
        def versioned(source, version):
            return {name: dict(item, version=version) for name, item in read(path / source).items()}
        compare(versioned("previous.jsonl", "standalone"), versioned("single.jsonl", "registry"), "mcp.wall")
    if (path := folder / "slabs-1").exists():
        def matched(label):
            a, b = (read(path / f"{prefix}{label}.jsonl") for prefix in ("", "replay-"))
            assert len(a) == 24 and a.keys() == b.keys()
            for name, row in a.items():
                assert row["values"] == b[name]["values"] and row["version"] == b[name]["version"]
                assert fastest(row)[2] == fastest(b[name])[2] == 9
            # Each matched pair has two runs of nine in opposite order.
            # Keep the row containing the fastest valid whole observation.
            return {key: min((a[key], b[key]), key=lambda row: fastest(row)[0]) for key in a}
        compare(matched("current"), matched("indexed"), "slab512.apply")
        compare(matched("indexed"), matched("sweep"), "slab512.apply")
        compare(matched("sweep"), matched("bounds"), "slab512.apply")
    if (path := folder / "lift-1").exists():
        eager, plans, borrow = (read(path / f"{v}.jsonl") for v in ("eager", "plans", "borrow"))
        assert len(eager) == len(plans) == len(borrow) == 15
        compare(eager, plans, "many.apply")
        compare(plans, borrow, "many.apply")
    if (path := folder / "promote-1").exists():
        old, shared, typed = (read(path / f"menu{version}.jsonl") for version in range(3))
        assert len(old) == len(shared) == len(typed) == 4
        compare(old, shared, "mixed")
        compare(shared, typed, "mixed")
    if (path := folder / "placements-1").exists():
        versions = [matched_replays(path, v, 29) for v in PLACEMENT_VERSIONS]
        for old, new in zip(versions, versions[1:]):
            compare(old, new, "live.grid")
    for sub, prefix, files, case in [
        ("history-1", "history-", HISTORY_VERSIONS, "live.array"),
        ("origins-1", "origin-", ORIGIN_VERSIONS, "live.shift"),
        ("edits-1", "edits-", EDIT_VERSIONS, "live.all"),
        ("bounds-1", "bounds-", BOUNDS_VERSIONS, "live.shift"),
        ("workbench-open-1", "open-", OPEN_VERSIONS, "column-grid.file_query"),
        ("mirror-1", "mirror-", MIRRORS_VERSIONS, "live.all"),
        ("layer-state-1", "state-", LAYER_STATE_VERSIONS, "live.select"),
        ("palette-1", "palette-", PALETTE_VERSIONS, "live.many"),
        ("palette-files-1", "fm-paints-", PALETTE_FILES_VERSIONS, "catalog.save"),
        ("mixed-files-1", "mixed-", MIXED_FILES_VERSIONS, "many.save"),
        ("paint-menu-1", "paint-menu-", ("shared", "layers"), "array.paint"),
        ("flags-menu-1", "flags-menu-", ("shared", "access"), "array.hide"),
        ("move-menu-1", "move-menu-", ("shared", "rows"), "array.move"),
        ("rotate-menu-1", "rotate-menu-", ("shared", "columns"), "array.rotate"),
        ("previews-1", "preview-", PREVIEWS_VERSIONS, "live.iso"),
        ("clearances-1", "gap-", CLEARANCES_VERSIONS, "live.grid"),
        ("linework-1", "wire-", LINEWORK_VERSIONS, "live.grid"),
        ("edge-pages-1", "edges-", EDGE_PAGES_VERSIONS, "live.tail"),
        ("fill-1", "fill-", FILL_PROFILES_VERSIONS, "live.many"),
        ("bundles-1", "bundles-", BUNDLES_VERSIONS, "live.import"),
        ("rays-1", "rays-", RAYS_VERSIONS, "live.dense"),
        ("axes-1", "axes-", AXES_VERSIONS, "live.all"),
        ("height-1", "heights-", HEIGHTS_VERSIONS, "live.columns"),
        ("snap-1", "snaps-", SNAPS_VERSIONS, "live.dense"),
        ("takeoff-1", "takeoff-", TAKEOFF_VERSIONS, "live.columns"),
        ("totals-1", "totals-", TOTALS_VERSIONS, "live.columns"),
        ("definition-1", "definitions-", DEFINITIONS_VERSIONS, "live.columns"),
        ("object-state-1", "object-flags-", OBJECT_FLAGS_VERSIONS, "live.lock"),
        ("hierarchy-1", "nested-", HIERARCHY_VERSIONS, "live.level"),
        ("assembly-move-1", "assembly-", ASSEMBLY_MOVES_VERSIONS, "live.turn"),
        ("assembly-create-1", "build-", ASSEMBLY_CREATE_VERSIONS, "live.create"),
        ("member-path-1", "member-", MEMBER_PATHS_VERSIONS, "live.batch"),
        ("assembly-totals-1", "sumtree-", ASSEMBLY_TOTALS_VERSIONS, "live.tower"),
        ("assembly-menu-1", "tree-menu-", ("prior", "checked"), "large.move"),
        ("discovery-1", "discovery-", DISCOVERY_VERSIONS, "plugins.compact.intent"),
        ("sdk-tool-1", "tool-", ("full", "events", "sparse"), "tool.complete"),
        ("sdk-transfer-3", "transfer-", ("json", "postcard", "hashed"), "inspect.768"),
        ("sdk-loader-1", "loader-", ("all", "recipe", "plain"), "mcp.first"),
        ("assembly-preview-1", "preview-tree-", ASSEMBLY_PREVIEW_VERSIONS, "live.pair"),
        ("document-data-1", "records-", DATA_VERSIONS, "live.large"),
    ]:
        if not (path := folder / sub).exists():
            continue
        versions = [{name: dict(row, version=prefix + version)
                     for name, row in read(path / f"{version}.jsonl").items()} for version in files]
        for old, new in zip(versions, versions[1:]):
            compare(old, new, case)
    if (path := folder / "contours-1").exists():
        runs = contour_runs(path)
        compare(runs["prior"], runs["walk"], "dense_768.command")
    if (path := folder / "group-menu-1").exists():
        for op in ("layer", "many"):
            versions = [
                {key: dict(row, version=f"menu-{op}-{label}")
                 for key, row in read(path / f"{label}.jsonl").items() if key.endswith("." + op)}
                for label in ("shared", "resources", "rows")
            ]
            for old, new in zip(versions, versions[1:]):
                assert len(old) == 3 and all(row["journal"] for row in (*old.values(), *new.values()))
                compare(old, new, f"array.{op}")
    assert rows, "Missing optimization data"
    tsv(dest / "optimization.tsv", "baseline candidate case primary before_ns after_ns "
        "observed_delta_pct baseline_peak_rss_B candidate_peak_rss_B decision accepted_primary_savings_pct", rows)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("folder", type=Path)
    p.add_argument("--dest", type=Path)
    p.add_argument("--only", nargs="+", choices=["index", "booleans", "file_diff", "batch", "api", "optimization", "shared", "layers", "turns", "forks", "providers", "profiles", "lift", "promote", "placements", "events", "history", "origins", "edits", "menus", "bounds", "mirrors", "workbench_open", "layer_state", "palette", "palette_files", "mixed_files", "previews", "components", "records", "clearances", "linework", "edge_pages", "fill_profiles", "bundles", "rays", "axes", "native_save", "heights", "snaps", "takeoff", "totals", "definitions", "object_flags", "hierarchy", "assembly_moves", "assembly_create", "member_paths", "assembly_totals", "assembly_menu", "discovery", "assembly_preview", "contours"])
    args = p.parse_args()
    folder = args.folder
    dest = args.dest or folder
    dest.mkdir(exist_ok=True, parents=True)
    for f in (index, booleans, file_diff, batch, api, optimization, shared, layers, turns, forks, providers, profiles, lift, promote, placements, events, history, origins, edits, menus, bounds, mirrors, workbench_open, layer_state, palette, palette_files, mixed_files, previews, components, records, clearances, linework, edge_pages, fill_profiles, bundles, rays, axes, native_save, heights, snaps, takeoff, totals, definitions, object_flags, hierarchy, assembly_moves, assembly_create, member_paths, assembly_totals, assembly_menu, discovery, assembly_preview, contours):
        if not args.only or f.__name__ in args.only:
            if f is api:
                api(folder)
            else:
                f(folder, dest)


if __name__ == "__main__":
    main()
