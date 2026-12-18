"""Offline checks for control routing."""

import sys
import unittest
from itertools import product
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from day_controls import next_step


SOURCES = ("designer", "tester", "reproved")
FLAGS = tuple(product((False, True), repeat=4))  # carries, moved, stack_diff, files_hit


class DayControls(unittest.TestCase):
    def test_no_filing_always_goes_to_tester(self):
        for flags, result in product(FLAGS, (None, "pass", "fail", "timeout")):
            with self.subTest(flags=flags, result=result):
                self.assertEqual(next_step(None, *flags, result), "tester")

    def test_invalid_source_overrides_result(self):
        invalid = ("", "Tester", "reviewer", False, ["tester"])
        for source, flags, result in product(invalid, FLAGS, (None, "pass", "fail")):
            with self.subTest(source=source, flags=flags, result=result):
                self.assertEqual(next_step(source, *flags, result), "hold")

    def test_review_without_result_requires_an_unchanged_carry(self):
        reviewable = (("tester", True, False, False), ("reproved", True, False, False))
        for source, flags in product(SOURCES, FLAGS):
            with self.subTest(source=source, flags=flags):
                carries, moved, stack_diff, _ = flags
                key = (source, carries, moved, stack_diff)
                expected = "review" if key in reviewable else "reprove"
                self.assertEqual(next_step(source, *flags, None), expected)

    def test_pass_overrides_reproof_and_recut(self):
        for source, flags in product(SOURCES, FLAGS):
            with self.subTest(source=source, flags=flags):
                self.assertEqual(next_step(source, *flags, "pass"), "review")

    def test_failure_needs_recut_only_for_stack_changes_outside_files(self):
        for source, flags in product(SOURCES, FLAGS):
            with self.subTest(source=source, flags=flags):
                stack_diff, files_hit = flags[2:]
                expected = "hold" if (stack_diff, files_hit) == (True, False) else "tester"
                self.assertEqual(next_step(source, *flags, "fail"), expected)

    def test_only_exact_result_spellings_are_confirmed(self):
        unknown = (
            "timeout", "unjudged", "unknown", "novel", "", False, {},
            "PASS", "passed", "pass ", "FAIL", "failed", " fail",
        )
        for source, flags, result in product(SOURCES, FLAGS, unknown):
            with self.subTest(source=source, flags=flags, result=result):
                self.assertEqual(next_step(source, *flags, result), "hold")


if __name__ == "__main__":
    runner = unittest.TextTestRunner(stream=sys.stdout)
    result = unittest.main(testRunner=runner, exit=False).result
    if not result.wasSuccessful():
        raise SystemExit(1)
    print("lane-controls-next-step green")
