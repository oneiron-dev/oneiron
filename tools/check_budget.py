#!/usr/bin/env python3
"""Check the budget of every crate: under 40,000 lines of Rust, and its own check under 10 seconds.

What it does
  Counts the lines of the `*.rs` files of every member (read from the manifests; no cargo needed) and reads the last
  row of each crate in `target/figures/crate_seconds.tsv`, which `tools/crate_seconds.sh` writes on the measuring
  machine. A crate over either number is cut before more code enters it (the plan of the move, part 1).

Arguments
  --workspace PATH   the workspace root (default: the folder above this tools folder)
  --lines N          the budget of lines (default 40000)      --seconds S   the budget of seconds (default 10)
  --tsv              print the table as tab separated values

Exit codes
  0  every crate inside both budgets (a crate with no measured seconds is inside)    1  a crate is over    2  the workspace cannot be read
"""
import os, sys
from pathlib import Path
here = Path(__file__).resolve().parent
sys.path.insert(0, str(here))
import rust_workspace as rw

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
        tests[f.member.name] = tests.get(f.member.name, 0) + sum(1 for x in flags[1:] if x)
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
    rows = [("crate", "rust_lines", "of_them_tests", "check_s", "budget")]
    for m in ws.members:
        n, s = lines.get(m.name, 0), seconds.get(m.name)
        bad = n > max_lines or (s is not None and s > max_seconds)
        if bad: over.append(m.name)
        rows.append((m.name, str(n), str(tests.get(m.name, 0)), "-" if s is None else f"{s:.2f}", "OVER" if bad else "ok"))
    rows.append(("total", str(sum(lines.values())), str(sum(tests.values())), "", ""))
    for r in rows:
        print("\t".join(r) if sep else f"{r[0]:22} {r[1]:>10} {r[2]:>14} {r[3]:>8}  {r[4]}")
    if over:
        print(f"over the budget ({max_lines} lines, {max_seconds:g} s): {', '.join(over)}")
    return 1 if over else 0

sys.exit(main())
