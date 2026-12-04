#!/usr/bin/env python3
"""workspace_hack.py: write or check `workspace-hack/Cargo.toml`, the member that gives every test build ONE feature
set for the outside crates.

Why. Cargo unifies an outside crate's features over the members ONE command selects. `cargo test -p <pack>`,
`tools/test_change.py <crate>` and `cargo test --workspace` select different members, so an outside crate that one
member's dependencies alone turn fewer features on in is built again in another variant (from nothing, at opt-level 3)
when the selection changes, and every crate above it with it: measured on the builders' host, `cargo test -p pack-mail`
after `cargo test --workspace` built 59 crates again for 5 s of tests. workspace-hack names, as DEV-dependencies, every
outside crate that some member alone would build with other features than the whole workspace, each with the
workspace's features; `tools/test_change.py` adds it to every build it starts (the root manifest's
`[workspace.metadata.tests] unify_features_with`). Only test builds see it: a shipped build (`cargo build -p host-node`)
and `cargo check` do not build dev-dependencies of a member they did not select, and compile to what they compiled to
before. Nothing names workspace-hack, so the order check needs no exception (it is a leaf that names no crate of ours).

Usage
    python3 -I tools/workspace_hack.py           check: exit 1 when workspace-hack/Cargo.toml is not what --write writes
    python3 -I tools/workspace_hack.py --write   write it: after any change of a member's dependencies or of Cargo.lock
    python3 -I tools/workspace_hack.py --show    also print, for each crate it names, one member that flips it
The land step runs `python3 -I tools/workspace_hack.py --write` before it commits a changed Cargo.toml or Cargo.lock
(then `cargo metadata --offline` once, so Cargo.lock holds the member). Targets: x86_64-unknown-linux-gnu (the build
hosts) and aarch64-apple-darwin (the Macs); a crate whose features are the same on both stands in [dev-dependencies],
one that differs stands in each target's own table. The features are read with `cargo tree`, whose resolver is the one
`cargo test` uses: the target side from normal and dev edges without proc-macros (named as dev-dependencies); the host
side, what the whole graph (proc-macro and build edges) flips beyond that, named as build-dependencies with the union
of the host's and the target's features (Cargo's resolver unifies them although the member has no build script).

Exit codes: 0 the file is as written (or was written); 1 it differs; 2 cargo failed or a bad argument.
"""
import concurrent.futures
import json
import os
import re
import subprocess
import sys

TARGETS = ("x86_64-unknown-linux-gnu", "aarch64-apple-darwin")
LINE = re.compile(r"^(\S+) v(\S+)( \([^)]*\))? \[(.*)\]( \(\*\))?$")  # `name vX.Y.Z [f1,f2]`; members and git crates carry `(source)`
HEADER = """# Written by `python3 -I tools/workspace_hack.py --write`: do not edit by hand (without --write it checks this file).
# Every outside crate that one member alone would build with other features than the whole workspace does, with the
# workspace's features (dev-dependencies for the target, build-dependencies for the host): tools/test_change.py adds
# this member to every test build it starts, so that no selection builds these crates again. A shipped build never sees it.
[package]
name = "{name}"
description = "Test equipment: names outside crates with the workspace's features so that every test build unifies them the same way. Holds no code."
version.workspace = true
edition.workspace = true
publish.workspace = true

[package.metadata.order]
layer = "leaf"

[lib]
test = false
doctest = false
"""


def cargo(ws, args):
    p = subprocess.run(["cargo"] + args + ["--offline"], cwd=ws, capture_output=True, text=True)
    if p.returncode != 0:
        print(f"cargo {' '.join(args)} failed: {p.stderr.strip()}", file=sys.stderr)
        sys.exit(2)
    return p.stdout


def features(ws, select, target, side):
    """(name, version) -> the features `cargo test` with the selection `select` turns on, for the outside crates.

    `side` "target": normal and dev edges without proc-macros, the crates built for the target; "all": every edge,
    so that a crate built for the host (under a proc-macro or a build script) shows its features too.
    """
    edges = "normal,dev,no-proc-macro" if side == "target" else "normal,build,dev"
    out = cargo(ws, ["tree", "-e", edges, "--target", target, "-f", "{p} [{f}]", "--prefix", "none"] + select)
    found = {}
    for line in out.splitlines():
        m = LINE.match(line.strip())
        if m and not m.group(3):
            found.setdefault((m.group(1), m.group(2)), set()).update(f for f in m.group(4).split(",") if f)
    return found


def unifier_name(ws):
    md = json.loads(cargo(ws, ["metadata", "--format-version", "1", "--no-deps"]))
    name = ((md.get("metadata") or {}).get("tests") or {}).get("unify_features_with")
    if not name:
        print("the root manifest has no `unify_features_with` in [workspace.metadata.tests]", file=sys.stderr)
        sys.exit(2)
    # A proc-macro member's own dependencies are built for the host, apart from the target's: it is left out.
    return name, sorted(p["name"] for p in md["packages"]
                        if p["name"] != name and not any("proc-macro" in t["kind"] for t in p["targets"]))


def flipped(ws, members, unifier, target, with_unifier, side):
    """(the workspace's features, crate -> one member whose selection builds it with other features) for one target.

    A member's selection is the member alone, or the member and the unifier as it stands on disk (`with_unifier`):
    a crate the unifier names can bring in a crate below it with fewer features than the workspace turns on.
    """
    whole = features(ws, ["--workspace", "--exclude", unifier], target, side)
    extra = ["-p", unifier] if with_unifier else []
    with concurrent.futures.ThreadPoolExecutor(16) as pool:
        alone = dict(zip(members, pool.map(lambda m: features(ws, ["-p", m] + extra, target, side), members)))
    flips = {}
    for m in members:
        for crate, f in alone[m].items():
            if crate in whole and f != whole[crate]:
                flips.setdefault(crate, m)
    return whole, flips


def entry(key, crate, f):
    name, version = crate
    feats = ", ".join(f'"{x}"' for x in sorted(f - {"default"}))
    rename = f'package = "{name}", ' if key != name else ""
    no_default = "" if "default" in f else "default-features = false, "
    return f'{key} = {{ {rename}version = "{version}", {no_default}features = [{feats}] }}'


NAMED = re.compile(r'^(\S+) = \{ (?:package = "(\S+)", )?version = "(\S+)"', re.M)
TABLES = (("target", "dev-dependencies"), ("host", "build-dependencies"))


def named(text):
    """side -> the (name, version) of every outside crate a written manifest names on that side."""
    found, side = {"target": set(), "host": set()}, None
    for line in (text or "").splitlines():
        if line.startswith("["):
            side = next((sd for sd, table in TABLES if line.rstrip("]").endswith(table)), None)
        m = NAMED.match(line)
        if m and side:
            found[side].add((m.group(2) or m.group(1), m.group(3)))
    return found


def manifest_text(name, crates, whole):
    """The manifest that names `crates[side]`, each with the workspace's features per target (`whole[side][target]`):
    the target side as dev-dependencies, the host side (crates under a proc-macro or a build script) as
    build-dependencies, which Cargo's resolver unifies with the host's crates though the member has no build script."""
    every = set().union(*crates.values())
    versions = {}
    for n, v in every:
        versions.setdefault(n, set()).add(v)
    key = {c: c[0] if len(versions[c[0]]) == 1 else f"{c[0]}-{c[1].replace('.', '-')}" for c in every}
    text = HEADER.format(name=name)
    for side, table in TABLES:
        common, own = [], {t: [] for t in TARGETS}
        for c in sorted(crates[side]):
            fs = {t: whole[side][t].get(c) for t in TARGETS}
            if all(fs[t] is not None for t in TARGETS) and len({frozenset(fs[t]) for t in TARGETS}) == 1:
                common.append(entry(key[c], c, fs[TARGETS[0]]))
            else:
                for t in TARGETS:
                    if fs[t] is not None:
                        own[t].append(entry(key[c], c, fs[t]))
        if common or side == "target":
            text += f"\n[{table}]\n" + "".join(e + "\n" for e in common)
        for t in TARGETS:
            if own[t]:
                text += f"\n[target.{t}.{table}]\n" + "".join(e + "\n" for e in own[t])
    return text


def one_pass(ws, name, members, with_unifier, show):
    """(side -> target -> the workspace's features, side -> the crates some member's selection flips).

    The host side is what the whole graph flips beyond the target side: a crate built for the host alone."""
    whole, crates = {"target": {}, "host": {}}, {"target": set(), "host": set()}
    for side in ("target", "host"):
        for t in TARGETS:
            whole[side][t], flips = flipped(ws, members, name, t, with_unifier, "target" if side == "target" else "all")
            crates[side] |= set(flips) - (crates["target"] if side == "host" else set())
            for c, m in sorted(flips.items()) if show else ():
                print(f"{c[0]} {c[1]} ({side}, {t}): {m}" + (f" and {name}" if with_unifier else "") + " builds it with other features", file=sys.stderr)
    return whole, crates


def main(argv):
    if "-h" in argv or "--help" in argv:
        print(__doc__)
        return 0
    unknown = set(argv[1:]) - {"--write", "--show"}
    if unknown:
        print(f"unknown argument {' '.join(sorted(unknown))} (--help)", file=sys.stderr)
        return 2
    ws = os.path.dirname(os.path.dirname(os.path.realpath(__file__)))
    name, members = unifier_name(ws)
    path = os.path.join(ws, name, "Cargo.toml")
    show = "--show" in argv
    try:
        now = open(path, encoding="utf-8").read()
    except OSError:
        now = None
    if "--write" in argv:
        os.makedirs(os.path.join(ws, name, "src"), exist_ok=True)
        lib = os.path.join(ws, name, "src", "lib.rs")
        if not os.path.exists(lib):
            with open(lib, "w", encoding="utf-8") as f:
                f.write("//! Test equipment with no code: its manifest names outside crates with the workspace's features (tools/workspace_hack.py).\n")
        whole, crates = one_pass(ws, name, members, False, show)  # each member alone
        passes = 1
        while True:  # then each member with the unifier as written, until no selection flips a crate
            text = manifest_text(name, crates, whole)
            with open(path, "w", encoding="utf-8") as f:
                f.write(text)
            whole, more = one_pass(ws, name, members, True, show)
            passes += 1
            if all(more[sd] <= crates[sd] for sd in crates):
                break
            crates = {sd: crates[sd] | more[sd] for sd in crates}
        print(f"wrote {os.path.relpath(path, ws)}: {len(crates['target'])} outside crates for the target, {len(crates['host'])} for the host "
              f"({passes} passes over {len(members)} members)")
        return 0
    if now is None:
        print(f"{os.path.relpath(path, ws)} is missing: run python3 -I tools/workspace_hack.py --write")
        return 1
    whole, flips = one_pass(ws, name, members, True, show)
    crates = named(now)
    if all(flips[sd] <= crates[sd] for sd in crates) and now == manifest_text(name, crates, whole):
        print(f"{os.path.relpath(path, ws)} holds: {sum(map(len, crates.values()))} outside crates, and no member's selection with it flips one")
        return 0
    print(f"{os.path.relpath(path, ws)} is stale: {sum(len(flips[sd] - crates[sd]) for sd in crates)} crate(s) flip, or a feature changed: "
          "run python3 -I tools/workspace_hack.py --write")
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
