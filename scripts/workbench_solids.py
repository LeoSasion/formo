"""Expose the shared Solid Tools commands to the egui document session."""
from functools import lru_cache

from core import solids
from core.group import Group
from core.outliner import editing_inside_component
from core.solids import SolidOperationCommand


@lru_cache(maxsize=1)
def available():
    try:
        import manifold3d
    except (ImportError, OSError):
        return False
    return hasattr(manifold3d, "Manifold")


def check(document, args):
    if not isinstance(args, dict):
        raise ValueError("Choose a closed solid group or component.")
    if not available():
        return {"valid": False, "revision": document.revision}
    try:
        group = document._entity(args.get("id"))
    except ValueError:
        group = None
    return {"valid": isinstance(group, Group) and solids.is_solid(group),
            "revision": document.revision}


def apply(document, args):
    if not available():
        raise ValueError("Solid tools are unavailable on this server.")
    if editing_inside_component(document.scene):
        raise ValueError("Leave the component edit before using solid tools.")
    operation = args.get("operation")
    if operation not in solids.OPS:
        raise ValueError("Choose a solid operation.")
    targets, groups = document._targets(args)
    if len(targets) != len(groups):
        raise ValueError("Choose closed solid groups or components.")
    if len(groups) < 2 or (operation in (solids.SUBTRACT, solids.TRIM, solids.SPLIT)
                          and len(groups) != 2):
        raise ValueError("Choose two solids for this operation.")
    command = SolidOperationCommand(operation, groups)
    try:
        command.prepare()
    except solids.SolidError as error:
        message = {
            "not a solid": "Choose closed solid groups or components.",
            "no overlap": "The two solids do not overlap.",
            "empty": "The operation leaves nothing.",
            "not manifold": "A selected solid has geometry the operation cannot read.",
        }.get(str(error), str(error))
        raise ValueError(message) from error
    before = set(document.scene.selection)
    document.scene.select(targets)
    try:
        document._execute(command)
    except ValueError:
        document.scene.select(before)
        raise
