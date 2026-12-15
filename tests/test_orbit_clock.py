# SPDX-License-Identifier: GPL-3.0-or-later
"""The public Run can be extended with clocks, custom stops and changing timing."""
from decimal import Decimal

import pytest

from core.scene_animation import Pose, Run


def stop(i):
    return Pose((float(i), 0., 0.), 1., 0., 0.)


def test_public_leg_controls_arrival_and_is_read_after_the_time():
    seen = []

    class SlowRun(Run):
        @property
        def leg(self):
            seen.append("leg")
            return 2.

    class Time(float):
        def __gt__(self, other):
            seen.append("t")
            return super().__gt__(other)

    run = SlowRun(stop(0), [stop(1), stop(2)], 1., 0.)
    assert run.at(Time(1.5)) == (run.poses[0], 0)
    assert seen == ["t", "leg"]
    assert run.at(1.5) == (run.poses[0], 0)


def test_loop_is_consulted_after_floor_and_last_stop_uses_negative_index():
    reads = []

    class Clock(float):
        def __floordiv__(self, leg):
            run.loop = False
            return super().__floordiv__(leg)

    class Stops(list):
        def __getitem__(self, i):
            reads.append(i)
            return super().__getitem__(i)

    run = Run(stop(0), [], 1., 0.)
    run.poses = Stops([stop(1), stop(2)])
    assert run.at(Clock(2.25)) == (stop(2), 1)
    assert reads == [-1]
    assert run.at(3.) == (stop(2), 1)
    assert reads == [-1, -1]


def test_custom_elapsed_keeps_its_division_protocol():
    class Time(float):
        def __sub__(self, other):
            return Decimal("0.25")

    run = Run(stop(0), [stop(1)], 1., 0.)
    with pytest.raises(TypeError, match="unsupported operand type"):
        run.at(Time(.25))


def test_clock_may_update_transition_before_the_comparison():
    class Time(float):
        def __sub__(self, other):
            run.transition = 0.
            return super().__sub__(other)

    run = Run(stop(0), [stop(1)], 1., 0.)
    assert run.at(Time(.25)) == (stop(1), 0)


def test_a_retimed_run_still_uses_the_combined_leg():
    run = Run(stop(0), [stop(1), stop(2)], 2., 1.)
    run.pause = -1.
    pose, shown = run.at(1.5)
    assert shown == 0 and 1. < pose.target[0] < 2.
