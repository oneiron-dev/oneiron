// PORTED FROM crates/oneiron/src/setting/set.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/setting/change.rs @ fc850abbb26
//! Who may move a value which way is judged at the Gate (DESIGN.md 3.8; ARCH-0086 1.5, "Who may
//! make which move"). The classification is Setting's: which way a change moves a row, by the
//! key's rule, and whether the row is the actor's own, its child's or its own layer, from values
//! handed in. The Gate then applies the rule: a person who holds the key changes it at once; an
//! agent tightens at once and its loosening needs a signed yes; a free tightening is only on a row
//! that is the actor's own, its child's or its own layer.

use crate::compare::{Direction, direction};
use core_decls::setting::KeyDecl;
use crate::key::KeyTable;
use crate::row::{DefaultRead, SettingPlace, SlotRead, read_default, read_slot};
use crate::Value;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::store::View;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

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

impl RowRelation {
    /// "'Free' does not mean anyone may tighten anything" (ARCH-0086 1.5): only these three.
    pub fn tightens_freely(self) -> bool {
        !matches!(self, RowRelation::Other)
    }
}

/// Whose row `slot` is for `actor`. A project's or the vault's row has no subject: it is nobody's own.
pub fn relation(actor: &Actor, slot: &SlotRef, kin: &Kin) -> RowRelation {
    match (actor, slot) {
        (Actor::Person(a), SlotRef::Value { place: SettingPlace::Person(p), .. }) if a == p => RowRelation::Own,
        (Actor::Person(_), SlotRef::Value { place: SettingPlace::Person(p), .. }) if kin.children.contains(p) => {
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
/// strictest value. A key with no order has no safe move: anything but "the same" cannot be compared.
pub fn classify_move(
    decl: &KeyDecl,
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
    let before_value = |read: &SlotRead| match read {
        SlotRead::Value(v) => Some(v.clone()),
        SlotRead::Unreadable => Some(decl.strictest.clone()),
        SlotRead::NoRow => None,
    };
    if *place == SettingPlace::Vault {
        let from = before_value(before).unwrap_or_else(default_value);
        let to = after.cloned().unwrap_or_else(default_value);
        return direction(rule, &from, &to);
    }
    match (before_value(before), after) {
        (None, None) => Direction::Same,
        (None, Some(_)) if rule.has_meet() => Direction::Tightens,
        (Some(_), None) if rule.has_meet() => Direction::Loosens,
        (None, Some(_)) | (Some(_), None) => Direction::CannotCompare,
        (Some(from), Some(to)) => direction(rule, &from, to),
    }
}

/// Which way a pack's changed default moves the accepted default (ARCH-0086 1.5, "A pack changes
/// its default"). A lost or unreadable default stands as the strictest.
pub fn classify_default_change(decl: &KeyDecl, before: &DefaultRead, after: &Value) -> Direction {
    let from = match before {
        DefaultRead::Accepted(d) => d.clone(),
        DefaultRead::Lost | DefaultRead::Unreadable => decl.strictest.clone(),
    };
    direction(decl.rule, &from, after)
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
    let decl = keys.require(key)?;
    let (before, _) = read_slot(view, decl, &place);
    let default = read_default(view, decl);
    Ok(MoveClass {
        direction: classify_move(decl, &place, &before, after, &default),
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
        direction: classify_default_change(decl, &read_default(view, decl), after),
        relation: relation(actor, &SlotRef::Default { key: key.clone() }, kin),
    })
}
