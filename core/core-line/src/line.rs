// PORTED FROM crates/oneiron/src/gpu_line/fold.rs @ fc850abbb26 (REWRITE: the cap counted against a line; the spend fold, periods and pools stay pack policy).
//! The cap of a line (a Setting, one value per line), the maximum a Grant carries on a line (a value handed in), and
//! the one function that says whether a quoted effect needs a hold at all.

use crate::LineId;
use crate::rows::{LineRow, UnitClass};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::setting::{AbsentEnd, CompareRule, KeyDecl, PlaceKind, Value, ValueType};
use core_setting::{KeyTable, ReadAt, SettingPlace, SlotStanding, Source, value_in_force};
use core_rows::store::View;
use serde::{Deserialize, Serialize};

/// The Setting that holds the cap somebody switched on: a family key, one value per line (card T28), at the line's
/// item ([`cap_place`]). The value is an `Int` in the line's unit, and the smaller is stricter. A row at the vault, if
/// somebody writes one, caps every line: it meets each line's own row, so it only tightens.
pub const KEY_CAP: Name = Name::new("line.cap");

// TRIAL[join-no-cap]: Line no longer reads or writes it; core-gate `tables/joins_bodies.rs` still names it. It goes when that test reads `Value::Absent` (LEAD.md `no-cap-absent`).
#[doc(hidden)]
pub const NO_CAP: i64 = i64::MAX;

/// Line's one setting key (handle D3). No line has a cap until somebody switches one on ("you should be able to set up
/// some rationing regime if you wanted to but not by default", the owner's ruling of 30 Nov 2026 on brakes), so the
/// default is the key's absent value (card T30), which stands at the loosest end of the order: switching a cap on, or
/// lowering it, is a tightening; raising or clearing it loosens. Every number, the largest too, is a finite cap. The
/// strictest, what a row that cannot be read or a lost default reads, is zero. The key is RISKY: it guards money
/// leaving, so only the Owner, or a Grant of the Owner's that names it, changes it.
pub fn cap_key() -> KeyDecl {
    KeyDecl::new(KEY_CAP, Value::Absent, Value::Int(0), CompareRule::SmallerIsStricter)
        .absent(AbsentEnd::Loosest, ValueType::Int)
        .at(&[PlaceKind::Vault, PlaceKind::Item])
        .risky()
}

/// The place of one line's value of [`KEY_CAP`]: the line's item.
pub fn cap_place(line: &LineId) -> SettingPlace {
    SettingPlace::Item(line.0)
}

/// The cap in force on one line, as a value handed to [`crate::hold`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    /// No cap is switched on: the line is never refused for a cap.
    Uncapped,
    /// Held plus spent may reach this amount, in the line's unit, and not pass it.
    AtMost(u64),
}

/// Reads the cap in force on `line` from the Setting, at the line's item (Line reads Setting itself: step 2, 4.3). The
/// absent value is no cap. Two caps switched on at once read the stricter (the key's order). What cannot be read is
/// zero: a row that cannot be read, a lost default, a negative value, and any row of the chain, the item's or the
/// vault's, that Setting reports in conflict or unreadable (its read gives the worst standing of the rows that took
/// part). A cap somebody switched on is never read as off.
pub fn cap_in_force(view: &dyn View, keys: &KeyTable, line: &LineRow) -> Result<Cap, Refusal> {
    let in_force = value_in_force(view, keys, &KEY_CAP, &ReadAt::item(line.line.0))?;
    let cannot_say = matches!(in_force.source, Source::Unreadable(_) | Source::Conflict | Source::DefaultLost)
        || matches!(in_force.standing, SlotStanding::Conflict | SlotStanding::Unreadable);
    Ok(match in_force.value {
        _ if cannot_say => Cap::AtMost(0),
        Value::Absent => Cap::Uncapped,
        Value::Int(n) => Cap::AtMost(u64::try_from(n).unwrap_or(0)),
        _ => Cap::AtMost(0),
    })
}

/// A maximum the caller's Grant carries on a line: the line's id and a number (step 2, 4.2: "an
/// id is not a lean"). The Gate reads it from the Grant and hands it in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantMaximum {
    pub grant: Id,
    pub line: LineId,
    /// The largest amount one hold under this Grant may be, in the line's unit.
    pub maximum: u64,
}

/// Who is charged for a quoted effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Charged {
    /// Work on one of the owner's own machines: nobody bills it.
    OwnersOwnMachine,
    /// A payer outside, by id: a provider's account, a cloud account, a card.
    Payer(Id),
}

/// Whether a quoted effect needs a hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldNeed {
    /// No hold: the effect meets no check of Line.
    NoHold(NoHoldBecause),
    /// A hold before the effect. `capped` is true for every unit: any line may carry a cap that
    /// somebody switched on, and none carries one by default.
    // TRIAL[join-capped]: the field is kept for the Gate's pattern (core-gate-read's `Money::Hold`); it says nothing since every line is read the same way.
    Hold { capped: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoHoldBecause {
    /// The verb's declaration says that it cannot make money leave.
    MoneyCannotLeave,
    /// "there is no reason to limit our free at home GPU usage" [his, 28 Nov 2026].
    OwnersOwnMachine,
}

// PORTED FROM crates/oneiron/src/gpu_line/doors_caller.rs and crates/oneiron/src/llm/run_admission/host.rs @ fc850abbb26 (the free route, LN16: declared, never inferred). host.rs FIX 7766 (an allocation records the wallet named for it) is the hold's payer; FIX 7767 (walletless allocations, resident shares) and FIX 11768 (route ids) are pack policy and Model's, not brought.
/// Whether a quoted effect needs a hold at all, from who is charged and whether money can leave
/// (the verb's declaration, D2). The free route is declared (`Charged::OwnersOwnMachine`), never
/// inferred from the caller; free work on his own machines never meets this check (DESIGN.md
/// 3.16).
pub fn needs_hold(_unit: UnitClass, charged: Charged, money_can_leave: bool) -> HoldNeed {
    if !money_can_leave {
        return HoldNeed::NoHold(NoHoldBecause::MoneyCannotLeave);
    }
    match charged {
        Charged::OwnersOwnMachine => HoldNeed::NoHold(NoHoldBecause::OwnersOwnMachine),
        Charged::Payer(_) => HoldNeed::Hold { capped: true },
    }
}
