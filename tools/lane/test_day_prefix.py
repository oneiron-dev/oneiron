"""Offline checks for the publishable first-parent prefix."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from day_prefix import prefix


def entry(tip, hand="clean", *, paths=(), at=()):
    return dict(id=tip, hand=hand, paths=paths, at=at)


def review(hold, *fixes, status="cleared", valid=True, paths=()):
    return dict(hold=hold, fixes=fixes, status=status, valid=valid, paths=paths)


class DayPrefix(unittest.TestCase):
    def test_clean_tips_and_unresolved_hold(self):
        clean = [entry("a"), entry("b")]
        blocked = [entry("h", "hold"), entry("f")]
        self.assertIsNone(prefix([]))
        self.assertEqual(prefix(clean), "b")
        self.assertIsNone(prefix(blocked))
        self.assertEqual(prefix(clean + blocked), "b")

    def test_gap_or_duplicate_stops_before_processing_the_tip(self):
        for stop in (entry("x", None), entry("x", "pending"), entry("a")):
            with self.subTest(stop=stop):
                train = [entry("a"), entry("b"), stop, entry("later")]
                self.assertEqual(prefix(train), "b")

    def test_every_protected_path_cancels_carry_until_reviewed_again(self):
        clear = review("h", "rename", "fix", paths=("scope",))
        train = [
            entry("h", "hold", paths=("held",)),
            entry("rename", paths=("old", "new")),
            entry("fix", paths=("fixed",), at=[clear]),
            entry("carry", paths=("elsewhere",)),
        ]
        self.assertEqual(prefix(train), "carry")
        for path in ("held", "old", "new", "fixed", "scope"):
            with self.subTest(path=path):
                changed = train + [entry("touch", paths=[path]), entry("later")]
                self.assertEqual(prefix(changed), "carry")
                self.assertEqual(prefix(changed + [entry("again", at=[clear])]), "again")

    def test_at_tip_review_wins_after_overlap_and_replaces_scope(self):
        train = [
            entry("h", "hold", paths=iter(["held"])),
            entry("f", paths=["first"], at=[review("h", "f", paths=["scope"])]),
            entry("g", paths=["scope"], at=[review("h", "g")]),
            entry("next", paths=["first"]),
            entry("touch", paths=["held"]),
        ]
        self.assertEqual(prefix(train), "next")

    def test_stands_and_clearances_apply_in_filing_order(self):
        clear = review("h", "f")
        stands = review("h", status="stands")
        train = [entry("h", "hold"), entry("f", at=[clear])]
        self.assertEqual(prefix(train + [entry("s", at=[stands]), entry("t")]), "f")
        self.assertEqual(prefix(train + [entry("s", at=[clear, stands])]), "f")
        self.assertEqual(prefix(train + [entry("s", at=[stands, clear])]), "s")

    def test_only_nonempty_lists_of_seen_later_clean_fixes_count(self):
        train = [
            entry("before"), entry("h", "hold"), entry("other", "hold"),
            entry("f", at=[review("other", "f")]),
        ]
        for fixes in ((), ("before",), ("h",), ("other",), ("f", "future"), ("f", "before")):
            with self.subTest(fixes=fixes):
                tip = entry("r", at=[review("h", *fixes)])
                self.assertEqual(prefix(train + [tip, entry("future")]), "before")

    def test_ignored_decisions_do_not_grant_or_disturb_clearance(self):
        train = [entry("h", "hold"), entry("f")]
        ignored = [
            review("unknown", "f"), review("f", "f"),
            review("h", "f", valid=0), review("h", "f", status="pending"),
            review("h", status="stands", valid=False),
            review("h", "f", "missing", paths=["unrelated"]),
        ]
        clear = entry("yes", at=[review("h", "f", valid=1, paths=["scope"])])
        for decision in ignored:
            with self.subTest(decision=decision):
                tip = entry("tip", at=[decision])
                self.assertIsNone(prefix(train + [tip]))
                touch = entry("touch", paths=["scope"])
                self.assertEqual(prefix(train + [clear, tip, touch]), "tip")

    def test_all_holds_sharing_a_fix_must_be_cleared_again(self):
        first, second = review("a", "f"), review("b", "f")
        train = [
            entry("a", "hold"), entry("b", "hold"),
            entry("f", paths=iter(["shared"]), at=[first, second]),
            entry("touch", paths=["shared"], at=[first]),
            entry("later"),
        ]
        self.assertEqual(prefix(train), "f")


if __name__ == "__main__":
    result = unittest.main(exit=False).result
    if not result.wasSuccessful():
        raise SystemExit(1)
    print("lane-clean-publish-prefix green")
