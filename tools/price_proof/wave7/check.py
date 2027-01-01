#!/usr/bin/env python3
"""Verify the Wave 7 decisions. Run with --faults to require Lean to reject each change.

    python3 -I tools/price_proof/wave7/check.py [--work DIR] [--jobs 2] [--out DIR] [--only NAME ...]

Same switches, receipts and exit codes as ../check.py. These proofs have no generated steps.
"""
import importlib.util
import json
from pathlib import Path
import re
import shutil
import sys
import tempfile
import traceback

HERE = Path(__file__).resolve().parent
# A private instance of the existing runner. Keep its sandbox, pins, receipt checks,
# fault classification, parallelism and CLI; do not change the other suites' files.
loader = importlib.util.spec_from_file_location("price_check", HERE.parent / "check.py")
check = importlib.util.module_from_spec(loader)
loader.loader.exec_module(check)
NotChecked = check.NotChecked

PROOFS = {
    "hexbyte": ("hexbyte::nibble", ["Lemmas", "Decisions"]),
    "reserve": ("reserve::reserve_of", ["Lemmas", "Decisions"]),
    "strict": ("strict::Strictness::of", ["Decisions"]),
    "renew": ("renew::renews_after_refusal", ["Scalar"]),
    "blank": ("blank::blank", ["Scalar", "ByteSwitch"]),
    "segment": ("segment::is_raw_segment_break_byte", ["Scalar", "ByteSwitch"]),
    "isguest": ("isguest::ChildPolicy::is_guest", ["Scalar"]),
    "disclaim": ("disclaim::ChildPolicy::disclaims_responsibility", ["Scalar"]),
    "guest": ("guest::ChildPolicy::guest", ["Decisions"]),
    "stopped": ("stopped::host_stop_complete", ["Scalar"]),
    "askmove": ("askmove::ask_move", ["Decisions"]),
    "landmove": ("landmove::land_move", ["Decisions"]),
}
FAULTS = [
    ("hexbyte", "lowercase starts at eleven", "+ 10", "+ 11"),
    ("hexbyte", "nine missing", "b'9'", "b'8'"),
    ("reserve", "zero limit gets half", "        window / 4", "        window / 2"),
    ("reserve", "ceiling becomes floor", "most.min", "most.max"),
    ("strict", "reverse-only reported strict", "(false, true) => Strictness::Looser", "(false, true) => Strictness::AtLeastAsStrict"),
    ("strict", "unrelated rules ordered", "(false, false) => Strictness::CannotCompare", "(false, false) => Strictness::Looser"),
    ("renew", "wrong status triggers renewal", "status == NOT_AUTHORIZED", "status == 403"),
    ("renew", "forced flag reversed", "!forced_before", "forced_before"),
    ("blank", "space omitted", "b' ' | ", ""),
    ("blank", "vertical tab accepted", "b'\\n'", "b'\\n' | b'\\x0b'"),
    ("segment", "no split at NUL", "b'\\0' | ", ""),
    ("segment", "splits at colon", "b';'", "b';' | b':'"),
    ("segment", "no split at ampersand", " | b'&'", ""),
    ("segment", "no split at opening bracket", " | b'['", ""),
    ("segment", "no split at closing bracket", " | b']'", ""),
    ("isguest", "ordinary guest not recognized", "Self::Guest | Self::GuestDisclaimed", "Self::GuestDisclaimed"),
    ("isguest", "opted-in guest not recognized", " | Self::GuestDisclaimed", ""),
    ("disclaim", "ordinary guest also disclaims", "matches!(self, Self::GuestDisclaimed)", "matches!(self, Self::Guest | Self::GuestDisclaimed)"),
    ("disclaim", "wrong policy disclaims", "matches!(self, Self::GuestDisclaimed)", "matches!(self, Self::Organ)"),
    ("guest", "default chooses opt-in", "            Self::Guest\n", "            Self::GuestDisclaimed\n"),
    ("guest", "opt-in ignored", "            Self::GuestDisclaimed\n", "            Self::Guest\n"),
    ("stopped", "tracker ignored", " && tracked_empty", ""),
    ("stopped", "group condition reversed", "!pgid_is_alive", "pgid_is_alive"),
    ("askmove", "deletion asks for erasure", "=> EndMove::AskDelete", "=> EndMove::AskErase"),
    ("askmove", "erasure asks for deletion", "=> EndMove::AskErase", "=> EndMove::AskDelete"),
    ("landmove", "wrong destination on deletion", "EndState::Deleted", "EndState::Erased"),
    ("landmove", "erasure uses deletion move", "EndMove::Erase,", "EndMove::Delete,"),
]

HEX = "core/core-base/src/hex.rs"
BROKER = "core/core-secret/src/broker.rs"
RENEWAL = "core/core-secret/src/renewal.rs"
RULE = "core/core-secret/src/rule.rs"
RAW = "core/core-secret/src/scan/raw.rs"
NATIVE = "hosts/home/src/native/mod.rs"
CHILD = "hosts/node/src/child.rs"
STOP = "hosts/node/src/outside/native_stop.rs"
END = "core/core-vault/src/end.rs"
LIFE = "core/core-vault/src/life.rs"


def scan(text):
    """A stand-alone copy must not change what these language names mean."""
    names = "u8|u16|u64|usize|bool|Option|Some|None|From|matches|Default|Self"
    for item in re.findall(r"^(?:pub(?:\([^)]*\))? +)?(?:use\s[^;]*;|"
                           r"(?:type|mod|struct|enum|union|trait|fn|const|static)\s+\w+|macro_rules!\s*\w+)", text, re.M):
        if re.search(rf"\*|\b({names})\b|macro_rules!", item):
            raise NotChecked(f"possible shadowing: {item}")


def start(lines, header, derive=None):
    if lines.count(header) != 1:
        raise NotChecked(f"expected one `{header}`")
    first = i = lines.index(header)
    if derive:
        if not i or lines[i - 1] != f"#[derive({derive})]":
            raise NotChecked(f"check derives on `{header}`")
        i -= 1
    while i and (not lines[i - 1].strip() or lines[i - 1].lstrip().startswith("//")):
        i -= 1
    if i and lines[i - 1].lstrip().startswith("#"):
        raise NotChecked(f"unexpected attribute on `{header}`")
    return first


def block(lines, header, derive=None):
    first = start(lines, header + " {", derive)
    end = header[:len(header) - len(header.lstrip())] + "}"
    try:
        return lines[first:lines.index(end, first + 1) + 1]
    except ValueError:
        raise NotChecked(f"no end of `{header}`") from None


COPY = "Clone, Copy, Debug, PartialEq, Eq"


def enum(lines, name, tags, derive=COPY):
    items = block(lines, "pub enum " + name, derive)
    if [s.strip() for s in items[1:-1] if not s.lstrip().startswith("//")] != [t + "," for t in tags.split()]:
        raise NotChecked(f"check shape and order of {name}")
    return items


def decision(lines, left, right):
    """Isolate a local let/match between its producer and its use. No arm rewriting."""
    i = start(lines, left) + 1
    j = start(lines, right)
    if j != i + 4 or lines[j - 1] != "    };":
        raise NotChecked("check the bounds of the end decision")
    return lines[i:j]


def copy_items(tree, name):
    listed = (HERE / "paths").read_text().splitlines()

    def read(path):
        if path not in listed:
            raise NotChecked(f"{path} missing from wave7/paths")
        text = (tree / path).read_text()
        scan(text)
        return text.splitlines()

    if name in ("guest", "isguest", "disclaim"):
        lines = read(CHILD)
        parts = [enum(lines, "ChildPolicy", "Organ Guest GuestDisclaimed"), block(lines, "impl ChildPolicy")]
    elif name == "strict":
        lines = read(RULE)
        parts = [enum(lines, "Strictness", "AtLeastAsStrict Looser CannotCompare"), block(lines, "impl Strictness")]
    elif name == "stopped":
        parts = [block(read(STOP), "fn host_stop_complete(root_reaped: bool, tracked_empty: bool, pgid_is_alive: bool) -> bool")]
    elif name == "blank":
        parts = [block(read(BROKER), "fn blank(b: u8) -> bool")]
    elif name == "segment":
        parts = [block(read(RAW), "fn is_raw_segment_break_byte(byte: u8) -> bool")]
    elif name == "renew":
        lines = read(RENEWAL)
        parts = [[lines[start(lines, "pub const NOT_AUTHORIZED: u16 = 401;")]],
                 block(lines, "pub fn renews_after_refusal(status: u16, forced_before: bool) -> bool")]
    elif name == "hexbyte":
        parts = [block(read(HEX), "pub fn nibble(digit: u8) -> Option<u8>")]
    elif name == "reserve":
        parts = [block(read(NATIVE), "fn reserve_of(window: u64, most: u64) -> u64")]
    elif name in ("askmove", "landmove"):
        lines, life = read(END), read(LIFE)
        start(lines, "use crate::life::{END_LIFE, EndMove, EndState};")
        parts = [enum(lines, "EndAct", "Delete Erase", COPY + ", Serialize, Deserialize"),
                 enum(life, "EndMove", "AskDelete AskErase Object ObjectionEnds Delete Return KeptTimeEnds Erase")]
        # Only the pure decision is in scope, not the View, Batch or Life::go.
        if name == "askmove":
            body = block(lines, "pub fn ask(view: &dyn View, act: EndAct, wait_ends: Moment) -> Result<Batch, Refusal>")
            step = decision(body, "    let (from, _) = state(view)?;", "    let to = END_LIFE.go(from, by, EndState::Waiting)?;")
            start(step, "    let by = match act {")
            parts.append(["pub fn ask_move(act: EndAct) -> EndMove {", *step, "    by", "}"])
        else:
            parts.append(enum(life, "EndState", "Rooted Waiting Held Deleted Gone Erased", COPY + ", serde::Serialize, serde::Deserialize"))
            record = block(lines, "pub struct VaultEnd", "Clone, Debug, PartialEq, Eq, Serialize, Deserialize")
            field = record[start(record, "    pub act: EndAct,")]
            body = block(lines, "pub fn land(view: &dyn View, now: Moment) -> Result<Batch, Refusal>")
            step = decision(body, "    }", "    e.state = END_LIFE.go(from, by, to)?;")
            start(step, "    let (by, to) = match e.act {")
            parts.append(["pub struct Input {", field, "}"])
            # Use the original match expression as the tail expression; no unpack/repack.
            step[0] = "    " + step[0].split(" = ", 1)[1]
            step[-1] = step[-1].removesuffix(";")
            parts.append(["pub fn land_move(e: Input) -> (EndMove, EndState) {", *step, "}"])
    else:
        raise NotChecked(f"unknown module {name}")
    return "\n\n".join("\n".join(part) for part in parts) + "\n"


class Run(check.Run):
    """Stage a Wave 7 unit and require an ordinary Lean error for a refusal."""

    def __init__(self, work, name, copied):
        self.name, self.work = name, work
        self.function, lemmas = PROOFS[name]
        self.folder = Path(tempfile.mkdtemp(prefix=f"{name}-", dir=work / "runs"))
        src, proof = self.folder / "src", self.folder / "proof"
        src.mkdir()
        proof.mkdir()
        (src / "lib.rs").write_text(f"pub mod {name};\n")
        self.source = src / f"{name}.rs"
        self.source.write_text(copied)
        sources = []
        for part in ["Spec", *lemmas, "Steps", "Proof"]:
            folder = HERE / name
            if part in lemmas:
                folder = HERE.parent if part in ("Decisions", "Scalar", "Lemmas") else HERE
            shutil.copy(folder / f"{part}.lean", proof)
            sources.append({"module": part, "path": f"{part}.lean", "role": "specification" if part == "Spec" else "proof"})
        (self.folder / "request.json").write_text(json.dumps({
            "schema_version": 1,
            "compilation": {"source_root": "src", "crate_root": "lib.rs", "crate_name": "price_arithmetic",
                            "edition": "2024", "source_files": ["lib.rs", self.source.name]},
            "scope": {"kind": "selected_unit", "roots": [self.function]},
            "proof": {"source_root": "proof", "sources": sources}}, indent=1))

    def verify(self, tag):
        proved = super().verify(tag)
        if self.refused_by_lean:
            # Anneal also reports an exhausted elaboration budget as proof_failed.
            receipt = json.loads((self.folder / f"{tag}.receipt.json").read_text())
            detail = receipt.get("detail", "")
            self.refused_by_lean = (
                receipt.get("status") == "proof_failed" and receipt.get("phase") == "audit"
                and detail.startswith("Lean exited with status 1:") and "Steps.lean" in detail
                and not re.search(r"timeout|heartbeats|recursion depth|out of memory", detail, re.I)
            )
        return proved


if __name__ == "__main__":
    check.__doc__ = __doc__
    check.PROOFS, check.FAULTS = PROOFS, FAULTS
    check.Run, check.copy_items = Run, copy_items
    try:
        sys.exit(check.main())
    except NotChecked as why:
        print(f"NOT CHECKED  {why}")
    except Exception:
        print(f"NOT CHECKED  {traceback.format_exc()}")
    sys.exit(2)
