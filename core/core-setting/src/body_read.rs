//! The reads a pack's body asks of the core while it runs, beside the values handed with its act
//! (`core_pack_api::CoreCalls::setting_at`, `setting_of_person`, `setting_origin`; needs TAG-N4, SHARE-PERSON-KEY,
//! AV-3, C-4 and OPS-MARK-READ of the fan-out). Each is the ONE read ([`value_in_force`]) at another reader, behind
//! the check of what the asking act may read: a key of its own pack, inside what the Gate judged for the act. The
//! Gate hands values (the pack, the judged place, the proved actor, a chain of parents); Setting decides.

use crate::key::KeyTable;
use crate::read::{InForce, ReadAt, Source, places_that_decide, read_mark, value_in_force};
use crate::row::{SettingPlace, SlotId, SlotRead, read_pin_slot};
use crate::slot::SettingPart;
use crate::words;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::setting::{KeyDecl, PlaceKind, SetBy};
use core_rows::scope::Place;
use core_rows::store::View;
use core_scope::ancestry::inside_along;

/// A key the pack `owner` declared, or the refusal of every read here: a body reads no key of another pack.
fn own_key<'a>(keys: &'a KeyTable, owner: &Name, key: &Name) -> Result<&'a KeyDecl, Refusal> {
    match keys.owner_of(key) == Some(owner) {
        true => keys.require(key),
        false => Err(Refusal::new(words::UNKNOWN_KEY, format!("the pack {owner} declares no setting key {key}"))),
    }
}

/// The value in force of `key`, a key of the pack `owner`, at `place` for the reader `at`, asked by an act the Gate
/// judged at `judged`. `at.chain` is the chain of parents of `place` (distance 0: the place itself); the person and
/// the machine are the act's own, as for the values handed with the act.
/// Refused: a key of another pack (`setting.unknown_key`), and a place that is not inside `judged` along that chain
/// (`setting.outside_the_judged_place`): another world, a project that does not descend from the judged one, a wider
/// facet or relationship, or a chain that is not the place's own.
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

/// The value in force of `key`, a key of the pack `owner` kept at a person's place, for `person`, at the act's own
/// place and machine (`at`, whose person is replaced by `person`).
/// Refused: a key of another pack (`setting.unknown_key`); a key that admits no person's place
/// (`setting.place_not_admitted`); and for an act by hand the value of anyone but its actor and the one it is made
/// for (`setting.another_persons_value`): the pack's own act reads every person's value of the pack's own keys.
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

/// The value in force of `key`, a key of the pack `owner`, for the reader `at`, with its [`Origin`]. `part`: the
/// folded acts of Setting the Gate holds; `rooted`: the Gate's word that the vault has its root. The mark is the one
/// the Gate judges a change by: in a rooted vault the Owner's signed moves, else the declared mark; with no root the
/// stored mark, and no act is named. The Gate names each act's moment and signer from the vault's log of acts.
/// Refused: a key of another pack (`setting.unknown_key`).
pub fn value_with_origin(view: &dyn View, part: &SettingPart, keys: &KeyTable, owner: &Name, key: &Name, at: &ReadAt, rooted: bool) -> Result<Origin, Refusal> {
    let decl = own_key(keys, owner, key)?;
    let in_force = value_in_force(view, keys, key, at)?;
    let acts = match in_force.source {
        Source::Row(place) if rooted => part.heads(&SlotId { key: key.clone(), place }),
        Source::Pin(place) if rooted => part.pin_heads(&SlotId { key: key.clone(), place }),
        Source::Unreadable(Some(place)) if rooted => {
            let slot = SlotId { key: key.clone(), place };
            if read_pin_slot(view, decl, &place).0 == SlotRead::Unreadable {
                part.pin_heads(&slot)
            } else {
                part.heads(&slot)
            }
        }
        _ => Vec::new(),
    };
    let mark = if rooted { part.mark(key).unwrap_or(decl.set_by) } else { read_mark(view, decl) };
    Ok(Origin { in_force, mark, acts })
}

/// [`value_with_origin`], with every place whose own value decided it, the narrowest first, and the heads of the signed
/// acts at each (none where the vault has no root or the key is one machine's own). What `at` does not reach is not
/// named: the chain is the one the Gate judged for the act.
pub fn value_with_contributors(view: &dyn View, part: &SettingPart, keys: &KeyTable, owner: &Name, key: &Name, at: &ReadAt, rooted: bool) -> Result<(Origin, Vec<(SettingPlace, Vec<Id>)>), Refusal> {
    let decl = own_key(keys, owner, key)?;
    let origin = value_with_origin(view, part, keys, owner, key, at, rooted)?;
    let pin_decided = matches!(origin.in_force.source, Source::Pin(_))
        || matches!(
            origin.in_force.source,
            Source::Unreadable(Some(p)) if read_pin_slot(view, decl, &p).0 == SlotRead::Unreadable
        );
    let acts = |place: SettingPlace| {
        if !rooted {
            return Vec::new();
        }
        let slot = SlotId {
            key: key.clone(),
            place,
        };
        if pin_decided {
            part.pin_heads(&slot)
        } else {
            part.heads(&slot)
        }
    };
    let by = places_that_decide(view, decl, at, &origin.in_force)
        .into_iter()
        .map(|place| (place, acts(place)))
        .collect();
    Ok((origin, by))
}
