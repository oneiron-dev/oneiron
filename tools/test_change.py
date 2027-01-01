#!/usr/bin/env python3
"""test_change.py: run the tests a change reaches. The one command before a hand-in or a merge.

    python3 -I tools/test_change.py <crate> [<crate> ...]    the crates that changed
    python3 -I tools/test_change.py --since <commit>         the crates of the files changed since that commit (git:
                                                             committed, uncommitted and new files). A change of the
                                                             root `Cargo.toml`, of `Cargo.lock` or of
                                                             `rust-toolchain.toml` rebuilds every member: it counts
                                                             as a change of every member that is no pack. A shared
                                                             Rust source changes each member that includes it.
                                                             Files reaching no test are printed
    python3 -I tools/test_change.py --after-merge            every pack's tests (also --all-packs); it reports and
                                                             never blocks
    python3 -I tools/test_change.py --self-test              the rule, the files --since counts, the verdict of
                                                             --after-merge, the `members run:` line and the run
                                                             side by side, over made-up members and fixed lines;
                                                             no cargo
    [--every-dependent]   the old reading: every pack that depends on a changed crate, not the canaries alone
    [--jobs N]            how many test programs run at the same time (default: half the threads this process may
                          use, at least 1); 1 runs them one after another, in cargo's order
    [--print]             print the cargo commands and stop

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

How it runs them. `cargo test -p a -p b` builds side by side and then runs the test programs one after another, so a
change pays the sum of its members' tests. Here:
  1. ONE build of everything: `cargo test --no-run` for the members (a build fault is told once, and stops the run);
     cargo names the test programs it built (`--message-format=json-render-diagnostics`). A build cache spoiled by a
     full disk is the one fault it mends: when rust-lld finds a crate's archive without its own hidden symbols
     (`undefined hidden symbol`, `in archive .../lib<crate>-<hash>.rlib`), cargo still counts that archive fresh and
     every later link of it fails the same way; those crates are cleaned (`cargo clean -p`, an outside crate's archive
     removed) and the build runs again, at most once for each crate, saying so.
  2. The test programs run side by side, at most `--jobs` at a time, each as cargo runs it: in its member's folder,
     with `CARGO_MANIFEST_DIR` and the `CARGO_PKG_*` of the member. Every program runs to its end whatever the others
     say (the meaning of `--no-fail-fast`). Each program's output is kept and printed whole, under the `Running` line
     cargo prints, in cargo's order: a member's programs stay together and nothing is mixed line by line. A program
     that fails is followed by cargo's own line `error: test failed, to rerun pass `-p <member> ...``.
  3. The doc tests run as before, by cargo: ONE `cargo test --doc` for the same members. With `--jobs 1` it runs
     after the programs (the order of `cargo test`); otherwise it takes one of the places and starts with them. Its
     output is printed last.
Two members' tests that share a fixed port, folder or file name pass one after another and fail side by side: run
with `--jobs 1` to tell such a pair from a real fault.

It prints the cargo commands, one line `members run: <member>=<its test targets> ...`, the output, one line with the
seconds of the build and of the run, the places and the slowest programs, and one last line: the members, the counts
of tests passed, failed and ignored, the wall seconds (build and run together) and the load of the machine. Keep the
output as a log: `tools/check_test_names.py <log>` reads the `members run:` line and holds the baseline tests of those
members by name and state.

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
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from rust_workspace import SKIPPED_FOLDER_NAMES, mask_rust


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


def build_selection(names, metadata):
    """The members one build selects for the tests of `names` (which alone run), sorted.

    Cargo unifies features over the members ONE command selects. So the build and the doc tests select, beside
    `names`: every member that turns a feature of another member on when that member is built (core-gate-tests turns
    on the feature of core-gate that opens its steps to those tests), and the member named by `unify_features_with`
    in the root manifest's `[workspace.metadata.tests]`, which names the outside crates with the workspace's features
    (tools/workspace_hack.py).
    Left out, a selection builds those crates again in another variant than `cargo test --workspace` and the other
    selections do, and every crate above them with it: measured on the builders' host, the doc tests of a change below
    the Gate built core-gate and every crate above it a second time in the same run.
    """
    pkgs = {p["name"]: p for p in metadata["packages"]}
    unifier = ((metadata.get("metadata") or {}).get("tests") or {}).get("unify_features_with")
    chosen = set(names) | ({unifier} if unifier in pkgs else set())
    while True:
        built, todo = set(chosen), [d["name"] for n in chosen for d in pkgs[n]["dependencies"] if d["name"] in pkgs]
        while todo:  # the members it builds: every dependency of a chosen one, then normal and build ones below
            n = todo.pop()
            if n not in built:
                built.add(n)
                todo += [d["name"] for d in pkgs[n]["dependencies"] if d["name"] in pkgs and d.get("kind") != "dev"]
        more = {n for n, p in pkgs.items() if n not in chosen and any(d["name"] in built and d.get("features") for d in p["dependencies"])}
        if not more:
            return sorted(chosen)
        chosen |= more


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


def rust_inclusions(ws):
    """Index file-to-file links, including shared sources that do not belong to a crate."""
    reference = re.compile(r'(?:#\s*\[\s*path\s*=\s*|\binclude\s*!\s*[({\[]\s*)(?:r#*)?"([^"]+)"')
    users = {}
    for directory, dirs, names in os.walk(ws):
        dirs[:] = [d for d in dirs if not d.startswith(".") and d not in SKIPPED_FOLDER_NAMES]
        for name in names:
            if not name.endswith(".rs"):
                continue
            source = Path(directory, name)
            text = source.read_text(encoding="utf-8", errors="replace")
            if "path" not in text and "include" not in text:
                continue
            code = None
            for match in reference.finditer(text):
                if code is None:
                    code = mask_rust(text)
                if not code[match.start()].isspace():
                    target = os.path.normpath(os.path.join(directory, match[1]))
                    users.setdefault(target, set()).add(str(source))
    return users


def rust_consumers(path, users):
    seen, pending = set(), [path]
    while pending:
        current = pending.pop()
        if current not in seen:
            seen.add(current)
            pending.extend(users.get(current, ()))
    return seen


def members_changed(files, ws, folders, layers):
    """(members the changed `files` change, the root files among them, the files left out: they reach no test).

    A file belongs to the member whose folder holds it. A root file of ROOT_FILES changes every member that is no
    pack (the canaries follow by the rule). A Rust source also belongs to members that include it, even through another file.
    """
    ws = os.path.realpath(ws)
    files = list(filter(None, files))
    users = rust_inclusions(ws) if any(f.endswith(".rs") for f in files) else {}
    members, root, left_out = set(), [], []
    for f in files:
        if f in ROOT_FILES:
            root.append(f)
            members |= {n for n in layers if layers[n] != "pack"}
            continue
        reached = set()
        for path in rust_consumers(os.path.join(ws, f), users):
            owners = [n for n, d in folders.items() if path.startswith(d + os.sep)]
            if owners:
                reached.add(max(owners, key=lambda n: len(folders[n])))
        if reached:
            members.update(reached)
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


def build_command(names):
    return ["cargo", "test", "--no-run", "--locked", "--message-format=json-render-diagnostics"] + [x for n in names for x in ("-p", n)]


def doc_command(names):
    return ["cargo", "test", "--doc", "--locked", "--no-fail-fast"] + [x for n in names for x in ("-p", n)]


def default_jobs():
    """How many test programs run at the same time when --jobs is not given: half the threads this process may use.

    A test program already runs its tests on every thread; half leaves the programs room and still lets the long
    ones overlap.
    """
    try:
        threads = len(os.sched_getaffinity(0))
    except AttributeError:
        threads = os.cpu_count() or 1
    return max(1, threads // 2)


def test_counts(out):
    """[passed, failed, ignored], summed over every `test result:` line of the output."""
    results = re.findall(r"test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored", out)
    return [sum(int(r[k]) for r in results) for k in range(3)]


def failed_members(out):
    """(members with a failed test, members that do not compile), as cargo's lines name them."""
    return set(re.findall(r"`-p (\S+) --", out)), set(re.findall(r"could not compile `([^`]+)`", out))


# The variable of the loader's search path, as cargo sets it for a test program it runs.
DYLIB_VAR = {"darwin": "DYLD_FALLBACK_LIBRARY_PATH", "win32": "PATH"}.get(sys.platform, "LD_LIBRARY_PATH")


def toolchain_libdir(ws):
    """The folder of the toolchain's own libraries (`rustc --print target-libdir`, under the workspace's pin)."""
    p = subprocess.run(["rustc", "--print", "target-libdir"], cwd=ws, capture_output=True, text=True)
    return p.stdout.strip() if p.returncode == 0 else ""


def programs_built(json_lines, packages, ws, names, libdir=""):
    """The test programs one `cargo test --no-run` built for the members `names`, in cargo's order of running.

    `json_lines`: cargo's standard output; `packages`: the packages of `cargo metadata`. One dict for each program:
    `member`, `title` (what cargo prints after `Running`), `rerun` (cargo's words to run it again), `argv`, `cwd`, `env`.
    The loader's path holds, as when cargo runs a program, the program's own folder and `libdir`: the test program of
    a proc-macro crate links the standard library dynamically and does not start without it.
    """
    by_manifest = {p["manifest_path"]: p for p in packages}
    found = []
    for line in json_lines:
        try:
            m = json.loads(line) if line.startswith("{") else {}
        except ValueError:
            continue
        p = by_manifest.get(m.get("manifest_path"))
        if m.get("reason") != "compiler-artifact" or not m.get("executable") or not m["profile"].get("test") or not p or p["name"] not in names:
            continue
        t, folder = m["target"], os.path.dirname(p["manifest_path"])
        kind = t["kind"][0] if t["kind"][0] in ("bin", "test", "bench", "example") else "lib"
        version = (p["version"].split("-")[0].split("+")[0].split(".") + ["", "", ""])[:3]
        found.append({
            "member": p["name"], "order": (names.index(p["name"]), ("lib", "bin", "test", "bench", "example").index(kind), t["name"]),
            "title": ("unittests " if kind in ("lib", "bin") else "") + f"{os.path.relpath(t['src_path'], folder)} ({os.path.relpath(m['executable'], ws)})",
            "rerun": f"-p {p['name']} " + ("--lib" if kind == "lib" else f"--{kind} {t['name']}"),
            "argv": [m["executable"]], "cwd": folder,
            "env": dict(os.environ, **{DYLIB_VAR: os.pathsep.join(x for x in (os.path.dirname(m["executable"]), libdir, os.environ.get(DYLIB_VAR, "")) if x)},
                        CARGO_MANIFEST_DIR=folder, CARGO_MANIFEST_PATH=p["manifest_path"], CARGO_PKG_NAME=p["name"],
                        CARGO_PKG_VERSION=p["version"], CARGO_PKG_VERSION_MAJOR=version[0], CARGO_PKG_VERSION_MINOR=version[1],
                        CARGO_PKG_VERSION_PATCH=version[2]),
        })
    return sorted(found, key=lambda x: x["order"])


def run_program(program):
    """Runs one program to its end: (its whole output, its exit code)."""
    p = subprocess.run(program["argv"], cwd=program["cwd"], env=program.get("env"), stdin=subprocess.DEVNULL,
                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
    return p.stdout, p.returncode


def run_side_by_side(programs, jobs, run_one=run_program, write=sys.stdout.write):
    """Runs `programs` at most `jobs` at a time, every one to its end whatever the others say.

    Prints each program's output whole, in the order of `programs`, as soon as it and every program before it has
    ended; a program with `first` starts before the others when `jobs` is over 1 (it is still printed in its place).
    Out: (1 when a program failed, else 0; everything printed, as text; [(seconds, program)], slowest first).
    """
    def timed(program):
        t0 = time.monotonic()
        out, code = run_one(program)
        return out, code, time.monotonic() - t0

    failed, printed, took = 0, [], []
    with ThreadPoolExecutor(max_workers=max(1, jobs)) as pool:
        starts = sorted(programs, key=lambda p: not (jobs > 1 and p.get("first")))  # stable: the given order otherwise
        waits = {id(p): pool.submit(timed, p) for p in starts}
        for program in programs:
            out, code, seconds = waits[id(program)].result()
            took.append((seconds, program))
            text = (f"     Running {program['title']}\n" if program.get("title") else "") + out + ("" if out.endswith("\n") or not out else "\n")
            if code != 0:
                failed = 1
                if program.get("rerun"):  # cargo's own words, so that one reader names the member in either order
                    text += f"error: test failed, to rerun pass `{program['rerun']}`" + (f" (it ended with {code})\n" if code != 101 else "\n")
            write(text)
            sys.stdout.flush()
            printed.append(text)
    return failed, "".join(printed), sorted(took, key=lambda x: -x[0])


def run_build(ws, names):
    """The one build: (cargo's exit code, what it said on its error stream, its lines of JSON)."""
    p = subprocess.Popen(build_command(names), cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, errors="replace")
    said = []

    def follow():
        for line in p.stderr:
            sys.stdout.write(line)
            sys.stdout.flush()
            said.append(line)

    reader = threading.Thread(target=follow)
    reader.start()
    json_lines = p.stdout.readlines()
    reader.join()
    return p.wait(), "".join(said), json_lines


# A build cache spoiled by a full disk (an archive written in part): rust-lld finds symbols that one crate's code units
# share missing from that crate's own archive. Its lines: `rust-lld: error: undefined hidden symbol: anon.<h>.<n>.llvm.<n>`,
# then `>>> ... in archive <target>/debug/deps/lib<crate>-<hash>.rlib` for each place that refers to it.
HIDDEN_SYMBOL = "undefined hidden symbol:"
IN_ARCHIVE = re.compile(r"in archive (\S*/lib(\w+)-[0-9a-f]+\.rlib)")


def spoiled_archives(out, metadata):
    """The archives a spoiled build cache left, from cargo's output: (members, paths of outside crates' archives).

    Only the archives under an `undefined hidden symbol` error count; an ordinary undefined symbol is a fault of the
    code and names nothing here. A member is named by its package, an outside crate by its archive's path.
    """
    libs = {t["name"].replace("-", "_"): p["name"] for p in metadata["packages"] for t in p.get("targets", []) if "lib" in t["kind"]}
    members, outside, hidden = set(), set(), False
    for line in out.splitlines():
        if "error: " in line:
            hidden = HIDDEN_SYMBOL in line
        m = IN_ARCHIVE.search(line) if hidden else None
        if m:
            (members.add(libs[m.group(2)]) if m.group(2) in libs else outside.add(m.group(1)))
    return sorted(members), sorted(outside)


def clean_spoiled(ws, members, outside, target_dir):
    """cargo cleans the members (their archives, fingerprints and incremental caches); an outside crate's archive is
    removed when it lies under the workspace's target folder (cargo then builds it again)."""
    if members:
        subprocess.run(["cargo", "clean"] + [x for m in members for x in ("-p", m)], cwd=ws)
    root = os.path.realpath(target_dir) + os.sep
    for path in outside:
        if os.path.realpath(path).startswith(root):
            try:
                os.remove(path)
            except FileNotFoundError:
                pass


def run_tests(ws, names, targets, metadata, jobs):
    """Builds once, then runs the test programs and the doc tests of `names`; (exit code, the output, seconds).

    The build and the doc tests select `build_selection(names, metadata)`; the doc tests run only when one of `names`
    has doc tests, and the members added to the selection have none (doctest = false).
    """
    packages = metadata["packages"]
    selected = build_selection(names, metadata)
    with_docs = any(t.endswith("[doc]") for n in names for t in targets[n])
    print("$ " + " ".join(build_command(selected)))
    print(f"$ then the test programs it built, {jobs} at a time" + (", and " + " ".join(doc_command(selected)) if with_docs else ""))
    print(ran_line(names, targets), flush=True)
    t0 = time.monotonic()
    code, out, json_lines = run_build(ws, selected)
    cleaned = set()
    while code != 0:  # a spoiled cache: its crates cleaned, once each, and the build again (only the last build's words count)
        members, outside = spoiled_archives(out, metadata)
        members, outside = [m for m in members if m not in cleaned], [o for o in outside if o not in cleaned]
        if not members and not outside:
            break
        print(f"a build cache spoiled: rust-lld finds hidden symbols missing from the archives of {' '.join(members + outside)}; "
              "they are cleaned and the build runs again", flush=True)
        clean_spoiled(ws, members, outside, metadata.get("target_directory") or os.path.join(ws, "target"))
        cleaned |= set(members + outside)
        code, out, json_lines = run_build(ws, selected)
    built = time.monotonic() - t0
    if code != 0:
        return code, out, built
    programs = programs_built(json_lines, packages, ws, names, toolchain_libdir(ws))
    if with_docs:
        programs.append({"member": "doc tests", "argv": doc_command(selected), "cwd": ws, "first": True})
    code, ran, took = run_side_by_side(programs, jobs)
    seconds = time.monotonic() - t0
    slowest = ", ".join(f"{p['member']} {p['title'].split(' (')[0] if p.get('title') else ''} {s:.1f} s".replace("  ", " ") for s, p in took[:5])
    print(f"build {built:.1f} s, run {seconds - built:.1f} s with {jobs} at a time; {len(programs)} programs, the slowest: {slowest}")
    return code, out + ran, seconds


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


AFTER_MERGE = "after_merge"  # a test target of this name, `test = false` in its manifest, runs after a merge alone


def after_merge_members(metadata):
    """The members with a program that runs after a merge alone: a test target named `after_merge`."""
    return sorted(p["name"] for p in metadata["packages"] if any(t["name"] == AFTER_MERGE and "test" in t["kind"] for t in p["targets"]))


def after_merge_command(names, metadata):
    """cargo runs those programs, by name, over the same selection as every build here (`build_selection`)."""
    return ["cargo", "test", "--locked", "--no-fail-fast", "--test", AFTER_MERGE] + [x for n in build_selection(names, metadata) for x in ("-p", n)]


def after_merge(ws, layers, targets, metadata, jobs):
    packs = sorted(n for n in layers if layers[n] == "pack")
    no_build, seconds = [], 0.0
    while True:  # a pack that does not compile stops cargo's build: it is set aside and the rest run again
        names = [p for p in packs if p not in no_build]
        cargo_code, out, s = run_tests(ws, names, targets, metadata, jobs) if names else (0, "", 0.0)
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
    late = after_merge_members(metadata)
    if late:  # the programs that run after a merge alone (a long run, a tail): reported, they block nothing
        command = after_merge_command(late, metadata)
        print("$ " + " ".join(command), flush=True)
        p = subprocess.run(command, cwd=ws, capture_output=True, text=True, errors="replace")
        print(p.stdout + p.stderr, flush=True)
        bad = sorted(set().union(*failed_members(p.stdout + p.stderr)))
        for name in bad:
            print(f"FAILED (reported, blocks nothing): the program after a merge of {name}")
        print(f"the programs after a merge pass: {' '.join(late)}" if p.returncode == 0 else
              f"the programs after a merge: cargo said {p.returncode} ({' '.join(bad) or 'see its output above'})")
    return code


def print_commands(names, targets, jobs, metadata, after=False):
    selected = build_selection(names, metadata)
    print(" ".join(build_command(selected)))
    print(f"then the test programs it built for {' '.join(names)}, {jobs} at a time")
    if any(t.endswith("[doc]") for n in names for t in targets[n]):
        print(" ".join(doc_command(selected)))
    if after and after_merge_members(metadata):
        print(" ".join(after_merge_command(after_merge_members(metadata), metadata)))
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

    from tempfile import TemporaryDirectory
    with TemporaryDirectory() as temp:
        shared_folders = {}
        for name, source in [
            ("pack-small", '#[path = "../../shared.rs"] mod shared;'),
            ("pack-wire", 'include!("../../shared.rs"); include!("../../pack-small/src/forms.rs");'),
            ("pack-third", '// #[path = "../../shared.rs"]\nconst SAMPLE: &str = r#"include!("../../shared.rs");"#;'),
        ]:
            member = Path(temp, name)
            (member / "src").mkdir(parents=True)
            (member / "src/lib.rs").write_text(source)
            shared_folders[name] = str(member.resolve())
        case("a deleted shared source changes all its users, excluding comments and strings", "shared.rs",
             members_changed(["shared.rs", "other.rs"], temp, shared_folders, layers),
             ({"pack-small", "pack-wire"}, [], ["other.rs"]))
        case("a form included from a sibling changes both crates", "pack-small/src/forms.rs",
             members_changed(["pack-small/src/forms.rs"], temp, shared_folders, layers),
             ({"pack-small", "pack-wire"}, [], []))

        Path(temp, "pack-small/src/forms.rs").write_text('#[path = "order.rs"] mod order;')
        Path(temp, "pack-small/src/order.rs").write_text('include!("forms.rs");')
        case("a nested helper reaches every consumer even when source references form a cycle", "order.rs",
             members_changed(["pack-small/src/order.rs"], temp, shared_folders, layers),
             ({"pack-small", "pack-wire"}, [], []))
        Path(temp, "shared.rs").write_text('include!("common.rs");')
        case("a shared file outside any member can include another shared file", "common.rs",
             members_changed(["common.rs"], temp, shared_folders, layers),
             ({"pack-small", "pack-wire"}, [], []))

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

    # a build cache spoiled by a full disk: the archives named under rust-lld's `undefined hidden symbol`, no other
    libs = {"packages": [{"name": n, "targets": [{"name": n.replace("-", "_"), "kind": ["lib"]}, {"name": "walk", "kind": ["test"]}]}
                         for n in ("core-top", "host", "core-low")]}
    deps_dir = "/t/target/debug/deps"

    def lld(kind, symbol, *crates):
        return (f"          rust-lld: error: {kind}: {symbol}\n" + "".join(
            f"          >>> referenced by mod.rs:810 (/rustc/0/library/core/src/ptr/mod.rs:810)\n"
            f"          >>>               {c}-0.rcgu.o:({c}::error::Error::new::h0) in archive {deps_dir}/lib{c}-0123456789abcdef.rlib\n"
            for c in crates))
    spoiled = ("error: linking with `cc` failed: exit status: 1\n  = note: some arguments are omitted\n"
               + lld("undefined hidden symbol", "anon.1f9b.7.llvm.1771", "host", "serde_json")
               + lld("undefined hidden symbol", "core::ptr::drop_in_place$LT$core_low..Placement$GT$::hdd54 (.llvm.5659)", "core_top")
               + "          rust-lld: error: too many errors emitted, stopping now\n"
               + "error: could not compile `pack-wire` (test \"wire\") due to 1 previous error\n")
    case("a spoiled cache: the members and the outside crates whose archives lack their own hidden symbols", "host serde_json core_top",
         spoiled_archives(spoiled, libs), (["core-top", "host"], [f"{deps_dir}/libserde_json-0123456789abcdef.rlib"]))
    case("an ordinary undefined symbol is a fault of the code: no archive is named", "undefined symbol",
         spoiled_archives("error: linking with `cc` failed\n" + lld("undefined symbol", "core_low::gone", "host"), libs), ([], []))
    case("after a hidden symbol, an ordinary one's archives do not count", "hidden core_low, then undefined host",
         spoiled_archives(lld("undefined hidden symbol", "anon.0.1.llvm.2", "core_low") + lld("undefined symbol", "core_low::gone", "host"), libs),
         (["core-low"], []))
    case("a build that fails with no link error names nothing", "could not compile", spoiled_archives(no_compile, libs), ([], []))

    # the line that names what ran: written and read back
    targets = {"core-low": ["core_low", "core_low[doc]", "walk[tests/walk.rs]"], "host": []}
    case("the line of the members run reads back as written", "core-low host",
         members_run(["$ cargo test\n", ran_line(["core-low", "host"], targets) + "\n"]), targets)
    case("a log without that line is a whole workspace's log", "no line", members_run(["test a ... ok\n"]), None)
    built = programs_built(['{"reason": "compiler-artifact", "manifest_path": "/w/core-low/Cargo.toml", "executable": "/w/target/debug/deps/core_low-0", '
                            '"profile": {"test": true}, "target": {"name": "core_low", "kind": ["proc-macro"], "src_path": "/w/core-low/src/lib.rs"}}'],
                           [{"name": "core-low", "version": "0.0.1", "manifest_path": "/w/core-low/Cargo.toml"}], "/w", ["core-low"], "/toolchain/lib")
    case("a program starts with its own folder and the toolchain's libraries on the loader's path, as under cargo", "proc-macro",
         built[0]["env"][DYLIB_VAR].split(os.pathsep)[:2], ["/w/target/debug/deps", "/toolchain/lib"])

    # the build selection: the members that turn a feature on, and the member that unifies the outside crates
    def pkg(name, *deps):
        return {"name": name, "dependencies": [{"name": d, "kind": k, "features": f} for d, k, f in deps]}
    md = {"metadata": {"tests": {"unify_features_with": "hack"}}, "packages": [
        pkg("core-low"), pkg("core-top", ("core-low", None, [])), pkg("hack"),
        pkg("core-top-tests", ("core-top", "dev", ["opened"]), ("core-low", "dev", [])),
        pkg("pack-small", ("core-low", None, []), ("core-top", "dev", [])),
        pkg("tool", ("pack-small", None, []))]}
    md["packages"][0]["targets"] = [{"name": "after_merge", "kind": ["test"]}, {"name": "core_low", "kind": ["lib"]}]
    for p in md["packages"][1:]:
        p["targets"] = [{"name": "after_merge", "kind": ["example"]}]  # another kind of target of that name does not count
    case("a program after a merge is a test target named after_merge, run by name over the build selection", "core-low",
         (after_merge_members(md), after_merge_command(after_merge_members(md), md)[4:]),
         (["core-low"], ["--test", "after_merge", "-p", "core-low", "-p", "hack"]))
    for what, names, want in [
        ("a member whose tests build the opened crate selects the crate that opens it, and the unifier", ["pack-small"], ["core-top-tests", "hack", "pack-small"]),
        ("a member below the opened crate selects the unifier alone", ["core-low"], ["core-low", "hack"]),
        ("a dev-dependency of a member that is not selected is not built: nothing is opened", ["tool"], ["hack", "tool"]),
    ]:
        case(what, " ".join(names), build_selection(names, md), want)

    # the run side by side: made-up programs, no process
    def program(member, rerun):
        return {"member": member, "title": f"unittests src/lib.rs (target/debug/deps/{member.replace('-', '_')}-0123456789abcdef)", "rerun": rerun}

    two = [program("core-low", "-p core-low --lib"), program("pack-wire", "-p pack-wire --lib")]
    says = {"core-low": ("test a ... ok\ntest result: ok. 2 passed; 0 failed; 0 ignored;\n", 0),
            "pack-wire": ("test b ... FAILED\ntest result: FAILED. 1 passed; 1 failed; 3 ignored;\n", 101)}
    for jobs in (1, 2):
        shown = []
        code, out, _ = run_side_by_side(two, jobs, lambda p: says[p["member"]], shown.append)
        case(f"two members, one fails, {jobs} at a time: the exit code, the member named, the counts summed", "core-low pack-wire",
             (code, sorted(failed_members(out)[0]), test_counts(out), out == "".join(shown)), (1, ["pack-wire"], [3, 1, 3], True))
        case(f"that failure is a pack's after a merge ({jobs} at a time): reported, exit 0", "pack-wire",
             after_merge_verdict(out, code, packs), (0, ["pack-wire"], [], []))
    code, out, _ = run_side_by_side(two[:1], 2, lambda p: says[p["member"]], lambda text: None)
    case("every program passes: exit 0 and no member named", "core-low", (code, failed_members(out)), (0, (set(), set())))
    code, out, _ = run_side_by_side(two[:1], 2, lambda p: ("", -6), lambda text: None)
    case("a program that dies with no result line fails the run and is named", "core-low", (code, sorted(failed_members(out)[0])), (1, ["core-low"]))

    three = [program(m, f"-p {m} --lib") for m in ("core-low", "core-top", "host")]
    seen, lock = [], threading.Lock()

    def in_order(p):
        with lock:
            seen.append("start " + p["member"])
        time.sleep(0.01)
        with lock:
            seen.append("end " + p["member"])
        return "", 0

    run_side_by_side(three, 1, in_order, lambda text: None)
    case("the bound of 1 runs the programs one after another, in the order given", "core-low core-top host", seen,
         [f"{w} {m}" for m in ("core-low", "core-top", "host") for w in ("start", "end")])

    both_in = threading.Barrier(2)

    def together(p):  # each waits until the other has started too: only two at the same time get through
        try:
            both_in.wait(timeout=10)
        except threading.BrokenBarrierError:
            return "alone\n", 1
        if p["member"] == "core-low":
            time.sleep(0.05)  # the first ends after the second
        return f"test of {p['member']} ... ok\n", 0

    shown = []
    code, out, _ = run_side_by_side(three[:2], 2, together, shown.append)
    case("a bound of 2 runs two at the same time; each output is whole and in the order given, whichever ends first", "core-low core-top",
         (code, [text.splitlines()[1] for text in shown]), (0, ["test of core-low ... ok", "test of core-top ... ok"]))
    seen.clear()
    run_side_by_side(three[:2] + [dict(three[2], first=True)], 1, in_order, lambda text: None)
    case("the doc tests' place with a bound of 1 is the last, as in cargo's order", "core-low core-top host(first)", seen[-2:], ["start host", "end host"])

    # the programs cargo built, from its lines of JSON: cargo's `Running` line, its order, its words to run one again
    ws = os.path.join(os.sep, "w")
    pkgs = [{"name": n, "version": "0.1.2", "manifest_path": os.path.join(ws, n, "Cargo.toml")} for n in ("core-low", "host")]

    def artifact(member, kind, name, src, test=True, exe=True):
        return json.dumps({"reason": "compiler-artifact", "manifest_path": os.path.join(ws, member, "Cargo.toml"), "profile": {"test": test},
                           "target": {"kind": [kind], "name": name, "src_path": os.path.join(ws, member, src)},
                           "executable": os.path.join(ws, "target", "debug", "deps", f"{name.replace('-', '_')}-0123456789abcdef") if exe else None}) + "\n"

    built = programs_built([artifact("host", "test", "walk", "tests/walk.rs"), artifact("host", "bin", "host", "src/main.rs"),
                            artifact("host", "lib", "host", "src/lib.rs"), artifact("host", "lib", "host", "src/lib.rs", test=False, exe=False),
                            artifact("host", "example", "show", "examples/show.rs", test=False), "not json\n",
                            artifact("core-low", "lib", "core_low", "src/lib.rs"), artifact("pack-wire", "lib", "pack_wire", "src/lib.rs")],
                           pkgs, ws, ["core-low", "host"])
    case("the programs cargo built: in cargo's order, named as cargo names them; an example and a member not asked for are left out",
         "core-low host", [(b["title"], b["rerun"], b["cwd"]) for b in built],
         [("unittests src/lib.rs (target/debug/deps/core_low-0123456789abcdef)", "-p core-low --lib", os.path.join(ws, "core-low")),
          ("unittests src/lib.rs (target/debug/deps/host-0123456789abcdef)", "-p host --lib", os.path.join(ws, "host")),
          ("unittests src/main.rs (target/debug/deps/host-0123456789abcdef)", "-p host --bin host", os.path.join(ws, "host")),
          ("tests/walk.rs (target/debug/deps/walk-0123456789abcdef)", "-p host --test walk", os.path.join(ws, "host"))])
    case("a program runs with its member's folder and name in its environment", "host",
         [built[1]["env"].get(k) for k in ("CARGO_MANIFEST_DIR", "CARGO_PKG_NAME", "CARGO_PKG_VERSION_MINOR")], [os.path.join(ws, "host"), "host", "1"])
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
    jobs = default_jobs()
    if "--jobs" in a:
        i = a.index("--jobs")
        if i + 1 == len(a) or not a[i + 1].isdigit() or int(a[i + 1]) < 1:
            stop("--jobs needs a number, 1 or more")
        jobs = int(a[i + 1])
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
            return print_commands(sorted(n for n in layers if layers[n] == "pack"), targets, jobs, metadata, after=True)
        return after_merge(ws, layers, targets, metadata, jobs)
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
        return print_commands(names, targets, jobs, metadata)
    code, out, seconds = run_tests(ws, names, targets, metadata, jobs)
    last_line("the tests this change reaches", names, test_counts(out), seconds)
    if code != 0:
        print(f"FAILED: {' '.join(sorted(set().union(*failed_members(out)))) or 'cargo (see its output above)'}")
    return 1 if code else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
