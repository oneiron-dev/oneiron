//! The relation (PORT of old `crates/oneiron/src/counterparty_contact/trusted_contact.rs`, lines 74 to 300): both
//! agree, the person by naming and the contact by accepting that exact version as an adult; a new reach is a new
//! version that needs a new acceptance; either party ends it. Its row sits at the person's own place.

use super::{done, own_row, unreadable, writer};
use crate::forms::{AcceptArgs, NameArgs, Party, Relation, RelationAnswer, RelationRef, RelationState, Relations};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, Declaration};

/// One relation for each person and contact; naming again is its next version. The key is the person's stored id,
/// then the contact's: it hangs on the person's own row, so an erase of the person takes it (`goes_with`).
pub fn relation_key(person: Id, contact: Id) -> RowKey {
    RowKey::new(kinds::RELATION, [person.to_stored(), contact.to_stored()].concat())
}

/// What a write of a relation needs: the declaration (its kind), the act, its view and Memory's move.
pub struct Act<'a> {
    pub d: &'a Declaration,
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
}

/// The relation goes with an erase of EITHER party (old lines 168 to 188): of the person by its key, which hangs on
/// the person's row, and of the contact by its source, the contact's row in Memory. It is read only by who reaches
/// its place and reads that row. A contact whose row the actor is not shown (no such contact, one erased, one out
/// of the actor's reach) refuses the write with Memory's word: no relation is made that the contact's erase would
/// not take, nor with someone who is not there (old lines 78 to 88 and 205 to 210).
fn put(act: &Act, key: &RowKey, relation: &Relation) -> Result<Answer, Refusal> {
    let draft = Draft::in_form(key.clone(), kinds::RELATION, act.cx.place, relation).map_err(|_| unreadable("the relation"))?;
    let kind = act.d.kinds.iter().find(|kind| kind.name == kinds::RELATION).expect("a kind of the pack");
    let contact = [RowKey::by_id(TABLE_ENTITY, relation.contact)];
    let batch = act.core.memory().put_table_row(act.view, kind, &writer(act.cx, act.core), draft, &contact)?;
    Ok(done(&RelationAnswer { relation: key.clone(), version: relation.version, state: relation.state }, batch))
}

/// The PROVED actor, a person acting for themselves, names `contact` on `thread`: the row sits at the call's place. Naming the same contact again replaces the naming and the contact's acceptance with it (old lines 186 to
/// 228); a notice staged for the old version is withdrawn at its send, which reads the relation again.
pub fn name(act: &Act, args: NameArgs) -> Result<Answer, Refusal> {
    // CHOICE[trust-for-themselves]: "for themselves only" (need G82) is the proved actor, a person whose act is for
    // nobody else: an agent's act for a person, or any act whose `for_whom` is another, names nobody (the Gate
    // meets two holders' powers and does not say they are one). The contact is another person (old line 210).
    let (cx, view) = (act.cx, act.view);
    let person = cx.actor;
    if person.kind != HolderKind::Person || cx.for_whom != person || args.contact == person.id {
        return Err(Refusal::new(words::NOT_ANOTHER_PERSON, "a trusted contact is another person, named by a person for themselves"));
    }
    let key = relation_key(person.id, args.contact);
    let prior = own_row::<Relation>(cx, view, &key)?;
    let version = prior.map_or(1, |(_, prior)| prior.version.saturating_add(1));
    let relation = Relation { person: person.id, contact: args.contact, thread: args.thread, version, state: RelationState::Named, ended_by: None, changed_at: cx.at };
    put(act, &key, &relation)
}

/// The contact accepts the naming at the version they were shown, as an adult (old lines 233 to 260). Only the
/// contact the row names accepts, as the proved actor; a relation that is not theirs reads as none.
pub fn accept(act: &Act, args: AcceptArgs) -> Result<Answer, Refusal> {
    let (cx, view) = (act.cx, act.view);
    if !args.adult {
        return Err(Refusal::new(words::NOT_AN_ADULT, "a trusted contact says they are an adult"));
    }
    let Some((_, mut relation)) = own_row::<Relation>(cx, view, &args.relation)?.filter(|(_, r)| party_of(cx, r) == Some(Party::Contact)) else {
        return Err(Refusal::new(words::NO_SUCH_RELATION, "no one named this caller a trusted contact here"));
    };
    if relation.version != args.version || relation.state == RelationState::Ended {
        return Err(Refusal::new(words::NOT_THE_NAMING_SHOWN, "this is not the naming the contact was shown"));
    }
    relation.state = RelationState::Live;
    relation.changed_at = cx.at;
    put(act, &args.relation, &relation)
}

/// Which party of `relation` the PROVED actor is, acting for themselves; `None` for anyone else, whatever person
/// the act says it is for.
fn party_of(cx: &ActContext, relation: &Relation) -> Option<Party> {
    if cx.actor.kind != HolderKind::Person || cx.for_whom != cx.actor {
        None
    } else if cx.actor.id == relation.person {
        Some(Party::Person)
    } else if cx.actor.id == relation.contact {
        Some(Party::Contact)
    } else {
        None
    }
}

/// Either party ends the relation (old lines 262 to 293); ending again changes nothing. A notice staged from it is
/// withdrawn at its send.
pub fn end(act: &Act, args: RelationRef) -> Result<Answer, Refusal> {
    let (cx, view) = (act.cx, act.view);
    let found = own_row::<Relation>(cx, view, &args.relation)?;
    let Some((mut relation, by)) = found.and_then(|(_, r)| party_of(cx, &r).map(|by| (r, by))) else {
        return Err(Refusal::new(words::NO_SUCH_RELATION, "only the person or their contact ends a relation"));
    };
    if relation.state != RelationState::Ended {
        relation.state = RelationState::Ended;
        relation.ended_by = Some(by);
        relation.changed_at = cx.at;
    }
    put(act, &args.relation, &relation)
}

/// The proved actor's own relations at the call's place: those they are the person or the contact of.
pub fn list(cx: &ActContext, view: &dyn View) -> Result<Answer, Refusal> {
    let mut relations = Vec::new();
    for (key, row) in view.scan(&kinds::RELATION, &[]) {
        if !row.place.is_inside(&cx.place) {
            continue;
        }
        let relation = row.read_in_form::<Relation>().map_err(|_| unreadable("a stored relation"))?;
        if party_of(cx, &relation).is_some() {
            relations.push((RowKey::new(kinds::RELATION, key), relation));
        }
    }
    Ok(done(&Relations { relations }, Batch::new()))
}
