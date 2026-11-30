//! The cap of a line (a Setting), the maximum a Grant carries on a line (a value handed in), and
//! the one function that says whether a quoted effect needs a hold at all.

use crate::LineId;
use crate::rows::{LineRow, UnitClass};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::setting::{Carrier, CompareRule, KeyDecl, Loss, Value, WorkBound};
use core_setting::{KeyTable, ReadAt, value_in_force};
use core_rows::store::View;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The Setting that holds the cap of every capped line: a map from a line's id (hex) to its cap
/// in the line's unit. A line with no entry has a cap of zero.
pub const KEY_CAP: Name = Name::new("line.cap");

/// Line's one setting key (handle D3). Its default refuses work, so it names its carrier: a cash
/// line starts at zero until he raises it ("Credit freely, cash asks", ARCH-0085 6.3; DESIGN.md
/// part 5, money).
// TRIAL[line-2]: a cap per line needs a key with items (ARCH-0086 `item`); built one Map key with no order, whose missing entry reads zero.
pub fn cap_key() -> KeyDecl {
    KeyDecl::new(KEY_CAP, Value::Map(BTreeMap::new()), Value::Map(BTreeMap::new()), CompareRule::NotComparable)
        .refuses_work(WorkBound::Cap, Some(Carrier::Loss(Loss::MoneyLeaving)))
}

/// The cap in force on one line, as a value handed to [`crate::hold`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    /// A credit line: it spends freely.
    Uncapped,
    /// Held plus spent may reach this amount, in the line's unit, and not pass it.
    AtMost(u64),
}

/// The text a line's id has as an entry of [`KEY_CAP`].
pub fn cap_entry(line: &LineId) -> String {
    line.0.to_hex()
}

/// Reads the cap in force on `line` from the Setting, at the vault (Line reads Setting itself:
/// step 2, 4.3). A missing entry, an entry that is not a whole number, or a value that cannot be
/// read gives zero: the strictest, never "no limit".
pub fn cap_in_force(view: &dyn View, keys: &KeyTable, line: &LineRow) -> Result<Cap, Refusal> {
    if !line.unit.is_capped() {
        return Ok(Cap::Uncapped);
    }
    let in_force = value_in_force(view, keys, &KEY_CAP, &ReadAt::vault())?;
    let cap = in_force
        .value
        .as_map()
        .and_then(|m| m.get(&cap_entry(&line.line)))
        .and_then(Value::as_int)
        .map_or(0, |n| u64::try_from(n).unwrap_or(0));
    Ok(Cap::AtMost(cap))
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
    /// A hold before the effect; `capped` is false for credit, which spends freely.
    Hold { capped: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoHoldBecause {
    /// The verb's declaration says that it cannot make money leave.
    MoneyCannotLeave,
    /// "there is no reason to limit our free at home GPU usage" [his, 28 Nov 2026].
    OwnersOwnMachine,
}

/// Whether a quoted effect needs a hold at all, from the unit, who is charged and whether money
/// can leave (the verb's declaration, D2). Free work on his own machines never meets this check
/// (DESIGN.md 3.16).
pub fn needs_hold(unit: UnitClass, charged: Charged, money_can_leave: bool) -> HoldNeed {
    if !money_can_leave {
        return HoldNeed::NoHold(NoHoldBecause::MoneyCannotLeave);
    }
    match charged {
        Charged::OwnersOwnMachine => HoldNeed::NoHold(NoHoldBecause::OwnersOwnMachine),
        Charged::Payer(_) => HoldNeed::Hold { capped: unit != UnitClass::Credit },
    }
}
