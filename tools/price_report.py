#!/usr/bin/env python3
"""Print the numbers of a `price_cut.py` result: seconds per real change, over the changes that touch the core.

  python3 -I tools/price_report.py <out.json> [--json]

Each set of the result counts as many times as it has changes (118 in all). Printed: check seconds per change
(median, 90th percentile, worst); the tests a change can reach (median, worst) and edit to green (check plus reachable
tests of the same change: median, 90th percentile), once for each reading that was measured: packs reached as the
canaries alone (the rule of `tools/test_change.py`), and every pack that depends on the change (`price_cut.py
--every-dependent`); the core from nothing; the depth of the graph; after how many of the
changes a pack was checked again; what a pack pays after an edit in the pack and after an edit in a core crate; the
five slowest sets; and, when `<out.json>.cargo.log` is beside it, the outside crates that `Compiling` names inside the
test sets (0 when every selection builds with the workspace's features: `tools/workspace_hack.py`). Exit 0; 2 on bad input.
"""
import json, os, re, sys

def outside_compiled(log_path):
    """set -> the outside crates cargo compiled during that test set's runs, from price_cut.py's cargo log. A crate of
    the workspace is named with its folder; an outside crate is not."""
    found, current = {}, None
    for line in open(log_path, errors="replace"):
        m = re.match(r"==== \S+ (\S+)(?: (\S+))? ", line)
        if m:
            t = re.match(r"==== \S+ test (\S+) \d+", line)
            current = t.group(1) if t and "test_change.py" in line else None
            continue
        c = re.match(r"\s+Compiling (\S+) v\S+\s*$", line)
        if c and current:
            found.setdefault(current, []).append(c.group(1))
    return found

def quantile(pairs, q):
    """pairs: (value, weight). The smallest value with at least q of the weight at or below it."""
    pairs = sorted(pairs); total = sum(w for _, w in pairs); run = 0
    for v, w in pairs:
        run += w
        if run >= q * total: return v
    return pairs[-1][0]

def main():
    a = [x for x in sys.argv[1:] if not x.startswith("--")]
    if len(a) != 1 or "--help" in sys.argv:
        print(__doc__); return 2 if len(a) != 1 else 0
    d = json.load(open(a[0]))
    cs = [(s["median_seconds"], s["changes"]) for s in d["check_sets"]]
    n = sum(w for _, w in cs)
    out = {"host": d.get("host"), "commit": d.get("commit"), "changes": n, "sets": len(cs),
           "check_median": quantile(cs, 0.5), "check_p90": quantile(cs, 0.9), "check_worst": max(v for v, _ in cs),
           "check_mean": round(sum(v * w for v, w in cs) / n, 2),
           "core_from_nothing_own": d["cold_own"]["median_seconds"], "from_nothing_with_outside_crates": d["cold_all"]["seconds"],
           "core_crates": d["graph"]["core_crates"], "depth_core": d["graph"]["depth_core"],
           "changes_after_which_a_pack_is_checked_again": sum(s["changes"] for s in d["check_sets"] if s.get("pack_checked_again")),
           "pack_own_check": d["pack_check"]["own"]["median_seconds"],
           "pack_after_core_edit": {k: [v["seconds"], len(v["rechecked"])] for k, v in d["pack_check"]["after_notion_edit"].items()},
           "cargo_failures": d.get("cargo_failures")}
    readings = [("test_sets", "", "the canary packs alone" if "canary_packs" in d else "as measured"),
                ("test_sets_every_dependent", "_every_dependent", "every pack that depends on the change")]
    for key, suffix, _ in readings:
        if key not in d: continue
        ts = {s["set"]: s["median_seconds"] for s in d[key]}
        tw = [(s["median_seconds"], s["changes"]) for s in d[key]]
        green = [(s["median_seconds"] + ts[s["set"]], s["changes"]) for s in d["check_sets"] if s["set"] in ts]
        out.update({"tests_median" + suffix: quantile(tw, 0.5), "tests_worst" + suffix: max(v for v, _ in tw),
                    "edit_to_green_p90" + suffix: round(quantile(green, 0.9), 2), "edit_to_green_median" + suffix: round(quantile(green, 0.5), 2)})
    if "test_sets" in d:
        out.update({"test_counts": d.get("test_counts"), "pack_own_tests": d.get("pack_test_own", {}).get("median_seconds")})
    if "--json" in sys.argv:
        print(json.dumps(out, indent=1)); return 0
    print(f"{out['changes']} core changes in {out['sets']} sets, on {out['host']}, commit {out['commit']}, {out['core_crates']} core crates, depth {out['depth_core']}")
    print(f"check per change: median {out['check_median']} s, 90th {out['check_p90']} s, worst {out['check_worst']} s, mean {out['check_mean']} s")
    for _, x, packs in readings:
        if "tests_median" + x in out:
            print(f"reachable tests (packs: {packs}; test programs at a time: {d['settings'].get('test_jobs', 'one, the old order')}): "
                  f"median {out['tests_median' + x]} s, worst {out['tests_worst' + x]} s; "
                  f"edit to green: median {out['edit_to_green_median' + x]} s, 90th {out['edit_to_green_p90' + x]} s")
    if "tests_median" in out:
        print(f"tests of the whole workspace: {out['test_counts']}")
    print(f"core from nothing: own crates {out['core_from_nothing_own']} s, with outside crates {out['from_nothing_with_outside_crates']} s")
    print(f"a pack is checked again after {out['changes_after_which_a_pack_is_checked_again']} of {out['changes']} core changes")
    print(f"pack edited: check {out['pack_own_check']} s" + (f", its tests {out['pack_own_tests']} s" if out.get("pack_own_tests") else ""))
    print("pack after an edit in: " + ", ".join(f"{k} {v[0]} s ({v[1]} crates again)" for k, v in out["pack_after_core_edit"].items()))
    slow = sorted(d["check_sets"], key=lambda s: -s["median_seconds"])[:5]
    print("slowest sets: " + ", ".join(f"{s['set']} {s['median_seconds']} s ({s['changes']})" for s in slow))
    log = a[0] + ".cargo.log"
    if os.path.exists(log):
        found = outside_compiled(log)
        print(f"outside crates compiled in the test sets: {sum(map(len, found.values()))}" +
              "".join(f"; {k} {len(v)} ({' '.join(sorted(set(v))[:6])})" for k, v in sorted(found.items(), key=lambda kv: -len(kv[1]))[:5]))
    print(f"cargo commands that failed: {out['cargo_failures']}")
    return 0

sys.exit(main())
