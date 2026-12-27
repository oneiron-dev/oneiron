#!/usr/bin/env python3
"""Verify the Wave 4 decisions. Run with --faults to require Lean to reject each change.

    python3 -I tools/price_proof/wave4/check.py [--work DIR] [--jobs 2] [--out DIR] [--only NAME ...]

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
    "silence": ("silence::WhyNoEnd::by_rule", ["Scalar"]),
    "basis": ("basis::ContributorBasis::is_no_wider_than", ["Decisions"]),
    "legacy": ("<legacy::Reply as core::convert::From<legacy::LegacyOpeningChoice>>::from", ["Decisions"]),
    "savepeer": ("<savepeer::StoredBehind as core::convert::From<savepeer::BehindState>>::from", ["Decisions"]),
    "wiretag": ("wiretag::ReceiptWireVersion::to_wire_byte", ["Scalar"]),
    "routeband": ("routeband::is_valid_band", ["Scalar"]),
    "readtag": ("readtag::ReceiptWireVersion::from_wire_byte", ["Decisions"]),
    "imagebit": ("imagebit::image_piece", ["Scalar", "Ranges"]),
    "arraylen": ("arraylen::array_header", ["Scalar", "Ranges"]),
    "uintlen": ("uintlen::uint", ["Scalar", "Ranges"]),
}
FAULTS = [
    ("silence", "asked-once exception lost", " | WhyNoEnd::AskedOnce", ""),
    ("silence", "objection becomes a rule exception", "WhyNoEnd::OwnData |", "WhyNoEnd::OwnData | WhyNoEnd::HeldByObjection |"),
    ("basis", "acting alone passes for contributors", "(Self::ActingOnly, Self::ActingOnly)", "(Self::ActingOnly, _)"),
    ("basis", "tightening is rejected", "(Self::Contributors, _)", "(Self::Contributors, Self::Contributors)"),
    ("legacy", "old permanent opening silences future asks", "=> Reply::ApproveAlways", "=> Reply::StopAsking"),
    ("legacy", "old denial permits one act", "=> Reply::Deny", "=> Reply::ApproveOnce"),
    ("savepeer", "erase lag lost on save", "=> StoredBehind::BehindErase", "=> StoredBehind::Behind"),
    ("savepeer", "ordinary lag saved as current", "BehindState::Behind => StoredBehind::Behind,", "BehindState::Behind => StoredBehind::CaughtUp,"),
    ("wiretag", "direct emits batch byte", "=> RECEIPT_WIRE_V1,", "=> RECEIPT_WIRE_V2_BATCH,"),
    ("wiretag", "batch emits a reserved byte", "=> RECEIPT_WIRE_V2_BATCH,", "=> 0,"),
    ("routeband", "route accepts first reserved floor", "level::RESTRICTED |", "level::RESTRICTED | 4 |"),
    ("routeband", "route rejects a sealed floor", " | level::SEALED", ""),
    ("readtag", "unknown byte falls back to direct", "_ => None", "_ => Some(Self::DirectV1)"),
    ("readtag", "batch parsed as direct", "Some(Self::GroupBatchV2)", "Some(Self::DirectV1)"),
    ("imagebit", "sets the blob bit instead", "IMAGE_PIECE_BIT | generation", "(1 << 63) | generation"),
    ("imagebit", "toggles the image bit", "IMAGE_PIECE_BIT | generation", "IMAGE_PIECE_BIT ^ generation"),
    ("arraylen", "fixarray counted as array16", "0..=15 => 1", "0..=15 => 3"),
    ("arraylen", "large arrays use a short header", "_ => 5", "_ => 3"),
    ("uintlen", "positive fixint costs two bytes", "0..=127 => 1", "0..=127 => 2"),
    ("uintlen", "large integer loses four bytes", "_ => 9", "_ => 5"),
]

SILENCE = "core/core-checkin/src/silence.rs"
ACT = "core/core-checkin/src/act.rs"
ASK = "core/core-checkin/src/ask.rs"
CHECKIN = "core/core-checkin/src/lib.rs"
OPENING = "core/core-gate-read/src/opening.rs"
WIRE = "core/core-gate-read/src/crypto_policy.rs"
ROUTES = "core/core-gate-read/src/model_routes.rs"
LIFE = "core/core-replica/src/life.rs"
BEHIND = "core/core-replica/src/behind.rs"
ENGINE = "core/core-store/src/engine.rs"
DOOR = "core/core-store/src/door.rs"
SCOPE = "core/core-rows/src/scope.rs"


def scan(text, indent=""):
    """A stand-alone copy must not change what these language names mean."""
    names = "u8|u64|usize|bool|Option|Some|None|From|matches|Default|Self"
    for item in re.findall(rf"^{indent}(?:pub(?:\([^)]*\))? +)?(?:use\s[^;]*;|"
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


SERDE = "Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize"


def enum(lines, name, tags, derive=SERDE):
    # The specs count tags in declaration order. No payloads, cfg or explicit discriminants.
    result = block(lines, "pub enum " + name, derive)
    expected = [t + "," for t in tags.split()]
    if name == "ContributorBasis":
        expected.insert(0, "#[default]")
    if [s.strip() for s in result[1:-1] if not s.lstrip().startswith("//")] != expected:
        raise NotChecked(f"check shape and order of {name}")
    if name == "ContributorBasis":
        result.insert(0, "#[derive(Default)]")
    return result


def method(lines, name, signature):
    body = block(lines, "impl " + name)
    return [body[0], *block(body, "    " + signature), body[-1]]


def copy_items(tree, module):
    # A trait's canonical path starts with '<module::'.
    name = module.removeprefix("<")
    listed = (HERE / "paths").read_text().splitlines()

    def read(path, required=None):
        if path not in listed:
            raise NotChecked(f"{path} missing from wave4/paths")
        text = (tree / path).read_text()
        scan(text)
        lines = text.splitlines()
        if required:
            start(lines, required)
        return lines

    if name == "silence":
        lines = read(SILENCE)
        tags = "OwnData AskedOnce HeldAfterTheLadder AffectedWithoutWait OwnProofWaits HeldByObjection ThePayersOwnAnswer"
        parts = [enum(lines, "WhyNoEnd", tags), block(lines, "impl WhyNoEnd")]
    elif name == "basis":
        lines = read(ACT)
        parts = [enum(lines, "ContributorBasis", "Contributors ActingOnly",
                      "Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize"),
                 method(lines, "ContributorBasis", "pub const fn is_no_wider_than(self, other: Self) -> bool")]
    elif name == "legacy":
        lines = read(OPENING, "use core_checkin::{AskId, Reply};")
        exports = read(CHECKIN, "pub mod ask;")
        first = start(exports, "pub use ask::{")
        if not re.search(r"\bReply,", "\n".join(exports[first:exports.index("};", first)])):
            raise NotChecked("check the Reply re-export")
        parts = [enum(lines, "LegacyOpeningChoice", "ApproveOnce ApproveAlways Deny",
                      "Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize"),
                 enum(read(ASK), "Reply", "ApproveOnce StopAsking Deny ApproveAlways"),
                 block(lines, "impl From<LegacyOpeningChoice> for Reply")]
    elif name == "savepeer":
        lines = read(BEHIND, "use crate::life::{BEHIND_LIFE, BehindMove, BehindState};")
        tags = "NotFilled Behind CaughtUp BehindErase"
        parts = [enum(read(LIFE), "BehindState", tags, "Clone, Copy, Debug, PartialEq, Eq"),
                 enum(lines, "StoredBehind", tags), block(lines, "impl From<BehindState> for StoredBehind")]
    elif name in ("wiretag", "readtag"):
        lines = read(WIRE)
        constants = ["pub const RECEIPT_WIRE_V1: u8 = 1;", "pub const RECEIPT_WIRE_V2_BATCH: u8 = 2;"]
        parts = [[lines[start(lines, const)] for const in constants],
                 enum(lines, "ReceiptWireVersion", "DirectV1 GroupBatchV2",
                      "Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize"),
                 block(lines, "impl ReceiptWireVersion")]
    elif name == "routeband":
        lines = read(ROUTES, "use core_rows::scope::{Axis, Place, level};")
        level = block(read(SCOPE), "pub mod level")
        scan("\n".join(level), "    ")
        parts = [level, block(lines, "fn is_valid_band(band: u8) -> bool")]
    elif name == "imagebit":
        lines = read(ENGINE)
        parts = [[lines[start(lines, "const IMAGE_PIECE_BIT: u64 = 1 << 62;")]],
                 block(lines, "pub(crate) fn image_piece(generation: u64) -> u64")]
    elif name in ("arraylen", "uintlen"):
        journal = block(read(DOOR), "mod journal_size")
        scan("\n".join(journal), "    ")
        signature = "fn array_header(len: usize) -> usize" if name == "arraylen" else "fn uint(n: u64) -> usize"
        parts = [block(journal, "    " + signature)]
    else:
        raise NotChecked(f"unknown module {module}")
    return "\n\n".join("\n".join(part) for part in parts) + "\n"


class Run(check.Run):
    """Stage a Wave 4 unit, including trait roots, then use check.Run.verify unchanged."""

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
                folder = HERE.parent if part in ("Decisions", "Scalar") else HERE
            shutil.copy(folder / f"{part}.lean", proof)
            sources.append({"module": part, "path": f"{part}.lean", "role": "specification" if part == "Spec" else "proof"})
        (self.folder / "request.json").write_text(json.dumps({
            "schema_version": 1,
            "compilation": {"source_root": "src", "crate_root": "lib.rs", "crate_name": "price_arithmetic",
                            "edition": "2024", "source_files": ["lib.rs", self.source.name]},
            "scope": {"kind": "selected_unit", "roots": [self.function]},
            "proof": {"source_root": "proof", "sources": sources}}, indent=1))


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
