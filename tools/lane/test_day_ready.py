"""Offline checks for one queue's ready decisions."""

import sys
import unittest
from copy import deepcopy
from itertools import permutations
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from day_ready import ready


def candidate(row, request, since, places, *, eligible=True):
    return dict(row=row, request=request, since=since, places=places, eligible=eligible)


class DayReady(unittest.TestCase):
    def test_tied_requests_compete_in_request_order(self):
        rows = [
            candidate("z", "a", 5, ["second", "first"]),
            candidate("y", "b", 5, ["second", "first"]),
            candidate("x", "c", 5, ["second", "first"]),
        ]
        for order in permutations(rows):
            for slots in permutations(["first", "second"]):
                self.assertEqual(ready(order, slots, [], []), [("a", "second"), ("b", "first")])

    def test_front_order_then_gates_then_ordinary_by_age(self):
        front = ["blocked", "off", "p", "q", "p"]
        gates = ["g2", "q", "g1", "g2"]
        slots = list("abcdefg")
        rows = [
            candidate("blocked", "missing", 0, ["busy"]),
            candidate("off", "disabled", 0, slots, eligible=0),
            candidate("other", "a", 2, slots),
            candidate("g1-extra", "b", 1, slots),
            candidate("g2", "c", 4, slots),
            candidate("g1", "d", 3, slots),
            candidate("q", "e", 5, slots),
            candidate("p", "f", 7, slots),
            candidate("p", "g", 6, slots, eligible=1),
        ]
        expected = list(zip("gfedcba", slots))
        self.assertEqual(ready(iter(rows), iter(slots), iter(gates), front), expected)

    def test_skip_blocked_rows_and_use_first_remaining_preference(self):
        rows = [
            candidate("r", "head", 0, ["busy"]),
            candidate("s", "pick", 1, ["busy", "z", "a"]),
            candidate("t", "blocked", 2, ["z"]),
            candidate("u", "empty", 3, []),
            candidate("v", "fallback", 4, ["z", "a", "b"]),
        ]
        inputs = (rows, ["a", "b", "z", "z"], ["r", "r"], ["r"])
        before = deepcopy(inputs)
        self.assertEqual(ready(*inputs), [("pick", "z"), ("fallback", "a")])
        self.assertEqual(inputs, before)

    def test_only_a_successful_match_consumes_a_request(self):
        rows = [
            candidate("p", "same", 3, ["busy"]),
            candidate("g", "same", 2, ["x"]),
            candidate("r", "same", 0, ["y"]),
            candidate("s", "later", 1, ["y"]),
        ]
        for order in permutations(rows):
            result = ready(order, ["x", "y"], ["g"], ["p"])
            self.assertEqual(result, [("same", "x"), ("later", "y")])

    def test_tied_copies_cannot_change_later_matches_by_arrival_order(self):
        rows = [
            candidate("r", "a", 1, ["x", "w"]),
            candidate("r", "a", 1, ["y", "w"]),
            candidate("s", "b", 1, ["y"]),
        ]
        for order in permutations(rows):
            self.assertEqual(ready(order, ["w", "x", "y"], [], []), [("a", "x"), ("b", "y")])

    def test_empty_queue_or_no_free_slots(self):
        self.assertEqual(ready([], ["x"], [], []), [])
        self.assertEqual(ready([candidate("r", "a", 1, ["x"])], [], [], []), [])


if __name__ == "__main__":
    result = unittest.main(exit=False).result
    if not result.wasSuccessful():
        raise SystemExit(1)
    print("lane-ready-at-every-queue green")
