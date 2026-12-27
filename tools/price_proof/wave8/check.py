#!/usr/bin/env python3
"""Verify the Wave 8 decisions. Run with --faults to require Lean to reject each change.

    python3 -I tools/price_proof/wave8/check.py [--work DIR] [--jobs 2] [--out DIR] [--only NAME ...]

Same switches, receipts and exit codes as ../check.py. These proofs have no generated steps.
"""
import hashlib
import importlib.util
import json
from pathlib import Path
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
    "deadline": ("deadline::later", ["Lemmas", "Calls"]),
    "waitclass": ("waitclass::wait_class_of", ["Decisions"]),
    "tables": ("tables::WriteClass::is_eligible_under", ["Decisions"]),
    "outcome": ("outcome::outcome_of", ["Decisions"]),
    "grouplimits": ("<grouplimits::GroupCommitLimits as core::default::Default>::default", ["Decisions"]),
    "tickbudget": ("<tickbudget::TickBudget as core::default::Default>::default", ["Decisions"]),
    "cutzero": ("cutzero::is_zero_u64", ["Decisions", "Counter"]),
    "roundzero": ("roundzero::is_zero_u32", ["Decisions", "Counter"]),
    "tryopen": ("tryopen::TryState::is_open", ["Scalar"]),
    "pendingcall": ("pendingcall::is_open", ["Scalar"]),
    "endtag": ("endtag::end_tag", ["Scalar"]),
    "rolewrite": ("rolewrite::is_write_role", ["Scalar"]),
    "priority": ("priority::role_rank", ["Scalar"]),
    "archival": ("archival::ReceiptSuitePolicy::requires_archival_slh_dsa", ["Scalar"]),
}

# Pin the entire source, including its imports, attributes and declaration order.
END = "core/core-gate-read/src/types.rs"
CUT = "core/core-gate/src/call/run_cut.rs"
COMMIT = "core/core-gate/src/commit.rs"
CALL_TRACKING = "core/core-gate/src/commit/call_key.rs"
RECEIPT = "core/core-gate/src/commit/receipt.rs"
MEASURE = "core/core-gate/src/commit/run_measure.rs"
JOINS = "core/core-gate/src/commit/run_measure/joins.rs"
SOURCES = "core/core-gate/src/commit/run_measure/sources.rs"
EFFECT = "core/core-gate/src/effect/rows.rs"
TABLES = "core/core-gate/src/tables.rs"
TICK = "core/core-gate/src/tick.rs"
MOMENT = "core/core-rows/src/scope.rs"
LIFE = "core/core-run/src/activity.rs"
RUN = "core/core-run/src/lib.rs"
TRIES = "core/core-run/src/tries.rs"
GATE = "core/core-gate/src/lib.rs"
PIN = {
    GATE: "c54c130991b046f3ef6d55a853648ea44cb4f2bb68117984f87f43409fe579d4",
    END: "9115ad44a6685aaa807ec488672a096069af46f4c9b7c41ecf26474297587ce1",
    CUT: "489eaceb73edb6f7bc5ee629f8d81a27f141b5865e501aa5408956abcfe71246",
    COMMIT: "bb8096d1448d8ee8ed6c206ada53021d222f0d19fa3600674c0261f550c4f930",
    CALL_TRACKING: "7612b3e92ea567cd67db9babba5112a42c906f5f52b95978aa07e73e01b0c238",
    RECEIPT: "4ad89dff78ee6b7e177661db209146d4a23eca94d1e5c3de76b33a7e4ebf78f0",
    MEASURE: "3b7ddd6c3ac3e2e78d002177110c612f2febc6c3ea9296aff457aca859dd32cf",
    JOINS: "763adbf7f3dd36c1c45686afb749e42a5b39734ba3b4d88e07a52848c43863b3",
    SOURCES: "9c061e02259728de250a1906a7567d8de3baedef8c0edd8d39417e9c62dd9b5f",
    EFFECT: "5fc931bb015c9aab1f245085ec0f4e25a545c7576151e648aa4ff4d29088efec",
    TABLES: "9896b0a3034f428f4a8908947aee0bdbb91a9170e8f7f51263676c5c037d634f",
    TICK: "803d26028f17136494d42c750f23fa102e9997abe15b15f69985a1e4fd6a2739",
    MOMENT: "a36346dc903ab9977629fadb0a0724b07c6774dd4a462f6b047c7e81897a3486",
    LIFE: "7e3948783e1ea76c1894af09f2ea34e4ec508a2451e46bd7fc30202a736aea50",
    RUN: "bc279926b81e1bb213fa8f1c92fcdfbfd52d3a4aef6b8b8a6f329ea36854a997",
    TRIES: "72b25ac4bf6f5aec33d9b8f751f66ce28b10346314106b29aabd06cd866a9e76",
}

# Inclusive, one-based ranges: whole declarations, then whole functions.
# For archival keep the original impl braces but omit unrelated methods.
ITEMS = {
    "deadline": [(MOMENT, 14, 14), (TRIES, 30, 32)],
    "waitclass": [(LIFE, 19, 36), (MEASURE, 259, 264), (JOINS, 848, 856)],
    "tables": [(TABLES, 1166, 1170), (COMMIT, 2363, 2370), (COMMIT, 2372, 2384)],
    "outcome": [(END, 411, 422), (MEASURE, 195, 202), (MEASURE, 525, 535)],
    "grouplimits": [(COMMIT, 2388, 2391), (COMMIT, 2393, 2400)],
    "tickbudget": [(TICK, 81, 84), (TICK, 86, 90)],
    "cutzero": [(CUT, 281, 283)],
    "roundzero": [(EFFECT, 734, 736)],
    "tryopen": [(RUN, 558, 570), (RUN, 572, 580)],
    "pendingcall": [(END, 411, 422), (CALL_TRACKING, 72, 74)],
    "endtag": [(END, 411, 422), (RECEIPT, 462, 474)],
    "rolewrite": [(SOURCES, 29, 42), (SOURCES, 507, 509)],
    "priority": [(SOURCES, 29, 42), (SOURCES, 511, 520)],
    "archival": [(TABLES, 1118, 1124), (TABLES, 1126, 1126), (TABLES, 1149, 1151), (TABLES, 1162, 1162)],
}


def copy_items(tree, module):
    # Trait paths start with <module::Type as ...>. The parent splits at ::.
    name = module.removeprefix("<")
    # ReceiptEnd reaches the three target modules via crate::types.
    if any(path == END for path, _, _ in ITEMS[name]):
        if hashlib.sha256((tree / GATE).read_bytes()).hexdigest() != PIN[GATE]:
            raise NotChecked("review the Gate re-export of ReceiptEnd")
    sources = {}
    parts = []
    for path, first, last in ITEMS[name]:
        if path not in sources:
            data = (tree / path).read_bytes()
            if hashlib.sha256(data).hexdigest() != PIN[path]:
                raise NotChecked(f"review Wave 8 extraction and tag order: {path} changed")
            sources[path] = data.decode("utf-8").splitlines(keepends=True)
        parts.append("".join(sources[path][first - 1:last]))
    return "\n".join(parts)


# Each change is applied independently, once, to the clean copy.
FAULTS = [
    ("deadline", "delay subtracted instead of added", "saturating_add", "saturating_sub"),
    ("deadline", "delay ignored", "saturating_add(ms)", "saturating_add(0)"),
    ("waitclass", "unknown treated as queued", "Some(WaitClass::Unknown)", "Some(WaitClass::Queue)"),
    ("waitclass", "person wait lost", "Some(WaitClass::Person)", "None"),
    ("waitclass", "running treated as queued", "Life::Ready =>", "Life::Running | Life::Ready =>"),
    ("tables", "direct writes can batch",
     "Self::DeclaredBatchEligible,",
     "Self::DeclaredBatchEligible | Self::DirectOnly,"),
    ("tables", "pages batch even under none",
     "crate::tables::BatchEligibility::PageData",
     "crate::tables::BatchEligibility::None | crate::tables::BatchEligibility::PageData"),
    ("tables", "declared class follows page policy",
     "Self::DeclaredBatchEligible, crate::tables::BatchEligibility::Declared",
     "Self::DeclaredBatchEligible, crate::tables::BatchEligibility::PageData"),
    ("outcome", "refusal recorded as applied", "Some(CallOutcome::Refused)", "Some(CallOutcome::Applied)"),
    ("outcome", "held not measured", "Some(CallOutcome::Held)", "None"),
    ("grouplimits", "one extra entry", "max_entries: 64", "max_entries: 65"),
    ("grouplimits", "byte cap halved", "1024 * 1024", "1024 * 512"),
    ("tickbudget", "no work on a fresh tick", "max_steps: 256", "max_steps: 0"),
    ("tickbudget", "extra step on a fresh tick", "max_steps: 256", "max_steps: 257"),
    ("cutzero", "one is omitted instead", "*n == 0", "*n == 1"),
    ("cutzero", "nonzero counts are omitted", "*n == 0", "*n != 0"),
    ("roundzero", "first round also omitted", "*v == 0", "*v <= 1"),
    ("roundzero", "zero round is not omitted", "*v == 0", "*v != 0"),
    ("tryopen", "unconfirmed no longer blocks", "TryState::None |", "TryState::Unconfirmed | TryState::None |"),
    ("tryopen", "written off still blocks", " | TryState::WrittenOff", ""),
    ("tryopen", "a parked try no longer blocks", "TryState::None |", "TryState::Parked | TryState::None |"),
    ("pendingcall", "intent no longer open", " | ReceiptEnd::IntentWritten", ""),
    ("pendingcall", "dropped calls stay open", "ReceiptEnd::Held |", "ReceiptEnd::Dropped | ReceiptEnd::Held |"),
    ("endtag", "refusal encoded as applied", "Refused => 2", "Refused => 1"),
    ("endtag", "intent encoded as outcome", "IntentWritten => 5", "IntentWritten => 6"),
    ("rolewrite", "producer support is only a read", " | DepRole::ProducerSource", ""),
    ("rolewrite", "joined support counts as a write",
     "DepRole::Changed |",
     "DepRole::JoinedSource | DepRole::Changed |"),
    ("priority", "producer tied with changed", "ProducerSource => 5", "ProducerSource => 4"),
    ("priority", "outer read outranks inner", "OuterRead => 1", "OuterRead => 3"),
    ("archival", "the wrong suite needs archival", "self, Self::FastPq", "self, Self::DualSlhDsa"),
    ("archival", "both suites require archival", "self, Self::FastPq", "self, Self::FastPq | Self::DualSlhDsa"),
]


class Run(check.Run):
    """Stage a Wave 8 unit, including trait roots, then use check.Run.verify unchanged."""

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
                folder = HERE.parent if part in ("Decisions", "Scalar", "Calls", "Lemmas") else HERE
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
