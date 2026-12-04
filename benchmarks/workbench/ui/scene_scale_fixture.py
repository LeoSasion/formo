"""Generate reproducible, project-readable IGZ fixtures for the scene scale benchmark."""

import argparse
from hashlib import file_digest
import json
from math import ceil, isqrt
from pathlib import Path


CASES = ("small", "large", "shared", "multilevel")
ENCODER = json.JSONEncoder(separators=(",", ":"), allow_nan=False)


def tile(x, y, z, span=0.8):
    points = [[x, y, z], [x + span, y, z],
              [x + span, y + span, z], [x, y + span, z]]
    return {
        "edges": [{"a": points[i], "b": points[(i + 1) % 4]} for i in range(4)],
        "faces": [{"vertices": points}],
    }


def grid_position(index, width, spacing):
    return (index % width) * spacing, (index // width) * spacing


def identity_at(x, y, z):
    return [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, y, z, 1]


def entity(index, name, **properties):
    return {"uid": f"{index + 1:032x}", "name": f"{name} {index + 1}", **properties}


def placement(index, name, x, y, z, **properties):
    return entity(index, name, proto=0, component=True, xform=identity_at(x, y, z),
                  **properties)


def partition(count, parts):
    for index in range(parts):
        yield count * index // parts, count * (index + 1) // parts


def generate_groups(case, count):
    if case in ("small", "shared"):
        width = isqrt(count - 1) + 1
        for i in range(count):
            x, y = grid_position(i, width, 1.2)
            if case == "small":
                yield entity(i, "Tile", **tile(x, y, 0))
            else:
                yield placement(i, "Component", x, y, 0)
    elif case == "large":
        parts = min(8, count)
        width = isqrt(ceil(count / parts) - 1) + 1
        for i, (start, stop) in enumerate(partition(count, parts)):
            faces, edges = [], []
            for j in range(stop - start):
                x, y = grid_position(j, width, 1.2)
                patch = tile(x + i * (width * 1.2 + 1.0), y, 0)
                faces.extend(patch["faces"])
                edges.extend(patch["edges"])
            yield entity(i, "Large mesh", faces=faces, edges=edges)
    else:
        floors = min(10, count)
        width = isqrt(ceil(count / floors) - 1) + 1
        for floor, (start, stop) in enumerate(partition(count, floors)):
            children = []
            for j in range(start, stop):
                x, y = grid_position(j - start, width, 1.2)
                children.append(placement(j, "Floor panel", x, y, 3.2 * floor))
            yield entity(count + floor, "Storey", faces=[], edges=[], children=children,
                         layer=f"Storey {floor + 1}")


def fixture_description(case, count):
    if case not in CASES or not 1 <= count <= 100_000:
        raise ValueError("Case must be supported and count must be in 1..100000.")
    roots = min(8, count) if case == "large" else min(10, count) if case == "multilevel" else count
    prototypes = int(case in ("shared", "multilevel"))
    return {
        "case": case,
        "scale": count,
        "root_objects": roots,
        "logical_objects": count + roots if case == "multilevel" else roots,
        "nested_placements": count if case == "multilevel" else 0,
        "prototypes": prototypes,
        "levels": roots if case == "multilevel" else 1,
        "expected_triangles": count * 2,
        "expected_edges": count * 4,
    }


def write_fixture(case, count, path):
    """Stream the top-level groups so the Python generator's peak is bounded by one group."""
    metadata = fixture_description(case, count)
    layers = [{"name": f"Storey {i + 1}", "visible": True} for i in range(metadata["levels"])]
    scene = {"edges": [], "faces": [], "ifc_namespace": "432c51cb47ef4fac9b72f7f55b3fa3a5"}
    if metadata["prototypes"]:
        scene["protos"] = [tile(0, 0, 0)]
    if case == "multilevel":
        scene["layers"] = [{"name": "Default", "visible": True}, *layers]
    with path.open("x", encoding="ascii", newline="\n") as out:
        out.write('{"igz_format":1,"scene":')
        out.write(ENCODER.encode(scene)[:-1])
        out.write(',"groups":[')
        for i, group in enumerate(generate_groups(case, count)):
            if i:
                out.write(",")
            out.writelines(ENCODER.iterencode(group))
        out.write(']}}\n')
    with path.open("rb") as result:
        metadata["sha256"] = file_digest(result, "sha256").hexdigest()
    metadata["bytes"] = path.stat().st_size
    return metadata


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--case", choices=CASES, required=True)
    parser.add_argument("--count", type=int, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    try:
        metadata = write_fixture(args.case, args.count, args.output)
    except ValueError as error:
        parser.error(str(error))
    print(json.dumps(metadata))


if __name__ == "__main__":
    main()
