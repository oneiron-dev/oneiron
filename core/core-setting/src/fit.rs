// PORTED FROM crates/oneiron/src/learning_setting/fit.rs @ fc850abbb26
//! A value fitted from runs (ARCH-0003, "learning settings"): still a Setting with a good default. Learning fits the
//! value from its checks; Setting keeps the fit, one row per slot, keyed exactly as the slot's value row, so a project's
//! fit is its own and never the vault's (old FIX 6038). A fit with no runs of its own is no fit. On a risky key with
//! an order a fit never widens what the key's rows allow (the value used is the stricter of the fit and the value in
//! force); on an ordinary key or a key with no order the fit stands in for the value in force at its own slot.

use crate::compare::meet_of;
use crate::key::KeyTable;
use crate::read::{InForce, ReadAt, read_mark, value_in_force};
use crate::row::{SettingPlace, SlotId, expect_as_seen, fits, store_place, value_row_key};
use crate::{KIND_FIT, TABLE_FIT, Value, words};
use core_base::register::{Name, Refusal};
use core_decls::setting::SetBy;
use core_rows::store::{Batch, Draft, RowKey, View};
use serde::{Deserialize, Serialize};

/// The body of a row of `setting.fit`: the value fitted for one slot, and the count of runs of its own it rests on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FitRow {
    pub slot: SlotId,
    pub value: Value,
    pub runs: u64,
}

/// The key of a slot's fit: the slot's own value-row key, in the fit's table.
pub fn fit_row_key(slot: &SlotId) -> RowKey {
    RowKey::new(TABLE_FIT, value_row_key(&slot.key, &slot.place).key)
}

/// Keeps a fit of one slot: refused for a key this build does not declare and for a value that does not fit the key.
pub fn record_fit(view: &dyn View, keys: &KeyTable, slot: SlotId, value: Value, runs: u64) -> Result<Batch, Refusal> {
    let decl = keys.require(&slot.key)?;
    fits(decl, &value)?;
    let rk = fit_row_key(&slot);
    let draft = Draft::in_form(rk.clone(), KIND_FIT, store_place(&slot.place), &FitRow { slot, value, runs })
        .map_err(|e| Refusal::new(words::DECLARATION_INVALID, e.to_string()))?;
    Ok(expect_as_seen(view, &rk, Batch::new()).put(draft))
}

/// The value a fitted key is used at, for a reader at one slot: the fit of exactly that slot when it has runs of its
/// own and fits the key, met with the value in force on a risky key with an order, else the fit (or the value in force
/// when there is no fit).
pub fn fitted_value(view: &dyn View, keys: &KeyTable, key: &Name, place: SettingPlace, at: &ReadAt) -> Result<InForce, Refusal> {
    let decl = keys.require(key)?;
    let mark = read_mark(view, decl);
    let in_force = value_in_force(view, keys, key, at)?;
    let slot = SlotId { key: key.clone(), place };
    let fit = view
        .get(&fit_row_key(&slot))
        .and_then(|r| r.read_in_form::<FitRow>().ok())
        .filter(|f| f.slot == slot && f.runs > 0 && fits(decl, &f.value).is_ok());
    let Some(fit) = fit else { return Ok(in_force) };
    let value = if mark == SetBy::Risky && decl.rule.has_meet() {
        meet_of(decl, &fit.value, &in_force.value).unwrap_or_else(|| decl.strictest.clone())
    } else {
        fit.value
    };
    Ok(InForce { value, ..in_force })
}
