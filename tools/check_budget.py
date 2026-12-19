#!/usr/bin/env python3
"""Check the budget of every crate: under 40,000 non-test lines of Rust (tests excluded), and its own check under 10 seconds.

What it does
  Counts the lines of the `*.rs` files of every member (read from the manifests; no cargo needed) and, of them, the
  lines of test code as `rust_workspace.py` marks them: items under `#[cfg(test)]` and the files such an item pulls in,
  files named `tests*.rs`, files under a `tests/`, `benches/` or `examples/` folder. The line budget counts the
  non-test lines alone (the total less the tests): a crate's tests never count against its 40,000 lines. The seconds
  are the last row of each crate in `target/figures/crate_seconds.tsv`, which `tools/crate_seconds.sh` writes on the
  measuring machine. A crate over either number is cut before more code enters it (the plan of the move, part 1).

Arguments
  --workspace PATH   the workspace root (default: the folder above this tools folder)
  --lines N          the budget of non-test lines (default 40000)      --seconds S   the budget of seconds (default 10)
  --tsv              print the table as tab separated values

Output
  One row per crate: `crate`; `total`, every line of its Rust; `test` (`of_them_tests` with --tsv), the lines of test
  code among them; `non_test`, the total less the tests, which the line budget counts; `check_s` ("-" when not
  measured); `budget`, `ok` or `OVER`. Then the row `total` with the sums of the three counts of lines.

Exit codes
  0  every crate inside both budgets (a crate with no measured seconds is inside)    1  a crate is over    2  the workspace cannot be read
"""
import os, sys
from pathlib import Path
here = Path(__file__).resolve().parent
sys.path.insert(0, str(here))
import rust_workspace as rw

def print_table(rows, sep):
    """Each row joined by `sep`; without one, every column as wide as its widest cell, the crate to the left, the
    numbers to the right and the budget last, so that the crates and the row `total` line up."""
    if sep:
        for r in rows: print(sep.join(r))
        return
    widths = [max(len(r[k]) for r in rows) for k in range(len(rows[0]))]
    for r in rows:
        cells = [r[0].ljust(widths[0])] + [c.rjust(w) for c, w in zip(r[1:-1], widths[1:-1])] + [r[-1]]
        print("  ".join(cells).rstrip())

def main():
    a = sys.argv[1:]
    if "--help" in a or "-h" in a:
        print(__doc__); return 0
    def opt(name, default):
        return a[a.index(name) + 1] if name in a else default
    root = Path(opt("--workspace", str(here.parent))).resolve()
    max_lines, max_seconds = int(opt("--lines", "40000")), float(opt("--seconds", "10"))
    try:
        ws = rw.Workspace(root)
    except SystemExit as e:
        print(e, file=sys.stderr); return 2
    lines, tests = {}, {}
    for f in ws.rust_files():
        if f.member is None: continue
        n = f.text.count("\n")
        lines[f.member.name] = lines.get(f.member.name, 0) + n
        flags = f.test_lines()
        # Lines 1..n are the n lines counted above; the flag past the last line break (the empty end of a test file)
        # is no line of the total, so a crate's tests never outnumber its lines.
        tests[f.member.name] = tests.get(f.member.name, 0) + sum(1 for x in flags[1:n + 1] if x)
    seconds = {}
    tsv = root / "target" / "figures" / "crate_seconds.tsv"
    if tsv.is_file():
        for row in tsv.read_text().split("\n")[1:]:
            c = row.split("\t")
            if len(c) >= 2 and c[1]:
                try: seconds[c[0]] = float(c[1])
                except ValueError: pass
    over = []
    sep = "\t" if "--tsv" in a else None
    rows = [("crate", "total", "of_them_tests" if sep else "test", "non_test", "check_s", "budget")]
    for m in ws.members:
        total, test_n, s = lines.get(m.name, 0), tests.get(m.name, 0), seconds.get(m.name)
        non_test = total - test_n
        bad = non_test > max_lines or (s is not None and s > max_seconds)
        if bad: over.append(m.name)
        rows.append((m.name, str(total), str(test_n), str(non_test), "-" if s is None else f"{s:.2f}",
                     "OVER" if bad else "ok"))
    all_lines, all_tests = sum(lines.values()), sum(tests.values())
    rows.append(("total", str(all_lines), str(all_tests), str(all_lines - all_tests), "", ""))
    print_table(rows, sep)
    if over:
        print(f"over the budget ({max_lines} non-test lines, {max_seconds:g} s): {', '.join(over)}")
    return 1 if over else 0

sys.exit(main())
