//! The relation (PORT of old `crates/oneiron/src/counterparty_contact/trusted_contact.rs`, lines 74 to 300): both
//! agree, the person by naming and the contact by accepting that exact version as an adult; a new reach is a new
//! version that needs a new acceptance; either party ends it. Its row sits at the person's own place.

use super::{done, own_row, unreadable};
use crate::forms::{AcceptArgs, NameArgs, Party, Relation, RelationAnswer, RelationRef, RelationState, Relations};
use crate::{kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, Answer};

/// One relation for each person and contact; naming again is its next version.
pub fn relation_key(person: Id, contact: Id) -> RowKey {
    RowKey::by_id(kinds::RELATION, Id::of(purposes::RELATION, &[person.as_bytes(), contact.as_bytes()]))
}

fn put(cx: &ActContext, key: &RowKey, relation: &Relation) -> Result<Answer, Refusal> {
    let draft = Draft::in_form(key.clone(), kinds::RELATION, cx.place, relation).map_err(|_| unreadable("the relation"))?;
    Ok(done(&RelationAnswer { relation: key.clone(), version: relation.version, state: relation.state }, Batch::new().put(draft)))
}

/// The person (the one the act is for) names `contact` on `thread`, for themselves only: the row sits at the call's
/// place. Naming the same contact again replaces the naming and the contact's acceptance with it (old lines 186 to
/// 228); a notice staged for the old version is withdrawn at its send, which reads the relation again.
pub fn name(cx: &ActContext, view: &dyn View, args: NameArgs) -> Result<Answer, Refusal> {
    // CHOICE[trust-for-themselves]: "for themselves only" (need G82) is the act's place and its person: a naming by
    // anyone but a person for themselves is refused, the contact is another person (old line 210).
    let person = cx.for_whom;
    if person.kind != HolderKind::Person || args.contact == person.id {
        return Err(Refusal::new(words::NOT_ANOTHER_PERSON, "a trusted contact is another person, named by a person for themselves"));
    }
    let key = relation_key(person.id, args.contact);
    let prior = own_row::<Relation>(cx, view, &key)?;
    let version = prior.map_or(1, |(_, prior)| prior.version.saturating_add(1));
    let relation = Relation { person: person.id, contact: args.contact, thread: args.thread, version, state: RelationState::Named, ended_by: None, changed_at: cx.at };
    put(cx, &key, &relation)
}

/// The contact accepts the naming at the version they were shown, as an adult (old lines 233 to 260). Only the
/// contact the row names accepts; a relation that is not theirs reads as none.
pub fn accept(cx: &ActContext, view: &dyn View, args: AcceptArgs) -> Result<Answer, Refusal> {
    if !args.adult {
        return Err(Refusal::new(words::NOT_AN_ADULT, "a trusted contact says they are an adult"));
    }
    let Some((_, mut relation)) = own_row::<Relation>(cx, view, &args.relation)?.filter(|(_, r)| r.contact == cx.for_whom.id) else {
        return Err(Refusal::new(words::NO_SUCH_RELATION, "no one named this caller a trusted contact here"));
    };
    if relation.version != args.version || relation.state == RelationState::Ended {
        return Err(Refusal::new(words::NOT_THE_NAMING_SHOWN, "this is not the naming the contact was shown"));
    }
    relation.state = RelationState::Live;
    relation.changed_at = cx.at;
    put(cx, &args.relation, &relation)
}

/// Either party ends the relation (old lines 262 to 293); ending again changes nothing. A notice staged from it is
/// withdrawn at its send.
pub fn end(cx: &ActContext, view: &dyn View, args: RelationRef) -> Result<Answer, Refusal> {
    let found = own_row::<Relation>(cx, view, &args.relation)?;
    let party = |r: &Relation| {
        if cx.for_whom.id == r.person {
            Some(Party::Person)
        } else if cx.for_whom.id == r.contact {
            Some(Party::Contact)
        } else {
            None
        }
    };
    let Some((mut relation, by)) = found.and_then(|(_, r)| party(&r).map(|by| (r, by))) else {
        return Err(Refusal::new(words::NO_SUCH_RELATION, "only the person or their contact ends a relation"));
    };
    if relation.state != RelationState::Ended {
        relation.state = RelationState::Ended;
        relation.ended_by = Some(by);
        relation.changed_at = cx.at;
    }
    put(cx, &args.relation, &relation)
}

/// The caller's own relations at the call's place: those they are the person or the contact of.
pub fn list(cx: &ActContext, view: &dyn View) -> Result<Answer, Refusal> {
    let me = cx.for_whom.id;
    let mut relations = Vec::new();
    for (key, row) in view.scan(&kinds::RELATION, &[]) {
        if !row.place.is_inside(&cx.place) {
            continue;
        }
        let relation = row.read_in_form::<Relation>().map_err(|_| unreadable("a stored relation"))?;
        if relation.person == me || relation.contact == me {
            relations.push((RowKey::new(kinds::RELATION, key), relation));
        }
    }
    Ok(done(&Relations { relations }, Batch::new()))
}
