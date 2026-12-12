"""Preview and edit the active context through the shared model commands."""
from core.edits import join_edges, join_preview
from core.history import CommandRejected, SnapshotMutation
from core.mesh import Edge


def _targets(document, args):
    selected = args.get("ids")
    if not isinstance(selected, list):
        raise ValueError("Choose editable edges in the current context.")
    if not selected:
        return list(document.edge_ids)
    edges, _ = document._targets(args)
    if not all(isinstance(edge, Edge) for edge in edges):
        raise ValueError("Choose editable edges in the current context.")
    return edges


def preview(document, args):
    if not isinstance(args, dict):
        raise ValueError("Choose editable edges in the current context.")
    edges = _targets(document, args)
    points = join_preview(document.scene.mesh, edges)
    return {"revision": document.revision,
            "points": [{"reason": reason, "position": vertex.position.toTuple()}
                       for vertex, reason in points.items()]}


def join(document, args):
    if args.get("revision") != document.revision:
        raise ValueError("The model changed. Preview the join again.")
    edges = _targets(document, args)
    picked = []

    def change(scene):
        picked.extend(join_edges(scene.mesh, edges))
        if len(picked) >= len(edges):
            raise CommandRejected("No collinear segments to join.")

    document._execute(SnapshotMutation(change, mesh=document.scene.mesh))
    if args["ids"]:
        document.scene.select(picked)
