//! Offers and invites: rows of the pack's own two tables. An offer is terms an Owner PREPARED: it is signed by
//! nobody, sent nowhere and grants nothing (the old `crates/oneiron/src/federation/connect_proposal.rs` kept a
//! proposal the same way: data until both Owners signed). An invite is the hash of a link's token and its state.
//! Every row sits at the call's place and is keyed under it: an act reads and writes where it was judged.

use super::{Act, done, own_row, owner_decided, put_from, rows_here};
use crate::forms::{Invite, InviteAnswer, InviteRef, InviteState, Offer, OfferAnswer, OfferArgs, OfferOrigin, OfferRef, OfferState, RedeemArgs};
use crate::pact_terms::{OPEN_OFFERS_MAX, TermsFault, check_terms, offer_id};
use crate::{kinds, others, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::PactTerms;
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY, read_entity};
use core_pack_api::rows::scope::Axis;
use core_pack_api::rows::store::{Batch, RowKey};
use core_pack_api::Answer;
use std::collections::BTreeSet;

/// The key of a row of the pack's at a place: of the place and the row's own id.
const PURPOSE_ROW_AT_PLACE: Purpose = Purpose::new("fed.row_at_place");

/// The key of the row of `kind` with the id `id` at the call's place.
fn key_here(act: &Act, kind: &Name, id: Id) -> RowKey {
    let place = postcard::to_allocvec(&act.cx.place).expect("a place is plain data");
    RowKey::by_id(kind.clone(), Id::of(PURPOSE_ROW_AT_PLACE, &[&place, &id.to_stored()]))
}

fn terms_kept(terms: &PactTerms) -> Result<(), Refusal> {
    check_terms(terms).map_err(|fault| match fault {
        TermsFault::Malformed(why) => Refusal::new(words::TERMS_MALFORMED, why),
        TermsFault::TooLarge(why) => Refusal::new(words::TOO_LARGE, why),
    })
}

fn offer_answer(row: &Offer, changed: bool) -> OfferAnswer {
    OfferAnswer { offer: row.offer, pact: row.terms.pact_id(), epoch: row.terms.epoch, state: row.state, origin: row.origin, changed }
}

/// The rows of the projects of THIS vault that the shares of `terms` name, on either side (the pack is not told
/// which party this vault is: a project the act is shown here is a local place, any other id is the other
/// vault's). An offer is written from them, so an erase of one takes the offer's row.
fn local_places(act: &Act, terms: &PactTerms) -> Vec<RowKey> {
    let named: BTreeSet<Id> = terms.shows.iter().flatten().filter_map(|share| if let Axis::One(project) = share.place.project { Some(project) } else { None }).collect();
    let stands = |project: &Id| read_entity(act.view, &EntityId(*project)).is_some_and(|(_, entity)| entity.kind == others::PROJECT);
    named.into_iter().filter(stands).map(|project| RowKey::by_id(TABLE_ENTITY, project)).collect()
}

/// Writes the offer's row from `places`, the local places its terms name.
fn put_offer(act: &Act, key: RowKey, row: &Offer, places: &[RowKey]) -> Result<Batch, Refusal> {
    put_from(act, key, &kinds::OFFER, row, places)
}

/// Keeps `terms` as an open offer at the call's place. Withdrawn terms are opened again. Terms that stand open
/// are LEFT AS THEY STAND, whoever asks: the answer gives the row's own origin and says that nothing changed, so
/// a redeem never takes over an offer the Owner made (its undo would withdraw his terms), nor a make a draft.
fn open(act: &Act, terms: PactTerms, origin: OfferOrigin) -> Result<Answer, Refusal> {
    terms_kept(&terms)?;
    let offer = offer_id(&terms);
    let key = key_here(act, &kinds::OFFER, offer);
    if let Some(stands) = own_row::<Offer>(act, &key)?.filter(|row| row.state == OfferState::Open) {
        return Ok(done(&offer_answer(&stands, false), Batch::new()));
    }
    if offers(act)?.iter().filter(|row| row.state == OfferState::Open).count() >= OPEN_OFFERS_MAX {
        return Err(Refusal::new(words::TOO_MANY_OPEN_OFFERS, "this place holds 64 open offers, the most this build keeps at one place; withdraw one first"));
    }
    let row = Offer { offer, terms, origin, state: OfferState::Open, changed_at: act.cx.at };
    let batch = put_offer(act, key, &row, &local_places(act, &row.terms))?;
    Ok(done(&offer_answer(&row, true), batch))
}

/// `fed.offer.make`: the Owner prepares terms. Nothing is signed and nothing leaves.
pub fn make(act: &Act, args: OfferArgs) -> Result<Answer, Refusal> {
    owner_decided(act)?;
    open(act, args.terms, OfferOrigin::MadeHere)
}

/// `fed.offer.withdraw`: the Owner withdraws an offer of this place; withdrawing again writes nothing. The
/// withdrawn row drops what each side shows and both key records: it keeps the offer's id, the two vaults' ids,
/// the opening and the epoch, and names no place and holds no bytes of a caller's choosing any more. It is written
/// from the same local places as the open row was (read before the shares go): the core's lineage beside it stays,
/// so an erase of such a place takes the withdrawn row too (a body drops no row of lineage; the Gate refuses it).
pub fn withdraw(act: &Act, args: OfferRef) -> Result<Answer, Refusal> {
    owner_decided(act)?;
    let key = key_here(act, &kinds::OFFER, args.offer);
    let Some(mut row) = own_row::<Offer>(act, &key)? else {
        return Err(Refusal::new(words::NO_SUCH_OFFER, "no offer by that id at this place"));
    };
    if row.state == OfferState::Withdrawn {
        return Ok(done(&offer_answer(&row, false), Batch::new()));
    }
    let places = local_places(act, &row.terms);
    (row.state, row.changed_at, row.terms.shows) = (OfferState::Withdrawn, act.cx.at, Default::default());
    // A key record is bytes a caller chose (the pack cannot tell a key from any other bytes): it goes too.
    row.terms.parties.iter_mut().for_each(|party| party.key.clear());
    let batch = put_offer(act, key, &row, &places)?;
    Ok(done(&offer_answer(&row, true), batch))
}

/// The invite's row written in `state`, unless it stands so already.
fn set_invite(act: &Act, link: Id, state: InviteState, stands: Option<Invite>) -> Result<Answer, Refusal> {
    if stands.is_some_and(|row| row.state == state) {
        return Ok(done(&InviteAnswer { link, state, changed: false }, Batch::new()));
    }
    let row = Invite { link, state, changed_at: act.cx.at };
    let batch = put_from(act, key_here(act, &kinds::INVITE, link), &kinds::INVITE, &row, &[])?;
    Ok(done(&InviteAnswer { link, state, changed: true }, batch))
}

/// `fed.invite.make`: the Owner keeps the hash of a link's token as an open invite (a revoked one opens again).
pub fn invite(act: &Act, args: InviteRef) -> Result<Answer, Refusal> {
    owner_decided(act)?;
    let stands = own_row::<Invite>(act, &key_here(act, &kinds::INVITE, args.link))?;
    set_invite(act, args.link, InviteState::Open, stands)
}

/// `fed.invite.revoke`: the Owner revokes an invite of this place.
pub fn revoke(act: &Act, args: InviteRef) -> Result<Answer, Refusal> {
    owner_decided(act)?;
    let Some(stands) = own_row::<Invite>(act, &key_here(act, &kinds::INVITE, args.link))? else {
        return Err(Refusal::new(words::NO_SUCH_INVITE, "no invite by that link at this place"));
    };
    set_invite(act, args.link, InviteState::Revoked, Some(stands))
}

/// `fed.invite.redeem`: the PREPARATION of a local draft. The Owner who was handed a link prepares terms in
/// answer: an open offer whose origin names the link, UNVERIFIED. This build verifies neither where the link came
/// from nor that its invite lives in the other vault (no row of another vault arrives before the brief's need
/// G59): the only check is local, that the link is not an invite this vault holds as its own, open or revoked.
/// Terms that stand open already are left as they stand, and the answer says so.
pub fn redeem(act: &Act, args: RedeemArgs) -> Result<Answer, Refusal> {
    owner_decided(act)?;
    if own_row::<Invite>(act, &key_here(act, &kinds::INVITE, args.link))?.is_some() {
        return Err(Refusal::new(words::INVITE_NOT_REDEEMABLE, "this link is an invite this vault made; the other vault redeems it"));
    }
    // NAMES[grant-slate]: the pack brief has a redeem also call `slate.draft`. That verb drafts ANOTHER thing: a
    // slate of modes for one actor's tools and powers (`DraftArgs { description: Description }`: a tool server, an
    // agent or a pack with its things), not the terms of a pact between two vaults. There is no second draft of
    // the same thing here, and nothing of a pact's terms fits its form: the call is not made (NOTES.md).
    open(act, args.terms, OfferOrigin::UnverifiedLink(args.link))
}

/// The offers inside the call's place.
pub fn offers(act: &Act) -> Result<Vec<Offer>, Refusal> {
    rows_here(act, &kinds::OFFER)
}

/// The invites inside the call's place.
pub fn invites(act: &Act) -> Result<Vec<Invite>, Refusal> {
    rows_here(act, &kinds::INVITE)
}
