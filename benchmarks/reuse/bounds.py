# SPDX-License-Identifier: GPL-3.0-or-later
"""Repeat the placement probes with closed bounds away from all origins."""
from functools import partial

from agent import routes
from origins import exercise

if __name__ == "__main__":
    routes(partial(exercise, bounds=True), heartbeat=True)
