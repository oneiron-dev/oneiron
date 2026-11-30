// PORTED FROM crates/oneiron/src/gpu_line/fold.rs @ fc850abbb26 (REWRITE: the cap counted against a line; the spend fold, periods and pools stay pack policy).
//! The cap of a line (a Setting), the maximum a Grant carries on a line (a value handed in), and
//! the one function that says whether a quoted effect needs a hold at all.

use crate::LineId;
use crate::rows::{LineRow, UnitClass};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::setting::{CompareRule, KeyDecl, Value};
use core_setting::{KeyTable, ReadAt, SlotStanding, Source, value_in_force};
use core_rows::store::View;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The Setting that holds the caps someone switched on: a map from a line's id (hex) to its cap
/// in the line's unit. A line with no entry has no cap.
pub const KEY_CAP: Name = Name::new("line.cap");

/// The entry of [`KEY_CAP`] that stands for every line that has no entry of its own. Only the
/// key's strictest value holds it (`{"*": 0}`), so every read that falls to the strictest (a lost
/// default, a row that cannot be read, a conflict, a row the rooting signed as the strictest)
/// caps every line at zero and never reads as "no cap".
pub const EVERY_LINE: &str = "*";

/// Line's one setting key (handle D3). Its default is the empty map: no line has a cap until
/// somebody switches one on ("you should be able to set up some rationing regime if you wanted to
/// but not by default", the owner's ruling of 30 Nov 2026 on brakes), so the default refuses no
/// work. The key is RISKY: it guards money leaving, so only the Owner, or a Grant of the Owner's
/// that names it, changes it.
// TRIAL[line-2]: a cap per line needs a key with one value per item (card T28; ARCH-0086 `item`); core-decls has no such form yet, so one Map key with no order is built.
pub fn cap_key() -> KeyDecl {
    let strictest = BTreeMap::from([(EVERY_LINE.to_string(), Value::Int(0))]);
    KeyDecl::new(KEY_CAP, Value::Map(BTreeMap::new()), Value::Map(strictest), CompareRule::NotComparable).risky()
}

/// The cap in force on one line, as a value handed to [`crate::hold`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    /// No cap is switched on: the line is never refused for a cap.
    Uncapped,
    /// Held plus spent may reach this amount, in the line's unit, and not pass it.
    AtMost(u64),
}

/// The text a line's id has as an entry of [`KEY_CAP`].
pub fn cap_entry(line: &LineId) -> String {
    line.0.to_hex()
}

/// Reads the cap in force on `line` from the Setting, at the vault (Line reads Setting itself:
/// step 2, 4.3). No entry is no cap, for every unit. An entry that cannot be read is zero: an
/// entry that is not a whole number, a row of the Setting that cannot be read, a lost default, a
/// conflict in the vault's slot. A cap somebody switched on is never read as off.
pub fn cap_in_force(view: &dyn View, keys: &KeyTable, line: &LineRow) -> Result<Cap, Refusal> {
    Ok(match cap_value_in_force(view, keys, &line.line)? {
        None => Cap::Uncapped,
        Some(value) => Cap::AtMost(value.as_int().and_then(|n| u64::try_from(n).ok()).unwrap_or(0)),
    })
}

/// One line's value of [`KEY_CAP`] in force: `None` when no entry stands for it, zero when the
/// Setting cannot say.
// TRIAL[seam-family]: core-decls has no family of keys yet (one value per item, `PlaceKind::Item`, Setting's second run); one line's value is read as its entry of one Map key. With the family this reads the line's item, and the item's slot gives the same three answers.
fn cap_value_in_force(view: &dyn View, keys: &KeyTable, line: &LineId) -> Result<Option<Value>, Refusal> {
    let zero = Some(Value::Int(0));
    let in_force = value_in_force(view, keys, &KEY_CAP, &ReadAt::vault())?;
    let cannot_say = matches!(in_force.source, Source::Unreadable(_) | Source::Conflict | Source::DefaultLost)
        || matches!(in_force.standing, SlotStanding::Conflict | SlotStanding::Unreadable);
    let Some(map) = in_force.value.as_map().filter(|_| !cannot_say) else { return Ok(zero) };
    Ok(map.get(&cap_entry(line)).or_else(|| map.get(EVERY_LINE)).cloned())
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
