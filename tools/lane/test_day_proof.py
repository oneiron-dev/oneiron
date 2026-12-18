"""Offline checks for proof routing."""

import sys
import unittest
from itertools import product
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from day_proof import next_step


SOURCES = ("designer", "tester", "reproved")
FLAGS = tuple(product((False, True), repeat=4))  # carries, moved, stack_diff, files_hit


class DayProof(unittest.TestCase):
    def test_provenance_takes_precedence_over_result(self):
        cases = (
            (None, "tester"), ("none", "tester"), ("", "tester"),
            ("reviewer", "hold"), ("Tester", "hold"), (False, "hold"),
        )
        results = (None, "absent", "pass", "fail", "timeout")
        for (source, expected), flags, result in product(cases, FLAGS, results):
            with self.subTest(source=source, flags=flags, result=result):
                self.assertEqual(next_step(source, *flags, result), expected)

    def test_current_pass_always_goes_to_review(self):
        for source, flags in product(SOURCES, FLAGS):
            with self.subTest(source=source, flags=flags):
                self.assertEqual(next_step(source, *flags, "pass"), "review")

    def test_failed_control_needs_recut_only_outside_files(self):
        # (stack_diff, files_hit) -> next step
        routes = {
            (False, False): "tester",
            (False, True): "tester",
            (True, False): "hold",
            (True, True): "tester",
        }
        for source, flags in product(SOURCES, FLAGS):
            with self.subTest(source=source, flags=flags):
                self.assertEqual(next_step(source, *flags, "fail"), routes[flags[2:]])

    def test_absent_result_allows_only_unchanged_non_designer_carry(self):
        reviewable = {("tester", True, False, False), ("reproved", True, False, False)}
        for source, flags, result in product(SOURCES, FLAGS, (None, "absent")):
            with self.subTest(source=source, flags=flags, result=result):
                carries, moved, stack_diff, _ = flags
                key = (source, carries, moved, stack_diff)
                expected = "review" if key in reviewable else "reprove"
                self.assertEqual(next_step(source, *flags, result), expected)

    def test_unconfirmed_results_are_neither_failures_nor_absences(self):
        results = ("timeout", "unknown", "error", "no_verdict", "inconclusive", "", False)
        for source, flags, result in product(SOURCES, FLAGS, results):
            with self.subTest(source=source, flags=flags, result=result):
                self.assertEqual(next_step(source, *flags, result), "hold")


if __name__ == "__main__":
    runner = unittest.TextTestRunner(stream=sys.stdout)
    result = unittest.main(testRunner=runner, exit=False).result
    if not result.wasSuccessful():
        raise SystemExit(1)
    print("lane-proof-next-step green")
