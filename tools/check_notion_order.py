#!/usr/bin/env python3
"""Check the order of the core's notions against the design, from `cargo metadata`.

What it does
  Reads `cargo metadata --format-version 1 --no-deps --offline` of the workspace (if cargo
  fails, the manifests themselves, with a note) and the design's order, kept below as data:
  step 2, part 4.2, the table "The order after step 2" (STEP-2-DESIGN-MATRIX.md lines 1238 to
  1260): each notion, its number, and what its definitions lean on.
  For every `core-*` crate:
  - fault: a normal (or build) dependency on another `core-*` crate whose number is not lower;
    a `core-*` crate that the table does not have;
  - (a) an extra lean: a `core-*` crate the code uses (its name appears in code outside the test
    parts) that the table's "leans on" does not list. "implied" says the lean is reachable
    through a listed lean (People -> Register through Vault); "new" says it is not;
  - (b) an unused lean: a lean the table lists that the code does not use;
  - apart, no fault: `core-*` dev-dependencies, and normal dependencies that only tests use.
  For every `pack-*` crate: fault when a normal (or build) dependency is `core-gate`.
  Other members (proofs, hosts) are listed with their `core-*` dependencies only.

Arguments
  --workspace PATH   the workspace root (default: the folder above this tools folder)
  --json             print one JSON object instead of the plain table

Exit codes
  0  no fault        1  at least one fault        2  the workspace cannot be read

Limits
  "Uses" is a text search for the crate's name in code (comments and strings cut, test parts cut;
  see rust_workspace.py). A re-export or a macro that names a crate for the code is not seen.
  The table names what definitions lean on; this check sees every use in code, including uses
  at run time, so (a) can list more than a definition needs.
"""

from __future__ import annotations

import argparse
import json
import re
import signal
import subprocess
import sys
from pathlib import Path

sys.dont_write_bytecode = True  # no __pycache__ beside the tools
sys.path.insert(0, str(Path(__file__).resolve().parent))
from rust_workspace import Dependency, Workspace, default_workspace_root  # noqa: E402

ALL_ABOVE = "all above"
DECLARATION_TYPES = "the declaration types of the notions above it"

# Step 2, part 4.2, "The order after step 2" (STEP-2-DESIGN-MATRIX.md lines 1238 to 1260).
# (number, notion, crate, what its definitions lean on)
NOTION_ORDER: list[tuple[int, str, str, list[str]]] = [
    (1, "Fingerprint", "core-fingerprint", []),
    (2, "Register", "core-register", []),
    (3, "Scope", "core-scope", ["Fingerprint", "Register"]),
    (4, "Secret", "core-secret", ["Fingerprint", "Register", "Scope"]),
    (5, "Store", "core-store", ["Fingerprint", "Register", "Scope", "Secret"]),
    (6, "Vault", "core-vault", ["Store", "Secret", "Fingerprint", "Register"]),
    (7, "Memory", "core-memory", ["Store", "Scope", "Fingerprint", "Register"]),
    (8, "People", "core-people", ["Vault", "Memory", "Store"]),
    (9, "Setting", "core-setting", ["Scope", "Store", "Register"]),
    (10, "Grant", "core-grant", ["People", "Scope", "Setting", "Store"]),
    (11, "Machine", "core-machine", ["Vault", "People", "Grant", "Setting", "Store"]),
    (12, "Project", "core-project", ["Scope", "Secret", "People", "Grant", "Memory", "Store"]),
    (13, "Line", "core-line", ["Scope", "Setting", "Machine", "Store"]),
    (14, "Schedule", "core-schedule", ["Store", "Setting"]),
    (15, "Replica", "core-replica",
     ["Store", "Vault", "Machine", "Grant", "Setting", "Memory", "Schedule", "Scope"]),
    (16, "Run", "core-run", ["Store", "Schedule", "Machine", "Replica", "Setting", "Line"]),
    (17, "Check-in", "core-checkin",
     ["Grant", "Setting", "Schedule", "People", "Project", "Run", "Scope", "Line"]),
    (18, "Pack (the contract)", "core-pack", ["Register", DECLARATION_TYPES]),
    (19, "Gate", "core-gate", [ALL_ABOVE]),
]

NUMBER_OF_CRATE = {crate: number for number, _, crate, _ in NOTION_ORDER}
CRATE_OF_NOTION = {notion: crate for _, notion, crate, _ in NOTION_ORDER}
SHORT_NAME = {crate: crate.removeprefix("core-") for crate in NUMBER_OF_CRATE}


def listed_leans(crate: str) -> tuple[set[str], bool]:
    """(crates the table lists for `crate`, whether any lower crate counts as listed)."""
    number = NUMBER_OF_CRATE[crate]
    leans = next(l for n, _, c, l in NOTION_ORDER if c == crate)
    listed: set[str] = set()
    wildcard = False
    for lean in leans:
        if lean == ALL_ABOVE:
            listed |= {c for c, k in NUMBER_OF_CRATE.items() if k < number}
        elif lean == DECLARATION_TYPES:
            wildcard = True
        else:
            listed.add(CRATE_OF_NOTION[lean])
    return listed, wildcard


def lean_closure() -> dict[str, set[str]]:
    """Every crate reachable through the table's leans, for each crate."""
    closure: dict[str, set[str]] = {}
    for number, _, crate, _ in NOTION_ORDER:
        listed, wildcard = listed_leans(crate)
        reach = set(listed)
        if wildcard:
            reach |= {c for c, k in NUMBER_OF_CRATE.items() if k < number}
        for lower in list(reach):
            reach |= closure.get(lower, set())
        closure[crate] = reach
    return closure


def metadata_dependencies(root: Path) -> tuple[dict[str, list[Dependency]] | None, str]:
    """Dependencies of each member from `cargo metadata`, or None with the reason."""
    command = ["cargo", "metadata", "--format-version", "1", "--no-deps", "--offline",
               "--manifest-path", str(root / "Cargo.toml")]
    try:
        done = subprocess.run(command, capture_output=True, text=True, timeout=120)
    except (OSError, subprocess.TimeoutExpired) as error:
        return None, f"cargo metadata did not run: {error}"
    if done.returncode != 0:
        last = (done.stderr.strip().splitlines() or ["(no message)"])[-1]
        return None, f"cargo metadata failed: {last}"
    data = json.loads(done.stdout)
    result: dict[str, list[Dependency]] = {}
    for package in data.get("packages", []):
        deps = []
        for d in package.get("dependencies", []):
            deps.append(Dependency(
                package=d["name"],
                name_in_code=(d.get("rename") or d["name"]).replace("-", "_"),
                kind=d.get("kind") or "normal",
                optional=bool(d.get("optional")),
                target=d.get("target"),
            ))
        result[package["name"]] = deps
    return result, "cargo metadata --no-deps"


def used_in_code(workspace: Workspace, member_name: str) -> tuple[set[str], set[str]]:
    """(crate names the shipped code names, crate names only test code names), as code names."""
    shipped: set[str] = set()
    tested: set[str] = set()
    for f in workspace.rust_files():
        if f.member is None or f.member.name != member_name:
            continue
        flags = f.test_lines()
        for line_number, line in enumerate(f.code.split("\n"), start=1):
            for name in re.findall(r"\b(core_[a-z0-9_]+|pack_[a-z0-9_]+)\b", line):
                (tested if flags[line_number] else shipped).add(name)
    return shipped, tested - shipped


def check(root: Path) -> dict:
    workspace = Workspace(root)
    from_metadata, source = metadata_dependencies(workspace.root)
    if from_metadata is None:
        source = f"the manifests ({source})"
    closure = lean_closure()
    member_names = {m.name for m in workspace.members}
    report = {"workspace": str(workspace.root), "source": source, "table": [], "crates": [],
              "packs": [], "other_members": [], "faults": [], "extra_leans": [], "unused_leans": [],
              "missing_crates": [], "manifest_errors": workspace.member_errors}

    for number, notion, crate, leans in NOTION_ORDER:
        report["table"].append({"number": number, "notion": notion, "crate": crate, "leans_on": leans})
        if crate not in member_names:
            report["missing_crates"].append(crate)

    for member in workspace.members:
        deps = from_metadata.get(member.name, member.dependencies) if from_metadata else member.dependencies
        core_deps = [d for d in deps if d.package in NUMBER_OF_CRATE or (d.package.startswith("core-") and d.package in member_names)]
        shipped, test_only = used_in_code(workspace, member.name)
        normal = [d for d in core_deps if d.kind in ("normal", "build")]
        dev = [d for d in core_deps if d.kind == "dev"]
        entry = {
            "crate": member.name,
            "folder": workspace.relative(member.folder),
            "normal_core_dependencies": sorted({d.package for d in normal}),
            "dev_core_dependencies": sorted({d.package for d in dev}),
            "outside_dependencies": sorted({f"{d.package} ({d.kind})" for d in deps if d not in core_deps}),
            "used_in_code": sorted((d.package for d in normal if d.name_in_code in shipped),
                                   key=lambda c: NUMBER_OF_CRATE.get(c, 99)),
        }
        if member.is_core and member.name in NUMBER_OF_CRATE:
            number = NUMBER_OF_CRATE[member.name]
            listed, wildcard = listed_leans(member.name)
            used = {d.package for d in normal if d.name_in_code in shipped}
            only_tests = sorted(d.package for d in normal if d.name_in_code in test_only)
            unused_declared = sorted(d.package for d in normal
                                     if d.name_in_code not in shipped and d.name_in_code not in test_only)
            faults = []
            for d in normal:
                other = NUMBER_OF_CRATE.get(d.package)
                if other is None:
                    faults.append(f"{d.package} is not in the design's order")
                elif other >= number:
                    faults.append(f"{d.kind} dependency on {d.package} (#{other}), not lower than #{number}")
            extra = []
            for lean in sorted(used - listed, key=NUMBER_OF_CRATE.get):
                if wildcard and NUMBER_OF_CRATE.get(lean, 99) < number:
                    continue
                through = sorted((l for l in listed if lean in closure.get(l, set())), key=NUMBER_OF_CRATE.get)
                extra.append({"lean": lean, "implied_through": through})
            unused = sorted(listed - used, key=NUMBER_OF_CRATE.get)
            entry.update({
                "number": number,
                "notion": next(n for k, n, c, _ in NOTION_ORDER if c == member.name),
                "table_leans": sorted(listed, key=NUMBER_OF_CRATE.get)
                + ([DECLARATION_TYPES] if wildcard else []),
                "used_in_code": sorted(used, key=NUMBER_OF_CRATE.get),
                "normal_dependencies_used_only_by_tests": only_tests,
                "normal_dependencies_not_used": unused_declared,
                "extra_leans": extra,
                "unused_leans": unused,
                "dev_dependencies_upward": sorted(d.package for d in dev
                                                  if NUMBER_OF_CRATE.get(d.package, 0) >= number),
                "faults": faults,
            })
            report["crates"].append(entry)
            report["faults"] += [f"{member.name}: {f}" for f in faults]
            report["extra_leans"] += [{"crate": member.name, **e} for e in extra]
            report["unused_leans"] += [{"crate": member.name, "lean": u} for u in unused]
        elif member.is_core:
            fault = f"{member.name}: a core crate that the design's order does not have"
            entry["faults"] = [fault]
            report["crates"].append(entry)
            report["faults"].append(fault)
        elif member.is_pack or workspace.relative(member.folder).startswith("packs/"):
            faults = [f"{d.kind} dependency on core-gate" for d in normal if d.package == "core-gate"]
            entry["faults"] = faults
            report["packs"].append(entry)
            report["faults"] += [f"{member.name}: {f}" for f in faults]
        else:
            report["other_members"].append(entry)
    report["crates"].sort(key=lambda e: e.get("number", 99))
    report["ok"] = not report["faults"]
    return report


def short(crates) -> str:
    return " ".join(SHORT_NAME.get(c, c) for c in crates) or "-"


def numbers(crates) -> str:
    return " ".join(str(NUMBER_OF_CRATE[c]) for c in crates if c in NUMBER_OF_CRATE) or "-"


def print_table(report: dict) -> None:
    print(f"Order of the notions (step 2, 4.2), checked from {report['source']}")
    print(f"workspace: {report['workspace']}")
    print("Crates by their number in the table; * = implied (reachable through a lean the table lists).")
    print()
    rows = [("#", "crate", "table: leans on", "code: uses", "(a) not in table", "(b) unused", "order")]
    for c in report["crates"]:
        if "number" not in c:
            rows.append(("?", c["crate"], "-", "-", "-", "-", "FAULT"))
            continue
        table_leans = "all lower" if c["crate"] == "core-gate" else numbers(
            l for l in c["table_leans"] if l in NUMBER_OF_CRATE)
        if c["crate"] == "core-pack":
            table_leans += " + declaration types"
        extra = " ".join(f"{NUMBER_OF_CRATE[e['lean']]}{'*' if e['implied_through'] else ''}"
                         for e in c["extra_leans"]) or "-"
        rows.append((str(c["number"]), c["crate"], table_leans, numbers(c["used_in_code"]), extra,
                     numbers(c["unused_leans"]), "FAULT" if c["faults"] else "ok"))
    widths = [max(len(r[k]) for r in rows) for k in range(len(rows[0]))]
    for k, r in enumerate(rows):
        print("  ".join(cell.rjust(widths[0]) if i == 0 else cell.ljust(widths[i]) for i, cell in enumerate(r)).rstrip())
        if k == 0:
            print("-" * (sum(widths) + 2 * (len(widths) - 1)))
    print()
    print("  " + "; ".join(f"{n} {SHORT_NAME[c]}" for n, _, c, _ in NOTION_ORDER))
    print()
    print(f"Faults ({len(report['faults'])}):")
    for f in report["faults"] or ["none"]:
        print(f"  {f}")
    print()
    new_leans = [e for e in report["extra_leans"] if not e["implied_through"]]
    implied = [e for e in report["extra_leans"] if e["implied_through"]]
    print(f"(a) Leans the code uses that the table does not list: {len(report['extra_leans'])} "
          f"({len(new_leans)} new, {len(implied)} implied)")
    for e in new_leans:
        print(f"  NEW  {e['crate']:<17} -> {e['lean']}  (the build needed more than the design drew)")
    by_crate: dict[str, list[str]] = {}
    for e in implied:
        by_crate.setdefault(e["crate"], []).append(e["lean"])
    for crate, leans in by_crate.items():
        print(f"  implied  {crate:<17} -> {short(leans)}")
    if not report["extra_leans"]:
        print("  none")
    print()
    print(f"(b) Leans the table lists that the code does not use ({len(report['unused_leans'])}):")
    by_crate: dict[str, list[str]] = {}
    for u in report["unused_leans"]:
        by_crate.setdefault(u["crate"], []).append(u["lean"])
    for crate, leans in by_crate.items():
        print(f"  {crate:<17} {short(leans)}")
    if not by_crate:
        print("  none")
    print()
    print("Apart, no fault:")
    for c in report["crates"]:
        notes = []
        if c.get("normal_dependencies_used_only_by_tests"):
            notes.append("normal dependency used only by tests: " + short(c["normal_dependencies_used_only_by_tests"]))
        if c.get("normal_dependencies_not_used"):
            notes.append("declared, not used in code: " + short(c["normal_dependencies_not_used"]))
        if c.get("dev_core_dependencies"):
            up = c.get("dev_dependencies_upward") or []
            notes.append("dev: " + short(c["dev_core_dependencies"]) + (f" (upward: {short(up)})" if up else ""))
        for n in notes:
            print(f"  {c['crate']:<17} {n}")
    print()
    print("Packs (a normal dependency on core-gate is a fault):")
    for p in report["packs"]:
        print(f"  {p['crate']:<17} normal: {short(p['normal_core_dependencies'])}; used in code: "
              f"{short(p['used_in_code'])}; dev: {short(p['dev_core_dependencies'])}"
              f"{'  FAULT: ' + '; '.join(p['faults']) if p['faults'] else ''}")
    if not report["packs"]:
        print("  none")
    if report["other_members"]:
        print()
        print("Other members (no rule):")
        for o in report["other_members"]:
            print(f"  {o['crate']:<17} normal: {short(o['normal_core_dependencies'])}; used in code: "
                  f"{short(o['used_in_code'])}; dev: {short(o['dev_core_dependencies'])}")
    if report["missing_crates"]:
        print()
        print("Notions of the table with no crate: " + short(report["missing_crates"]))
    if report["manifest_errors"]:
        print()
        print("Manifests that could not be read:")
        for e in report["manifest_errors"]:
            print(f"  {e}")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--workspace", type=Path, default=default_workspace_root(__file__))
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    try:
        report = check(args.workspace)
    except SystemExit as error:
        print(error, file=sys.stderr)
        return 2
    if args.json:
        json.dump(report, sys.stdout, indent=2)
        print()
    else:
        print_table(report)
    return 1 if report["faults"] else 0


if __name__ == "__main__":
    signal.signal(signal.SIGPIPE, signal.SIG_DFL)
    sys.exit(main())
