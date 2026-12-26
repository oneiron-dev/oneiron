#!/usr/bin/env python3
"""Check that every test of a baseline is still there, by name, with the same state and ignore reason.

What it does
  Reads a baseline (`tools/baselines/trial-tests.tsv`: the trial core's 1,028 passing and 9 ignored tests since card T23 is joined (1,027 and 10 before the join; 1,026 and 11 at the end of the core wave; 1,019 and 18 when the trial was moved in), one row
  per test: target, test path, state, ignore reason) and the output of `cargo test --workspace --no-fail-fast`.
  A baseline test is found when a test of the same path (module path and function name) is in the target the cut
  sent it to, in the same state (ok or ignored) with the same ignore reason. The cut is the table MOVED below:
  the two rules of form are modules of core-base, and the Gate's tests sit in the Gate's crates under the
  module path they had. A doc test is matched by the item it documents (its file and line change with a move).
  Tests that are new since the baseline are counted, not judged.

  A log of some members alone (before a merge). The output of `tools/test_change.py` holds a line
  `members run: <member>=<its test targets> ...`. When the log holds that line, the baseline tests of THOSE members
  are held by name and state, and the others are counted as not looked at. A baseline test that is not in the log
  is not looked at when no crate the cut may have sent it to ran. Where the cut may have sent it to one of several
  crates (the Gate's) and only some of them ran, the sources decide: it is not looked at when a crate that did
  not run still holds its name, and MISSING otherwise (it was in a crate that ran, and is gone). The whole
  workspace's log after the merge judges every baseline test. A log without that line is a whole workspace's log.

Arguments
  <cargo test log>     the output of `cargo test --workspace --no-fail-fast`, or of `tools/test_change.py` (stdout and
                       stderr together)
  --baseline FILE      default: tools/baselines/trial-tests.tsv beside this script
  --list-missing       print every baseline test that was not found
  --self-test          the two modes over fixed lines; no log, no baseline file

Exit codes
  0  every baseline test found in its state    1  a baseline test is missing, failed or changed state    2  bad input
"""
import os, re, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from test_change import members_run, ran_line  # noqa: E402  (the one place of the form of the `members run:` line)

# baseline target -> (new targets it may be in, module prefix it got)
MOVED = {
    "core_fingerprint": (["core_base"], "fingerprint::"),
    "core_register": (["core_base"], "register::"),
    "core_gate": (["core_gate", "core_gate_read", "core_gate_bodies", "core_gate_tests"], ""),
    "core_fingerprint[doc]": (["core-base[doc]", "core_base[doc]"], ""),
    # core-memory's integration tests are one test binary since the core wave (one link, not eight): a file is a module.
    "rows[tests/rows.rs]": (["memory[tests/memory/main.rs]"], "rows::"),
    "second_pass[tests/second_pass.rs]": (["memory[tests/memory/main.rs]"], "second_pass::"),
    "third_pass[tests/third_pass.rs]": (["memory[tests/memory/main.rs]"], "third_pass::"),
    "fourth_pass[tests/fourth_pass.rs]": (["memory[tests/memory/main.rs]"], "fourth_pass::"),
    # The stub of the notes pack is the test client since the core wave of 4 Dec 2026: the crate moved, its tests as they were.
    "pack_notes": (["proofs_test_client"], ""),
    "core_gate[doc]": (["core_gate[doc]", "core-gate[doc]", "core_gate_read[doc]", "core-gate-read[doc]", "core_gate_bodies[doc]", "core-gate-bodies[doc]"], ""),
}

def rows_of_log(lines):
    target, rows = "?", []
    for line in lines:
        m = re.match(r"\s+Running (\S+(?: \S+)?) \(.+/deps/([A-Za-z0-9_-]+)-[0-9a-f]+(?:\.exe)?\)", line)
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

def sources_hold():
    """holds(target, name): does the member of that target, in this script's workspace, hold `name` as a word in its Rust?"""
    texts = {}
    def holds(target, name):
        if not texts:
            from rust_workspace import Workspace, default_workspace_root
            texts[""] = Workspace(default_workspace_root(__file__))
        member = texts[""].member(target.split("[")[0].replace("_", "-"))
        if member is None: return True  # no member of that name: nothing says the test is gone
        if member.name not in texts:
            texts[member.name] = "\n".join(f.read_text(errors="replace") for f in texts[""].walk(member.folder, (".rs",)))
        return re.search(rf"\b{re.escape(name)}\b", texts[member.name]) is not None
    return holds

def judge(base, lines, list_missing=False, holds=lambda target, name: True):
    """The baseline's rows, a log's lines and what the sources hold in; (the lines to print, the exit code) out."""
    new, ran = rows_of_log(lines), members_run(lines)
    ran_targets = None if ran is None else {t.replace("-", "_") for own in ran.values() for t in own}
    index = {}
    for t, p, s, r in new:
        key = (t.replace("-", "_"), doc_item(p) if t.endswith("[doc]") else p)
        index.setdefault(key, []).append((s, r))
    missing, changed, failed = [], [], [x for x in new if x[2] == "FAILED"]
    used = not_run = 0
    for t, p, s, r in base:
        targets, prefix = MOVED.get(t, ([t], ""))
        found = None
        for nt in targets:
            key = (nt.replace("-", "_"), doc_item(p) if t.endswith("[doc]") else prefix + p)
            if key in index: found = index[key]; break
        if found is None:
            idle = [] if ran_targets is None else [nt for nt in targets if nt.replace("-", "_") not in ran_targets]
            name = (doc_item(p) if t.endswith("[doc]") else p).split("::")[-1]
            if idle and (len(idle) == len(targets) or any(holds(nt, name) for nt in idle)): not_run += 1
            else: missing.append((t, p))
            continue
        used += 1
        if (s, r) not in found: changed.append((t, p, s, r, found[0]))
    out = [f"baseline: {len(base)} tests ({sum(1 for b in base if b[2]=='ok')} ok, {sum(1 for b in base if b[2]=='ignored')} ignored)",
           f"this run: {len(new)} tests ({sum(1 for b in new if b[2]=='ok')} ok, {sum(1 for b in new if b[2]=='ignored')} ignored, {len(failed)} FAILED)"]
    if ran is not None:
        out.append(f"a log of {len(ran)} members ({' '.join(sorted(ran))}): {not_run} baseline tests of members that did not run were not looked at")
    out.append(f"found by name in the same state: {used - len(changed)} of {len(base) - not_run}; missing: {len(missing)}; state or reason changed: {len(changed)}; new since the baseline: {len(new) - used}")
    if list_missing or missing or changed:
        out += [f"  MISSING  {t}  {p}" for t, p in missing[:60]]
        out += [f"  CHANGED  {t}  {p}: was {s} {r!r}, is {got[0]} {got[1]!r}" for t, p, s, r, got in changed[:60]]
    out += [f"  FAILED   {t}  {p}" for t, p, s, r in failed[:40]]
    return out, 1 if (missing or changed or failed) else 0

def self_test():
    base = [("alpha", "tests::holds", "ok", ""), ("alpha", "tests::waits", "ignored", "slow"), ("beta", "tests::holds", "ok", ""),
            ("walk[tests/walk.rs]", "walks", "ok", ""), ("core_gate", "tests::judges", "ok", "")]
    run = lambda kind, binary: f"     Running {kind} (target/debug/deps/{binary}-0123456789abcdef)"
    alpha = [run("unittests src/lib.rs", "alpha"), "test tests::holds ... ok", "test tests::waits ... ignored, slow"]
    beta = [run("unittests src/lib.rs", "beta"), "test tests::holds ... ok", run("tests/walk.rs", "walk"), "test walks ... ok"]
    gate = [run("unittests src/lib.rs", "core_gate_read"), "test tests::judges ... ok"]
    some = lambda *members: [ran_line(sorted(m for m, _ in members), dict(members))]
    a, b = ("alpha", ["alpha", "alpha[doc]"]), ("beta", ["beta", "walk[tests/walk.rs]"])
    top, all_gate = ("core-gate", ["core_gate"]), [("core-gate", ["core_gate"]), ("core-gate-read", ["core_gate_read"]), ("core-gate-bodies", ["core_gate_bodies"]), ("core-gate-tests", ["core_gate_tests"])]
    gone, in_read = (lambda target, name: False), (lambda target, name: target == "core_gate_read")
    cases = [  # what, the log's lines, exit code, missing, not looked at (None: a whole workspace's log)
        ("the whole workspace, every baseline test there", alpha + beta + gate, 0, 0, None),
        ("the whole workspace, a crate's tests gone: MISSING", alpha + gate, 1, 2, None),
        ("the whole workspace, an ignored test now runs: CHANGED", alpha[:2] + ["test tests::waits ... ok"] + beta + gate, 1, 0, None),
        ("some members: the tests of a crate that did not run are not looked at", some(a) + alpha, 0, 0, 3),
        ("some members: a baseline test of a crate that ran is MISSING", some(a) + alpha[:2], 1, 1, 3),
        ("some members: a test file of a crate that ran is gone: MISSING", some(a, b) + alpha + beta[:2], 1, 1, 1),
        ("some members: a state that changed in a crate that ran", some(a) + alpha[:2] + ["test tests::waits ... ok"], 1, 0, 3),
        ("some members: a failed test", some(a) + [alpha[0], "test tests::holds ... FAILED", alpha[2]], 1, 0, 3),
        ("some members: a test the cut sent to one of three crates, held by one that did not run: not looked at", some(a, top) + alpha, 0, 0, 3, in_read),
        ("some members: the same test, held by no crate that did not run: MISSING", some(a, top) + alpha, 1, 1, 2, gone),
        ("some members: none of the three crates ran: not looked at, the sources are not asked", some(a) + alpha, 0, 0, 3, gone),
        ("some members: the same test, all the Gate's crates ran and none holds it: MISSING", some(a, *all_gate) + alpha, 1, 1, 2),
        ("some members: the same test, found in the crate the cut sent it to", some(*all_gate) + gate, 0, 0, 4),
        ("non-literal CARGO_TARGET_DIR and .exe suffix still match baseline", [
            "     Running unittests src/lib.rs (../target-row-after-landing/debug/deps/alpha-0123456789abcdef)",
            "test tests::holds ... ok",
            "test tests::waits ... ignored, slow",
            "     Running unittests src/lib.rs (/var/tmp/cargo-out/debug/deps/beta-0123456789abcdef.exe)",
            "test tests::holds ... ok",
            "     Running tests/walk.rs (../target-row-after-landing/debug/deps/walk-0123456789abcdef)",
            "test walks ... ok",
            "     Running unittests src/lib.rs (../target-row-after-landing/debug/deps/core_gate_read-0123456789abcdef)",
            "test tests::judges ... ok",
        ], 0, 0, None),
    ]
    held = []
    for what, lines, code, missing, not_run, *holds in cases:
        out, got = judge(base, lines, False, *holds)
        said = [l for l in out if l.startswith("a log of")]
        ok = (got == code and any(l.startswith("found by name") and f"missing: {missing};" in l for l in out)
              and (not said if not_run is None else bool(said) and f": {not_run} baseline tests" in said[0]))
        held.append(ok)
        print(f"{'ok  ' if ok else 'FAIL'} {what}: exit {got}")
    print(f"self-test: {sum(held)} of {len(held)} hold")
    return 0 if all(held) else 1

def main():
    if "--self-test" in sys.argv: return self_test()
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    if "--help" in sys.argv or "-h" in sys.argv or len(args) < 1:
        print(__doc__); return 0 if len(args) < 1 and ("--help" in sys.argv or "-h" in sys.argv) else 2
    here = os.path.dirname(os.path.abspath(__file__))
    baseline = os.path.join(here, "baselines", "trial-tests.tsv")
    if "--baseline" in sys.argv: baseline = sys.argv[sys.argv.index("--baseline") + 1]; args = [a for a in args if a != baseline]
    base = [tuple((l.rstrip("\n").split("\t") + ["", "", "", ""])[:4]) for l in open(baseline) if l.strip()]
    out, code = judge(base, open(args[0], errors="replace").read().split("\n"), "--list-missing" in sys.argv, sources_hold())
    print("\n".join(out))
    return code

sys.exit(main())
