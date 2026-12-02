//! The relation (PORT of old `crates/oneiron/src/counterparty_contact/trusted_contact.rs`, lines 74 to 300): both
//! agree, the person by naming and the contact by accepting that exact version as an adult; a new reach is a new
//! version that needs a new acceptance; either party ends it. Its row sits at the person's own place.

use super::{done, own_row, unreadable};
use crate::forms::{AcceptArgs, NameArgs, Party, Relation, RelationAnswer, RelationRef, RelationState, Relations};
use crate::{kinds, others, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY, WriteContext, Writer, WriterClass, read_entity};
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
fn put(act: &Act, human: Writer, key: &RowKey, relation: &Relation) -> Result<Answer, Refusal> {
    let draft = Draft::in_form(key.clone(), kinds::RELATION, act.cx.place, relation).map_err(|_| unreadable("the relation"))?;
    let kind = act.d.kinds.iter().find(|kind| kind.name == kinds::RELATION).expect("a kind of the pack");
    let contact = [RowKey::by_id(TABLE_ENTITY, relation.contact)];
    let batch = act.core.memory().put_table_row(act.view, kind, &WriteContext { writer: human, at: act.cx.at }, draft, &contact)?;
    Ok(done(&RelationAnswer { relation: key.clone(), version: relation.version, state: relation.state }, batch))
}

/// Naming, accepting and ending are a HUMAN party's own acts, made by their own call: an act another pack's body
/// called is refused `trust.called_by_a_body` (a nested act carries the human of the outer act, with args the body
/// chose); then the writer the Gate proved is a human and is the actor (an agent that holds a Member's powers, the
/// pack's own job, a machine: `trust.not_a_human`).
fn human(act: &Act) -> Result<Writer, Refusal> {
    if act.core.called_by_a_body() {
        return Err(Refusal::new(words::CALLED_BY_A_BODY, "a person names, accepts and ends a trusted contact by their own call, not through another pack"));
    }
    match act.core.memory().writer() {
        Some(writer) if writer.class == WriterClass::Human && writer.id == act.cx.actor.id => Ok(writer),
        _ => Err(Refusal::new(words::NOT_A_HUMAN, "a trusted contact is named, accepted and ended by a person themselves")),
    }
}

/// The contact is a row the actor is shown and one a contact can be: a contact of Memory, or a person of the vault
/// who is a human and in, by the facts of the shown `people.person` row (old lines 205 to 211). One word for a row
/// not shown and for one that is not valid.
fn a_valid_contact(view: &dyn View, contact: Id) -> Result<(), Refusal> {
    let valid = read_entity(view, &EntityId(contact)).is_some_and(|(_, entity)| {
        let fact = |name: &str| entity.fields.get(name).map(String::as_str);
        entity.kind == others::CONTACT || (entity.kind == others::PERSON && fact(others::PERSON_KIND) == Some("human") && fact(others::PERSON_STANDING) == Some("in"))
    });
    if valid { Ok(()) } else { Err(Refusal::new(words::NO_SUCH_CONTACT, "no contact by that id that a trusted contact can be")) }
}

/// The PROVED human, acting for themselves, names `contact`: the row sits at the call's place. Naming the same
/// contact again is the next version and voids the contact's acceptance (old lines 186 to 228). The refusals come
/// in the old order, every one before a row is written: the reach first (old lines 80 to 88, 207), then the
/// caller's proof, then another person who is in (old lines 209 to 211). A reach is refused until a published read
/// binds the thread to the contact (`trust.reach_not_checked`); a naming with NO reach stands, reaching no one,
/// until that read lands (NOTES.md: old line 83 refuses a missing address).
pub fn name(act: &Act, args: NameArgs) -> Result<Answer, Refusal> {
    // CHOICE[trust-for-themselves]: "for themselves only" (need G82) is the proved actor whose act is for nobody
    // else. The contact is another person (old line 210).
    let (cx, view) = (act.cx, act.view);
    if args.reach.is_some() {
        return Err(Refusal::new(words::REACH_NOT_CHECKED, "no published read of channels binds a thread to this contact"));
    }
    let human = human(act)?;
    if cx.for_whom != cx.actor || args.contact == human.id {
        return Err(Refusal::new(words::NOT_ANOTHER_PERSON, "a trusted contact is another person, named by a person for themselves"));
    }
    a_valid_contact(view, args.contact)?;
    let key = relation_key(human.id, args.contact);
    let prior = own_row::<Relation>(cx, view, &key)?;
    // A new naming takes a NEW version (old lines 212 to 214): an acceptance of an earlier one is told apart.
    let version = match prior {
        None => 1,
        Some((_, prior)) => prior.version.checked_add(1).ok_or_else(|| Refusal::new(words::NO_NEXT_VERSION, "this relation has no next version"))?,
    };
    let relation = Relation { person: human.id, contact: args.contact, reach: args.reach, version, state: RelationState::Named, ended_by: None, changed_at: cx.at };
    put(act, human, &key, &relation)
}

/// The contact accepts the naming at the version they were shown, as an adult (old lines 233 to 260). Only the
/// contact the row names accepts, as the proved human; a relation that is not theirs reads as none.
pub fn accept(act: &Act, args: AcceptArgs) -> Result<Answer, Refusal> {
    let (cx, view) = (act.cx, act.view);
    let human = human(act)?;
    if !args.adult {
        return Err(Refusal::new(words::NOT_AN_ADULT, "a trusted contact says they are an adult"));
    }
    let key = relation_key(args.relation.person, args.relation.contact);
    let Some((_, mut relation)) = own_row::<Relation>(cx, view, &key)?.filter(|(_, r)| party_of(cx, r) == Some(Party::Contact)) else {
        return Err(Refusal::new(words::NO_SUCH_RELATION, "no one named this caller a trusted contact here"));
    };
    if relation.version != args.version || relation.state == RelationState::Ended {
        return Err(Refusal::new(words::NOT_THE_NAMING_SHOWN, "this is not the naming the contact was shown"));
    }
    relation.state = RelationState::Live;
    relation.changed_at = cx.at;
    put(act, human, &key, &relation)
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

/// Either party, as the proved human, ends the relation (old lines 262 to 293); ending again writes nothing and
/// answers the state that stands (old lines 282 to 285).
pub fn end(act: &Act, args: RelationRef) -> Result<Answer, Refusal> {
    let (cx, view) = (act.cx, act.view);
    let human = human(act)?;
    let key = relation_key(args.person, args.contact);
    let found = own_row::<Relation>(cx, view, &key)?;
    let Some((mut relation, by)) = found.and_then(|(_, r)| party_of(cx, &r).map(|by| (r, by))) else {
        return Err(Refusal::new(words::NO_SUCH_RELATION, "only the person or their contact ends a relation"));
    };
    if relation.state == RelationState::Ended {
        return Ok(done(&RelationAnswer { relation: key, version: relation.version, state: relation.state }, Batch::new()));
    }
    relation.state = RelationState::Ended;
    relation.ended_by = Some(by);
    relation.changed_at = cx.at;
    put(act, human, &key, &relation)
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
