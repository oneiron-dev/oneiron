//! The rows of the pack as the body reads and writes them: an entity with its stored fields, the believed
//! claims about a person, a claim stated, a ladder, a person's address. Every read is through the act's view;
//! every write is a move of Memory's.

use super::{Call, refuse};
use crate::declaration::leans;
use crate::ladder::Ladder;
use crate::{ORIGIN, kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{ApprovalState, BeliefState, ClaimBody, ClaimId, EntityBody, EntityId, Filter, NewClaim, NewEntity, RecordBody, RecordId, Stake, TABLE_CLAIM, TABLE_ENTITY, claim_key, claim_of_key, read_entity, record_key};
use core_pack_api::rows::scope::{Place, Window};
use core_pack_api::rows::store::{Batch, Row, RowKey, Want};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The entity field that holds the pack's stored form, as JSON text.
const FIELD: &str = "crm";
/// The record field that holds a ladder, as JSON text.
pub(crate) const LADDER_FIELD: &str = "ladder";

/// An origin made from ids alone (never from content).
pub(crate) fn origin(parts: &[&[u8]]) -> Vec<u8> {
    Id::of(ORIGIN, parts).to_stored().to_vec()
}

pub(crate) fn entity_key(id: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, id)
}

/// The id Memory gives an entity of `kind` made from `origin`.
pub(crate) fn entity_id(kind: &Name, origin: &[u8]) -> Id {
    EntityId::of(&[kind.as_str().as_bytes(), origin]).0
}

/// An entity of `kind` that the act's view gives: its row, its label and its stored fields.
pub(crate) fn entity<T: DeserializeOwned>(call: &Call, kind: &Name, id: Id) -> Option<(Row, String, T)> {
    let (row, body) = read_entity(call.view, &EntityId(id))?;
    let stored = serde_json::from_str(body.fields.get(FIELD).filter(|_| &body.kind == kind)?).ok()?;
    Some((row, body.label, stored))
}

/// Puts an entity of `kind` (again, at the same origin: in place) with its stored fields.
#[allow(clippy::too_many_arguments)]
pub(crate) fn put_entity<T: Serialize>(call: &Call, kind: &Name, origin: Vec<u8>, place: Place, label: &str, stored: &T, document: Option<String>, written_from: Vec<RowKey>) -> Result<(Id, Batch), Refusal> {
    let fields = [(FIELD.to_owned(), serde_json::to_string(stored).expect("plain data"))].into_iter().collect();
    let new = NewEntity { origin, place, label: label.to_owned(), fields, level: core_pack_api::rows::scope::level::PRIVATE, document, source: call.source(), written_from };
    let (EntityId(id), batch) = call.core.memory().put_entity(call.view, call.kind(kind), &call.writer(), new)?;
    Ok((id, batch))
}

/// The person a claim is about, as the act's view gives the entity: a contact of the core's own kind (the old
/// "campaign membership requires a PERSON"). A person not shown, and an entity of another kind, are not there.
pub(crate) fn person(call: &Call, person: EntityId) -> Result<(Row, EntityBody), Refusal> {
    read_entity(call.view, &person).filter(|(_, body)| body.kind == leans::CONTACT).ok_or_else(|| refuse(words::NO_SUCH_ROW, "no person with that id is shown here"))
}

/// One believed claim of the pack about a person.
pub(crate) struct Head<T> {
    pub id: ClaimId,
    pub key: RowKey,
    pub place: Place,
    pub subject: EntityId,
    /// Who stated it, as Memory proved it.
    pub writer: Id,
    /// False for a claim that waits for a person's approval: it is read and not built on.
    pub approved: bool,
    pub value: T,
}

fn head_of<T: DeserializeOwned>(key: RowKey, row: &Row) -> Option<Head<T>> {
    let claim: ClaimBody = row.read()?;
    if claim.belief != BeliefState::Believed || claim.approval == ApprovalState::Rejected {
        return None;
    }
    let (subject, id) = claim_of_key(&key)?;
    Some(Head { id, key, place: row.place, subject, writer: claim.writer.id, approved: claim.approval == ApprovalState::Approved, value: serde_json::from_str(&claim.value).ok()? })
}

/// The believed claims of `kind` about `person` that the act's view gives (a claim's key starts with its subject).
pub(crate) fn claims<T: DeserializeOwned>(call: &Call, kind: &Name, person: EntityId) -> Vec<Head<T>> {
    let filter = Filter { kinds: vec![kind.clone()], ..Filter::default() };
    let seen = call.core.memory().read_rows_after(call.view, &TABLE_CLAIM, &filter, &person.0.to_stored(), None, 0);
    seen.into_iter().filter_map(|seen| head_of(seen.key, &seen.row)).filter(|head| head.subject == person).collect()
}

/// Every believed claim of `kind` that the act's view gives, about anyone, in key order (by person).
pub(crate) fn all_claims<T: DeserializeOwned>(call: &Call, kind: &Name) -> Vec<Head<T>> {
    let filter = Filter { kinds: vec![kind.clone()], ..Filter::default() };
    call.core.memory().read_rows(call.view, &TABLE_CLAIM, &filter, 0).into_iter().filter_map(|seen| head_of(seen.key, &seen.row)).collect()
}

/// States one claim of `kind` about `person` by Memory's own move. Answers its id, the move's batch whole, and
/// whether it is approved at birth (Memory decides: what an agent states waits for a person).
#[allow(clippy::too_many_arguments)]
pub(crate) fn state<T: Serialize>(call: &Call, kind: &Name, person: EntityId, place: Place, level: u8, value: &T, written_from: Vec<RowKey>, origin: Vec<u8>) -> Result<(ClaimId, Batch, bool), Refusal> {
    let new = NewClaim { subject: person, predicate: kind.clone(), value: serde_json::to_string(value).expect("plain data"), holds: Window::ALWAYS, place, source: call.source(), stake: Stake::Ordinary, level, written_from, origin };
    let (id, batch) = call.core.memory().state_claim(call.view, call.kind(kind), &call.writer(), new)?;
    let key = claim_key(person, id);
    let drafted = batch.wants.iter().find_map(|want| match want {
        Want::Put(draft) if draft.key == key => postcard::from_bytes::<ClaimBody>(&draft.body).ok(),
        _ => None,
    });
    Ok((id, batch, drafted.is_none_or(|claim| claim.approval != ApprovalState::Proposed)))
}

/// Withdraws every head handed in, by Memory's own move: each is closed and kept as history.
pub(crate) fn withdraw<T>(call: &Call, heads: &[Head<T>]) -> Result<Batch, Refusal> {
    let mut batch = Batch::new();
    for head in heads {
        batch = batch.and(call.core.memory().withdraw_claim(call.view, &call.writer(), &head.key)?);
    }
    Ok(batch)
}

/// The ladder at `id`, as the act's view gives its record.
pub(crate) fn ladder(call: &Call, id: Id) -> Result<Ladder, Refusal> {
    let gone = || refuse(words::NO_SUCH_ROW, "no ladder with that id is shown here");
    let row = call.core.memory().read_row(call.view, &record_key(RecordId(id))).filter(|row| row.kind == kinds::LADDER).ok_or_else(gone)?;
    let record: RecordBody = row.read().ok_or_else(gone)?;
    serde_json::from_str(record.fields.get(LADDER_FIELD).ok_or_else(gone)?).map_err(|_| gone())
}

/// Every claim about `person` that the act's view gives and the vault believes now, of any kind, with its key.
pub(crate) fn believed_about(call: &Call, person: EntityId) -> Vec<(RowKey, ClaimBody)> {
    let seen = call.core.memory().read_rows_after(call.view, &TABLE_CLAIM, &Filter::default(), &person.0.to_stored(), None, 0);
    seen.into_iter().filter_map(|seen| Some((seen.key, seen.row.read::<ClaimBody>()?))).filter(|(_, claim)| claim.subject == person && claim.belief == BeliefState::Believed && claim.believed_at(call.cx.at)).collect()
}

/// The address that reaches a person: the value of the core's believed address claim about the contact (the
/// first in key order where several stand), with that claim's key.
// CHOICE[CRM-ADDR]: a member's address is the core's own address claim of the contact; the pack keeps no copy.
pub(crate) fn address_of(believed: &[(RowKey, ClaimBody)]) -> Option<(RowKey, String)> {
    believed.iter().find(|(_, claim)| claim.predicate == leans::CONTACT_ADDRESS).map(|(key, claim)| (key.clone(), claim.value.clone()))
}
