# SPDX-License-Identifier: GPL-3.0-or-later
"""Acceptance policy for production promotion of a measured optimization."""
import pytest

from benchmarks.reuse.summary import fastest, latest_decision


def test_last_accepted_time_is_the_only_baseline():
    assert latest_decision(100, 85, True) == ("accepted", 15.)
    assert latest_decision(85, 75, True) == ("accepted_stop", pytest.approx(1000 / 85))
    assert latest_decision(100, 100, True) == ("accepted_stop", 0.)
    # Both print as 15.000%. Decide before formatting.
    assert latest_decision(1_000_000, 850_001, True)[0] == "accepted_stop"
    assert latest_decision(1_000_000, 849_999, True)[0] == "accepted"


@pytest.mark.parametrize("ns", [75, 100, 105])
def test_rejection_keeps_the_baseline_even_when_a_secondary_check_failed(ns):
    assert latest_decision(100, ns, False) == ("rejected_stop", 0.)


@pytest.mark.parametrize("baseline,candidate,accepted", [
    (100, 101, True), (100, 0, False), (-1, 80, True), (0, 90, False),
])
def test_unusable_comparisons_cannot_be_published(baseline, candidate, accepted):
    with pytest.raises(ValueError):
        latest_decision(baseline, candidate, accepted)


def test_fastest_complete_observation_keeps_sample_index_and_valid_count():
    samples = [{"stable": True, "ns": ns} for ns in (99, 900, 100, 850, 0, 82, 81, 63, 77)]
    samples[7]["stable"] = False
    assert fastest({"samples": samples}) == (77, 9, 7)
