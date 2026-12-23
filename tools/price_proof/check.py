#!/usr/bin/env python3
"""check.py: is the price of core/core-gate-read/src/quote.rs still proved for every input?

    python3 -I tools/price_proof/check.py

It copies `checked_ceiling`, `checked_room`, `fits_room` and their error, byte for byte, out of quote.rs into a crate with
nothing else in it, and has Anneal check the proof of each (price/, room/, fits/) against the compiler's own intermediate
code of that copy. The first run on a machine sets the verifier up (setup.sh). Nothing of the repository is written.

    --source FILE   another quote.rs (default: the one of this tree)
    --only NAME     one of price, room, fits (repeatable)
    --work FOLDER   where the verifier lives and the runs go (default: price_proof in the user's cache folder)
    --out FOLDER    keep each receipt, Anneal's own words, the source it judged, and steps that moved
    --write-steps   write the steps that pass for this source into <name>/Steps.lean of this tree
    --faults        the control: plant each fault of FAULTS in a copy; every one must be refused (exit 0 then)

Exit 0  PROVED        every function asked for.
Exit 3  STEPS MOVED   the statement still holds, but the compiler's steps are not the ones written down: a harmless edit.
                      Run with --write-steps and hand in the changed Steps.lean.
Exit 1  NOT PROVED    neither the steps written down nor new ones for this code prove the statement: read it as a changed
                      price until someone shows that it is not.
Exit 2  NOT CHECKED   the check itself could not run. It says nothing about the price, and it is not a pass.
"""
import argparse, concurrent.futures, json, os, pathlib, re, shutil, subprocess, sys, tempfile, time, traceback

HERE = pathlib.Path(__file__).resolve().parent
QUOTE = HERE.parent.parent / "core/core-gate-read/src/quote.rs"
ITEMS = ["enum CeilingError", "fn checked_ceiling", "fn checked_room", "fn fits_room"]
PROOFS = {"price": "checked_ceiling", "room": "checked_room", "fits": "fits_room"}
AXIOMS = {"propext", "Quot.sound", "Classical.choice"}  # Lean's own three; a proof here may stand on no other
# (proof, what a reader calls it, the words of quote.rs, the words planted)
FAULTS = [
    ("price", "the divisor and the rate change places in the last step", "sub_units.div_ceil(unit_divisor as u128)", "sub_units.div_ceil(units_per_quantum as u128)"),
    ("price", "the quanta are rounded down", "duration_ms.div_ceil(quantum_ms)", "(duration_ms / quantum_ms)"),
    ("price", "the largest price is refused", "ceiling > u64::MAX as u128", "ceiling >= u64::MAX as u128"),
    ("room", "what is held is not counted", "Ok(cap.saturating_sub(used))", "Ok(cap.saturating_sub(settled))"),
    ("fits", "the last unit of room is refused", "Ok(total <= cap)", "Ok(total < cap)"),
]


class NotChecked(Exception):
    pass


def copy_items(source):
    """The four items of quote.rs, verbatim, each with the comments and attributes above it."""
    lines = source.split("\n")
    # The copy stands alone, so a name of the language must mean the same in both places.
    names = "u64|u128|bool|Option|Result|Some|None|Ok|Err|Clone|Copy|Debug|PartialEq|Eq"
    for told in re.findall(r"^(?:pub(?:\([^)]*\))?\s+)?(?:use\s[^;]*;|(?:type|mod|struct|enum|union|trait|fn|const|static)\s+\w+|macro_rules!\s*\w+)", source, re.M):
        if re.search(rf"\*|\b({names})\b", told) or "macro_rules" in told:
            raise NotChecked(f"quote.rs may give a name of the language another meaning, so a copy could mean something else: {told}")
    parts = []
    for item in ITEMS:
        found = [i for i, line in enumerate(lines) if re.match(rf"pub {item}\b", line)]
        if len(found) != 1:
            raise NotChecked(f"quote.rs has {len(found)} items `pub {item}` at its top level, expected one")
        first = found[0]
        last = next((i for i in range(first, len(lines)) if lines[i] == "}"), None)
        if last is None:
            raise NotChecked(f"the end of `pub {item}` was not found")
        while first and re.match(r"(//|#\[)", lines[first - 1]):
            first -= 1
        parts.append("\n".join(lines[first:last + 1]))
    return "\n\n".join(parts) + "\n"


class Run:
    """One function's proof against one source, in a folder of its own under the work folder."""

    def __init__(self, work, name, copied):
        self.name, self.work = name, work
        self.folder = pathlib.Path(tempfile.mkdtemp(prefix=f"{name}-", dir=work / "runs"))
        (self.folder / "src").mkdir()
        (self.folder / "src/lib.rs").write_text("pub mod quote;\n")
        (self.folder / "src/quote.rs").write_text(copied)
        proof = self.folder / "proof"
        proof.mkdir()
        modules = ["Spec", "Lemmas", *(["Rounding"] if name == "price" else []), "Steps", "Proof"]
        for module in modules:
            shutil.copy((HERE if module == "Lemmas" else HERE / name) / f"{module}.lean", proof)
        sources = [{"module": m, "path": f"{m}.lean", "role": "specification" if m == "Spec" else "proof"} for m in modules]
        (self.folder / "request.json").write_text(json.dumps({
            "schema_version": 1,
            "compilation": {"source_root": "src", "crate_root": "lib.rs", "crate_name": "price_arithmetic", "edition": "2024", "source_files": ["lib.rs", "quote.rs"]},
            "scope": {"kind": "selected_unit", "roots": [f"quote::{PROOFS[name]}"]},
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
        self.receipt = self.folder / f"{tag}.receipt.json"
        if done.returncode == 0 and self.receipt.exists():
            receipt = json.loads(self.receipt.read_text())
            audit = receipt["audit"]
            if receipt["status"] == "selected_unit_verified" and [s["path"] for s in receipt["selected"]] == [f"quote::{PROOFS[self.name]}"] \
                    and set(audit["axioms"]) <= AXIOMS and not receipt["taint_reasons"]:
                return True
            raise NotChecked(f"Anneal's receipt for {PROOFS[self.name]} is not the one asked for: {self.receipt}")
        if done.returncode not in (0, 1):
            raise NotChecked(f"Anneal stopped with exit {done.returncode} for {PROOFS[self.name]}:\n{self.words[-3000:]}")
        return False

    def capture(self, tag):
        found = list((self.folder / tag).glob("**/capture.json"))
        return found[0] if found else None

    def write_steps(self, capture):
        """New steps for this code. False when its shape is not one the generator knows."""
        done = subprocess.run([sys.executable, "-I", HERE / "write_steps.py", self.name, capture, self.folder / "proof/Steps.lean"], capture_output=True, text=True)
        self.words += done.stderr
        return done.returncode == 0


def judge(work, name, copied):
    """(exit code, the run) for one function."""
    run = Run(work, name, copied)
    if run.verify("as-written"):
        return 0, run
    first, capture = run.words, run.capture("as-written")
    if capture is None:
        return 1, run
    if run.write_steps(capture) and run.verify("new-steps"):
        return 3, run
    run.words = first
    return 1, run


def main():
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument("--source", type=pathlib.Path, default=QUOTE)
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
    copied = copy_items(args.source.read_text())
    names = args.only or list(PROOFS)
    if args.faults:
        cases = []
        for name, label, was, planted in FAULTS:
            if name in names:
                if copied.count(was) != 1:
                    raise NotChecked(f"the fault \"{label}\" finds its words {copied.count(was)} times: {was}")
                cases.append((name, label, copied.replace(was, planted)))
    else:
        cases = [(name, None, copied) for name in names]
    word = {0: "PROVED", 3: "STEPS MOVED", 1: "NOT PROVED"}
    codes = []
    try:
        with concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
            for (name, label, _), (code, run) in zip(cases, pool.map(lambda c: judge(work, *c[::2]), cases)):
                codes.append(code)
                print(f"{word[code]:<12} {PROOFS[name]:<16}{f' fault: {label}' if label else ''} ({run.seconds:.0f} s)", flush=True)
                if code == 1 and not label:
                    print("\n".join("    " + line for line in run.words.strip().split("\n")[:40]))
                if code == 3 and args.write_steps and not label:
                    shutil.copy(run.folder / "proof/Steps.lean", HERE / name / "Steps.lean")
                    print(f"             written: {HERE.name}/{name}/Steps.lean")
                if args.out:
                    kept = args.out / (name if not label else f"{name}-{re.sub('[^a-z]+', '-', label.lower())}")
                    kept.mkdir(parents=True, exist_ok=True)
                    for file in [run.folder / "src/quote.rs", *run.folder.glob("*.txt"), *run.folder.glob("*.receipt.json"),
                                 *([run.folder / "proof/Steps.lean"] if code == 3 else [])]:
                        shutil.copy(file, kept)
                shutil.rmtree(run.folder)
    finally:
        print(f"set-up {setup_seconds:.0f} s, everything {time.monotonic() - started:.0f} s", flush=True)
    if args.faults:
        missed = codes.count(0) + codes.count(3)
        print(f"{len(codes) - missed} of {len(codes)} planted faults refused")
        return 1 if missed else 0
    return 1 if 1 in codes else 3 if 3 in codes else 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except NotChecked as why:
        print(f"NOT CHECKED  {why}")
    except Exception:  # a fault of this program is no judgement of the price either
        print(f"NOT CHECKED  {traceback.format_exc()}")
    sys.exit(2)
