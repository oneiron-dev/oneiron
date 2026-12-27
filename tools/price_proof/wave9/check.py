#!/usr/bin/env python3
"""Verify the Wave 9 decisions. Run with --faults to require Lean to reject each change.

    python3 -I tools/price_proof/wave9/check.py [--work DIR] [--jobs 2] [--out DIR] [--only NAME ...]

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
    "closed": ("closed::ProgramBody::is_closed", ["Scalar"]),
    "orders": ("orders::Comparison::orders", ["Scalar"]),
    "cause": ("cause::Loss::names_a_cause", ["Scalar"]),
    "provider": ("provider::Ending::is_a_loss", ["Scalar"]),
    "meter": ("meter::should_probe_meter_shortage", ["Scalar"]),
    "thread": ("thread::RecordKind::from_thread", ["Decisions"]),
    "roster": ("roster::Roster::of", ["Decisions"]),
    "role": ("role::role_of", ["Decisions"]),
    "phase": ("phase::phase_of_attempt", ["Decisions"]),
    "roomwrite": ("roomwrite::decide_write", ["Decisions"]),
    "askagain": ("askagain::decide_ask_again", ["Decisions"]),
}
FAULTS = [
    ("closed", "cancelled still eligible for hand-in", " | TaskState::Cancelled", ""),
    ("closed", "unconfirmed treated as closed", "TaskState::Done |", "TaskState::Unconfirmed | TaskState::Done |"),
    ("orders", "equality classified as ordering", "Self::Gt |", "Self::Eq | Self::Gt |"),
    ("orders", "inclusive lower bound missed", " | Self::Gte", ""),
    ("cause", "transport failure names a cause", "Loss::TransportInterruption | ", ""),
    ("cause", "preemption lacks a cause", "Loss::TransportInterruption |", "Loss::Preemption | Loss::TransportInterruption |"),
    ("provider", "reclamation is voluntary", " | Ending::Reclaimed", ""),
    ("provider", "switch counted as loss", "Ending::Lost |", "Ending::Switched | Ending::Lost |"),
    ("meter", "probe cancelled order", " && !cancelled", ""),
    ("meter", "probe active booking", " && !active_has_booking", ""),
    ("thread", "thread stored as trunk", "{ Self::Thread }", "{ Self::Record }"),
    ("thread", "trunk stored as thread", "{ Self::Record }", "{ Self::Thread }"),
    ("roster", "unread exposes people", "=> Roster::Unread", "=> Roster::People"),
    ("roster", "plain read exposes handles", "=> Roster::People", "=> Roster::WithHandles"),
    ("role", "action target becomes a readable query", "=> ReadRole::ActionTarget", "=> ReadRole::QueryResult"),
    ("role", "timeline read as entity set", "=> ReadRole::Timeline", "=> ReadRole::EntitySet"),
    ("phase", "unconfirmed reported as ended", "=> StatusPhase::Unconfirmed", "=> StatusPhase::Ended"),
    ("phase", "stopping reported as running", "=> StatusPhase::Stopping", "=> StatusPhase::Running"),
    ("roomwrite", "body bypasses person membership", "Person if is_room_member_at_place", "Person if called_by_a_body"),
    ("roomwrite", "pack admitted without nested call", "Pack if called_by_a_body", "Pack"),
    ("askagain", "private thread mistaken for room membership", "Person if is_room_member_at_place", "Person if is_private_thread_member_at_place"),
    ("askagain", "unchecked fallback permits writing", "_ => AskAgainVerdict::VerifyIfWrites", "_ => AskAgainVerdict::Allow"),
]

PROGRAM = "packs/pack-program/src/body.rs"
COMPARISON = "packs/pack-lens/src/wire/generated_ui/genui_expr.rs"
BOXES = "packs/pack-gpu-jobs/src/fleet/boxes.rs"
POOL = "packs/pack-gpu-jobs/src/fleet/pool.rs"
REPORTS = "packs/pack-gpu-jobs/src/body/reports.rs"
SHAPE = "packs/pack-talk/src/conversation_shape.rs"
KEPT = "packs/pack-talk/src/body/kept.rs"
FILE = "packs/pack-lens/src/file.rs"
HOUSE = "packs/pack-talk/src/body/house_access.rs"
TASKS = "packs/forms-tasks/src/lib.rs"
GPU = "packs/forms-gpu/src/lib.rs"
LENS = "packs/forms-lens/src/lib.rs"
GRANT = "core/core-decls/src/grant.rs"
API = "core/core-pack-api/src/lib.rs"
GPU_FORMS = "packs/pack-gpu-jobs/src/forms.rs"
LENS_FORMS = "packs/pack-lens/src/forms.rs"
WIRE = "packs/pack-lens/src/wire/wire_ids.rs"
DECLS = "core/core-decls/src/lib.rs"


def start(lines, header, attrs=()):
    if lines.count(header) != 1:
        raise NotChecked(f"expected one `{header}`")
    i = lines.index(header)
    j = i - len(attrs)
    if j < 0 or lines[j:i] != list(attrs):
        raise NotChecked(f"check attributes on `{header}`")
    while j and (not lines[j - 1].strip() or lines[j - 1].lstrip().startswith("//")):
        j -= 1
    if j and lines[j - 1].lstrip().startswith(("#", ")]")):
        raise NotChecked(f"unexpected attribute on `{header}`")
    return i


def block(lines, header, attrs=()):
    i = start(lines, header, attrs)
    end = header[:len(header) - len(header.lstrip())] + "}"
    try:
        return lines[i:lines.index(end, i + 1) + 1]
    except ValueError:
        raise NotChecked(f"no end of `{header}`") from None


def method(lines, name, signature):
    body = block(lines, f"impl {name} {{")
    return [body[0], *block(body, "    " + signature + " {"), body[-1]]


PLAIN = "Clone, Copy, Debug, PartialEq, Eq"
SERDE = PLAIN + ", Serialize, Deserialize"
HASHED = PLAIN + ", PartialOrd, Ord, Hash, Serialize, Deserialize"


def enum(lines, decl, tags, derives=SERDE):
    # Only plain fieldless variants. Keep names and positions tied to the spec, even on source drift.
    if decl == "pub enum LensHandleRole":
        attrs = ["#[derive(", *(f"    {t}," for t in derives.split(", ")), ")]",
                 '#[serde(rename_all = "snake_case")]']
    else:
        attrs = [f"#[derive({derives})]"]
    body = block(lines, decl + " {", attrs)
    variants = [s.strip() for s in body[1:-1] if not s.lstrip().startswith("//")]
    if variants != [t + "," for t in tags.split()]:
        raise NotChecked(f"check shape and tag order of {decl}")
    return body


def imported(lines, header, *names):
    i = start(lines, header + "{")
    try:
        items = " ".join(lines[i + 1:lines.index("};", i + 1)])
    except ValueError:
        raise NotChecked(f"no end of `{header}`") from None
    for name in names:
        if [s.strip() for s in items.split(",")].count(name) != 1:
            raise NotChecked(f"check import of {name} in {header}")


def copy_items(tree, module):
    listed = (HERE / "paths").read_text().splitlines()

    def read(path, *requires):
        if path not in listed:
            raise NotChecked(f"{path} missing from wave9/paths")
        text = (tree / path).read_text()
        # Language names in the extracted function must still have their original meaning.
        if path in (PROGRAM, COMPARISON, BOXES, POOL, REPORTS, SHAPE, KEPT, FILE, HOUSE):
            for item in re.findall(r"^(?:pub(?:\([^)]*\))? +)?(?:use\s[^;]*;|"
                                   r"(?:type|mod|struct|enum|union|trait|fn|const|static)\s+\w+|macro_rules!\s*\w+)", text, re.M):
                if re.search(r"\*|\b(bool|matches|Self)\b|macro_rules!", item):
                    raise NotChecked(f"possible shadowing in {path}: {item}")
        lines = text.splitlines()
        for header in requires:
            start(lines, header)
        return lines

    if module == "closed":
        lines = read(PROGRAM, "use forms_tasks::{TaskSeen, TaskState};")
        states = "Open Assigned Taken Blocked Unconfirmed Done Failed Cancelled Forked Asked Settled Withdrawn"
        parts = [enum(read(TASKS), "pub enum TaskState", states, HASHED),
                 [lines[start(lines, "pub struct ProgramBody;")]],
                 method(lines, "ProgramBody", "fn is_closed(state: TaskState) -> bool")]
    elif module == "orders":
        lines = read(COMPARISON)
        parts = [enum(lines, "enum Comparison", "Eq Neq Gt Gte Lt Lte", "Debug, Clone, Copy, PartialEq, Eq"),
                 method(lines, "Comparison", "const fn orders(self) -> bool")]
    elif module == "cause":
        lines = read(BOXES)
        tags = "Preemption OurSweep OtherStop Delete SelfShutdown TransportInterruption CouldNotTell"
        parts = [enum(lines, "pub enum Loss", tags, PLAIN + ", PartialOrd, Ord, Serialize, Deserialize"),
                 method(lines, "Loss", "fn names_a_cause(self) -> bool")]
    elif module == "provider":
        lines = read(POOL)
        tags = "Lost Reclaimed Switched Signalled WorkerKilled UnitsExhausted Released RanOut"
        parts = [enum(lines, "pub enum Ending", tags), method(lines, "Ending", "pub fn is_a_loss(self) -> bool")]
    elif module == "meter":
        parts = [block(read(REPORTS), "fn should_probe_meter_shortage(")]
    elif module == "thread":
        lines = read(SHAPE)
        parts = [enum(lines, "pub enum RecordKind", "Record Thread", "Clone, Copy, Debug, Eq, PartialEq"),
                 method(lines, "RecordKind", "pub fn from_thread(thread: bool) -> Self")]
    elif module == "roster":
        lines = read(KEPT)
        parts = [enum(lines, "enum Roster", "Unread People WithHandles", PLAIN),
                 method(lines, "Roster", "fn of(read: bool, handles: bool) -> Roster")]
    elif module == "role":
        lines = read(FILE, "use crate::forms::{AtomCount, Checked, LensFile, ReadDecl, ReadRole};",
                     "use crate::wire::wire_ids::{LensHandleName, LensHandleRole};")
        imported(read(LENS_FORMS), "pub use forms_lens::", "ReadRole")
        tags = "ClaimSet EntitySet Timeline QueryResult ActionTarget"
        parts = [enum(read(WIRE), "pub enum LensHandleRole", tags,
                      "Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize"),
                 enum(read(LENS), "pub enum ReadRole", tags, HASHED),
                 block(lines, "fn role_of(role: LensHandleRole) -> ReadRole {")]
    elif module == "phase":
        lines, forms = read(REPORTS), read(GPU_FORMS)
        imported(lines, "use crate::forms::", "AttemptPhase", "StatusPhase")
        imported(forms, "pub use forms_gpu::", "AttemptPhase")
        parts = [enum(read(GPU), "pub enum AttemptPhase", "Asked Running Stopping Ended Unconfirmed"),
                 enum(forms, "pub enum StatusPhase", "Waiting PlacedNoAttempt Asked Running Stopping Unconfirmed Ended",
                      "Clone, Debug, PartialEq, Eq, Serialize, Deserialize"),
                 block(lines, "fn phase_of_attempt(phase: AttemptPhase) -> StatusPhase {")]
    elif module in ("roomwrite", "askagain"):
        lines = read(HOUSE, "use core_pack_api::decls::grant::HolderKind;")
        read(API, "pub use core_decls as decls;")
        read(DECLS, "pub mod grant;")
        holder = enum(read(GRANT), "pub enum HolderKind", "Person Machine Pack",
                      PLAIN + ", Hash, PartialOrd, Ord, Serialize, Deserialize")
        if module == "roomwrite":
            parts = [holder, enum(lines, "pub(crate) enum WriteVerdict", "Allow DenyNotInRoom", PLAIN),
                     block(lines, "pub(crate) const fn decide_write(")]
        else:
            parts = [holder, enum(lines, "pub(crate) enum AskAgainVerdict", "Allow DenyNotInRoom VerifyIfWrites", PLAIN),
                     block(lines, "pub(crate) const fn decide_ask_again(")]
    else:
        raise NotChecked(f"unknown module {module}")
    return "\n\n".join("\n".join(part) for part in parts) + "\n"


class Run(check.Run):
    """Stage a Wave 9 unit, then use check.Run.verify unchanged."""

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
                folder = HERE.parent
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
