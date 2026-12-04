//! The link between one person in both vaults (old `crates/oneiron/src/federation/coreference.rs`): a Claim of
//! Memory's about the person HERE, written from that person's own row, so an erase of the person takes it. It
//! says only that the two are one: it pools no claims, carries no weight, and is shared with no vault in this
//! build. Memory's own rule says whether a stated link is believed at once or waits for a person's yes.

use super::{Act, done, owner_decided, unreadable};
use crate::forms::{LinkAnswer, LinkArgs, LinkSeen, LinkStateSeen};
use crate::{PREDICATE_SAME_PERSON, kinds, others, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{ApprovalState, BeliefState, ClaimBody, ClaimId, EntityId, Filter, NewClaim, Source, Stake, TABLE_CLAIM, TABLE_ENTITY, WriteContext, claim_key, read_entity};
use core_pack_api::rows::scope::{Window, level};
use core_pack_api::rows::store::{Batch, KindDecl, Row, RowKey, Want};
use core_pack_api::Answer;

/// The other vault's person as a claim's value holds them: two ids in hex. Ids, no word.
fn other(args: &LinkArgs) -> String {
    format!("{}/{}", args.vault.to_hex(), args.there.to_hex())
}

fn kind<'a>(act: &'a Act) -> &'a KindDecl {
    act.d.kinds.iter().find(|kind| kind.name == kinds::PERSON_LINK).expect("a kind of the pack")
}

fn write_context(act: &Act) -> Result<WriteContext, Refusal> {
    let writer = act.core.memory().writer().ok_or_else(|| Refusal::new(words::OWNER_ONLY, "a link is written by the Owner, and this act has no proved writer"))?;
    Ok(WriteContext { writer, at: act.cx.at })
}

fn state_of(claim: &ClaimBody) -> LinkStateSeen {
    match (claim.belief, claim.approval) {
        (BeliefState::Believed, ApprovalState::Approved | ApprovalState::Written) => LinkStateSeen::Confirmed,
        (BeliefState::Believed, ApprovalState::Proposed) => LinkStateSeen::Proposed,
        _ => LinkStateSeen::Removed,
    }
}

fn read_link(row: &Row) -> Result<ClaimBody, Refusal> {
    row.read::<ClaimBody>().ok_or_else(|| unreadable("a stored link"))
}

/// The link of `args` that stands (proposed or confirmed) among the claims about the person here that the act's
/// view gives inside the call's place: its key and its claim.
fn standing(act: &Act, args: &LinkArgs) -> Result<Option<(RowKey, ClaimBody)>, Refusal> {
    let value = other(args);
    for (key, row) in act.view.scan(&TABLE_CLAIM, &args.here.to_stored()) {
        if row.kind != kinds::PERSON_LINK || !row.place.is_inside(&act.cx.place) {
            continue;
        }
        let claim = read_link(&row)?;
        if claim.predicate == PREDICATE_SAME_PERSON && claim.value == value && state_of(&claim) != LinkStateSeen::Removed {
            return Ok(Some((RowKey::new(TABLE_CLAIM, key), claim)));
        }
    }
    Ok(None)
}

/// The id of the claim at `key` (a claim's key is its subject's id, then its own).
fn claim_of(key: &RowKey) -> Result<ClaimId, Refusal> {
    key.key.get(33..).and_then(Id::from_stored).map(ClaimId).ok_or_else(|| unreadable("a stored link's key"))
}

/// `fed.link.put`: the Owner states that a person of this vault, whose row he is shown and who is in, and a
/// person of another vault are one. Stating a link that stands writes nothing.
pub fn put(act: &Act, args: LinkArgs) -> Result<Answer, Refusal> {
    owner_decided(act)?;
    let person = read_entity(act.view, &EntityId(args.here)).filter(|(row, entity)| {
        row.place.is_inside(&act.cx.place) && entity.kind == others::PERSON && entity.fields.get(others::PERSON_STANDING).map(String::as_str) == Some("in")
    });
    if person.is_none() {
        return Err(Refusal::new(words::NO_SUCH_PERSON, "no person by that id who is in the vault at this place"));
    }
    if let Some((key, claim)) = standing(act, &args)? {
        return Ok(done(&LinkAnswer { link: claim_of(&key)?.0, state: state_of(&claim) }, Batch::new()));
    }
    let new = NewClaim {
        subject: EntityId(args.here),
        predicate: PREDICATE_SAME_PERSON,
        value: other(&args),
        holds: Window::ALWAYS,
        place: act.cx.place,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        // The strictest band of the place: a link tells that the Owner knows this person in another vault.
        level: level::RESTRICTED,
        written_from: vec![RowKey::by_id(TABLE_ENTITY, args.here)],
        // One link for each act that states one: a link stated again after its removal is a new claim.
        origin: act.cx.act.to_stored().to_vec(),
    };
    let (claim, batch) = act.core.memory().state_claim(act.view, kind(act), &write_context(act)?, new)?;
    let key = claim_key(EntityId(args.here), claim);
    let drafted = batch.wants.iter().find_map(|want| match want {
        Want::Put(draft) if draft.key == key => postcard::from_bytes::<ClaimBody>(&draft.body).ok(),
        _ => None,
    });
    let state = drafted.as_ref().map(state_of).ok_or_else(|| unreadable("the link Memory drafted"))?;
    Ok(done(&LinkAnswer { link: claim.0, state }, batch))
}

/// `fed.link.confirm`: the Owner's yes to a link that waits for one (Memory's accept). A confirmed link stands.
pub fn confirm(act: &Act, args: LinkArgs) -> Result<Answer, Refusal> {
    owner_decided(act)?;
    let Some((key, claim)) = standing(act, &args)? else { return Err(no_such_link()) };
    let id = claim_of(&key)?;
    let batch = match state_of(&claim) {
        LinkStateSeen::Proposed => act.core.memory().accept_claim(act.view, kind(act), &write_context(act)?, EntityId(args.here), id)?,
        _ => Batch::new(),
    };
    Ok(done(&LinkAnswer { link: id.0, state: LinkStateSeen::Confirmed }, batch))
}

/// `fed.link.remove`: the Owner withdraws the link. Memory closes the claim and keeps it as history; an erase of
/// the person takes it.
pub fn remove(act: &Act, args: LinkArgs) -> Result<Answer, Refusal> {
    owner_decided(act)?;
    let Some((key, _)) = standing(act, &args)? else { return Err(no_such_link()) };
    let batch = act.core.memory().withdraw_claim(act.view, &write_context(act)?, &key)?;
    Ok(done(&LinkAnswer { link: claim_of(&key)?.0, state: LinkStateSeen::Removed }, batch))
}

fn no_such_link() -> Refusal {
    Refusal::new(words::NO_SUCH_LINK, "no link of that person to that person of the other vault stands here")
}

/// The links inside the call's place that the act's view gives, removed ones too (they are history).
pub fn links(act: &Act) -> Result<Vec<LinkSeen>, Refusal> {
    let filter = Filter { kinds: vec![kinds::PERSON_LINK], inside: Some(act.cx.place), written: Window::ALWAYS };
    let seen = act.core.memory().read_rows(act.view, &TABLE_CLAIM, &filter, usize::MAX);
    seen.into_iter().map(|seen| {
        let claim = read_link(&seen.row)?;
        Ok(LinkSeen { link: claim_of(&seen.key)?.0, here: claim.subject.0, other: claim.value.clone(), state: state_of(&claim) })
    }).collect()
}
