//! A pack may read only its own keys, within the place and for the people
//! established by the Gate. Use the same resolution as the act's initial values.

use crate::key::KeyTable;
use crate::read::{InForce, ReadAt, Source, places_that_decide, read_mark, value_in_force};
use crate::row::{SettingPlace, SlotId, SlotRead, read_pin_slot};
use crate::slot::SettingPart;
use crate::words;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::setting::{KeyDecl, PlaceKind, SetBy, WriteMode};
use core_rows::scope::Place;
use core_rows::store::View;
use core_scope::ancestry::inside_along;

fn own_key<'a>(keys: &'a KeyTable, owner: &Name, key: &Name) -> Result<&'a KeyDecl, Refusal> {
    if keys.owner_of(key) != Some(owner) {
        return Err(Refusal::new(words::UNKNOWN_KEY, format!("the pack {owner} declares no setting key {key}")));
    }
    keys.require(key)
}

/// Read at a place inside the judged place. The chain must start at the requested project.
pub fn value_at_place(view: &dyn View, keys: &KeyTable, owner: &Name, key: &Name, judged: &Place, place: &Place, at: &ReadAt) -> Result<InForce, Refusal> {
    own_key(keys, owner, key)?;
    let own_chain = at.chain.ancestors.iter().any(|(distance, p)| *distance == 0 && p.project == place.project);
    if !own_chain || !inside_along(place, judged, &at.chain) {
        return Err(Refusal::new(words::OUTSIDE_THE_JUDGED_PLACE, format!("the place named for {key} is not inside the place this act was judged at: an act judged at a place that contains it reads it")));
    }
    value_in_force(view, keys, key, at)
}

/// Who asks for one person's value, as the Gate proved it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersonReader {
    /// An act the core started for the pack itself under the pack's own Grant (its job, its entry that hears).
    PacksOwnAct,
    /// An act by hand: its proved actor and the one it is made for.
    ByHand { actor: Id, for_whom: Id },
}

/// The pack's own job may read any person's value. An act by hand can ask
/// only for its actor or the person for whom it acts.
pub fn value_of_person(view: &dyn View, keys: &KeyTable, owner: &Name, key: &Name, person: Id, reader: PersonReader, at: &ReadAt) -> Result<InForce, Refusal> {
    let decl = own_key(keys, owner, key)?;
    if !decl.admits(PlaceKind::Person) {
        return Err(Refusal::new(words::PLACE_NOT_ADMITTED, format!("the setting key {key} keeps no value at a person's place")));
    }
    if matches!(reader, PersonReader::ByHand { actor, for_whom } if person != actor && person != for_whom) {
        return Err(Refusal::new(words::ANOTHER_PERSONS_VALUE, format!("the value of {key} of another person is read by the pack's own job, or by an act of that person or made for them")));
    }
    value_in_force(view, keys, key, &ReadAt { person: Some(person), ..at.clone() })
}

/// A value in force with the key's mark and the signed acts that set the value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub in_force: InForce,
    /// The key's mark in force, as the Gate judges a change of the key by it.
    pub mark: SetBy,
    /// The heads of the slot that decided the value (`in_force.source`): the signed acts no later act on that slot
    /// saw. Empty where no signed act decided: the accepted default, a lost default, a conflict between two
    /// parents, a rule across keys, and every row of a vault with no root or of a key of one machine.
    pub acts: Vec<Id>,
}

/// Name the signed heads that decided the value. Without a root the mark
/// comes from the stored row and no signed acts are attributed.
pub fn value_with_origin(view: &dyn View, part: &SettingPart, keys: &KeyTable, owner: &Name, key: &Name, at: &ReadAt, rooted: bool) -> Result<Origin, Refusal> {
    let decl = own_key(keys, owner, key)?;
    let (origin, _) = origin(view, rooted.then_some(part), keys, decl, at)?;
    Ok(origin)
}

/// Include all deciding places, narrowest first, within the chain judged for this act.
pub fn value_with_contributors(view: &dyn View, part: &SettingPart, keys: &KeyTable, owner: &Name, key: &Name, at: &ReadAt, rooted: bool) -> Result<(Origin, Vec<(SettingPlace, Vec<Id>)>), Refusal> {
    let decl = own_key(keys, owner, key)?;
    let part = rooted.then_some(part);
    let (origin, mode) = origin(view, part, keys, decl, at)?;
    let by = places_that_decide(view, decl, at, &origin.in_force)
        .into_iter()
        .map(|place| (place, heads(part, key, place, mode)))
        .collect();
    Ok((origin, by))
}

fn origin(
    view: &dyn View,
    part: Option<&SettingPart>,
    keys: &KeyTable,
    decl: &KeyDecl,
    at: &ReadAt,
) -> Result<(Origin, WriteMode), Refusal> {
    let key = &decl.name;
    let in_force = value_in_force(view, keys, key, at)?;
    let mark = match part {
        Some(part) => part.mark(key).unwrap_or(decl.set_by),
        None => read_mark(view, decl),
    };
    // An unreadable Pin can still be the row whose heads imposed the strictest value.
    let (place, mode) = match in_force.source {
        Source::Pin(place) => (Some(place), WriteMode::Pin),
        Source::Unreadable(Some(place))
            if part.is_some() && read_pin_slot(view, decl, &place).0 == SlotRead::Unreadable =>
        {
            (Some(place), WriteMode::Pin)
        }
        Source::Row(place) | Source::Unreadable(Some(place)) => (Some(place), WriteMode::Value),
        _ => (None, WriteMode::Value),
    };
    let acts = place.map_or_else(Vec::new, |place| heads(part, key, place, mode));
    Ok((Origin { in_force, mark, acts }, mode))
}

fn heads(part: Option<&SettingPart>, key: &Name, place: SettingPlace, mode: WriteMode) -> Vec<Id> {
    let Some(part) = part else { return Vec::new() };
    let slot = SlotId { key: key.clone(), place };
    match mode {
        WriteMode::Value => part.heads(&slot),
        WriteMode::Pin => part.pin_heads(&slot),
    }
}
