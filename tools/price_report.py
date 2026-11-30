#!/usr/bin/env python3
"""Print the numbers of a `price_cut.py` result: seconds per real change, over the changes that touch the core.

  python3 -I tools/price_report.py <out.json> [--json]

Each set of the result counts as many times as it has changes (118 in all). Printed: check seconds per change
(median, 90th percentile, worst); the tests a change can reach (median, worst); edit to green (check plus reachable
tests of the same change: 90th percentile); the core from nothing; the depth of the graph; after how many of the
changes a pack was checked again; what a pack pays after an edit in the pack and after an edit in a core crate; the
five slowest sets. Exit 0; 2 on bad input.
"""
import json, sys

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
    if "test_sets" in d:
        ts = {s["set"]: s["median_seconds"] for s in d["test_sets"]}
        tw = [(s["median_seconds"], s["changes"]) for s in d["test_sets"]]
        green = [(s["median_seconds"] + ts[s["set"]], s["changes"]) for s in d["check_sets"] if s["set"] in ts]
        out.update({"tests_median": quantile(tw, 0.5), "tests_worst": max(v for v, _ in tw),
                    "edit_to_green_p90": round(quantile(green, 0.9), 2), "edit_to_green_median": round(quantile(green, 0.5), 2),
                    "test_counts": d.get("test_counts"), "pack_own_tests": d.get("pack_test_own", {}).get("median_seconds")})
    if "--json" in sys.argv:
        print(json.dumps(out, indent=1)); return 0
    print(f"{out['changes']} core changes in {out['sets']} sets, on {out['host']}, commit {out['commit']}, {out['core_crates']} core crates, depth {out['depth_core']}")
    print(f"check per change: median {out['check_median']} s, 90th {out['check_p90']} s, worst {out['check_worst']} s, mean {out['check_mean']} s")
    if "tests_median" in out:
        print(f"reachable tests: median {out['tests_median']} s, worst {out['tests_worst']} s; edit to green: median {out['edit_to_green_median']} s, 90th {out['edit_to_green_p90']} s")
        print(f"tests of the whole workspace: {out['test_counts']}")
    print(f"core from nothing: own crates {out['core_from_nothing_own']} s, with outside crates {out['from_nothing_with_outside_crates']} s")
    print(f"a pack is checked again after {out['changes_after_which_a_pack_is_checked_again']} of {out['changes']} core changes")
    print(f"pack edited: check {out['pack_own_check']} s" + (f", its tests {out['pack_own_tests']} s" if out.get("pack_own_tests") else ""))
    print("pack after an edit in: " + ", ".join(f"{k} {v[0]} s ({v[1]} crates again)" for k, v in out["pack_after_core_edit"].items()))
    slow = sorted(d["check_sets"], key=lambda s: -s["median_seconds"])[:5]
    print("slowest sets: " + ", ".join(f"{s['set']} {s['median_seconds']} s ({s['changes']})" for s in slow))
    print(f"cargo commands that failed: {out['cargo_failures']}")
    return 0

sys.exit(main())
