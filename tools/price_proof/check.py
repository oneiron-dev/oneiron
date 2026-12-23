#!/usr/bin/env python3
"""check.py: are the price and the money lines still proved for every input?

    python3 -I tools/price_proof/check.py

    price, room, fits   checked_ceiling, checked_room, fits_room        core/core-gate-read/src/quote.rs
    take, close         LineCount::with_hold, LineCount::closed         core/core-line/src/hold.rs

It copies these functions and the types they use, byte for byte, into a crate with nothing else in it, and has Anneal check
the proof of each (price/, room/, ...) against the compiler's own intermediate code of that copy. The first run on a machine sets the
verifier up (setup.sh). Nothing of the repository is written.

    --tree FOLDER   another copy of the repository (default: this one)
    --only NAME     one of price, room, fits, take, close (repeatable)
    --work FOLDER   where the verifier lives and the runs go (default: price_proof in the user's cache folder)
    --out FOLDER    keep each receipt, the commits of the verifier (verifier.json), Anneal's own words, the source it judged,
                    and steps that moved
    --write-steps   write the steps that pass for this source into <name>/Steps.lean of this tree
    --faults        the control: plant each fault of FAULTS in a copy; Lean must refuse every one (exit 0 then)

Exit 0  PROVED        every function asked for.
Exit 3  STEPS MOVED   the statement still holds, but the compiler's steps are not the ones written down: a harmless edit.
                      Run with --write-steps and hand in the changed Steps.lean.
Exit 1  NOT PROVED    neither the steps written down nor new ones for this code prove the statement: read it as a changed
                      price or a changed count until someone shows that it is not. With --faults: a fault was PROVED.
Exit 2  NOT CHECKED   the check itself could not run. It says nothing about the code, and it is not a pass. With --faults: a
                      fault was NOT RUN, so nothing is known of the verifier.
"""
import argparse, concurrent.futures, json, os, pathlib, re, shutil, subprocess, sys, tempfile, time, traceback

HERE = pathlib.Path(__file__).resolve().parent
QUOTE, HOLD = "core/core-gate-read/src/quote.rs", "core/core-line/src/hold.rs"
ROWS, LINE = "core/core-line/src/rows.rs", "core/core-line/src/line.rs"
# the module of the copy: the items it holds, each with the file it comes from
ITEMS = {
    "quote": [(QUOTE, "pub enum CeilingError"), (QUOTE, "pub fn checked_ceiling"), (QUOTE, "pub fn checked_room"), (QUOTE, "pub fn fits_room")],
    "hold": [(ROWS, "pub struct LineCount"), (LINE, "pub enum Cap"), (HOLD, "pub(crate) enum CountRefused"), (HOLD, "impl LineCount"),
             (HOLD, "pub(crate) fn charged_for")],
}
# the proof: its function, and the lemmas it stands on
PROOFS = {
    "price": ("quote::checked_ceiling", ["Lemmas", "Rounding", "Calls"]),
    "room": ("quote::checked_room", ["Lemmas", "Calls"]),
    "fits": ("quote::fits_room", ["Lemmas", "Calls", "Memory"]),
    "take": ("hold::LineCount::with_hold", ["Lemmas", "Calls", "Memory"]),
    "close": ("hold::LineCount::closed", ["Lemmas", "Calls"]),
}
AXIOMS = {"propext", "Quot.sound", "Classical.choice"}  # Lean's own three; a proof here may stand on no other
# (proof, what a reader calls it, the words of the source, the words planted)
FAULTS = [
    ("price", "a price that does not fit is told as a zero input", "map_err(|_| CeilingError::Overflow)", "map_err(|_| CeilingError::ZeroInput)"),
    ("price", "the last division rounds down", "sub_units.div_ceil(u128::from(unit_divisor))", "sub_units / u128::from(unit_divisor)"),
    ("price", "a rate of zero is not refused", " || units_per_quantum == 0", ""),
    ("room", "a room below zero wraps round", "cap.saturating_sub(used)", "cap.wrapping_sub(used)"),
    ("fits", "the last unit of room is refused", "Ok(total <= cap)", "Ok(total < cap)"),
    ("fits", "a sum past 64 bits is answered", "used.checked_add(upper_bound)", "Some(used.saturating_add(upper_bound))"),
    ("take", "what is spent is forgotten", "self.held.checked_add(self.spent)", "self.held.checked_add(0)"),
    ("take", "what passes the cap is let through", "if after <= cap", "if after > cap"),
    ("take", "the hold is not counted", "self.held = self.held.checked_add(amount)", "self.held = self.held.checked_add(0)"),
    ("close", "a cost above the hold is charged", "cost.unwrap_or(amount).min(amount)", "cost.unwrap_or(amount)"),
    ("close", "a cost that is not known is charged as nothing", "cost.unwrap_or(amount)", "cost.unwrap_or(0)"),
]


class NotChecked(Exception):
    pass


def copy_items(tree, module):
    """The items of one module, verbatim, each with the comments and attributes above it."""
    parts, read = [], {}
    # The copy stands alone, so a name of the language must mean the same in both places.
    names = "u64|u128|bool|Option|Result|Some|None|Ok|Err|Clone|Copy|Debug|PartialEq|Eq|Default|Self"
    listed = (HERE / "paths").read_text().split()
    for file, _ in ITEMS[module]:
        if file in read:
            continue
        if file not in listed:
            raise NotChecked(f"{file} is copied but not named in tools/price_proof/paths, so the job would not see an edit of it")
        read[file] = (tree / file).read_text()
        for told in re.findall(r"^(?:pub(?:\([^)]*\))?\s+)?(?:use\s[^;]*;|(?:type|mod|struct|enum|union|trait|fn|const|static)\s+\w+|macro_rules!\s*\w+)", read[file], re.M):
            if re.search(rf"\*|\b({names})\b", told) or "macro_rules" in told:
                raise NotChecked(f"{file} may give a name of the language another meaning, so a copy could mean something else: {told}")
    for file, item in ITEMS[module]:
        lines = read[file].split("\n")
        found = [i for i, line in enumerate(lines) if re.match(rf"{re.escape(item)}\b", line)]
        if len(found) != 1:
            raise NotChecked(f"{file} has {len(found)} items `{item}` at its top level, expected one")
        first = found[0]
        last = next((i for i in range(first, len(lines)) if lines[i] == "}"), None)
        if last is None:
            raise NotChecked(f"the end of `{item}` was not found in {file}")
        while first and re.match(r"(//|#\[)", lines[first - 1]):
            first -= 1
        parts.append("\n".join(lines[first:last + 1]))
    return "\n\n".join(parts) + "\n"


class Run:
    """One function's proof against one source, in a folder of its own under the work folder."""

    def __init__(self, work, name, copied):
        self.name, self.work = name, work
        self.function, lemmas = PROOFS[name]
        module = self.function.split("::")[0]
        self.folder = pathlib.Path(tempfile.mkdtemp(prefix=f"{name}-", dir=work / "runs"))
        (self.folder / "src").mkdir()
        (self.folder / "src/lib.rs").write_text(f"pub mod {module};\n")
        self.source = self.folder / f"src/{module}.rs"
        self.source.write_text(copied)
        proof = self.folder / "proof"
        proof.mkdir()
        modules = ["Spec", *lemmas, "Steps", "Proof"]
        for part in modules:
            shutil.copy((HERE / name if (HERE / name / f"{part}.lean").exists() else HERE) / f"{part}.lean", proof)
        sources = [{"module": m, "path": f"{m}.lean", "role": "specification" if m == "Spec" else "proof"} for m in modules]
        (self.folder / "request.json").write_text(json.dumps({
            "schema_version": 1,
            "compilation": {"source_root": "src", "crate_root": "lib.rs", "crate_name": "price_arithmetic", "edition": "2024", "source_files": ["lib.rs", f"{module}.rs"]},
            "scope": {"kind": "selected_unit", "roots": [self.function]},
            "proof": {"source_root": "proof", "sources": sources}}, indent=1))

    def verify(self, tag):
        """Anneal's own judgement. True: it wrote a receipt and the receipt says what this check needs."""
        started = time.monotonic()
        at = f"/box/runs/{self.folder.name}"
        done = subprocess.run([HERE / "box.sh", self.work, f"cd {at} && cargo-anneal anneal verify --capture /box/bin/anneal-rustc-capture --sysroot /box/toolchain/rust "
                               f"--lean /box/toolchain/lean/bin/lean --request request.json --artifacts {tag} --receipt-out {tag}.receipt.json"],
                              capture_output=True, text=True)
        self.seconds = time.monotonic() - started
        self.words = done.stdout + done.stderr
        (self.folder / f"{tag}.txt").write_text(self.words)
        # what a planted fault must run into: not a build that failed, and not a check that broke off
        self.refused_by_lean = done.returncode == 1 and "VERIFICATION FAILED (proof_failed in phase `audit`" in self.words
        receipt_file = self.folder / f"{tag}.receipt.json"
        if done.returncode == 0 and receipt_file.exists():
            receipt = json.loads(receipt_file.read_text())
            verifier = json.loads((self.work / "verifier.json").read_text())
            if receipt["status"] == "selected_unit_verified" and [s["path"] for s in receipt["selected"]] == [self.function] \
                    and set(receipt["audit"]["axioms"]) <= AXIOMS and not receipt["taint_reasons"] \
                    and receipt["capture_binary_sha256"] == verifier["capture_binary_sha256"]:
                return True
            raise NotChecked(f"Anneal's receipt for {self.function} is not the one asked for: {receipt_file}")
        if done.returncode not in (0, 1) or "compiler_failed" in self.words:
            raise NotChecked(f"Anneal stopped with exit {done.returncode} for {self.function}:\n{self.words[-3000:]}")
        return False

    def write_steps(self, tag):
        """New steps for this code. False when its shape is not one the generator knows."""
        done = subprocess.run([sys.executable, "-I", HERE / "write_steps.py", self.name, self.folder / tag, self.folder / "proof/Steps.lean"], capture_output=True, text=True)
        self.words += done.stderr
        return done.returncode == 0


def judge(work, name, copied):
    """(exit code, the run) for one function."""
    run = Run(work, name, copied)
    if run.verify("as-written"):
        return 0, run
    first, refused = run.words, run.refused_by_lean
    if run.write_steps("as-written") and run.verify("new-steps"):
        return 3, run
    run.words, run.refused_by_lean = first, refused
    return 1, run


def judge_fault(work, name, copied):
    """The same for a planted fault, which counts as refused only when Lean refused it."""
    try:
        code, run = judge(work, name, copied)
    except NotChecked as why:
        return 2, str(why)
    return (code, run) if code != 1 or run.refused_by_lean else (2, run.words)


def main():
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument("--tree", type=pathlib.Path, default=HERE.parent.parent)
    ask.add_argument("--only", action="append", choices=PROOFS)
    ask.add_argument("--work", type=pathlib.Path, default=pathlib.Path(os.environ.get("XDG_CACHE_HOME") or pathlib.Path.home() / ".cache") / "price_proof")
    ask.add_argument("--out", type=pathlib.Path)
    ask.add_argument("--write-steps", action="store_true")
    ask.add_argument("--faults", action="store_true")
    ask.add_argument("--jobs", type=int, default=3, help="proofs at a time (default 3)")
    args = ask.parse_args()
    started = time.monotonic()
    work = args.work.resolve()
    if subprocess.run([HERE / "setup.sh", work], stdout=sys.stderr).returncode:
        raise NotChecked("the verifier could not be set up")
    setup_seconds = time.monotonic() - started
    (work / "runs").mkdir(exist_ok=True)
    verifier = json.loads((work / "verifier.json").read_text())
    print(f"verifier: fork {verifier['fork_commit']} on {verifier['upstream']} {verifier['upstream_commit']}", flush=True)
    names = args.only or list(PROOFS)
    copies = {name: copy_items(args.tree, PROOFS[name][0].split("::")[0]) for name in names}
    if args.faults:
        cases = []
        for name, label, was, planted in FAULTS:
            if name in names:
                if copies[name].count(was) != 1:
                    raise NotChecked(f"the fault \"{label}\" finds its words {copies[name].count(was)} times: {was}")
                cases.append((name, label, copies[name].replace(was, planted)))
    else:
        cases = [(name, None, copies[name]) for name in names]
    word = {0: "PROVED", 3: "STEPS MOVED", 1: "REFUSED" if args.faults else "NOT PROVED", 2: "NOT RUN"}
    codes = []
    if args.out:
        args.out.mkdir(parents=True, exist_ok=True)
        shutil.copy(work / "verifier.json", args.out)
    try:
        with concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
            for (name, label, _), (code, run) in zip(cases, pool.map(lambda c: (judge_fault if args.faults else judge)(work, c[0], c[2]), cases)):
                codes.append(code)
                said = f"{word[code]:<12} {PROOFS[name][0]:<28}{f' fault: {label}' if label else ''}"
                if code == 2:
                    print(said + "\n" + "\n".join("    " + line for line in run.strip().split("\n")[-20:]), flush=True)
                    continue
                print(f"{said} ({run.seconds:.0f} s)", flush=True)
                if code == 1 and not label:
                    print("\n".join("    " + line for line in run.words.strip().split("\n")[:40]))
                if code == 3 and args.write_steps and not label:
                    shutil.copy(run.folder / "proof/Steps.lean", HERE / name / "Steps.lean")
                    print(f"             written: {HERE.name}/{name}/Steps.lean")
                if args.out:
                    kept = args.out / (name if not label else f"{name}-{re.sub('[^a-z0-9]+', '-', label.lower())}")
                    kept.mkdir(parents=True, exist_ok=True)
                    for file in [run.source, *run.folder.glob("*.txt"), *run.folder.glob("*.receipt.json"),
                                 *([run.folder / "proof/Steps.lean"] if code == 3 else [])]:
                        shutil.copy(file, kept)
                shutil.rmtree(run.folder)
    finally:
        print(f"set-up {setup_seconds:.0f} s, everything {time.monotonic() - started:.0f} s", flush=True)
    if args.faults:
        print(f"{codes.count(1)} of {len(codes)} planted faults refused")
        return 1 if {0, 3} & set(codes) else 2 if 2 in codes else 0
    return 1 if 1 in codes else 3 if 3 in codes else 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except NotChecked as why:
        print(f"NOT CHECKED  {why}")
    except Exception:  # a fault of this program is no judgement of the code either
        print(f"NOT CHECKED  {traceback.format_exc()}")
    sys.exit(2)
