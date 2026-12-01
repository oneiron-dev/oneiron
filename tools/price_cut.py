#!/usr/bin/env python3
"""price_cut.py: time `cargo check` and the reachable tests of this workspace, change set by change set.

Usage (on the measuring machine, inside nothing else's build):
    python3 -I tools/price_cut.py <workspace dir> <changes_core_sets.tsv> <out json>
        [--cargo PATH] [--check-runs 3] [--test-runs-top 3] [--cold-runs 3] [--pack-runs 3]
        [--skip-tests] [--sets-limit N] [--pack-probes "store grant memory gate ..."] [--online] [--every-dependent]
        [--test-jobs N]

The change sets are `tools/timing/changes_core_sets.tsv`: the 118 real changes of the fortnight 14 to 28 Nov 2026
that touched the core, each placed on the crates of this cut (a set is a list of crates without the `core-` prefix).
A timing edit goes to the root file of each crate of the set (`<crate folder>/src/lib.rs`): one private const with a
new name. Nothing else names the crates: the members and their graph are read from `cargo metadata`, a pack is a
member whose manifest says `layer = "pack"`, and "the pack" of pack_check and pack_test_own is the first canary pack by
name (the first pack by name when no canary is named), so that the figure stays one pack's as packs are added. CARGO_BUILD_JOBS is removed from the environment (cargo uses
every thread); every cargo command runs with --offline unless --online is given. Wall seconds, time.monotonic().

Measures, in this order:
  cold_all         cargo check --workspace with an empty target folder (outside crates too), once
  cold_own         cargo clean -p <every workspace member>, then cargo check --workspace --timings,
                   median of --cold-runs; per-crate check seconds come from cargo's --timings page
  check_sets       for every set except `-`: the edit, then cargo check --workspace; median of --check-runs (a new
                   edit each run). `rechecked` lists the crates cargo checked again in the last run and
                   `pack_checked_again` says whether a pack was among them
  pack_check       cargo check -p <pack> after an edit in the pack (median of --pack-runs), and after an edit in
                   each crate of --pack-probes (once each), with the crates checked again
  pack_test_own    cargo test -p <pack> after an edit in the pack (median of --pack-runs)
  test_sets        after one untimed cargo test --workspace (its counts are recorded): for every set, the same kind
                   of edit, then the command a builder runs, `tools/test_change.py <the edited crates> --jobs N`:
                   that script says what the change reaches (each edited crate and every member that depends on it,
                   directly or not, by normal or dev dependency, and of the packs only the canaries of the root
                   manifest), builds once and runs the test programs N at a time (build and run together). N is
                   --test-jobs, by default that script's own default on this machine; 1 is the old order, one
                   program after another. Median of --test-runs-top for the sets of one crate that are changed
                   most, once for every other set
  test_sets_every_dependent   only with --every-dependent: the old reading as well, where a set reaches every pack
                   that depends on it. A set that reaches the same members under both readings is measured once
                   and its figure stands in both (`measured_once`)
Edits accumulate during the run (so no earlier edit is re-checked by a later set) and every edited file is put
back byte for byte, with its old modification time, at the end (also on an interrupt). It records uptime before and
after each phase, the CPU model, nproc and versions.
Exit 0 when every cargo command succeeded, 1 when one failed (recorded in the JSON), 2 on bad arguments.
"""
import json
import os
import re
import shutil
import signal
import socket
import statistics
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from test_change import default_jobs, graph_of, test_counts, tests_reached  # noqa: E402  (the one place of the rule: what a change's tests reach)

TEST_CHANGE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "test_change.py")

TOP_SETS = ["gate", "gate-read", "gate-bodies", "grant", "scope", "setting", "replica", "memory", "run", "secret", "store"]
PACK_PROBES = "store grant memory gate gate-read gate-bodies scope rows"


def uptime():
    try:
        return subprocess.run(["uptime"], capture_output=True, text=True).stdout.strip()
    except OSError:
        return open("/proc/loadavg").read().strip()


def loadavg():
    return open("/proc/loadavg").read().split()[:3]


def cpu_model():
    for line in open("/proc/cpuinfo"):
        if line.startswith("model name"):
            return line.split(":", 1)[1].strip()
    return "unknown"


class Runner:
    def __init__(self, ws, cargo, logf):
        self.ws = ws
        self.cargo = cargo
        self.log = logf
        self.env = dict(os.environ)
        for k in ("CARGO_BUILD_JOBS", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_TARGET_DIR"):
            self.env.pop(k, None)
        self.online = False
        self.env["CARGO_NET_OFFLINE"] = "true"
        self.env["CARGO_TERM_COLOR"] = "never"
        self.failures = 0

    def run(self, args, label, env_extra=None, command=None):
        """Runs cargo with `args`, or `command` as it stands (the test script, which runs the same cargo itself)."""
        env = dict(self.env)
        if env_extra:
            env.update(env_extra)
        cmd = command or [self.cargo] + args + ([] if self.online else ["--offline"])
        la = loadavg()
        self.log.write(f"\n==== {time.strftime('%T')} {label}: {' '.join(cmd)} (load {' '.join(la)})\n")
        self.log.flush()
        t0 = time.monotonic()
        p = subprocess.run(cmd, cwd=self.ws, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        dt = time.monotonic() - t0
        out = p.stdout
        # keep the head (what was built) and the tail (the test results) of a long output
        self.log.write(out if len(out) <= 60000 else out[:40000] + "\n[... output cut ...]\n" + out[-20000:])
        self.log.write(f"\n---- exit {p.returncode} in {dt:.3f} s\n")
        self.log.flush()
        if p.returncode != 0:
            self.failures += 1
        return {"seconds": round(dt, 3), "exit": p.returncode, "load_before": la}, p.stdout


class Editor:
    """Appends private consts; restores every touched file byte for byte with its mtime."""

    def __init__(self, ws):
        self.ws = ws
        self.saved = {}
        self.n = 0

    def edit(self, rel):
        path = os.path.join(self.ws, rel)
        if path not in self.saved:
            st = os.stat(path)
            self.saved[path] = (open(path, "rb").read(), st.st_atime_ns, st.st_mtime_ns)
        self.n += 1
        with open(path, "a", encoding="utf-8") as f:
            f.write(f"\n#[allow(dead_code)]\nconst TIMING_EDIT_{self.n}: u32 = {self.n};\n")

    def restore(self):
        for path, (data, at, mt) in self.saved.items():
            with open(path, "wb") as f:
                f.write(data)
            os.utime(path, ns=(at, mt))
        self.saved = {}


def median(xs):
    xs = [x for x in xs if x is not None]
    return round(statistics.median(xs), 3) if xs else None


def parse_timings(ws):
    """Per-unit seconds from the newest cargo-timing*.html under target/cargo-timings."""
    d = os.path.join(ws, "target", "cargo-timings")
    if not os.path.isdir(d):
        return None
    files = sorted((os.path.join(d, f) for f in os.listdir(d) if f.startswith("cargo-timing-")), key=os.path.getmtime)
    if not files:
        return None
    html = open(files[-1], encoding="utf-8").read()
    m = re.search(r"const UNIT_DATA = (\[.*?\]);\s*\n", html, re.S)
    if not m:
        return None
    try:
        data = json.loads(m.group(1))
    except json.JSONDecodeError:
        return None
    res = {}
    for u in data:
        name = u.get("name")
        if "build script" in str(u.get("target", "")):
            continue
        res[name] = max(res.get(name, 0.0), round(float(u.get("duration", 0.0)), 3))
    return res


def main(argv):
    a = argv[1:]
    opts = {"--cargo": "cargo", "--check-runs": "3", "--test-runs-top": "3", "--cold-runs": "3", "--pack-runs": "3", "--sets-limit": "0", "--pack-probes": PACK_PROBES,
            "--test-jobs": str(default_jobs())}
    flags = {"--skip-tests": False, "--online": False, "--every-dependent": False}
    pos = []
    i = 0
    while i < len(a):
        if a[i] in opts:
            opts[a[i]] = a[i + 1]
            i += 2
        elif a[i] in flags:
            flags[a[i]] = True
            i += 1
        elif a[i] in ("-h", "--help"):
            print(__doc__)
            return 0
        else:
            pos.append(a[i])
            i += 1
    if len(pos) != 3:
        print(__doc__, file=sys.stderr)
        return 2
    ws, sets_tsv, out_json = (os.path.abspath(p) for p in pos)
    own_tree = os.path.dirname(os.path.dirname(os.path.realpath(__file__)))
    if os.path.realpath(ws) != own_tree:  # the test script beside this one tests the tree it stands in, never another
        print(f"price_cut.py: the workspace {ws} is not the tree this script stands in ({own_tree}): run the copy inside that workspace", file=sys.stderr)
        return 2
    check_runs, test_top, cold_runs, pack_runs = (int(opts[k]) for k in ("--check-runs", "--test-runs-top", "--cold-runs", "--pack-runs"))
    logf = open(out_json + ".cargo.log", "w", encoding="utf-8")
    test_jobs = int(opts["--test-jobs"])
    R = Runner(ws, opts["--cargo"], logf)
    if os.path.dirname(opts["--cargo"]):  # the test script calls `cargo`: it finds this one
        R.env["PATH"] = os.path.dirname(os.path.abspath(opts["--cargo"])) + os.pathsep + R.env.get("PATH", "")
    if flags["--online"]:
        R.online = True
        R.env.pop("CARGO_NET_OFFLINE", None)
    E = Editor(ws)

    def on_signal(signum, _frame):
        E.restore()
        sys.exit(130)

    signal.signal(signal.SIGTERM, on_signal)
    signal.signal(signal.SIGINT, on_signal)

    res = {
        "tool": "price_cut.py",
        "cut": "the workspace as it is",
        "commit": subprocess.run(["git", "rev-parse", "--short", "HEAD"], cwd=ws, capture_output=True, text=True).stdout.strip() or "no git here",
        "workspace": ws,
        "started": time.strftime("%FT%T%z"),
        "host": socket.gethostname(),
        "cpu_model": cpu_model(),
        "nproc": os.cpu_count(),
        "cargo": subprocess.run([opts["--cargo"], "--version"], capture_output=True, text=True).stdout.strip(),
        "rustc": subprocess.run(["rustc", "--version"], capture_output=True, text=True, env=R.env).stdout.strip(),
        "settings": {"CARGO_BUILD_JOBS": "unset", "offline": True, "check_runs": check_runs, "test_runs_top": test_top,
                     "cold_runs": cold_runs, "pack_runs": pack_runs, "test_jobs": test_jobs},
        "uptime": {"start": uptime()},
    }

    # ---- graph from cargo metadata
    md = json.loads(subprocess.run([opts["--cargo"], "metadata", "--format-version", "1", "--no-deps"] + ([] if flags["--online"] else ["--offline"]),
                                   cwd=ws, env=R.env, capture_output=True, text=True, check=True).stdout)
    pkgs = {p["name"]: p for p in md["packages"]}
    names = sorted(pkgs)
    normal = {n: sorted({d["name"] for d in pkgs[n]["dependencies"] if d["name"] in pkgs and d.get("kind") in (None, "build")}) for n in names}
    layers, deps, _folders, canaries = graph_of(md)
    anydep = {n: sorted(deps[n]) for n in names}
    memo = {}

    def depth(n):
        if n not in memo:
            memo[n] = 1 + max((depth(d) for d in normal[n]), default=0)
        return memo[n]

    core = [n for n in names if n.startswith("core-")]
    res["graph"] = {
        "members": len(names),
        "core_crates": len(core),
        "depth_core": max(depth(n) for n in core),
        "depth_workspace": max(depth(n) for n in names),
        "normal_deps": normal,
        "all_deps": anydep,
    }

    res["canary_packs"] = sorted(canaries)

    # ---- the sets
    sets = []
    with open(sets_tsv, encoding="utf-8") as f:
        hdr = f.readline().rstrip("\n").split("\t")
        for line in f:
            row = dict(zip(hdr, line.rstrip("\n").split("\t")))
            if row[hdr[0]] == "-":
                continue
            sets.append((row[hdr[0]], int(row["changes"])))
    if int(opts["--sets-limit"]):
        sets = sets[: int(opts["--sets-limit"])]
    def crate_of(short):
        name = short if short in pkgs else "core-" + short
        if name not in pkgs:
            raise SystemExit(f"the change sets name {short!r}, which is no member of this workspace")
        folder = os.path.relpath(os.path.dirname(pkgs[name]["manifest_path"]), ws)
        return {"package": name, "edit_file": os.path.join(folder, "src", "lib.rs")}

    class Crates(dict):
        def __missing__(self, short):
            self[short] = crate_of(short)
            return self[short]

    notions = Crates()
    packs = [n for n in names if layers[n] == "pack"]
    if not packs:
        raise SystemExit("no member says layer = \"pack\" in [package.metadata.order]")
    pack_pkg = min(canaries, default=packs[0])
    pack_file = crate_of(pack_pkg)["edit_file"]
    res["pack"] = pack_pkg

    def edit_set(setname):
        for nt in setname.split(","):
            E.edit(notions[nt]["edit_file"])

    def set_packages(setname):
        return sorted({notions[nt]["package"] for nt in setname.split(",")})

    try:
        # ---- cold
        target = os.path.join(ws, "target")
        if os.path.exists(target):
            shutil.rmtree(target)
        res["uptime"]["before_cold"] = uptime()
        r, _ = R.run(["check", "--workspace"], "cold_all")
        res["cold_all"] = r
        clean_args = ["clean"]
        for n in names:
            clean_args += ["-p", n]
        runs = []
        per_crate_runs = []
        for k in range(cold_runs):
            R.run(clean_args, f"clean {k + 1}")
            r, _ = R.run(["check", "--workspace", "--timings"], f"cold_own {k + 1}")
            runs.append(r)
            per_crate_runs.append(parse_timings(ws) or {})
        res["cold_own"] = {"runs": runs, "median_seconds": median([x["seconds"] for x in runs])}
        pc = {}
        for n in names:
            vals = [d.get(n) for d in per_crate_runs if d.get(n) is not None]
            pc[n] = median(vals)
        res["per_crate_check_seconds"] = pc
        res["per_crate_note"] = "duration of each workspace crate's check unit in cargo --timings of the cold_own runs (median)"

        # ---- check per set
        res["uptime"]["before_check_sets"] = uptime()
        R.run(["check", "--workspace"], "settle before check sets")
        cs = []
        for setname, changes in sets:
            runs = []
            for k in range(check_runs):
                edit_set(setname)
                r, out = R.run(["check", "--workspace"], f"check {setname} {k + 1}")
                runs.append(r)
            rechecked = re.findall(r"Checking (\S+) v", out)
            cs.append({"set": setname, "changes": changes, "packages": set_packages(setname), "runs": runs,
                       "median_seconds": median([x["seconds"] for x in runs]), "rechecked": rechecked,
                       "pack_checked_again": any(p in rechecked for p in packs)})
        res["check_sets"] = cs

        # ---- pack
        res["uptime"]["before_pack"] = uptime()
        R.run(["check", "--workspace"], "settle before pack")
        R.run(["check", "-p", pack_pkg], "settle pack alone")
        runs = []
        for k in range(pack_runs):
            E.edit(pack_file)
            r, _ = R.run(["check", "-p", pack_pkg], f"pack own {k + 1}")
            runs.append(r)
        probes = {}
        for nt in opts["--pack-probes"].split():
            E.edit(notions[nt]["edit_file"])
            r, out = R.run(["check", "-p", pack_pkg], f"pack after {nt}")
            r["rechecked"] = re.findall(r"Checking (\S+) v", out)
            probes[nt] = r
        res["pack_check"] = {"own": {"runs": runs, "median_seconds": median([x["seconds"] for x in runs])}, "after_notion_edit": probes}

        if not flags["--skip-tests"]:
            res["uptime"]["before_tests"] = uptime()
            r, out = R.run(["test", "--workspace"], "test settle (counts)")
            p, f, ig = test_counts(out)
            res["test_counts"] = {"passed": p, "failed": f, "ignored": ig, "exit": r["exit"], "seconds": r["seconds"]}
            runs = []
            for k in range(pack_runs):
                E.edit(pack_file)
                r, _ = R.run(["test", "-p", pack_pkg], f"pack test own {k + 1}")
                runs.append(r)
            res["pack_test_own"] = {"runs": runs, "median_seconds": median([x["seconds"] for x in runs])}

            def measure_test_sets(every_dependent):
                ts = []
                for setname, changes in sets:
                    pk = set_packages(setname)
                    reach = tests_reached(pk, deps, layers, canaries, every_dependent)
                    same = [s for s in res.get("test_sets", []) if s["set"] == setname and s["reachable"] == reach]
                    if same:
                        ts.append(dict(same[0], measured_once=True))
                        continue
                    nrun = test_top if ("," not in setname and setname in TOP_SETS) else 1
                    runs = []
                    for k in range(nrun):
                        edit_set(setname)
                        command = [sys.executable, "-I", TEST_CHANGE] + pk + ["--jobs", str(test_jobs)] + (["--every-dependent"] if every_dependent else [])
                        r, _ = R.run(None, f"test {setname} {k + 1}" + (" every dependent" if every_dependent else ""), command=command)
                        runs.append(r)
                    ts.append({"set": setname, "changes": changes, "packages": pk, "reachable": reach, "runs": runs,
                               "median_seconds": median([x["seconds"] for x in runs])})
                return ts

            res["test_sets"] = measure_test_sets(False)
            if flags["--every-dependent"]:
                res["test_sets_every_dependent"] = measure_test_sets(True)
    finally:
        E.restore()
        res["uptime"]["end"] = uptime()
        res["finished"] = time.strftime("%FT%T%z")
        res["cargo_failures"] = R.failures
        os.makedirs(os.path.dirname(out_json), exist_ok=True)
        with open(out_json, "w", encoding="utf-8") as f:
            json.dump(res, f, indent=1)
        logf.close()
    print(f"wrote {out_json} (cargo failures: {R.failures}; test programs at a time: {test_jobs})")
    return 1 if R.failures else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
