# SPDX-License-Identifier: GPL-3.0-or-later
from __future__ import annotations

import re

from PySide6.QtOpenGL import QOpenGLShader, QOpenGLShaderProgram


_ATTRIBUTE_LOCATION = re.compile(
    r"^layout\(location\s*=\s*(\d+)\)\s+(in\s+\w+\s+(\w+))", re.MULTILINE)


def compile_program(widget, directory, vertex: str, fragment: str) -> QOpenGLShaderProgram:
    """Link a viewport program, keeping its attribute slots on GLSL 1.30."""
    program = QOpenGLShaderProgram(widget)
    compatible = getattr(widget, "_gl_compat", False)
    for stage, filename in ((QOpenGLShader.Vertex, vertex),
                            (QOpenGLShader.Fragment, fragment)):
        path = directory / filename
        if compatible:
            source = path.read_text(encoding="utf-8")
            source = source.replace("#version 330 core", "#version 130", 1)
            # The same VAO feeds the face, depth and ground programs.
            for slot, _, name in _ATTRIBUTE_LOCATION.findall(source):
                program.bindAttributeLocation(name, int(slot))
            compiled = program.addShaderFromSourceCode(
                stage, _ATTRIBUTE_LOCATION.sub(r"\2", source))
        else:
            compiled = program.addShaderFromSourceFile(stage, str(path))
        if not compiled:
            raise RuntimeError(f"{filename}: {program.log()}")
    if not program.link():
        raise RuntimeError(f"{vertex} / {fragment}: {program.log()}")
    return program
