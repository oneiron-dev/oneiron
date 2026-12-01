#!/usr/bin/env python3
"""test_change.py: run the tests a change reaches. The one command before a hand-in or a merge.

    python3 -I tools/test_change.py <crate> [<crate> ...]    the crates that changed
    python3 -I tools/test_change.py --since <commit>         the crates of the files changed since that commit (git:
                                                             committed, uncommitted and new files). A change of the
                                                             root `Cargo.toml`, of `Cargo.lock` or of
                                                             `rust-toolchain.toml` rebuilds every member: it counts
                                                             as a change of every member that is no pack. Any other
                                                             file outside every member reaches no test and is printed
    python3 -I tools/test_change.py --after-merge            every pack's tests (also --all-packs); it reports and
                                                             never blocks
    python3 -I tools/test_change.py --self-test              the rule, the files --since counts, the verdict of
                                                             --after-merge and the `members run:` line, over made-up
                                                             members and fixed lines; no cargo
    [--every-dependent]   the old reading: every pack that depends on a changed crate, not the canaries alone
    [--print]             print the cargo command and stop

The rule (the owner's ruling on tests of 1 Dec 2026: "Tests prove a promise or a door. They run after merge and
never block one."). Every pack's tests open the Gate and the host, so by the graph a change of the core reaches every
pack. Before a merge a change runs:
  - the tests of every changed crate and of every member that depends on it, directly or not, by a normal, a dev or
    a build dependency, EXCEPT packs;
  - of the packs that depend on it, the canary packs alone;
  - a changed pack's own tests. A change inside one pack therefore runs that pack's tests, and with them the tests of
    a member that is no pack and names that pack: a proof that uses a pack as its example depends on it, and its
    tests prove that pack through the Gate.
A member that depends on nothing changed is not run (the crypto leaf's slow suite runs only when that leaf changes).
All packs' tests run after the merge (`--after-merge`): a failing pack is printed, and the exit code stays 0.

The canary packs are named in ONE place, `[workspace.metadata.tests]` of the root manifest, and read through
`cargo metadata`, as are the members, their dependencies and their layers. A pack is a member whose manifest says
`layer = "pack"` in `[package.metadata.order]`. Nothing here names a crate.

It prints the cargo command, one line `members run: <member>=<its test targets> ...`, cargo's output, and one last
line: the members, the counts of tests passed, failed and ignored, the wall seconds (build and run together) and the
load of the machine. Keep the output as a log: `tools/check_test_names.py <log>` reads the `members run:` line and
holds the baseline tests of those members by name and state.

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


ROOT_FILES = ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml")  # at the root: a change of one rebuilds every member
RAN = "members run:"


def test_targets(metadata):
    """Member -> its test targets, each named as `check_test_names.py` names a target of cargo's log."""
    out = {}
    for p in metadata["packages"]:
        folder = os.path.dirname(p["manifest_path"])
        own = [f"{t['name']}[{os.path.relpath(t['src_path'], folder)}]" if "test" in t["kind"] else t["name"]
               for t in p["targets"] if t.get("test")]
        out[p["name"]] = sorted(own + [f"{t['name']}[doc]" for t in p["targets"] if t.get("doctest")])
    return out


def ran_line(names, targets):
    """The one line that says which members ran, each with its test targets; `members_run` reads it back."""
    return RAN + " " + " ".join(f"{n}={','.join(targets[n])}" for n in names)


def members_run(lines):
    """Member -> its test targets, from every `members run:` line of a log; None when the log holds no such line."""
    ran = None
    for line in lines:
        if line.startswith(RAN):
            ran = ran or {}
            for word in line[len(RAN):].split():
                name, _, own = word.partition("=")
                ran[name] = [t for t in own.split(",") if t]
    return ran


def members_changed(files, ws, folders, layers):
    """(members the changed `files` change, the root files among them, the files left out: they reach no test).

    A file belongs to the member whose folder holds it. A root file of ROOT_FILES changes every member that is no
    pack (the canaries follow by the rule). Any other file outside every member is left out.
    """
    members, root, left_out = set(), [], []
    for f in filter(None, files):
        owners = [n for n, d in folders.items() if os.path.join(ws, f).startswith(d + os.sep)]
        if f in ROOT_FILES:
            root.append(f)
            members |= {n for n in layers if layers[n] != "pack"}
        elif owners:
            members.add(max(owners, key=lambda n: len(folders[n])))
        else:
            left_out.append(f)
    return members, root, left_out


def changed_files(ws, commit):
    """The files changed since `commit`, relative to `ws`: committed, uncommitted and new."""
    files = []
    for args in (["diff", "-z", "--name-only", "--no-renames", "--relative", commit], ["ls-files", "-z", "--others", "--exclude-standard"]):
        p = subprocess.run(["git"] + args, cwd=ws, capture_output=True, text=True, errors="replace")
        if p.returncode != 0:
            stop(f"git {' '.join(args)} failed: {p.stderr.strip()}")
        files += p.stdout.split("\0")
    return [f for f in files if f]


def cargo_command(names):
    return ["cargo", "test", "--locked", "--no-fail-fast"] + [x for n in names for x in ("-p", n)]


def test_counts(out):
    """[passed, failed, ignored], summed over every `test result:` line of cargo's output."""
    results = re.findall(r"test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored", out)
    return [sum(int(r[k]) for r in results) for k in range(3)]


def failed_members(out):
    """(members with a failed test, members that do not compile), as cargo's output names them."""
    return set(re.findall(r"`-p (\S+) --", out)), set(re.findall(r"could not compile `([^`]+)`", out))


def run_tests(ws, names, targets):
    """Runs cargo test for `names`, printing as it goes; (cargo's exit code, its output, seconds)."""
    print("$ " + " ".join(cargo_command(names)))
    print(ran_line(names, targets), flush=True)
    t0 = time.monotonic()
    p = subprocess.Popen(cargo_command(names), cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    lines = []
    for line in p.stdout:
        sys.stdout.write(line)
        lines.append(line)
    return p.wait(), "".join(lines), time.monotonic() - t0


def last_line(what, names, counts, seconds):
    load = " ".join(f"{x:.1f}" for x in os.getloadavg())
    print(f"{what}: {len(names)} member{'s' if len(names) != 1 else ''} ({' '.join(names)}): {counts[0]} passed, {counts[1]} failed, "
          f"{counts[2]} ignored in {seconds:.1f} s (load {load})")


def after_merge_verdict(out, cargo_code, packs, set_aside=()):
    """The verdict of one after-merge run, from values alone.

    In: cargo's output and exit code, the packs, the packs set aside before this run because they do not compile.
    Out: (exit code, packs with a failed test, packs that do not compile, what failed and is no pack). The exit code
    is 0 whatever the packs say; 1 when something that is no pack failed, or cargo failed and named nothing.
    """
    tests, build = failed_members(out)
    not_a_pack = sorted((tests | build) - set(packs))
    code = 1 if not_a_pack or (cargo_code != 0 and not tests and not build) else 0
    return code, sorted(tests & set(packs)), sorted(set(set_aside) | (build & set(packs))), not_a_pack


def after_merge(ws, layers, targets):
    packs = sorted(n for n in layers if layers[n] == "pack")
    no_build, seconds = [], 0.0
    while True:  # a pack that does not compile stops cargo's build: it is set aside and the rest run again
        names = [p for p in packs if p not in no_build]
        cargo_code, out, s = run_tests(ws, names, targets) if names else (0, "", 0.0)
        seconds += s
        code, failed, now_no_build, not_a_pack = after_merge_verdict(out, cargo_code, packs, no_build)
        if now_no_build == no_build or not_a_pack:
            break
        no_build = now_no_build
    last_line("after merge, every pack", packs, test_counts(out), seconds)
    for name in failed:
        print(f"FAILED (reported, blocks nothing): the tests of {name}")
    for name in now_no_build:
        print(f"FAILED (reported, blocks nothing): {name} does not compile")
    if code:
        print(f"cargo failed outside the packs: {' '.join(not_a_pack) or 'see its output above'}")
    elif not failed and not now_no_build:
        print("every pack's tests pass")
    return code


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
    held = []

    def case(what, shown, got, want):
        held.append(got == want)
        print(f"{'ok  ' if got == want else 'FAIL'} {what}: {shown} -> {got}")

    for what, changed, every, want in cases:
        case(what, " ".join(changed), " ".join(tests_reached(changed, deps, layers, canaries, every)), " ".join(sorted(want)))

    # --since: which members a changed file changes (a made-up root; every member's folder has its name)
    folders = {n: os.path.join(os.sep, "w", n) for n in layers}
    no_pack = {n for n in layers if layers[n] != "pack"}
    for root_file in ROOT_FILES:
        members, root, left_out = members_changed([root_file], os.path.join(os.sep, "w"), folders, layers)
        case("a root file that rebuilds every member changes every member that is no pack, and the canaries follow",
             root_file, (tests_reached(members, deps, layers, canaries), root, left_out),
             (sorted(no_pack | canaries), [root_file], []))
    for other in ("NOTES.md", ".gitattributes", os.path.join("tools", "Cargo.toml")):
        case("any other file outside every member reaches no test and is named as left out", other,
             members_changed([other], os.path.join(os.sep, "w"), folders, layers), (set(), [], [other]))
    case("a member's own manifest and a file of its folder change that member alone", "host/Cargo.toml host/src/lib.rs",
         members_changed([os.path.join("host", "Cargo.toml"), os.path.join("host", "src", "lib.rs")], os.path.join(os.sep, "w"), folders, layers),
         ({"host"}, [], []))

    # --after-merge: the verdict over fixed lines of cargo's output (exit code, failed tests, no build, no pack)
    packs = ["pack-small", "pack-third", "pack-wire"]
    test_fails = "test result: FAILED. 3 passed; 1 failed; 0 ignored;\nerror: test failed, to rerun pass `-p pack-wire --lib`\n"
    no_compile = "error: could not compile `pack-third` (lib test) due to 1 previous error\n"
    for what, out, cargo_code, want in [
        ("every pack passes: exit 0", "test result: ok. 4 passed; 0 failed; 0 ignored;\n", 0, (0, [], [], [])),
        ("a pack's test fails: reported, exit 0", test_fails, 101, (0, ["pack-wire"], [], [])),
        ("a pack does not compile: reported, exit 0", no_compile, 101, (0, [], ["pack-third"], [])),
        ("a member that is no pack does not compile: exit 1", "error: could not compile `core-top` (lib) due to 2 previous errors\n", 101,
         (1, [], [], ["core-top"])),
        ("a member that is no pack fails a test: exit 1", "error: test failed, to rerun pass `-p proof --test walk`\n", 101, (1, [], [], ["proof"])),
        ("cargo fails and names nothing (a stale lock file): exit 1", "error: the lock file needs to be updated but --locked was passed\n", 101,
         (1, [], [], [])),
    ]:
        case(what, repr(out.strip().splitlines()[-1]), after_merge_verdict(out, cargo_code, packs), want)
    case("a pack set aside in an earlier run stays named when the rest pass", "set aside pack-third",
         after_merge_verdict("test result: ok. 4 passed; 0 failed; 0 ignored;\n", 0, packs, ["pack-third"]), (0, [], ["pack-third"], []))
    case("the counts are summed over every result line", "two result lines",
         test_counts(test_fails + "test result: ok. 2 passed; 0 failed; 5 ignored;\n"), [5, 1, 5])

    # the line that names what ran: written and read back
    targets = {"core-low": ["core_low", "core_low[doc]", "walk[tests/walk.rs]"], "host": []}
    case("the line of the members run reads back as written", "core-low host",
         members_run(["$ cargo test\n", ran_line(["core-low", "host"], targets) + "\n"]), targets)
    case("a log without that line is a whole workspace's log", "no line", members_run(["test a ... ok\n"]), None)
    print(f"self-test: {sum(held)} of {len(held)} hold")
    return 0 if all(held) else 1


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
    metadata = json.loads(md.stdout)
    layers, deps, folders, canaries = graph_of(metadata)
    targets = test_targets(metadata)
    if flags & {"--after-merge", "--all-packs"}:
        if crates or since:
            stop("--after-merge runs every pack's tests: it takes no crate and no --since")
        if "--print" in flags:
            print(" ".join(cargo_command(sorted(n for n in layers if layers[n] == "pack"))))
            return 0
        return after_merge(ws, layers, targets)
    no_member = [c for c in crates if c not in layers]
    if no_member:
        stop(f"no member of this workspace: {' '.join(no_member)}")
    changed = set(crates)
    if since:
        members, root, left_out = members_changed(changed_files(ws, since), ws, folders, layers)
        changed |= members
        if root:
            print(f"changed at the root (every member that is no pack counts as changed): {' '.join(root)}")
        if left_out:
            print(f"left out, changed outside every member (they reach no test here): {' '.join(left_out)}")
    if not changed:
        if not since:
            stop("name the crates that changed, or --since <commit>, or --after-merge (--help)")
        print("no member changed: no test to run")
        return 0
    names = tests_reached(changed, deps, layers, canaries, "--every-dependent" in flags)
    print(f"changed: {' '.join(sorted(changed))}")
    if "--print" in flags:
        print(" ".join(cargo_command(names)))
        return 0
    code, out, seconds = run_tests(ws, names, targets)
    last_line("the tests this change reaches", names, test_counts(out), seconds)
    if code != 0:
        print(f"FAILED: {' '.join(sorted(set().union(*failed_members(out)))) or 'cargo (see its output above)'}")
    return 1 if code else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
