// PORTED FROM crates/oneiron/src/setting/set.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/setting/change.rs @ fc850abbb26
//! Who may move a value which way is judged at the Gate (DESIGN.md 3.8; ARCH-0086 1.5, "Who may
//! make which move"). The classification is Setting's: which way a change moves a row, by the
//! key's rule, and whether the row is the actor's own, its child's or its own layer, from values
//! handed in. The Gate then applies the rule: a person who holds the key changes it at once; an
//! agent tightens at once and its loosening needs a signed yes; a free tightening is only on a row
//! that is the actor's own, its child's or its own layer.

use crate::compare::{Direction, direction_under};
use core_decls::setting::{ChangeSigner, KeyDecl, SuppliedRule};
use crate::key::KeyTable;
use crate::mark::mark_row_key;
use crate::row::{
    DefaultRead, SettingPlace, SlotRead, pin_row_key, read_default, read_pin_slot, read_slot,
    slot_row_key, store_place,
};
use crate::slot::SlotStanding;
use crate::{KIND_CHANGE, TABLE_CHANGE, Value, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::setting::{CompareRule, SetBy};
use core_rows::form::encode;
use core_rows::store::{Batch, Draft, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

use crate::{SlotWrite, ValueBound, ValueBoundRules, Written, mark::bound_refused};

pub(crate) fn check_bound(decl: &KeyDecl, bound: &ValueBound) -> Result<(), Refusal> {
    let ordered = decl.rule != CompareRule::NotComparable;
    let fits = |v: &Value| crate::value_fits(decl, v);
    let valid = match bound {
        ValueBound::Meet => ordered,
        ValueBound::NoWiderThan(limit) => ordered && fits(limit),
        ValueBound::OneOf(values) => {
            !values.is_empty()
                && values.iter().all(fits)
                && values.windows(2).all(|pair| pair[0] < pair[1])
        }
        ValueBound::Any => true,
    };
    valid.then_some(()).ok_or_else(bound_refused)
}

pub(crate) fn admit_bound(
    keys: &KeyTable,
    decl: &KeyDecl,
    bound: &ValueBound,
    before: &SlotRead,
    write: &SlotWrite,
) -> Result<(), Refusal> {
    check_bound(decl, bound)?;
    let candidate = match &write.value {
        Written::Set(bytes) => postcard::from_bytes::<Value>(bytes).map_err(|_| bound_refused())?,
        // Removing a local bound can expose a wider inherited value now or later.
        Written::Clear if *bound == ValueBound::Any => return Ok(()),
        Written::Clear if write.place == SettingPlace::Vault => decl.default.clone(),
        Written::Clear | Written::PinSet(_) | Written::PinClear => return Err(bound_refused()),
    };
    let current = before
        .as_value(decl)
        .unwrap_or_else(|| decl.default.clone());
    (crate::value_fits(decl, &candidate)
        && bound.admits(decl, keys.supplied(&decl.name), &current, &candidate))
    .then_some(())
    .ok_or_else(bound_refused)
}

/// Who makes a change, as the Gate proved it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Actor {
    /// A person: a human or an agent.
    Person(Id),
    Machine(Id),
    Pack(Name),
}

/// The values the Gate hands in to tell whose row a row is.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Kin {
    /// The people the actor is the verified parent or grantor of (ARCH-0086 1.5: "the
    /// `delegated_by` principal of the subject's live grant"; a spawn's parent is no grantor).
    pub children: BTreeSet<Id>,
    /// For a pack: the keys its install named. Their default is the pack's own layer.
    pub pack_keys: BTreeSet<Name>,
}

/// The row a change writes: a value at a place, or the default the vault accepted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SlotRef {
    Value { key: Name, place: SettingPlace },
    Default { key: Name },
}

/// Whose row it is, for the actor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RowRelation {
    Own,
    Child,
    OwnLayer,
    Other,
}

/// Whose row `slot` is for `actor`. A project's or the vault's row has no subject: it is nobody's own.
pub fn relation(actor: &Actor, slot: &SlotRef, kin: &Kin) -> RowRelation {
    match (actor, slot) {
        // A person's own value at a pack's row (need G80) is that person's row, as their value at the vault's level is.
        (Actor::Person(a), SlotRef::Value { place: SettingPlace::Person(p) | SettingPlace::PersonAtRow { person: p, .. }, .. }) if a == p => {
            RowRelation::Own
        }
        (Actor::Person(_), SlotRef::Value { place: SettingPlace::Person(p) | SettingPlace::PersonAtRow { person: p, .. }, .. })
            if kin.children.contains(p) =>
        {
            RowRelation::Child
        }
        (Actor::Machine(a), SlotRef::Value { place: SettingPlace::Machine(m), .. }) if a == m => RowRelation::Own,
        (Actor::Pack(_), SlotRef::Default { key }) if kin.pack_keys.contains(key) => RowRelation::OwnLayer,
        _ => RowRelation::Other,
    }
}

/// A change, classified: which way it moves its row, and whose row it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveClass {
    pub direction: Direction,
    pub relation: RowRelation,
}

/// Which way a set (`after: Some`) or a clear (`after: None`) of one value row moves it: the row
/// it leaves against the row it replaces (ARCH-0086 1.5, the table under "The rule").
///
/// Below the vault: adding a row only narrows; clearing one drops a bound; a change compares the
/// two values. At the vault: the row it replaces is the prior row, else the accepted default; a
/// clear leaves the accepted default. A row that cannot be read, and a lost default, stand as the
/// strictest value. A key with no order has no safe move: anything but "the same" cannot be compared. A key ordered
/// and never merged takes its direction from the order `supplied` (`KeyTable::supplied`).
pub fn classify_move(
    decl: &KeyDecl,
    supplied: Option<&SuppliedRule>,
    place: &SettingPlace,
    before: &SlotRead,
    after: Option<&Value>,
    default: &DefaultRead,
) -> Direction {
    let rule = decl.rule;
    let default_value = || match default {
        DefaultRead::Accepted(d) => d.clone(),
        DefaultRead::Lost | DefaultRead::Unreadable => decl.strictest.clone(),
    };
    if *place == SettingPlace::Vault {
        let from = before.as_value(decl).unwrap_or_else(default_value);
        let to = after.cloned().unwrap_or_else(default_value);
        return direction_under(decl, supplied, &from, &to);
    }
    match (before.as_value(decl), after) {
        (None, None) => Direction::Same,
        // A new peer might widen the effective value if its alternative is enabled.
        // The slot alone cannot prove a tightening, including in the list of changes.
        (None, Some(_)) if matches!(place, SettingPlace::Circle(_))
            && matches!(decl.combination, Some(crate::Combination::GovernedAlternative { .. })) =>
        {
            Direction::CannotCompare
        }
        (None, Some(_)) if rule.has_meet() => Direction::Tightens,
        (Some(_), None) if rule.has_meet() => Direction::Loosens,
        (None, Some(_)) | (Some(_), None) => Direction::CannotCompare,
        (Some(from), Some(to)) => direction_under(decl, supplied, &from, to),
    }
}

/// Which way a pack's changed default moves the accepted default (ARCH-0086 1.5, "A pack changes
/// its default"). A lost or unreadable default stands as the strictest.
pub fn classify_default_change(decl: &KeyDecl, supplied: Option<&SuppliedRule>, before: &DefaultRead, after: &Value) -> Direction {
    let from = match before {
        DefaultRead::Accepted(d) => d.clone(),
        DefaultRead::Lost | DefaultRead::Unreadable => decl.strictest.clone(),
    };
    direction_under(decl, supplied, &from, after)
}

/// The check a key's owning notion supplies (`SuppliedRule::check`), run for a set (`after: Some`) or a clear of one
/// value row against the row this view holds: the judgement of a change where nothing judges it afterwards (a vault
/// with no root, a key of one machine). A key that names no rule passes. A row that stands in conflict cannot say
/// which values its heads hold: like a row that cannot be read, it stands as the key's strictest. In a rooted vault
/// the answer is the fold's own ([`crate::SettingPart::check_next`]), which [`crate::set_as`] asks instead.
pub fn check_change(view: &dyn View, keys: &KeyTable, key: &Name, place: SettingPlace, after: Option<&Value>, signer: ChangeSigner) -> Result<(), Refusal> {
    let decl = keys.require(key)?;
    let Some(rule) = keys.supplied(key) else { return Ok(()) };
    let (row, standing) = read_slot(view, decl, &place);
    let row = if standing == SlotStanding::Conflict { SlotRead::Unreadable } else { row };
    let before: Vec<Value> = row.as_value(decl).into_iter().collect();
    (rule.check)(&before, after, signer)
}

/// Supplied-rule check for a Pin write against the existing Pin row (unrooted / install-synced).
pub fn check_pin_change(
    view: &dyn View,
    keys: &KeyTable,
    key: &Name,
    place: SettingPlace,
    after: Option<&Value>,
    signer: ChangeSigner,
) -> Result<(), Refusal> {
    let decl = keys.require(key)?;
    let Some(rule) = keys.supplied(key) else { return Ok(()) };
    let (row, standing) = read_pin_slot(view, decl, &place);
    let row = if standing == SlotStanding::Conflict { SlotRead::Unreadable } else { row };
    let before: Vec<Value> = row.as_value(decl).into_iter().collect();
    (rule.check)(&before, after, signer)
}

impl crate::ReadContext<'_> {
    pub fn classify_change(
        &self,
        view: &dyn View,
        keys: &KeyTable,
        actor: &Actor,
        kin: &Kin,
        key: &Name,
        place: SettingPlace,
        after: Option<&Value>,
    ) -> Result<MoveClass, Refusal> {
        self.classify_change_with_mode(
            view,
            keys,
            actor,
            kin,
            key,
            place,
            after,
            core_decls::setting::WriteMode::Value,
        )
    }

    /// Classifies a value or Pin set/clear. Every Pin set or Pin clear classifies as
    /// [`Direction::Loosens`] (`ARCH-0086:518`: "Any move of a pin — safe when: never").
    #[allow(clippy::too_many_arguments)]
    pub fn classify_change_with_mode(
        &self,
        view: &dyn View,
        keys: &KeyTable,
        actor: &Actor,
        kin: &Kin,
        key: &Name,
        place: SettingPlace,
        after: Option<&Value>,
        mode: core_decls::setting::WriteMode,
    ) -> Result<MoveClass, Refusal> {
        if matches!(place, SettingPlace::Circle(_))
            && (!matches!(actor, Actor::Person(id) if self.actor == Some(*id))
                || !self.circle_fits(&place)
                || !keys.require(key)?.admits(place.kind()))
        {
            return Err(Refusal::new(words::PLACE_NOT_ADMITTED, "not an active circle here"));
        }
        match mode {
            core_decls::setting::WriteMode::Value => {
                classify_row(view, keys, actor, kin, key, place, after)
            }
            core_decls::setting::WriteMode::Pin => {
                let _ = keys.require(key)?;
                Ok(MoveClass {
                    direction: Direction::Loosens,
                    relation: relation(actor, &SlotRef::Value { key: key.clone(), place }, kin),
                })
            }
        }
    }
}

/// Classifies a Pin set or clear (`ARCH-0086:518`: always [`Direction::Loosens`]).
pub fn classify_pin_change(
    keys: &KeyTable,
    actor: &Actor,
    kin: &Kin,
    key: &Name,
    place: SettingPlace,
) -> Result<MoveClass, Refusal> {
    if matches!(place, SettingPlace::Circle(_)) {
        return Err(Refusal::new(words::PLACE_NOT_ADMITTED, "a circle needs a read context"));
    }
    let _ = keys.require(key)?;
    Ok(MoveClass {
        direction: Direction::Loosens,
        relation: relation(actor, &SlotRef::Value { key: key.clone(), place }, kin),
    })
}

/// Classifies a set or a clear of a value row against the rows of one view: the Gate's one call
/// before it judges the change.
pub fn classify_change(
    view: &dyn View,
    keys: &KeyTable,
    actor: &Actor,
    kin: &Kin,
    key: &Name,
    place: SettingPlace,
    after: Option<&Value>,
) -> Result<MoveClass, Refusal> {
    if matches!(place, SettingPlace::Circle(_)) {
        return Err(Refusal::new(words::PLACE_NOT_ADMITTED, "a circle needs a read context"));
    }
    classify_row(view, keys, actor, kin, key, place, after)
}

fn classify_row(
    view: &dyn View,
    keys: &KeyTable,
    actor: &Actor,
    kin: &Kin,
    key: &Name,
    place: SettingPlace,
    after: Option<&Value>,
) -> Result<MoveClass, Refusal> {
    let decl = keys.require(key)?;
    let (before, _) = read_slot(view, decl, &place);
    let default = read_default(view, decl);
    Ok(MoveClass {
        direction: classify_move(decl, keys.supplied(key), &place, &before, after, &default),
        relation: relation(actor, &SlotRef::Value { key: key.clone(), place }, kin),
    })
}

/// Classifies a pack's change of the accepted default of a key against the rows of one view.
pub fn classify_default(
    view: &dyn View,
    keys: &KeyTable,
    actor: &Actor,
    kin: &Kin,
    key: &Name,
    after: &Value,
) -> Result<MoveClass, Refusal> {
    let decl = keys.require(key)?;
    Ok(MoveClass {
        direction: classify_default_change(decl, keys.supplied(key), &read_default(view, decl), after),
        relation: relation(actor, &SlotRef::Default { key: key.clone() }, kin),
    })
}

/// What one change changed, from what to what: a value of a key at a place, or the key's mark.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeOf {
    Value { place: SettingPlace, from: Option<Value>, to: Option<Value>, direction: Direction },
    Mark { from: SetBy, to: SetBy },
}

/// The body of a row of `setting.change`: one entry of the vault's list of changes (draft.md chapter 2, "Unsafe
/// switches and the list of changes", item 4: what was changed, by whom, under which Grant, when, and from what to
/// what). Who and when are the commit's stamp on the row; the rest is here. The vault writes it; no pack does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeRow {
    pub key: Name,
    pub of: ChangeOf,
    /// The Grant the change was made under; `None` for the Owner's own change.
    pub under: Option<Id>,
}

pub(crate) const PURPOSE_CHANGE: Purpose = Purpose::new("setting.change");

/// The entry of the list of changes for a change judged on this view, added to the change's own batch so that both
/// land in one commit (SG8). Its key is named by what it changes, from which row and to what, so the same change made
/// again from the same row, judged on the same view, is the same entry (SG17). A change from no row has no row to be
/// named from, and a second one to the same value (set, cleared, set again) would take the name of the first: an
/// entry takes the first name of its change that is free in the view, so it replaces none.
pub fn record_change(
    view: &dyn View,
    keys: &KeyTable,
    batch: Batch,
    key: &Name,
    of: ChangeOf,
    under: Option<Id>,
) -> Result<Batch, Refusal> {
    record_change_with_key(view, keys, batch, key, of, under, false)
}

/// Like [`record_change`], but derives the `TABLE_CHANGE` row key and prior version from the Pin
/// slot row key ([`pin_row_key`]) so Pin entries never collide with Value entries at the same
/// `(key, place)`.
pub fn record_pin_change(
    view: &dyn View,
    keys: &KeyTable,
    batch: Batch,
    key: &Name,
    of: ChangeOf,
    under: Option<Id>,
) -> Result<Batch, Refusal> {
    record_change_with_key(view, keys, batch, key, of, under, true)
}

fn record_change_with_key(
    view: &dyn View,
    keys: &KeyTable,
    batch: Batch,
    key: &Name,
    of: ChangeOf,
    under: Option<Id>,
    is_pin: bool,
) -> Result<Batch, Refusal> {
    let decl = keys.require(key)?;
    let (row_key, to) = match &of {
        ChangeOf::Value { place, to, .. } => {
            let rk = if is_pin {
                pin_row_key(decl, place)
            } else {
                slot_row_key(decl, place)
            };
            (rk, encode(to))
        }
        ChangeOf::Mark { to, .. } => (mark_row_key(key), encode(to)),
    };
    let to = to.map_err(|e| Refusal::new(words::DECLARATION_INVALID, e.to_string()))?;
    let prior = view.get(&row_key).map(|r| r.version().to_stored());
    let named = |again: u32| {
        let again = again.to_be_bytes();
        let mut parts = vec![
            row_key.table.as_str().as_bytes(),
            &row_key.key[..],
            prior.as_ref().map_or(&b"none"[..], |p| &p[..]),
            &to[..],
        ];
        // The first entry of a change keeps the name it had before the entries were counted.
        parts.extend((again != [0; 4]).then_some(&again[..]));
        RowKey::new(TABLE_CHANGE, Id::of(PURPOSE_CHANGE, &parts).to_stored().to_vec())
    };
    let mut rk = named(0);
    for again in 1.. {
        if view.get(&rk).is_none() {
            break;
        }
        rk = named(again);
    }
    let row = ChangeRow {
        key: key.clone(),
        of,
        under,
    };
    let draft = Draft::in_form(rk, KIND_CHANGE, store_place(&SettingPlace::Vault), &row)
        .map_err(|e| Refusal::new(words::DECLARATION_INVALID, e.to_string()))?;
    Ok(batch.put(draft))
}

/// The entry for a set (`after: Some`) or a clear (`after: None`) of one value row, classified as [`classify_move`] does.
pub fn value_change(view: &dyn View, keys: &KeyTable, key: &Name, place: SettingPlace, after: Option<&Value>) -> Result<ChangeOf, Refusal> {
    let decl = keys.require(key)?;
    Ok(change_of(decl, keys.supplied(key), place, &read_slot(view, decl, &place).0, after, &read_default(view, decl)))
}

/// [`value_change`] of a row that reads `before`, under the accepted default `default`.
pub(crate) fn change_of(decl: &KeyDecl, supplied: Option<&SuppliedRule>, place: SettingPlace, before: &SlotRead, after: Option<&Value>, default: &DefaultRead) -> ChangeOf {
    let direction = match classify_move(decl, supplied, &place, before, after, default) {
        // A key with no order is not looser for another value: the list says "changed".
        Direction::CannotCompare if decl.rule == CompareRule::NotComparable => Direction::Changed,
        d => d,
    };
    ChangeOf::Value { place, from: before.as_value(decl), to: after.cloned(), direction }
}

/// The list-of-changes entry for a Pin set (`after: Some`) or Pin clear (`after: None`).
/// Every Pin move classifies as [`Direction::Loosens`] (`ARCH-0086:518`).
pub fn pin_change(
    view: &dyn View,
    keys: &KeyTable,
    key: &Name,
    place: SettingPlace,
    after: Option<&Value>,
) -> Result<ChangeOf, Refusal> {
    let decl = keys.require(key)?;
    let (before, _) = read_pin_slot(view, decl, &place);
    Ok(ChangeOf::Value {
        place,
        from: before.as_value(decl),
        to: after.cloned(),
        direction: Direction::Loosens,
    })
}

/// Canonical exact-length decoder for `setting.set` (`T = SlotValue`) and `setting.clear`
/// (`T = Slot`) arguments supporting:
/// 1. bare `T` -> `(T, None, WriteMode::Value)`,
/// 2. `(T, WriteMode)` -> `(T, None, mode)` (1-byte canonical `WriteMode`),
/// 3. `(T, GovernanceProof)` -> `(T, Some(proof), WriteMode::Value)`,
/// 4. `(T, GovernanceProof, WriteMode)` -> `(T, Some(proof), mode)`.
///
/// Any malformed or non-canonical trailing bytes are strictly refused (never falling back to
/// `WriteMode::Value`).
pub fn decode_write_args<T: Serialize + for<'de> Deserialize<'de>>(
    bytes: &[u8],
) -> Result<(T, Option<crate::GovernanceProof>, core_decls::setting::WriteMode), Refusal> {
    use core_decls::setting::WriteMode;
    let (args, tail) = postcard::take_from_bytes::<T>(bytes)
        .map_err(|_| Refusal::new(words::ACT_UNREADABLE, "invalid setting arguments"))?;
    if tail.is_empty() {
        return Ok((args, None, WriteMode::Value));
    }
    if let Ok((mode, rest)) = postcard::take_from_bytes::<WriteMode>(tail)
        && rest.is_empty()
        && postcard::to_allocvec(&mode).ok().as_deref() == Some(tail)
    {
        return Ok((args, None, mode));
    }
    let (proof, rest) = postcard::take_from_bytes::<crate::GovernanceProof>(tail)
        .map_err(|_| Refusal::new(words::BOUND_REFUSED, "invalid delegation or write mode"))?;
    if rest.is_empty() {
        if postcard::to_allocvec(&proof).ok().as_deref() != Some(tail) {
            return Err(Refusal::new(words::BOUND_REFUSED, "non-canonical delegation"));
        }
        return Ok((args, Some(proof), WriteMode::Value));
    }
    let (mode, rem) = postcard::take_from_bytes::<WriteMode>(rest)
        .map_err(|_| Refusal::new(words::BOUND_REFUSED, "invalid write mode"))?;
    if !rem.is_empty()
        || postcard::to_allocvec(&(&proof, mode)).ok().as_deref() != Some(tail)
    {
        return Err(Refusal::new(words::BOUND_REFUSED, "non-canonical setting arguments"));
    }
    Ok((args, Some(proof), mode))
}
