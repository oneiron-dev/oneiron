#!/usr/bin/env python3
"""Verify the Wave 6 decisions. Run with --faults to require Lean to reject each change.

    python3 -I tools/price_proof/wave6/check.py [--work DIR] [--jobs 2] [--out DIR] [--only NAME ...]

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
    "archive": ("archive::ForkState::is_archived", ["Scalar"]),
    "rerank": ("rerank::Effort::reranks", ["Scalar"]),
    "semantic": ("semantic::is_semantic_read", ["Scalar"]),
    "seeded": ("seeded::Own::starts_from_rows", ["Scalar"]),
    "writer": ("writer::class_of_writer", ["Decisions"]),
    "stamp": ("stamp::publish_taint_stamp", ["Decisions"]),
    "hours": ("hours::hours_named", ["Scalar", "Compare"]),
    "sigma": ("sigma::resolve_sigma_secs", ["Scalar", "Compare"]),
    "tokens": ("tokens::tokens_for_bytes", ["Decisions", "Lemmas", "Rounding"]),
    "packing": ("packing::zstd", ["Decisions", "Lemmas"]),
    "bykind": ("bykind::BudgetCounts::get", ["Decisions", "Lemmas"]),
    "wider": ("wider::Change::widened", ["Decisions", "Lemmas"]),
}
FAULTS = [
    ("archive", "withdrawn fork not archived", " | ForkState::Withdrawn", ""),
    ("archive", "merged fork archived", "ForkState::Rejected |", "ForkState::Merged | ForkState::Rejected |"),
    ("rerank", "high skips reranking", "Self::High | ", ""),
    ("rerank", "medium gets reranked", "Self::High |", "Self::Medium | Self::High |"),
    ("semantic", "graph counts as semantic", "ScorePart::Words |", "ScorePart::Graph | ScorePart::Words |"),
    ("semantic", "retry loses semantic credit", " | ScorePart::SecondQuestionRetry", ""),
    ("seeded", "sources skips seeds", " | Own::Sources", ""),
    ("seeded", "time read takes seeds", "Own::Walk |", "Own::Time | Own::Walk |"),
    ("writer", "nonperson treated as statement", "else { ProcessClass::Concluded }", "else { ProcessClass::Stated }"),
    ("writer", "person treated as inference", "{ ProcessClass::Stated }", "{ ProcessClass::Concluded }"),
    ("stamp", "live taint allowed", "=> Err(TaintRefused::TaintedLive)", "=> Ok(false)"),
    ("stamp", "live taint reported as stale", "=> Err(TaintRefused::TaintedLive)", "=> Err(TaintRefused::TaintedStale)"),
    ("stamp", "stale stamp omitted", "=> Ok(true)", "=> Ok(false)"),
    ("stamp", "refusal replaced by permission", "=> Err(TaintRefused::TaintedStale)", "=> Ok(true)"),
    ("hours", "midnight endpoint rejected", "to <= HOURS_A_DAY", "to < HOURS_A_DAY"),
    ("hours", "invalid start admitted", "from < HOURS_A_DAY", "from <= HOURS_A_DAY"),
    ("sigma", "default shortened", "86_400", "3_600"),
    ("sigma", "positive overrides discarded", "else { sigma_secs }", "else { DEFAULT_SIGMA_SECS }"),
    ("tokens", "three bytes per token", "div_ceil(4)", "div_ceil(3)"),
    ("tokens", "five bytes per token", "div_ceil(4)", "div_ceil(5)"),
    ("packing", "plain codec selected", "codec: Codec::Zstd", "codec: Codec::Plain"),
    ("packing", "unit flag discarded", "        one_unit,", "        one_unit: false,"),
    ("bykind", "turns spend claims", "=> self.turns", "=> self.claims"),
    ("bykind", "facets spend summaries", "=> self.facets", "=> self.summaries"),
    ("wider", "model expansion ignored", "|| self.models_widened", "|| self.tightened"),
    ("wider", "both increases required", "self.bound_widened ||", "self.bound_widened &&"),
]


def scan(text, indent=""):
    """A stand-alone copy must not change what these language names mean."""
    names = "u8|u64|i32|usize|bool|Result|Ok|Err|matches|Default|Self"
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


PLAIN = "Debug, Clone, Copy, PartialEq, Eq"
API = "Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize"


def shape(lines, header, fields, derive=PLAIN):
    # Numeric tag and field positions in the contracts depend on declaration order.
    item = block(lines, header, derive)
    actual = [s.strip() for s in item[1:-1] if not s.lstrip().startswith("//")]
    if actual != fields:
        raise NotChecked(f"check fields of `{header}`")
    return item


def tags(lines, header, names, derive=PLAIN):
    return shape(lines, header, [s + "," for s in names.split()], derive)


def method(lines, name, signature):
    body = block(lines, "impl " + name)
    return [body[0], *block(body, "    " + signature), body[-1]]


def copy_items(tree, module):
    listed = (HERE / "paths").read_text().splitlines()

    def read(path):
        if path not in listed:
            raise NotChecked(f"{path} missing from wave6/paths")
        text = (tree / path).read_text()
        if path == "packs/pack-document-editing/src/forms.rs":
            start(text.splitlines(), "mod bundle;")
            start(text.splitlines(), "pub use bundle::*;")
            read("packs/pack-document-editing/src/forms/bundle.rs")
            scan(text.replace("pub use bundle::*;", ""))
        else:
            scan(text)
        return text.splitlines()

    if module == "archive":
        lines = read("packs/pack-document-editing/src/forms.rs")
        start(lines, "    pub fn is_archived(self) -> bool {")
        parts = [tags(lines, "pub enum ForkState", "Open Merged Switched Rejected Withdrawn",
                      "Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize"), block(lines, "impl ForkState")]
    elif module == "writer":
        lines = read("packs/pack-document-editing/src/receipt_admission.rs")
        parts = [tags(lines, "pub enum ProcessClass", "Stated Concluded"),
                 block(lines, "pub fn class_of_writer(writer_is_a_person: bool) -> ProcessClass")]
    elif module == "rerank":
        lines = read("packs/pack-recall-ranking/src/effort_plan.rs")
        effort = shape(lines, "pub enum Effort", ["Light,", "#[default]", "Medium,", "High,", "Xhigh,", "Max,"],
                       "Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default")
        parts = [["#[derive(Default)]", *effort], method(lines, "Effort", "pub const fn reranks(self) -> bool")]
    elif module == "semantic":
        lines = read("packs/pack-recall-ranking/src/capability_budget.rs")
        start(lines, "use crate::match_rank::ScorePart;")
        kinds = "Words Vector Sound SecondQuestion SecondQuestionRetry Media Time Graph Other"
        parts = [tags(read("packs/pack-recall-ranking/src/match_rank.rs"), "pub enum ScorePart", kinds, PLAIN + ", Hash"),
                 block(lines, "pub fn is_semantic_read(part: ScorePart) -> bool")]
    elif module == "seeded":
        lines = read("packs/pack-recall-ranking/src/body/arms.rs")
        parts = [tags(lines, "pub(super) enum Own", "Words Vector Time Walk Sources Ranked", "Clone, Copy, Debug, PartialEq, Eq"),
                 method(lines, "Own", "pub(super) fn starts_from_rows(self) -> bool")]
    elif module == "stamp":
        lines = read("packs/pack-artifacts/src/serve_check.rs")
        parts = [tags(lines, "pub enum TaintState", "Clean TaintedLive TaintedStale"),
                 tags(lines, "pub enum TaintRefused", "TaintedLive TaintedStale"),
                 block(lines, "pub fn publish_taint_stamp(state: TaintState, stale_publish_allowed: bool) -> Result<bool, TaintRefused>")]
    elif module == "hours":
        lines = read("packs/pack-model-routing/src/call_deadline.rs")
        parts = [[lines[start(lines, "const HOURS_A_DAY: u8 = 24;")]],
                 block(lines, "pub fn hours_named(from: u8, to: u8) -> bool")]
    elif module == "sigma":
        lines = read("packs/pack-recall-ranking/src/time_score.rs")
        parts = [[lines[start(lines, "pub const DEFAULT_SIGMA_SECS: u64 = 86_400;")]],
                 block(lines, "pub fn resolve_sigma_secs(sigma_secs: u64) -> u64")]
    elif module == "tokens":
        lines = read("packs/pack-context-board/src/frame.rs")
        parts = [block(lines, "pub(crate) fn tokens_for_bytes(bytes: usize) -> usize")]
    elif module == "packing":
        lines = read("packs/pack-storage-tiers/src/tiers.rs")
        start(lines, "use core_pack_api::tier_of::{Codec, Packing, Pair, Spot};")
        api = read("core/core-pack-api/src/tier_of.rs")  # data declarations only
        fields = ["pub codec: Codec,", "pub level: i32,", "pub piece_bytes: u64,", "pub one_unit: bool,"]
        parts = [shape(api, "pub struct Packing", fields, API), tags(api, "pub enum Codec", "Plain Zstd", API),
                 block(lines, "pub const fn zstd(level: i32, piece_bytes: u64, one_unit: bool) -> Packing")]
    elif module == "bykind":
        lines = read("packs/pack-recall-ranking/src/budget_cut.rs")
        fields = [f"pub {field}: usize," for field in ("claims", "turns", "summaries", "facets", "other")]
        parts = [tags(lines, "pub enum BudgetKind", "Claim Turn Summary Facet Other"),
                 shape(lines, "pub struct BudgetCounts", fields, "Debug, Clone, Copy, Default, PartialEq, Eq"),
                 method(lines, "BudgetCounts", "pub fn get(self, kind: BudgetKind) -> usize")]
    elif module == "wider":
        lines = read("packs/pack-agent-definitions/src/rules.rs")
        start(lines, "    pub fn widened(&self) -> bool {")
        fields = ["pub bound_widened: bool,", "pub tightened: bool,", "pub models_widened: bool,"]
        parts = [shape(lines, "pub struct Change", fields, "Clone, Copy, Debug, PartialEq, Eq, Default"),
                 block(lines, "impl Change")]
    else:
        raise NotChecked(f"unknown module {module}")
    return "\n\n".join("\n".join(part) for part in parts) + "\n"


class Run(check.Run):
    """Stage a Wave 6 unit, then use check.Run.verify unchanged."""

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
                if part == "Rounding":
                    folder = HERE.parent / "price"
                else:
                    folder = HERE.parent if part in ("Decisions", "Scalar", "Lemmas") else HERE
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
