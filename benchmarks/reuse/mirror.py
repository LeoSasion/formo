# SPDX-License-Identifier: GPL-3.0-or-later
"""Reflect placements across world X = 1 m without copying the definition."""
from functools import partial

from agent import routes
from bulk_edits import exercise

if __name__ == "__main__":
    routes(partial(exercise, reflected=True), heartbeat=True)
