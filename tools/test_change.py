#!/usr/bin/env python3
"""test_change.py: run the tests a change reaches. The one command before a hand-in or a merge.

    python3 -I tools/test_change.py <crate> [<crate> ...]    the crates that changed
    python3 -I tools/test_change.py --since <commit>         the crates of the files changed since that commit (git:
                                                             committed, uncommitted and new files)
    python3 -I tools/test_change.py --after-merge            every pack's tests (also --all-packs); it reports and
                                                             never blocks
    python3 -I tools/test_change.py --self-test              the rule over a made-up graph of members; no cargo
    [--every-dependent]   the old reading: every pack that depends on a changed crate, not the canaries alone
    [--print]             print the cargo command and stop

The rule (the owner's ruling on tests of 1 Dec 2026: "Tests prove a promise or a door. They run after merge and
never block one."). Every pack's tests open the Gate and the host, so by the graph a change of the core reaches every
pack. Before a merge a change runs:
  - the tests of every changed crate and of every member that depends on it, directly or not, by a normal, a dev or
    a build dependency, EXCEPT packs;
  - of the packs that depend on it, the canary packs alone;
  - a changed pack's own tests. A change inside one pack therefore runs that pack's tests alone, and with them only
    the tests of a member that names that pack (a proof that uses it as its example), which nothing else would run.
A member that depends on nothing changed is not run (the crypto leaf's slow suite runs only when that leaf changes).
All packs' tests run after the merge (`--after-merge`): a failing pack is printed, and the exit code stays 0.

The canary packs are named in ONE place, `[workspace.metadata.tests]` of the root manifest, and read through
`cargo metadata`, as are the members, their dependencies and their layers. A pack is a member whose manifest says
`layer = "pack"` in `[package.metadata.order]`. Nothing here names a crate.

It prints the cargo command, cargo's output, and one last line: the members, the counts of tests passed, failed and
ignored, the wall seconds (build and run together) and the load of the machine.

Exit codes
  0  every test passed; or --after-merge ran (whatever the packs' tests said); or nothing changed in a member
  1  a test failed or cargo failed; with --after-merge only when cargo failed on something that is not a pack
  2  bad arguments, a crate that is no member, or no canary table in the root manifest
"""
import json
import os
import re
import subprocess
import sys
import time


def stop(message):
    print(message, file=sys.stderr)
    sys.exit(2)


def tests_reached(changed, deps, layers, canaries, every_dependent=False):
    """The members whose tests a change of the crates `changed` runs, sorted.

    `deps`: member -> the set of members it names (any kind); `layers`: member -> its layer; `canaries`: a set of
    packs. A pack is reached only when it changed itself or is a canary, unless `every_dependent` (the old reading).
    """
    changed = set(changed)
    up = set(changed)
    grew = True
    while grew:
        grew = False
        for name in deps:
            if name not in up and deps[name] & up:
                up.add(name)
                grew = True
    if every_dependent:
        return sorted(up)
    return sorted(n for n in up if layers[n] != "pack" or n in changed or n in canaries)


def graph_of(metadata):
    """From the JSON of `cargo metadata --no-deps`: (layers, deps, folders, canaries), each by member name."""
    pkgs = {p["name"]: p for p in metadata["packages"]}
    layers = {n: ((p.get("metadata") or {}).get("order") or {}).get("layer") for n, p in pkgs.items()}
    deps = {n: {d["name"] for d in p["dependencies"] if d["name"] in pkgs} for n, p in pkgs.items()}
    folders = {n: os.path.realpath(os.path.dirname(p["manifest_path"])) for n, p in pkgs.items()}
    canaries = ((metadata.get("metadata") or {}).get("tests") or {}).get("canary_packs")
    if canaries is None:
        stop("the root manifest has no `canary_packs` in [workspace.metadata.tests]")
    wrong = [c for c in canaries if layers.get(c) != "pack"]
    if wrong:
        stop(f"[workspace.metadata.tests] names {wrong} as canaries: no member with layer = \"pack\" has that name")
    return layers, deps, folders, set(canaries)


def changed_since(ws, commit, folders):
    """(members with a file changed since `commit`, changed files that belong to no member)."""
    files = []
    for args in (["diff", "--name-only", "--no-renames", "--relative", commit], ["ls-files", "--others", "--exclude-standard"]):
        p = subprocess.run(["git"] + args, cwd=ws, capture_output=True, text=True)
        if p.returncode != 0:
            stop(f"git {' '.join(args)} failed: {p.stderr.strip()}")
        files += p.stdout.split("\n")
    members, outside = set(), []
    for f in filter(None, files):
        full = os.path.join(ws, f)
        owners = [n for n, d in folders.items() if full.startswith(d + os.sep)]
        if owners:
            members.add(max(owners, key=lambda n: len(folders[n])))
        else:
            outside.append(f)
    return members, outside


def run_tests(ws, names):
    """Runs cargo test for `names`; (exit code, [passed, failed, ignored], members cargo names as failed, seconds)."""
    cmd = ["cargo", "test", "--no-fail-fast"] + [x for n in names for x in ("-p", n)]
    print("$ " + " ".join(cmd), flush=True)
    t0 = time.monotonic()
    p = subprocess.Popen(cmd, cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    lines = []
    for line in p.stdout:
        sys.stdout.write(line)
        lines.append(line)
    code = p.wait()
    out = "".join(lines)
    results = re.findall(r"test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored", out)
    counts = [sum(int(r[k]) for r in results) for k in range(3)]
    return code, counts, {"tests": set(re.findall(r"`-p (\S+) --", out)), "build": set(re.findall(r"could not compile `([^`]+)`", out))}, time.monotonic() - t0


def last_line(what, names, counts, seconds):
    load = " ".join(f"{x:.1f}" for x in os.getloadavg())
    print(f"{what}: {len(names)} member{'s' if len(names) != 1 else ''} ({' '.join(names)}): {counts[0]} passed, {counts[1]} failed, "
          f"{counts[2]} ignored in {seconds:.1f} s (load {load})")


def after_merge(ws, layers):
    packs = sorted(n for n in layers if layers[n] == "pack")
    no_build, failed, counts, seconds, code = [], set(), [0, 0, 0], 0.0, 0
    while True:  # a pack that does not compile stops cargo's build: it is set aside and the rest run again
        names = [p for p in packs if p not in no_build]
        code, c, named, s = run_tests(ws, names) if names else (0, [0, 0, 0], {"tests": set(), "build": set()}, 0.0)
        seconds += s
        new = sorted(n for n in named["build"] if n in names)
        if not new:
            counts, failed = c, named["tests"]
            break
        no_build += new
    last_line("after merge, every pack", packs, counts, seconds)
    for name in sorted(failed & set(packs)):
        print(f"FAILED (reported, blocks nothing): the tests of {name}")
    for name in no_build:
        print(f"FAILED (reported, blocks nothing): {name} does not compile")
    not_a_pack = sorted((failed | named["build"]) - set(packs))
    if not_a_pack or (code != 0 and not failed):
        print(f"cargo failed outside the packs: {' '.join(not_a_pack) or 'see its output above'}")
        return 1
    if not failed and not no_build:
        print("every pack's tests pass")
    return 0


def self_test():
    layers = {"core-low": "values", "core-top": "gate", "host": "host", "leaf-slow": "leaf", "leaf-used": "leaf",
              "pack-small": "pack", "pack-wire": "pack", "pack-third": "pack", "proof": "proof"}
    deps = {n: set() for n in layers}
    deps["core-low"] = {"leaf-used"}
    deps["core-top"] = {"core-low"}
    deps["host"] = {"core-top"}
    for pack in ("pack-small", "pack-wire", "pack-third"):
        deps[pack] = {"core-low", "core-top", "host"}  # the contract, and the Gate and the host for the tests
    deps["proof"] = {"core-top", "pack-small"}  # a proof that uses one pack as its example
    canaries = {"pack-small", "pack-wire"}
    core = ["core-low", "core-top", "host", "pack-small", "pack-wire", "proof"]
    cases = [
        ("a core crate reaches its dependents and the canaries, no other pack", ["core-low"], False, core),
        ("the top of the core reaches the host and the canaries", ["core-top"], False, core[1:]),
        ("a leaf under the core reaches the core and the canaries", ["leaf-used"], False, core + ["leaf-used"]),
        ("a pack that is no canary reaches itself alone", ["pack-third"], False, ["pack-third"]),
        ("a canary pack reaches itself alone", ["pack-wire"], False, ["pack-wire"]),
        ("a pack that a proof names reaches itself and that proof", ["pack-small"], False, ["pack-small", "proof"]),
        ("a core crate and a pack reach both readings together", ["core-top", "pack-third"], False, core[1:] + ["pack-third"]),
        ("a leaf nothing depends on reaches itself, and no canary", ["leaf-slow"], False, ["leaf-slow"]),
        ("the old reading reaches every pack", ["core-top"], True, core[1:] + ["pack-third"]),
    ]
    bad = 0
    for what, changed, every, want in cases:
        got = tests_reached(changed, deps, layers, canaries, every)
        ok = got == sorted(want)
        bad += not ok
        print(f"{'ok  ' if ok else 'FAIL'} {what}: {' '.join(changed)} -> {' '.join(got)}")
    print(f"self-test: {len(cases) - bad} of {len(cases)} hold")
    return 1 if bad else 0


def main(argv):
    a = argv[1:]
    if "-h" in a or "--help" in a:
        print(__doc__)
        return 0
    if "--self-test" in a:
        return self_test()
    since = None
    if "--since" in a:
        i = a.index("--since")
        if i + 1 == len(a):
            stop("--since needs a commit")
        since = a[i + 1]
        del a[i:i + 2]
    flags = {x for x in a if x.startswith("--")}
    crates = [x for x in a if not x.startswith("--")]
    unknown = flags - {"--after-merge", "--all-packs", "--every-dependent", "--print"}
    if unknown:
        stop(f"unknown argument {' '.join(sorted(unknown))} (--help prints the arguments)")
    ws = os.path.dirname(os.path.dirname(os.path.realpath(__file__)))
    md = subprocess.run(["cargo", "metadata", "--format-version", "1", "--no-deps"], cwd=ws, capture_output=True, text=True)
    if md.returncode != 0:
        stop(f"cargo metadata failed: {md.stderr.strip()}")
    layers, deps, folders, canaries = graph_of(json.loads(md.stdout))
    if flags & {"--after-merge", "--all-packs"}:
        if crates or since:
            stop("--after-merge runs every pack's tests: it takes no crate and no --since")
        if "--print" in flags:
            print("cargo test --no-fail-fast " + " ".join(f"-p {n}" for n in sorted(layers) if layers[n] == "pack"))
            return 0
        return after_merge(ws, layers)
    no_member = [c for c in crates if c not in layers]
    if no_member:
        stop(f"no member of this workspace: {' '.join(no_member)}")
    changed = set(crates)
    if since:
        members, outside = changed_since(ws, since, folders)
        changed |= members
        if outside:
            print(f"changed outside every member (they reach no test here): {' '.join(outside)}")
    if not changed:
        if not since:
            stop("name the crates that changed, or --since <commit>, or --after-merge (--help)")
        print("no member changed: no test to run")
        return 0
    names = tests_reached(changed, deps, layers, canaries, "--every-dependent" in flags)
    print(f"changed: {' '.join(sorted(changed))}")
    if "--print" in flags:
        print("cargo test --no-fail-fast " + " ".join(f"-p {n}" for n in names))
        return 0
    code, counts, named, seconds = run_tests(ws, names)
    last_line("the tests this change reaches", names, counts, seconds)
    if code != 0:
        print(f"FAILED: {' '.join(sorted(named['tests'] | named['build'])) or 'cargo (see its output above)'}")
    return 1 if code else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
