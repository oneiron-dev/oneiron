"""Offline checks for the three-way undo of one file."""

import sys
import unittest
from collections import Counter
from functools import lru_cache
from itertools import product
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import day_revert


RUST = "fn a() {\n}\nfn helper() {\n}\nconst X: i32 = 1;\nconst Y: i32 = 2;\n"
RUST_LANDED = RUST.replace("fn helper() {\n}\n", "")

# name: (text before the landing, text it landed, today's text). The landing
# deleted lines, today's text has them back, and something beside them changed.
RESTORED = {
    "block with a repeated last line": (
        RUST, RUST_LANDED, RUST.replace("X: i32 = 1", "X: i32 = 2")),
    "edit after the block": ("A\nB\nA\nC\n", "A\nC\n", "A\nB\nA\nD\n"),
    "insertion after the block": ("A\nB\nA\nC\n", "A\nC\n", "A\nB\nA\nE\nC\n"),
    "edit before the block": ("C\nA\nB\nA\nM\n", "C\nA\nM\n", "D\nA\nB\nA\nM\n"),
    "context that repeats below": ("A\nB\nC\nA\nC\n", "A\nC\nA\nC\n", "A\nB\nD\nA\nC\n"),
    "deletion that stands in front": ("A\nB\nZ\nB\nC\n", "A2\nZ\nB\nC\n", "A2\nB\nB\nD\n"),
}

# The undo has no one right place, or most of it is in today's text already.
AMBIGUOUS = {
    "back one blank line higher": ("a\n\n\nH\nz\n", "a\n\n\nz\n", "a\n\nH\n\nz\n"),
    "block back one line lower": ("a\nH1\nH2\nc\nd\n", "a\nc\nd\n", "a\nc\nH1\nH2\nd\n"),
    "half of the block back": ("A\nB1\nB2\nC\n", "A\nC\n", "A\nB2\nC\n"),
    "back with other line ends": ("A\nB\nC\n", "A2\nC\n", "A2\nB\r\nD\n"),
    "back without a final newline": ("A\nB\nA\nC", "A\nC", "A\nB\nA\nD"),
    "back where no alignment shows it": ("A\nB\nB\nC\nA\n", "C\nA\n", "C\nA\nB\nB\nC\n"),
    "one of two equal blocks deleted": ("a\nR\nb\na\nb\n", "a\nb\na\nb\n", "a\nb\n"),
    "one of two equal lines edited": ("C\n", "A\nC\nC\n", "A\nC\nA\n"),
    "edit of a line that moved": ("A\nA\nB\n", "A\nB\nA\n", "C\nB\nA\n"),
    "insertion beside a doubled line": ("A\nA\n", "A\n", "n\nA\n"),
    "edit where the line was": ("A\nB\nC\n", "A\nC\n", "A\nD\n"),
    "edit where the block was": ("A\nB\nA\nC\n", "A\nC\n", "A\nD\n"),
}

# The same three texts, then the one right result.
INDEPENDENT = {
    "edit below a repeated last line": (
        RUST, RUST_LANDED, RUST_LANDED.replace("Y: i32 = 2", "Y: i32 = 3"),
        RUST.replace("Y: i32 = 2", "Y: i32 = 3")),
    "edit above a repeated last line": (
        RUST, RUST_LANDED, RUST_LANDED.replace("fn a", "fn b"), RUST.replace("fn a", "fn b")),
    "line added to the function above": (
        RUST, RUST_LANDED, RUST_LANDED.replace("fn a() {\n", "fn a() {\n    1\n"),
        RUST.replace("fn a() {\n", "fn a() {\n    1\n")),
    "lines side by side": (
        "before\nother\n", "landed\nother\n", "landed\nlater\n", "before\nlater\n"),
    "lines side by side, one repeated": (
        "before\nother\n", "landed\nother\n", "landed\nlanded\n", "before\nlanded\n"),
    "blocks side by side": (
        "p1\np2\np3\ny\nz\n", "x\ny\nz\n", "x\nq1\nq2\nz\n", "p1\np2\np3\nq1\nq2\nz\n"),
    "every other line": (
        "p1\nl2\np3\nl4\n", "l1\nl2\nl3\nl4\n", "l1\nq2\nl3\nq4\n", "p1\nq2\np3\nq4\n"),
    "beyond a line that occurs once": (
        "A\nB\nC\n", "A\nC\n", "A\nC\nB\n", "A\nB\nC\nB\n"),
    "neighbour of an added line": ("a\nc\n", "a\nADD\nc\n", "a\nADD\nd\n", "a\nd\n"),
}


def split(*texts):
    return [text.splitlines(keepends=True) for text in texts]


def undo(before, landed, today):
    return day_revert._combine("example", landed, before, today, undo=True)


def attempt(before, landed, today):
    try:
        return undo(list(before), list(landed), list(today))
    except ValueError:
        return None


class Scratch:
    """What _apply asks of the scratch repository, kept in memory."""

    def __init__(self):
        self.blobs = []

    def git(self, *args, data):
        assert args == ("hash-object", "-w", "--stdin")
        self.blobs.append(data.decode())
        return f"{len(self.blobs) - 1}\n"

    def blob(self, oid):
        return self.blobs[int(oid)]

    def undo(self, *texts):
        before, landed, today = [
            ("100644", self.git("hash-object", "-w", "--stdin", data=text.encode()).strip())
            for text in texts
        ]
        mode, oid = day_revert._apply(self, self.blob, "example", landed, before, today, undo=True)
        assert mode == "100644"
        return self.blob(oid)


# An oracle for small texts that shares nothing with the code under test.
def small(letters, longest):
    return [text for size in range(longest + 1) for text in product(letters, repeat=size)]


@lru_cache(maxsize=None)
def alignments(left, right):
    """Every longest alignment of two texts, each as a set of line pairs."""
    if not left or not right:
        return {frozenset()}
    found = alignments(left[:-1], right) | alignments(left, right[:-1])
    if left[-1] == right[-1]:
        last = len(left) - 1, len(right) - 1
        found |= {pairs | {last} for pairs in alignments(left[:-1], right[:-1])}
    longest = max(map(len, found))
    return {pairs for pairs in found if len(pairs) == longest}


def distance(left, right):
    return len(left) + len(right) - 2 * len(next(iter(alignments(left, right))))


@lru_cache(maxsize=None)
def readings(source, other):
    """The edits of every longest alignment that needs the fewest hunks."""
    found = []
    for pairs in alignments(source, other):
        hunks, i, j = [], 0, 0
        for stop, to in [*sorted(pairs), (len(source), len(other))]:
            if (i, j) != (stop, to):
                hunks.append((i, stop, other[j:to]))
            i, j = stop + 1, to + 1
        found.append(hunks)
    fewest = min(map(len, found))
    return [hunks for hunks in found if len(hunks) == fewest]


def merged(source, hunks):
    """The text two sets of hunks give together, or None when two collide."""
    text, cursor, last = (), 0, None
    for start, stop, lines in sorted(hunks):
        if start < cursor or last == (start, stop):
            return None
        text += source[cursor:start] + lines
        cursor, last = stop, (start, stop)
    return text + source[cursor:]


def one_edit(text, block):
    """Every text one line away, with the lines of the block left as they are."""
    for gap in range(len(text) + 1):
        if not block.start < gap < block.stop:
            for line in "ABCn":
                yield text[:gap] + (line,) + text[gap:]
    for index in range(len(text)):
        if index not in block:
            yield text[:index] + text[index + 1:]
            for line in "ABCn":
                yield text[:index] + (line,) + text[index + 1:]


class DayRevert(unittest.TestCase):
    def test_a_restored_deletion_is_not_added_again(self):
        for name, texts in RESTORED.items():
            with self.subTest(name):
                with self.assertRaisesRegex(ValueError, "already restored lines: example"):
                    undo(*split(*texts))
                with self.assertRaisesRegex(ValueError, "already restored lines: example"):
                    Scratch().undo(*texts)

    def test_a_restored_deletion_is_refused_upside_down(self):
        for name, texts in RESTORED.items():
            with self.subTest(name), self.assertRaises(ValueError):
                undo(*(lines[::-1] for lines in split(*texts)))

    def test_an_ambiguous_undo_is_refused(self):
        for name, texts in AMBIGUOUS.items():
            with self.subTest(name):
                with self.assertRaises(ValueError):
                    undo(*split(*texts))
                with self.assertRaises(ValueError):
                    Scratch().undo(*texts)

    def test_independent_edits_still_revert(self):
        for name, (before, landed, today, expected) in INDEPENDENT.items():
            with self.subTest(name):
                self.assertEqual(Scratch().undo(before, landed, today), expected)
                before, landed, today, undone = split(before, landed, today, expected)
                self.assertEqual(undo(before, landed, today), undone)
                redone = day_revert._combine("example", before, landed, undone, undo=False)
                self.assertEqual(redone, today)

    def test_an_edit_one_line_away_reverts_when_no_line_repeats(self):
        # Without a repeated line nothing is ambiguous, so nothing is refused.
        before = tuple("ABCDEF")
        for start, stop in ((i, j) for j in range(1, 7) for i in range(j)):
            landed = before[:start] + before[stop:]
            for gap in range(len(landed) + 1):
                at = gap if gap < start else gap + stop - start
                cases = []
                if gap != start:
                    cases.append((landed[:gap] + ("n",) + landed[gap:],
                                  before[:at] + ("n",) + before[at:]))
                if gap < len(landed) and gap not in (start - 1, start):
                    for new in ((), ("n",)):
                        cases.append((landed[:gap] + new + landed[gap + 1:],
                                      before[:at] + new + before[at + 1:]))
                for today, expected in cases:
                    with self.subTest(landed=landed, today=today):
                        self.assertEqual(attempt(before, landed, today), list(expected))

    def test_no_small_restored_block_is_added_again(self):
        # Every block of every text of up to four lines comes back, and any
        # one other line changes. Only a text without the block may merge.
        refused = 0
        for before in small("ABC", 4):
            for start, stop in ((i, j) for j in range(len(before) + 1) for i in range(j)):
                landed = before[:start] + before[stop:]
                for today in set(one_edit(before, range(start, stop))) - {landed}:
                    if (Counter(today) - Counter(landed)).keys() & {*before[start:stop]}:
                        refused += 1
                        if attempt(before, landed, today) is not None:
                            self.fail(f"{before} -> {landed}, today {today}: added again")
        self.assertGreater(refused, 10_000)

    def test_anchors_are_in_every_longest_alignment(self):
        for left, right in product(small("AB", 5), repeat=2):
            shared = frozenset.intersection(*alignments(left, right))
            self.assertEqual(day_revert._anchors(left, right), sorted(shared), (left, right))

    def test_no_result_hangs_on_the_choice_of_alignment(self):
        # Of all small texts: what merges has one answer under every best
        # reading of both changes, and is nearer to the landing than to before.
        texts = small("AB", 4)
        accepted = 0
        for before, landed, today in product(texts, repeat=3):
            result = attempt(before, landed, today) if landed not in (before, today) else None
            if result is None:
                continue
            accepted += 1
            answers = {merged(landed, ours + theirs) for ours in readings(landed, before)
                       for theirs in readings(landed, today)}
            case = before, landed, today
            self.assertEqual(answers - {None}, {tuple(result)}, case)
            self.assertLess(distance(landed, today), distance(before, today), case)
        self.assertGreater(accepted, 1_000)


if __name__ == "__main__":
    runner = unittest.TextTestRunner(stream=sys.stdout)
    result = unittest.main(testRunner=runner, exit=False).result
    if not result.wasSuccessful():
        raise SystemExit(1)
    print("lane-revert-fix-hold-2 green")
