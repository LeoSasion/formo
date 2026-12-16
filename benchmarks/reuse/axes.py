# SPDX-License-Identifier: GPL-3.0-or-later
"""Turn a tall placement grid about X with a shared off-origin pivot."""
from functools import partial

from agent import routes
from bulk_edits import exercise

if __name__ == "__main__":
    routes(partial(exercise, turned=True), heartbeat=True)
