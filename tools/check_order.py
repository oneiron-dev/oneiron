#!/usr/bin/env python3
"""Check the order of the workspace: which crate may name which.

What it does
  Every member says its own place in its manifest, so no list of crates is kept by hand:

      [package.metadata.order]
      layer = "values" | "notion" | "gate" | "leaf" | "forms" | "pack" | "proof" | "host" | "import"
      row = 7        # core crates only: a crate names only crates of a lower row
      publisher = "pack-tasks"    # crates of published forms only: the pack whose forms it holds

  The dependencies are Cargo's own (`cargo metadata`, the resolved graph). Faults:
  (1) a member without `layer`, or a core crate (`core-*`) without `row`, or two core crates with one row;
  (2) a core crate with a normal or build dependency on a core crate whose row is not lower;
  (3) a `values` crate that names a crate of another layer (values stand on values only);
  (4) a `notion` crate that names a `gate` crate; any core crate that names a crate of forms, a pack, a proof, a host or an
      importer;
  (5) a `leaf` crate that names a crate of the core other than `core-base`;
  (6) a `pack` crate with a normal or build dependency on any workspace crate other than `core-pack-api` and the
      crates of published forms, or whose resolved closure of normal dependencies holds a workspace crate that is
      neither of layer `values` nor of layer `forms` (a pack reaches no crate that holds rules);
  (7) a `proof` crate that is a normal dependency of a core crate, a crate of forms or a pack;
  (8) a `forms` crate that is not named `forms-<port>`, whose publisher is neither a workspace pack nor its listed
      hub publisher, or that names a workspace crate other than `core-pack-api` and crates of its own layer.
      `tools/check_forms.py` holds that no pack spells one of its types again.
  (9) a consolidated heavy crate listed in `TEST_BINARY_LIMITS` whose integration test binary count (`kind` contains
      `"test"`) exceeds its limit; add new tests as submodules inside an existing suite rather than new `tests/*.rs`.
  Dev-dependencies are free (a notion tests on a real Store, a pack in a real vault) and are listed with --verbose.

Arguments
  --workspace PATH   the workspace root (default: the folder above this tools folder)
  --json             print a JSON object
  --verbose          also list each member's row, layer and dependencies by kind

Exit codes
  0  no fault    1  a fault    2  the workspace cannot be read (cargo metadata failed)
"""
import argparse, json, os, subprocess, sys

# These forms stay in the workspace when their publishers move to the hub in Wave 0.
HUB_PUBLISHERS = {
    ("forms-agent-voices", "pack-agent-voices"),
    ("forms-code-verification", "pack-code-verification"),
    ("forms-task-types", "pack-task-types"),
    ("forms-tools", "pack-tool-connectors"),
}

# Integration test binary ratchet for consolidated heavy crates (rule 9).
# Add new tests as submodules of an existing suite (e.g. tests/all/ or tests/*_suite/) rather than new tests/*.rs.
TEST_BINARY_LIMITS = {
    "core-base": 1,
    "core-checkin": 1,
    "core-gate": 4,
    "core-gate-read": 1,
    "core-gate-tests": 9,
    "core-memory": 1,
    "core-store": 2,
    "host-home": 13,
    "host-job-unit": 1,
    "host-node": 29,
    "proofs-host": 3,
}


def check_test_binary_limits(packages):
    faults = []
    for p in sorted(packages, key=lambda item: item["name"]):
        name = p["name"]
        limit = TEST_BINARY_LIMITS.get(name)
        if limit is None:
            continue
        tests = sorted(t["name"] for t in p.get("targets", []) if "test" in (t.get("kind") or []))
        if len(tests) > limit:
            faults.append((
                9,
                name,
                f"has {len(tests)} integration test binaries (ratchet limit {limit}); add new tests inside an existing suite instead of a new top-level tests/*.rs",
            ))
    return faults

def main():
    ap = argparse.ArgumentParser(add_help=False)
    ap.add_argument("--workspace", default=os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    ap.add_argument("--json", action="store_true"); ap.add_argument("--verbose", action="store_true")
    ap.add_argument("--help", "-h", action="store_true")
    a = ap.parse_args()
    if a.help:
        print(__doc__); return 0
    try:
        out = subprocess.run(["cargo", "metadata", "--format-version", "1", "--offline", "--locked"], cwd=a.workspace,
                             capture_output=True, text=True)
        if out.returncode != 0:
            out = subprocess.run(["cargo", "metadata", "--format-version", "1"], cwd=a.workspace, capture_output=True, text=True)
        if out.returncode != 0:
            print(out.stderr.strip(), file=sys.stderr); return 2
        meta = json.loads(out.stdout)
    except (OSError, ValueError) as e:
        print(f"error: {e}", file=sys.stderr); return 2
    members = set(meta["workspace_members"])
    by_id = {p["id"]: p for p in meta["packages"]}
    name_of = {i: by_id[i]["name"] for i in members}
    info = {}
    for i in members:
        p = by_id[i]
        order = ((p.get("metadata") or {}).get("order") or {})
        info[p["name"]] = {"layer": order.get("layer"), "row": order.get("row"), "publisher": order.get("publisher"), "normal": set(), "dev": set(), "id": i}
    resolve = {n["id"]: n for n in meta["resolve"]["nodes"]}
    for i in members:
        me = name_of[i]
        for d in resolve[i]["deps"]:
            if d["pkg"] not in members: continue
            kinds = {k["kind"] or "normal" for k in d["dep_kinds"]}
            if kinds & {"normal", "build"}: info[me]["normal"].add(name_of[d["pkg"]])
            elif "dev" in kinds: info[me]["dev"].add(name_of[d["pkg"]])
    faults = []
    rows = {}
    for name, m in sorted(info.items()):
        if m["layer"] not in ("values", "notion", "gate", "leaf", "forms", "pack", "proof", "host", "import"):
            faults.append((1, name, "its manifest has no [package.metadata.order] layer (or an unknown one)")); continue
        if name.startswith("core-"):
            if not isinstance(m["row"], int):
                faults.append((1, name, "a core crate without a row in [package.metadata.order]")); continue
            if m["row"] in rows:
                faults.append((1, name, f"row {m['row']} is also the row of {rows[m['row']]}"))
            rows[m["row"]] = name
    def layer(n): return info[n]["layer"]
    for name, m in sorted(info.items()):
        if layer(name) == "forms" or name.startswith("forms-"):
            if layer(name) != "forms" or not name.startswith("forms-"):
                faults.append((8, name, "a crate of published forms is named `forms-<port>` and is of layer `forms`"))
            elif m["publisher"] in info:
                if layer(m["publisher"]) != "pack":
                    faults.append((8, name, f"its publisher {m['publisher']} is no pack of the workspace"))
            elif (name, m["publisher"]) not in HUB_PUBLISHERS:
                faults.append((8, name, f"its publisher {m['publisher']} is neither a workspace pack nor its hub publisher"))
        for dep in sorted(m["normal"]):
            d = info[dep]
            if name.startswith("core-"):
                if dep.startswith("core-") and isinstance(m["row"], int) and isinstance(d["row"], int) and d["row"] >= m["row"]:
                    faults.append((2, name, f"names {dep} (row {d['row']}), which is not below its own row {m['row']}"))
                if layer(name) == "values" and layer(dep) != "values":
                    faults.append((3, name, f"a crate of values names {dep}, a crate of layer {layer(dep)}"))
                if layer(name) == "notion" and layer(dep) == "gate":
                    faults.append((4, name, f"a notion names the Gate's crate {dep}"))
                if layer(dep) in ("forms", "pack", "proof", "host", "import"):
                    faults.append((4, name, f"a core crate names {dep}, a crate of layer {layer(dep)}"))
            if layer(name) == "leaf" and dep != "core-base":
                faults.append((5, name, f"a copied leaf names {dep}; a leaf may name core-base only"))
            if layer(name) == "pack" and dep != "core-pack-api" and layer(dep) != "forms":
                faults.append((6, name, f"a pack names {dep}; a pack names core-pack-api and crates of published forms, nothing else of the workspace"))
            if layer(name) == "forms" and dep != "core-pack-api" and layer(dep) != "forms":
                faults.append((8, name, f"a crate of published forms names {dep}; it names core-pack-api and crates of its own layer"))
            if layer(dep) == "proof" and layer(name) in ("values", "notion", "gate", "forms", "pack", "leaf"):
                faults.append((7, name, f"names the proof crate {dep} as a normal dependency"))
        if layer(name) == "pack":
            seen, todo = set(), [m["id"]]
            while todo:
                cur = todo.pop()
                for d in resolve[cur]["deps"]:
                    kinds = {k["kind"] or "normal" for k in d["dep_kinds"]}
                    if not (kinds & {"normal", "build"}) or d["pkg"] in seen: continue
                    seen.add(d["pkg"]); todo.append(d["pkg"])
            for i in sorted(seen & members):
                if layer(name_of[i]) not in ("values", "forms"):
                    faults.append((6, name, f"reaches {name_of[i]} (layer {layer(name_of[i])}) through its normal dependencies"))
    faults.extend(check_test_binary_limits(by_id[i] for i in members))
    if a.json:
        print(json.dumps({"faults": [{"rule": r, "crate": c, "what": w} for r, c, w in faults],
                          "members": {n: {"layer": m["layer"], "row": m["row"], "normal": sorted(m["normal"]), "dev": sorted(m["dev"])} for n, m in info.items()}}, indent=1))
    else:
        print(f"Order check of {a.workspace}: {len(info)} members, {len(faults)} fault(s)")
        if a.verbose:
            for name, m in sorted(info.items(), key=lambda kv: (kv[1]["row"] if isinstance(kv[1]["row"], int) else 999, kv[0])):
                row = f"{m['row']:>2}" if isinstance(m["row"], int) else " -"
                print(f"  {row}  {str(m['layer']):7} {name:20} names: {' '.join(sorted(m['normal'])) or '-'}   | tests also: {' '.join(sorted(m['dev'])) or '-'}")
        for r, c, w in faults:
            print(f"  FAULT ({r}) {c}: {w}")
    return 1 if faults else 0

if __name__ == "__main__":
    sys.exit(main())
