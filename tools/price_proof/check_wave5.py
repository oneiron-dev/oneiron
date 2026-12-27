#!/usr/bin/env python3
"""Wave 5: memory, declarations and rows. Same CLI and verdicts as check.py, only these roots."""
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))  # python3 -I: use only the adjacent checker
import check
from check import NotChecked

LIFE = "core/core-memory/src/life.rs"
VECTOR = "core/core-memory/src/index/vector_index.rs"
BAND = "core/core-memory/src/word_band.rs"
SCOPE = "core/core-rows/src/scope.rs"
TIME = "core/core-rows/src/time.rs"
SETTING = "core/core-decls/src/setting.rs"
SCHEDULE = "core/core-decls/src/schedule.rs"
PACT = "core/core-decls/src/grant/pact.rs"

# File, declarations in copy order, selected callable. Methods belong to the last declaration.
ROOTS = {
    "eraseorder": (LIFE, ["PresenceState"], "PresenceState::erase_order"),
    "rulemeet": (SETTING, ["CompareRule"], "CompareRule::has_meet"),
    "ruletype": (SETTING, ["ValueType", "CompareRule"], "CompareRule::takes"),
    "stepbefore": (TIME, ["Step"], "Step::after"),
    "funnelactive": (VECTOR, ["MrlFunnel"], "MrlFunnel::active"),
    "funnelpair": (VECTOR, ["MrlFunnel"], "MrlFunnel::new"),
    "signpair": (SETTING, ["ChangeSignature", "ChangeSigner"], "ChangeSigner::signed_in"),
    "plainlevel": (BAND, ["PlainBand"], "plain_band_level"),
    "normalkey": (SETTING, ["SetBy"], "SetBy::is_normal"),
    "vaultjob": (SCHEDULE, ["JobPlace"], "JobPlace::is_vault"),
    "pactend": (PACT, ["PactState"], "PactState::is_ended"),
}


def helpers(name):
    if name in ("eraseorder", "rulemeet"):
        return ["Scalar"]
    if name in ("funnelactive", "funnelpair", "signpair", "plainlevel"):
        return ["Lemmas", "Calls"]
    if name in ("normalkey", "vaultjob", "pactend"):
        return ["Decisions", "Wave5Borrow"]
    return ["Decisions"]


PROOFS = {name: (f"w5_{name}::{fn}", helpers(name))
          for name, (_, _, fn) in ROOTS.items()}

# The specs name tags and struct fields by position. Pin the complete shapes, including attributes.
USUAL = "Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize"
ENUMS = {
    "PresenceState": (USUAL, "Born Shown Archived Deleted EraseBegun ErasedSweepOwed ErasedCompleteOnMachine "
                             "ErasedCompleteInVault ErasedClosedWithRemovedMachine Sealed"),
    "CompareRule": (USUAL, "SmallerIsStricter LargerIsStricter FalseIsStricter TrueIsStricter SubsetIsStricter "
                           "SupersetIsStricter SubsetPerEntryIsStricter NotComparable OrderedNeverMerged"),
    "ValueType": (USUAL, "Bool Int Text Name List Map Absent"),
    "ChangeSigner": (USUAL, "Owner UnderGrant"),
    "PlainBand": ("Clone, Copy, Debug, PartialEq, Eq", "Stamped(u8) Unstamped Unproved"),
    "SetBy": ("Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize", "#[default] Normal Risky"),
    "JobPlace": ("Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize", "#[default] Vault Subject"),
    "PactState": ("Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize",
                  "Offered Live Suspended Disconnected Dissolved"),
    "Step": ("Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord",
             "Queue Parse Admission PackBody MemoryReads CommitPrepare StoreBuild JournalAppend JournalSync Publish ReceiptView Reply"),
}
FORMAT_ATTR = '    #[serde(default = "format_1")]'
STRUCTS = {
    "ChangeSignature": (USUAL, ["    pub signer: ChangeSigner,", FORMAT_ATTR, "    pub format: u8,"]),
    "MrlFunnel": ("Clone, Copy, Debug, Default, PartialEq, Eq", ["    pub fast_dims: usize,", "    pub shortlist_k: usize,"]),
}

FAULTS = [
    ("eraseorder", "machine completion equals vault completion", "ErasedCompleteOnMachine => 3", "ErasedCompleteOnMachine => 4"),
    ("eraseorder", "a non-erase starts progress", "_ => 0", "_ => 1"),
    ("rulemeet", "incomparable values meet", "CompareRule::NotComparable | ", ""),
    ("rulemeet", "ordered unmerged rows meet", " | CompareRule::OrderedNeverMerged", ""),
    ("ruletype", "numeric rules take booleans", "Some(ValueType::Int)", "Some(ValueType::Bool)"),
    ("ruletype", "entrywise rule takes a list", "Some(ValueType::Map)", "Some(ValueType::List)"),
    ("stepbefore", "commit starts at the nested read", "Some(Step::PackBody)", "Some(Step::MemoryReads)"),
    ("stepbefore", "publish skips journal sync", "Some(Step::JournalSync)", "Some(Step::JournalAppend)"),
    ("funnelpair", "dimension limit comes from candidate count", "            fast_dims,", "            fast_dims: shortlist_k,"),
    ("funnelpair", "shortlist size comes from dimensions", "            shortlist_k,", "            shortlist_k: fast_dims,"),
    ("signpair", "grant holder becomes owner", "signer: self", "signer: ChangeSigner::Owner"),
    ("signpair", "format is forced to one", "self, format }", "self, format: 1 }"),
    ("plainlevel", "unproved falls back to unstamped", "Unproved => None", "Unproved => Some(level::UNSTAMPED)"),
    ("plainlevel", "a stamp is ignored", "Stamped(b) => Some(b)", "Stamped(b) => Some(level::PUBLIC)"),
    ("normalkey", "risky keys count as normal", "self, SetBy::Normal", "self, SetBy::Normal | SetBy::Risky"),
    ("normalkey", "only risky keys count as normal", "self, SetBy::Normal", "self, SetBy::Risky"),
    ("vaultjob", "subject job counts as vault-wide", "self, JobPlace::Vault", "self, JobPlace::Vault | JobPlace::Subject"),
    ("vaultjob", "vault and subject reversed", "self, JobPlace::Vault", "self, JobPlace::Subject"),
    ("pactend", "disconnection is not final", "PactState::Disconnected | ", ""),
    ("pactend", "suspension counts as an end", "self, PactState::Disconnected", "self, PactState::Suspended | PactState::Disconnected"),
    ("funnelactive", "a zero shortlist still narrows", "self.shortlist_k > 0 && ", ""),
    ("funnelactive", "equal dimensions activate the funnel", "self.fast_dims < dimensions", "self.fast_dims <= dimensions"),
]


def read_source(tree, file):
    if file not in (HERE / "wave5.paths").read_text().splitlines():
        raise NotChecked(f"{file} missing from wave5.paths")
    text = (tree / file).read_text()
    if file == BAND and "use core_rows::scope::{Moment, Place, level};" not in text.splitlines():
        raise NotChecked("check the origin of level in word_band.rs")
    names = "u8|usize|bool|Option|Some|None|matches|Default|Self"
    for decl in re.findall(r"^(?:pub(?:\([^)]*\))?\s+)?(?:use\s[^;]*;|(?:type|mod|struct|enum|union|trait|fn|const|static)\s+\w+|macro_rules!\s*\w+)", text, re.M):
        if re.search(rf"\*|\b({names})\b|macro_rules!", decl):
            raise NotChecked(f"check for shadowing in {file}: {decl}")
    return text.splitlines()


def block(lines, header, indent="", *, derived=False):
    starts = [i for i, line in enumerate(lines) if re.fullmatch(indent + header + r" \{", line)]
    if len(starts) != 1:
        raise NotChecked(f"expected one {header}, got {len(starts)}")
    start = starts[0]
    i = start - int(derived)
    while i > 0 and (not lines[i - 1].strip() or lines[i - 1].lstrip().startswith("//")):
        i -= 1
    if i < 0 or (i and lines[i - 1].lstrip().startswith("#[")):
        raise NotChecked(f"unexpected attribute on {header}")
    try:
        end = lines.index(indent + "}", start + 1)
    except ValueError:
        raise NotChecked(f"missing end of {header}") from None
    return lines[start - int(derived):end + 1]


def declaration(lines, ty):
    if ty in ENUMS:
        derives, tags = ENUMS[ty]
        expected = ["    " + t + ("" if t == "#[default]" else ",") for t in tags.split()]
        item = block(lines, "pub enum " + ty, derived=True)
    else:
        derives, expected = STRUCTS[ty]
        item = block(lines, "pub struct " + ty, derived=True)
    if item[0] != f"#[derive({derives})]" or [s for s in item[2:-1] if not s.lstrip().startswith("//")] != expected:
        raise NotChecked(f"check derives, attributes, fields and tag order of {ty}")
    # No serde in the standalone crate. Retain Default for the two #[default] variants.
    keep = ["#[derive(Default)]"] if "    #[default]" in expected else []
    return keep + [s for s in item[1:] if s != FORMAT_ATTR]


def copy_items(tree, module):
    file, types, function = ROOTS[module.removeprefix("w5_")]
    lines = read_source(tree, file)
    parts = []
    if file == BAND:
        parts.append(block(read_source(tree, SCOPE), "pub mod level"))
    parts.extend(declaration(lines, ty) for ty in types)
    if "::" in function:
        ty, method = function.split("::")
        impl = block(lines, "impl " + ty)
        body = block(impl, rf"(?:pub )?(?:const )?fn {method}\(.*", "    ")
        parts.append([impl[0], *body, impl[-1]])
    else:
        parts.append(block(lines, rf"pub\(crate\) fn {function}\(.*"))
    return "\n\n".join("\n".join(part) for part in parts) + "\n"


if __name__ == "__main__":
    # Reuse Run, judge, judge_fault, setup and the receipt checks without modifying the other suites.
    check.__doc__ = __doc__
    check.PROOFS, check.FAULTS, check.copy_items = PROOFS, FAULTS, copy_items
    try:
        sys.exit(check.main())
    except Exception as exc:
        print(f"NOT CHECKED  {exc}", file=sys.stderr)
        sys.exit(2)
