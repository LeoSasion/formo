# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
"""File-format import / export: OBJ, COLLADA, glTF, STL, 3MF, IFC, native .fm.

Named ``formats`` rather than ``io`` to avoid shadowing the Python standard
library ``io`` module.
"""

DOCUMENT_SUFFIX = ".fm"
DOCUMENT_SUFFIXES = (DOCUMENT_SUFFIX, ".igz")
