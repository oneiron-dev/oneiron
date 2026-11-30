//! The ONE mark of a Setting, risky or normal (the owner's ruling of 1 Dec 2026; draft.md chapter 2, "Unsafe switches and
//! the list of changes", where "an unsafe switch" now reads "a risky Setting"). A key declares the mark it starts with
//! (`KeyDecl::set_by`, the catalogue's `set_by` class); the Owner moves it, both ways, and the move is a row of its own,
//! so it is an entry in the list of changes. There is no switch beside it and no shrink-only lock.
//!
//! Who may change a key is judged here from values the Gate hands in (is the caller the Owner; which Grants of the
//! Owner's that name the key stand now); the Gate fetches them and applies the verdict with its ordinary checks.

use crate::compare::direction;
use crate::key::KeyTable;
use crate::read::{ReadAt, value_in_force};
use crate::row::{SettingPlace, expect_as_seen, store_place};
use crate::{KIND_MARK, TABLE_MARK, Value, words};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::setting::{KeyDecl, SetBy};
use core_rows::store::{Batch, Draft, RowKey, View};
use serde::{Deserialize, Serialize};

/// The body of a row of `setting.mark`: the mark the Owner moved a key to. No row: the key's declared mark.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkRow {
    pub key: Name,
    pub set_by: SetBy,
}

pub fn mark_row_key(key: &Name) -> RowKey {
    RowKey::new(TABLE_MARK, key.as_str().as_bytes().to_vec())
}

/// The mark in force of a key: the Owner's last move, else the declared mark. A row that cannot be read reads
/// `Risky`, the stricter of the two, as an unreadable value reads its strictest (SG-2).
pub fn mark_in_force(view: &dyn View, keys: &KeyTable, key: &Name) -> Result<SetBy, Refusal> {
    let decl = keys.require(key)?;
    Ok(read_mark(view, decl))
}

fn read_mark(view: &dyn View, decl: &KeyDecl) -> SetBy {
    match view.get(&mark_row_key(&decl.name)) {
        None => decl.set_by,
        Some(row) => match row.read_in_form::<MarkRow>() {
            Ok(body) if body.key == decl.name => body.set_by,
            _ => SetBy::Risky,
        },
    }
}

/// A Grant of the Owner's that names Setting keys, as the Gate fetched it. The Gate hands in only Grants that stand
/// now: a Grant taken back is not handed in, so its holder's next change is refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnerGrant {
    pub grant: Id,
    /// The keys the Grant names.
    pub keys: Vec<Name>,
}

/// What the Gate proved of the caller of a change, for the judgement of who may change a key.
#[derive(Clone, Copy, Debug)]
pub struct Caller<'a> {
    /// The caller is an Owner of the vault.
    pub is_owner: bool,
    /// The Grants of the Owner's held by the caller that stand now.
    pub owner_grants: &'a [OwnerGrant],
}

/// Why a change of a key may go ahead.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MayChange {
    /// A normal key: the Gate's ordinary check of the Grant for Settings decides, as for any act.
    Ordinary,
    /// A risky key, changed by the Owner.
    Owner,
    /// A risky key, changed under this Grant of the Owner's that names it.
    UnderOwnerGrant(Id),
}

/// Who may change a key whose mark in force is `mark`: values in, a verdict out. A refusal names the key, which the
/// Owner may change or move to normal: the Setting that would let the change through.
pub fn may_change(key: &Name, mark: SetBy, caller: &Caller) -> Result<MayChange, Refusal> {
    match mark {
        SetBy::Normal => Ok(MayChange::Ordinary),
        SetBy::Risky if caller.is_owner => Ok(MayChange::Owner),
        SetBy::Risky => caller
            .owner_grants
            .iter()
            .find(|g| g.keys.contains(key))
            .map(|g| MayChange::UnderOwnerGrant(g.grant))
            .ok_or_else(|| {
                Refusal::new(
                    words::RISKY_NEEDS_OWNER,
                    format!("the setting key {key} is risky: the Owner changes it, grants a change of it, or moves it to normal"),
                )
            }),
    }
}

/// The Owner's move of a key's mark, as a batch: one row of `setting.mark`, an entry in the list of changes. Only the
/// Owner moves a mark, in either direction. A move to the mark in force writes nothing and still expects the row as
/// this view saw it, so the same move made twice leaves one entry (SG17).
pub fn move_mark(view: &dyn View, keys: &KeyTable, key: &Name, to: SetBy, caller: &Caller) -> Result<Batch, Refusal> {
    let decl = keys.require(key)?;
    if !caller.is_owner {
        return Err(Refusal::new(
            words::MARK_NEEDS_OWNER,
            format!("the mark of the setting key {key} is moved by the Owner alone"),
        ));
    }
    let rk = mark_row_key(key);
    let batch = expect_as_seen(view, &rk, Batch::new());
    if read_mark(view, decl) == to {
        return Ok(batch);
    }
    let draft = Draft::in_form(rk, KIND_MARK, store_place(&SettingPlace::Vault), &MarkRow { key: key.clone(), set_by: to })
        .map_err(|e| Refusal::new(words::DECLARATION_INVALID, e.to_string()))?;
    Ok(batch.put(draft))
}

/// A key declared risky that stands relaxed now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelaxedRisky {
    pub key: Name,
    /// The Owner moved the key's mark to normal.
    pub mark_now_normal: bool,
    /// The value in force at the vault is looser than the declared default (or cannot be compared with it).
    pub value_looser: bool,
    pub value_in_force: Value,
}

/// The risky Settings now relaxed: every key declared risky whose mark the Owner moved to normal, or whose value in
/// force at the vault is looser than its declared default. The taint line (the vault's status, every receipt and
/// every report) reads this list; a normal key's change is a row in the list of changes and nothing more.
pub fn relaxed_risky(view: &dyn View, keys: &KeyTable) -> Vec<RelaxedRisky> {
    keys.iter()
        .filter(|decl| decl.set_by == SetBy::Risky)
        .filter_map(|decl| {
            let in_force = value_in_force(view, keys, &decl.name, &ReadAt::vault()).ok()?;
            let mark_now_normal = read_mark(view, decl) == SetBy::Normal;
            let value_looser = direction(decl.rule, &decl.default, &in_force.value).is_loose();
            (mark_now_normal || value_looser).then(|| RelaxedRisky {
                key: decl.name.clone(),
                mark_now_normal,
                value_looser,
                value_in_force: in_force.value,
            })
        })
        .collect()
}
