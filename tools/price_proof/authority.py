#!/usr/bin/env python3
"""Proofs of isolated authority decisions; see AUTHORITY.md for the precise boundaries.

Use the same options as check.py, including --only, --out, --work and --faults.
"""
import hashlib
import importlib.util
from pathlib import Path
import sys
import traceback

HERE = Path(__file__).resolve().parent
# Load the adjacent runner explicitly (also under python -I). Keep its sandbox, request,
# audit, fault classification and CLI unchanged. Only the input catalogue is different.
spec = importlib.util.spec_from_file_location("price_check", HERE / "check.py")
check = importlib.util.module_from_spec(spec)
sys.dont_write_bytecode = True
spec.loader.exec_module(check)

# File, 1-based line, left and right context, and the two already-computed bools.
# The expression between those delimiters is the Rust body, not a reimplementation.
PAIRS = {
    "binding": ("core/core-grant/src/circles.rs", 183,
                "if ", " && !self.ends.iter().any(|end| reaches(at, end)) {", "expired", "proved"),
    "legacy": ("core/core-grant/src/act_power.rs", 2370,
               "let ordinary_res = (", ").then(|| ctx.eval_ordinary(query.holder));", "legacy_named", "legacy_vault"),
    "roster": ("core/core-scope/src/log.rs", 448,
               "counts.insert(line.id, ", ");", "footing_fell", "met_an_end"),
    "claimant": ("core/core-scope/src/reader.rs", 203,
                 "(", ") && !readable(reader, [at_its_place]).is_empty()", "named", "the_owner"),
    "taint": ("core/core-setting/src/mark.rs", 806,
              "(", ").then(|| RelaxedRisky {", "mark_now_normal", "value_looser"),
    "preserve": ("core/core-setting/src/shape.rs", 46,
                 "if ", " {", "later_edit", "from_the_fold"),
    "skip": ("core/core-setting/src/slot.rs", 1063,
             "if ", " {", "new", "walk_behind"),
    "area": ("core/core-setting/src/read.rs", 402,
             "if ", " || !self.active(room, Some(person)) {", "here", "ancestor"),
    "rooting": ("core/core-setting/src/slot.rs", 1340,
                "let rooting = ", " && *act.kind == ACT_BATCH && w.seen.is_empty() && also_saw.is_empty();", "rootings_batch", "checked"),
}
PROOFS = {name: (f"auth_{name}::{name}", ["Scalar"]) for name in PAIRS}
PROOFS.update({
    "weight": ("auth_weight::weight", ["Decisions"]),
    "seat": ("auth_seat::seat", ["Scalar"]),
    "thread_basis": ("auth_thread_basis::basis", ["Decisions"]),
    "tier": ("auth_tier::effective_tier", ["Lemmas", "Decisions"]),
})

FAULTS = [
    ("weight", "a proposal gains full authority", "=> CountsFor::Proposal", "=> CountsFor::Full"),
    ("weight", "an own-counting hold becomes safe", "=> CountsFor::Held", "=> CountsFor::SafeMove"),
    ("weight", "mere entry doubt gains full authority", "=> CountsFor::SafeMove", "=> CountsFor::Full"),
    ("binding", "expiry is ignored", "!expired && !proved", "!proved"),
    ("binding", "proved end no longer vetoes", "!expired && !proved", "!expired"),
    ("legacy", "a named opening alone is skipped", "legacy_named || legacy_vault", "legacy_vault"),
    ("legacy", "a vault opening alone is skipped", "legacy_named || legacy_vault", "legacy_named"),
    ("roster", "a fallen footing still counts", "!footing_fell && !met_an_end", "!met_an_end"),
    ("roster", "a concurrent end loses to the add", "!footing_fell && !met_an_end", "!footing_fell"),
    ("claimant", "a named holder is ignored", "named || the_owner", "the_owner"),
    ("claimant", "the owner exception disappears", "named || the_owner", "named"),
    ("taint", "only a looser value is reported", "mark_now_normal || value_looser", "value_looser"),
    ("taint", "only the softened mark is reported", "mark_now_normal || value_looser", "mark_now_normal"),
    ("preserve", "the newer edit loses protection", "later_edit || from_the_fold", "from_the_fold"),
    ("preserve", "the signed fold loses protection", "later_edit || from_the_fold", "later_edit"),
    ("skip", "a first visit can be skipped", "!new && !walk_behind", "!walk_behind"),
    ("skip", "a walk behind can be skipped", "!new && !walk_behind", "!new"),
    ("area", "the current area is rejected", "!(here || ancestor)", "!ancestor"),
    ("area", "an ancestor is rejected", "!(here || ancestor)", "!here"),
    ("rooting", "an unproved rooting passes the first gate", "rootings_batch && checked", "checked"),
    ("rooting", "an unchecked key passes the first gate", "rootings_batch && checked", "rootings_batch"),
    ("seat", "a conflict passes the seat gate", " | SlotStanding::Settled", " | SlotStanding::Settled | SlotStanding::Conflict"),
    ("seat", "a settled seat cannot proceed", " | SlotStanding::Settled", ""),
    ("thread_basis", "members claim outside standing", "true => Basis::Roster", "true => Basis::Outside"),
    ("thread_basis", "outsiders claim membership", "false => Basis::Outside", "false => Basis::Roster"),
    ("tier", "the restricted boundary is excluded", "level >= core_rows", "level > core_rows"),
    ("tier", "a low band overrides a requested A", "        requested\n", "        Tier::B\n"),
]

PINS = {path: sha for sha, path in (line.split() for line in (HERE / "authority.paths").read_text().splitlines())}


def copy_items(tree, module):
    """Fail closed even on changes to a binding, an enclosing branch or an import."""
    def lines(file, first, last):
        data = (tree / file).read_bytes()
        if hashlib.sha256(data).hexdigest() != PINS.get(file):
            raise check.NotChecked(f"review the decision and context in {file} before updating authority.paths")
        return "\n".join(data.decode().splitlines()[first - 1:last])

    def between(file, n, left, right):
        line = lines(file, n, n).strip()
        if not (line.startswith(left) and line.endswith(right)):
            raise check.NotChecked(f"expected decision not found in {file}:{n}")
        return line[len(left):-len(right)]

    name = module.removeprefix("auth_")
    if name == "tier":
        # Preserve the compiler path of the level constant in the copied function.
        levels = lines("core/core-rows/src/scope.rs", 269, 282)
        tier = lines("core/core-scope/src/disclosure.rs", 22, 28)
        function = lines("core/core-scope/src/disclosure.rs", 32, 38)
        return f"mod core_rows {{ pub mod scope {{\n{levels}\n}} }}\n\n{tier}\n\n{function}\n"
    if name == "thread_basis":
        basis = lines("core/core-scope/src/log.rs", 97, 103)
        body = lines("core/core-scope/src/thread.rs", 348, 351)
        return f"{basis}\n\nfn basis(on_the_roster: bool) -> Basis {{\n{body}\n}}\n"
    if name == "weight":
        # Only the table after a decider is known. Lift the three tuple inputs;
        # no substitute relation(), actor or kin model, no rewritten match arms.
        file = "core/core-setting/src/slot.rs"
        doubt, count = lines(file, 288, 294), lines(file, 310, 319)
        head = lines(file, 334, 334)
        if head.strip() != "match (proofs.power_live, own, proofs.doubt) {":
            raise check.NotChecked("review the inputs to counts_for")
        signature = "fn weight(power_live: bool, own: bool, doubt: Doubt) -> CountsFor {"
        return "\n".join([doubt, "", count, "", signature, head.replace("proofs.", ""), lines(file, 335, 340), ""])
    if name == "seat":
        standing = lines("core/core-decls/src/setting.rs", 646, 659)
        body = between("core/core-setting/src/slot.rs", 663, "if ", " {")
        return f"{standing}\n\nfn seat(standing: SlotStanding) -> bool {{\n    {body}\n}}\n"
    file, n, left, right, a, b = PAIRS[name]
    body = between(file, n, left, right)
    return f"fn {name}({a}: bool, {b}: bool) -> bool {{\n    {body}\n}}\n"


if __name__ == "__main__":
    check.__doc__ = __doc__
    check.PROOFS, check.FAULTS, check.copy_items = PROOFS, FAULTS, copy_items
    try:
        sys.exit(check.main())
    except check.NotChecked as why:
        print(f"NOT CHECKED  {why}")
        sys.exit(2)
    except Exception:
        print(f"NOT CHECKED  {traceback.format_exc()}")
        sys.exit(2)
