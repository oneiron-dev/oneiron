#!/usr/bin/env python3
"""Check that every test of a baseline is still there, by name, with the same state and ignore reason.

What it does
  Reads a baseline (`tools/baselines/trial-tests.tsv`: the trial core's 1,027 passing and 10 ignored tests since card T23 (1,026 and 11 at the end of the core wave; 1,019 and 18 when the trial was moved in), one row
  per test: target, test path, state, ignore reason) and the output of `cargo test --workspace --no-fail-fast`.
  A baseline test is found when a test of the same path (module path and function name) is in the target the cut
  sent it to, in the same state (ok or ignored) with the same ignore reason. The cut is the table MOVED below:
  the two rules of form are modules of core-base, and the Gate's tests sit in the Gate's three crates under the
  module path they had. A doc test is matched by the item it documents (its file and line change with a move).
  Tests that are new since the baseline are counted, not judged.

Arguments
  <cargo test log>     the output of `cargo test --workspace --no-fail-fast` (stdout and stderr together)
  --baseline FILE      default: tools/baselines/trial-tests.tsv beside this script
  --list-missing       print every baseline test that was not found

Exit codes
  0  every baseline test found in its state    1  a baseline test is missing, failed or changed state    2  bad input
"""
import os, re, sys

# baseline target -> (new targets it may be in, module prefix it got)
MOVED = {
    "core_fingerprint": (["core_base"], "fingerprint::"),
    "core_register": (["core_base"], "register::"),
    "core_gate": (["core_gate", "core_gate_read", "core_gate_bodies"], ""),
    "core_fingerprint[doc]": (["core-base[doc]", "core_base[doc]"], ""),
    # core-memory's integration tests are one test binary since the core wave (one link, not eight): a file is a module.
    "rows[tests/rows.rs]": (["memory[tests/memory/main.rs]"], "rows::"),
    "second_pass[tests/second_pass.rs]": (["memory[tests/memory/main.rs]"], "second_pass::"),
    "third_pass[tests/third_pass.rs]": (["memory[tests/memory/main.rs]"], "third_pass::"),
    "fourth_pass[tests/fourth_pass.rs]": (["memory[tests/memory/main.rs]"], "fourth_pass::"),
    "core_gate[doc]": (["core_gate[doc]", "core-gate[doc]", "core_gate_read[doc]", "core-gate-read[doc]", "core_gate_bodies[doc]", "core-gate-bodies[doc]"], ""),
}

def rows_of_log(path):
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    target, rows = "?", []
    for line in open(path, errors="replace"):
        m = re.match(r"\s+Running (\S+(?: \S+)?) \(target/\S+/deps/([A-Za-z0-9_]+)-[0-9a-f]+\)", line)
        if m:
            kind, binary = m.group(1), m.group(2)
            target = binary if kind.startswith("unittests") else f"{binary}[{kind}]"; continue
        m = re.match(r"\s+Doc-tests (\S+)", line)
        if m:
            target = f"{m.group(1)}[doc]"; continue
        m = re.match(r"test (.+?) \.\.\. (ok|FAILED|ignored)(?:, (.*))?$", line.rstrip("\n"))
        if m: rows.append((target, m.group(1), m.group(2), m.group(3) or ""))
    return rows

def doc_item(path):
    m = re.match(r"\S+ - (.+?) \(line \d+\)", path)
    return m.group(1).split("::")[-1] if m else path

def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    if "--help" in sys.argv or "-h" in sys.argv or len(args) < 1:
        print(__doc__); return 0 if len(args) < 1 and ("--help" in sys.argv or "-h" in sys.argv) else 2
    here = os.path.dirname(os.path.abspath(__file__))
    baseline = os.path.join(here, "baselines", "trial-tests.tsv")
    if "--baseline" in sys.argv: baseline = sys.argv[sys.argv.index("--baseline") + 1]; args = [a for a in args if a != baseline]
    base = [tuple((l.rstrip("\n").split("\t") + ["", "", "", ""])[:4]) for l in open(baseline) if l.strip()]
    new = rows_of_log(args[0])
    index = {}
    for t, p, s, r in new:
        key = (t.replace("-", "_"), doc_item(p) if t.endswith("[doc]") else p)
        index.setdefault(key, []).append((s, r))
    missing, changed, failed = [], [], [x for x in new if x[2] == "FAILED"]
    used = 0
    for t, p, s, r in base:
        targets, prefix = MOVED.get(t, ([t], ""))
        found = None
        for nt in targets:
            key = (nt.replace("-", "_"), doc_item(p) if t.endswith("[doc]") else prefix + p)
            if key in index: found = index[key]; break
        if found is None: missing.append((t, p)); continue
        used += 1
        if (s, r) not in found: changed.append((t, p, s, r, found[0]))
    print(f"baseline: {len(base)} tests ({sum(1 for b in base if b[2]=='ok')} ok, {sum(1 for b in base if b[2]=='ignored')} ignored)")
    print(f"this run: {len(new)} tests ({sum(1 for b in new if b[2]=='ok')} ok, {sum(1 for b in new if b[2]=='ignored')} ignored, {len(failed)} FAILED)")
    print(f"found by name in the same state: {used - len(changed)} of {len(base)}; missing: {len(missing)}; state or reason changed: {len(changed)}; new since the baseline: {len(new) - used}")
    if "--list-missing" in sys.argv or missing or changed:
        for t, p in missing[:60]: print(f"  MISSING  {t}  {p}")
        for t, p, s, r, got in changed[:60]: print(f"  CHANGED  {t}  {p}: was {s} {r!r}, is {got[0]} {got[1]!r}")
    for t, p, s, r in failed[:40]: print(f"  FAILED   {t}  {p}")
    return 1 if (missing or changed or failed) else 0

sys.exit(main())
