#!/usr/bin/env python3
"""Checks of tools/check_budget.py through its command line: the line budget counts the non-test lines of Rust.

Each case writes a one-crate Cargo workspace into a temporary folder: a root manifest, one member whose literal Rust
lines are shipped code and test code (an inline `#[cfg(test)]` module and/or a file under `tests/`), and, when the case
has seconds, `target/figures/crate_seconds.tsv` as `tools/crate_seconds.sh` writes it (an older row first, so that only
the last row of the crate can decide). It runs `python3 -I -B tools/check_budget.py --workspace <folder>` without and
with `--tsv` and holds the exit code, the header, the crate's row, the row `total` and the closing line. Then the module
docstring, `--help` and `-h`, a workspace that cannot be read, and the live workspace
(`python3 -I tools/check_budget.py --workspace .`, about three minutes: every Rust file of the tree is read).

Run:  python3 -I tools/test_check_budget.py      Exit 0 when every check holds, 1 otherwise. Standard library only.
"""
import ast
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

TOOLS = Path(__file__).resolve().parent
TOOL = TOOLS / "check_budget.py"
ROOT = TOOLS.parent
CRATE = "pack-budget-probe-long-crate-name"  # longer than a fixed column of 22: the table must still line up
HEADER = ["crate", "total", "test", "non_test", "check_s", "budget"]
HEADER_TSV = ["crate", "total", "of_them_tests", "non_test", "check_s", "budget"]
SECONDS_HEADER = "crate\tcheck_s\tworkspace_s\ttest_s\trust_lines\thost\twhen\n"


def shipped_lines(count):
    return [f"pub fn shipped_{i}() -> u32 {{ {i} }}" for i in range(count)]


def inline_test_module(count):
    """An inline test module of exactly `count` lines, from its `#[cfg(test)]` to its closing brace (0: none)."""
    if count == 0:
        return []
    assert count >= 3, "a test module takes at least its attribute, its head and its closing brace"
    body = [f"    #[test] fn case_{i}() {{ assert_eq!({i} + 1, {i + 1}); }}" for i in range(count - 3)]
    return ["#[cfg(test)]", "mod tests {", *body, "}"]


def test_file_lines(count):
    return [f"#[test] fn whole_{i}() {{ assert!({i} < {i + 1}); }}" for i in range(count)]


def write(path, lines):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("".join(line + "\n" for line in lines), encoding="utf-8")


def one_crate(folder, non_test, inline=0, whole=0, seconds=()):
    """The workspace of one member, CRATE: `non_test` shipped lines then an inline test module of `inline` lines in
    src/lib.rs, `whole` lines in tests/probe.rs (no such file when 0), and one row of crate_seconds.tsv for each of
    `seconds`, in order (no such file when there are none)."""
    write(folder / "Cargo.toml", ["[workspace]", 'members = ["crates/*"]', 'resolver = "2"'])
    member = folder / "crates" / CRATE
    write(member / "Cargo.toml", ["[package]", f'name = "{CRATE}"', 'version = "0.1.0"', 'edition = "2021"'])
    write(member / "src" / "lib.rs", shipped_lines(non_test) + inline_test_module(inline))
    if whole:
        write(member / "tests" / "probe.rs", test_file_lines(whole))
    if seconds:
        rows = [f"{CRATE}\t{s}\t1.00\t2.00\t{non_test + inline + whole}\tprobe-host\t2026-12-19 08:00:{k:02}"
                for k, s in enumerate(seconds)]
        tsv = folder / "target" / "figures" / "crate_seconds.tsv"
        tsv.parent.mkdir(parents=True)
        tsv.write_text(SECONDS_HEADER + "".join(row + "\n" for row in rows), encoding="utf-8")


def run(command, cwd=None):
    done = subprocess.run(command, cwd=cwd, capture_output=True, text=True, timeout=1200)
    return done.returncode, done.stdout, done.stderr


def check_budget(folder, *options):
    return run([sys.executable, "-I", "-B", str(TOOL), "--workspace", str(folder), *options])


def parse(stdout, tsv):
    """(header, crate rows, the row `total`, the lines after it) of the table check_budget.py printed."""
    lines = stdout.splitlines()
    cells = [line.split("\t") if tsv else line.split() for line in lines]
    end = next(k for k, row in enumerate(cells) if row and row[0] == "total")
    return cells[0], cells[1:end], cells[end], lines[end + 1:]


class LineBudgetCountsNonTestLines(unittest.TestCase):
    maxDiff = None

    def assert_aligned(self, stdout):
        """In the default table every column of numbers ends at one place on every line, the row `total` too, and the
        budget starts at one place."""
        lines = stdout.splitlines()
        end = next(k for k, line in enumerate(lines) if line.split()[:1] == ["total"])
        spans = [[m.span() for m in re.finditer(r"\S+", line)] for line in lines[:end + 1]]
        self.assertEqual({len(s) for s in spans[:-1]}, {6}, stdout)
        self.assertEqual(len(spans[-1]), 4, stdout)
        for column in (1, 2, 3):  # total, test, non_test
            self.assertEqual(len({s[column][1] for s in spans}), 1, f"column {HEADER[column]}:\n{stdout}")
        self.assertEqual(len({s[4][1] for s in spans[:-1]}), 1, f"column check_s:\n{stdout}")
        self.assertEqual(len({s[5][0] for s in spans[:-1]}), 1, f"column budget:\n{stdout}")

    def case(self, non_test, *, inline=0, whole=0, lines=50, max_s=None, seconds=(), check_s="-", budget):
        """One workspace, run without and with --tsv. `lines` and `max_s` are the --lines and --seconds given (None:
        the option is left out, the default holds); every part of the output is held."""
        test = inline + whole
        options = (["--lines", str(lines)] if lines is not None else []) + (["--seconds", max_s] if max_s else [])
        closing = []
        if budget == "OVER":
            shown_s = float(max_s) if max_s else 10.0
            closing = [f"over the budget ({40000 if lines is None else lines} non-test lines, {shown_s:g} s): {CRATE}"]
        with tempfile.TemporaryDirectory(prefix="check-budget-") as tmp:
            one_crate(Path(tmp), non_test, inline, whole, seconds)
            for tsv in (False, True):
                with self.subTest(non_test=non_test, inline=inline, whole=whole, options=options, tsv=tsv):
                    code, out, err = check_budget(Path(tmp), *options, *(["--tsv"] if tsv else []))
                    self.assertEqual(code, 1 if budget == "OVER" else 0, out + err)
                    header, crates, total, after = parse(out, tsv)
                    self.assertEqual(header, HEADER_TSV if tsv else HEADER)
                    self.assertEqual(crates, [[CRATE, str(non_test + test), str(test), str(non_test), check_s, budget]])
                    self.assertEqual(total, ["total", str(non_test + test), str(test), str(non_test)]
                                     + (["", ""] if tsv else []))
                    self.assertEqual(after, closing)
                    if not tsv:
                        self.assert_aligned(out)

    def test_tests_do_not_count_against_the_line_budget(self):
        # 105 lines in all, over --lines 50; the 25 that are no tests are inside it.
        self.case(25, inline=40, whole=40, budget="ok")
        self.case(25, inline=80, budget="ok")
        self.case(25, whole=80, budget="ok")

    def test_non_test_lines_over_the_line_budget(self):
        self.case(60, inline=10, budget="OVER")

    def test_the_boundary_of_the_line_budget(self):
        for layout in (dict(inline=13), dict(whole=13)):
            self.case(50, **layout, budget="ok")
            self.case(51, **layout, budget="OVER")

    def test_seconds_over_their_budget_whatever_the_lines(self):
        # check_s 12.50 (the last row; an older row says 3.00): over --seconds 10, inside --seconds 12.5.
        self.case(17, inline=7, max_s="10", seconds=("3.00", "12.50"), check_s="12.50", budget="OVER")
        self.case(17, inline=7, max_s="12.5", seconds=("3.00", "12.50"), check_s="12.50", budget="ok")

    def test_the_default_budget_of_seconds(self):
        # --seconds left out: 10 s. 10.00 is inside, 10.01 over (an older row on the other side each time).
        self.case(17, whole=7, seconds=("30.00", "10.00"), check_s="10.00", budget="ok")
        self.case(17, whole=7, seconds=("3.00", "10.01"), check_s="10.01", budget="OVER")

    def test_the_default_budget_of_lines(self):
        self.case(40000, inline=9, lines=None, budget="ok")
        self.case(40001, inline=9, lines=None, budget="OVER")

    def test_both_tables_name_total_test_and_non_test(self):
        with tempfile.TemporaryDirectory(prefix="check-budget-") as tmp:
            one_crate(Path(tmp), 25, inline=40, whole=40)
            for tsv, test_column in ((False, "test"), (True, "of_them_tests")):
                with self.subTest(tsv=tsv):
                    code, out, err = check_budget(Path(tmp), "--lines", "50", *(["--tsv"] if tsv else []))
                    self.assertEqual(code, 0, out + err)
                    header, crates, total, _ = parse(out, tsv)
                    for row in (dict(zip(header, crates[0])), dict(zip(header, total))):
                        self.assertEqual((row["total"], row[test_column], row["non_test"]), ("105", "80", "25"))

    def test_the_docstring_says_the_line_budget_excludes_tests(self):
        doc = ast.get_docstring(ast.parse(TOOL.read_text(encoding="utf-8")))
        first = doc.splitlines()[0]
        self.assertIn("under 40,000 non-test lines of Rust (tests excluded)", first)
        self.assertIn("its own check under 10 seconds", first)
        self.assertIn("a crate's tests never count against its 40,000 lines", " ".join(doc.split()))
        self.assertRegex(doc, r"--lines N +the budget of non-test lines \(default 40000\)")
        self.assertRegex(doc, r"--seconds S +the budget of seconds \(default 10\)")
        for flag in ("--help", "-h"):
            with self.subTest(flag=flag):
                code, out, err = run([sys.executable, "-I", "-B", str(TOOL), flag])
                self.assertEqual(code, 0, err)
                self.assertIn(first, out)

    def test_a_workspace_that_cannot_be_read_exits_2(self):
        with tempfile.TemporaryDirectory(prefix="check-budget-") as tmp:
            code, out, err = check_budget(Path(tmp))
            self.assertEqual((code, out), (2, ""))
            self.assertIn("no Cargo.toml", err)
            write(Path(tmp) / "Cargo.toml", ["[package]", 'name = "alone"', 'version = "0.1.0"'])
            code, out, err = check_budget(Path(tmp))
            self.assertEqual((code, out), (2, ""))
            self.assertIn("has no [workspace] table", err)

    def test_the_live_workspace_is_inside_the_budget(self):
        code, out, err = run([sys.executable, "-I", "tools/check_budget.py", "--workspace", "."], cwd=ROOT)
        self.assertEqual(code, 0, out[-3000:] + err)
        header, crates, total, after = parse(out, tsv=False)
        self.assertEqual((header, after), (HEADER, []))
        self.assertGreater(len(crates), 1)
        for name, lines, test, non_test, _check_s, budget in crates:
            with self.subTest(crate=name):
                self.assertLessEqual(0, int(test))
                self.assertLessEqual(int(test), int(lines))
                self.assertEqual(int(non_test), int(lines) - int(test))
                self.assertEqual(budget, "ok")
        self.assertEqual(total, ["total"] + [str(sum(int(row[k]) for row in crates)) for k in (1, 2, 3)])
        self.assert_aligned(out)


if __name__ == "__main__":
    unittest.main(verbosity=2)
