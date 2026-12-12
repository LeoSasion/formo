"""Editing a terrain via the same endpoints as the Rust cursor tools."""
import pytest
from urllib.error import HTTPError
from tests.test_formo_workbench import request_workbench  # noqa: F401


def test_terrain_cursor_commands_share_the_document_history(request_workbench):
    route = "/api/session/" + request_workbench("/api/session", {"kind": "new"})["session"]

    def command(op, **args):
        return request_workbench(route + "/command", dict(op=op, **args))

    grid = command("terrain_grid", start=[0, 0, 1], end=[6, 6, 2], cell=1, relief=0)
    surface, = grid["terrain"]["surfaces"]
    assert surface["points"] == 49
    group = surface["id"]
    raised = command("terrain_deform", target=group, start=[3, 3, 1], height=2, radius=3)
    assert raised["mesh"] != grid["mesh"]
    assert command("undo")["mesh"] == grid["mesh"]
    assert command("redo")["mesh"] == raised["mesh"]
    face = command("rectangle", start=[2, 2, 5], end=[4, 4, 5])
    platform = command("terrain_stamp", target=group, footprint=face["selected"], height=4, slope=1)
    assert platform["mesh"] != face["mesh"]
    assert command("undo")["mesh"] == face["mesh"]
    with pytest.raises(HTTPError):
        command("terrain_deform", target=group, start=[3, 3, 1], height=2, radius=-1)
    guide = command("guide_point", point=[1, 2, 1])["mesh"]["guides"][0]
    lifted = command("terrain_height", id=guide["id"], height=4)
    assert lifted["mesh"]["guides"][0]["position"] == [1, 2, 4]
    assert command("undo")["mesh"]["guides"][0]["position"] == [1, 2, 1]
    command("guide_point", point=[2, 3, 1])
    command("guide_point", point=[5, 1, 2])
    built = command("terrain_points", ids=[], size=0)
    assert len(built["terrain"]["surfaces"]) == 2


def test_contour_chain_height_drape_and_history():
    from scripts.formo_workbench import Document
    from PySide6.QtGui import QVector3D as V

    doc = Document()
    mesh = doc.scene.mesh
    edges = [mesh.add_edge(V(0, 0, 1), V(3, 0, 1)),
             mesh.add_edge(V(3, 0, 1), V(6, 0, 1)),
             mesh.add_edge(V(0, 6, 2), V(6, 6, 2))]
    doc.snapshot("test")
    ids = [doc.edge_ids[e] for e in edges]
    doc.command({"op": "terrain_height", "id": ids[0], "height": 3})
    assert edges[1].b.z() == 3 and edges[2].b.z() == 2
    doc.command({"op": "undo"})
    doc.snapshot("test")
    doc.command({"op": "terrain_contours", "ids": list(doc.edge_ids.values()), "size": 1})
    assert len(doc.scene.groups) == 1 and doc.scene.groups[0].mesh.faces
    doc.command({"op": "undo"})
    doc.command({"op": "terrain_grid", "start": [-1, -1, 0], "end": [7, 7, 0],
                 "cell": 2, "relief": 0})
    ground, = doc.scene.groups
    count = len(ground.mesh.edges)
    doc.snapshot("test")
    doc.command({"op": "terrain_drape", "ids": list(doc.edge_ids.values()), "target": ground.uid})
    assert len(ground.mesh.edges) > count
    doc.command({"op": "undo"})
    assert len(ground.mesh.edges) == count
