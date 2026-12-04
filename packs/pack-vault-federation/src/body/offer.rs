//! Offers and invites: rows of the pack's own two tables. An offer is terms an Owner PREPARED: it is signed by
//! nobody, sent nowhere and grants nothing (the old `crates/oneiron/src/federation/connect_proposal.rs` kept a
//! proposal the same way: data until both Owners signed). An invite is the hash of a link's token and its state.
//! Every row sits at the call's place and is keyed under it: an act reads and writes where it was judged.

use super::{Act, done, own_row, owner_decided, owner_started, unreadable};
use crate::forms::{Invite, InviteAnswer, InviteRef, InviteState, Offer, OfferAnswer, OfferArgs, OfferOrigin, OfferRef, OfferState, RedeemArgs};
use crate::pact_terms::{TermsFault, check_terms};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::PactTerms;
use core_pack_api::rows::store::{Batch, Draft, RowKey};
use core_pack_api::Answer;
use serde::Serialize;

/// An offer's id: a fingerprint of the bytes both Owners would sign. The same terms are the same offer.
const PURPOSE_OFFER: Purpose = Purpose::new("fed.offer");
/// The key of a row of the pack's at a place: of the place and the row's own id.
const PURPOSE_ROW_AT_PLACE: Purpose = Purpose::new("fed.row_at_place");

/// The id of the offer of `terms`.
pub fn offer_id(terms: &PactTerms) -> Id {
    Id::of(PURPOSE_OFFER, &[&terms.signed_bytes()])
}

/// The key of the row of `kind` with the id `id` at the call's place.
fn key_here(act: &Act, kind: &Name, id: Id) -> RowKey {
    let place = postcard::to_allocvec(&act.cx.place).expect("a place is plain data");
    RowKey::by_id(kind.clone(), Id::of(PURPOSE_ROW_AT_PLACE, &[&place, &id.to_stored()]))
}

fn put<T: Serialize>(act: &Act, key: RowKey, kind: &Name, row: &T) -> Result<Batch, Refusal> {
    let draft = Draft::in_form(key, kind.clone(), act.cx.place, row).map_err(|_| unreadable("a row of the fed pack"))?;
    Ok(Batch::new().put(draft))
}

fn terms_kept(terms: &PactTerms) -> Result<(), Refusal> {
    check_terms(terms).map_err(|fault| match fault {
        TermsFault::Malformed(why) => Refusal::new(words::TERMS_MALFORMED, why),
        TermsFault::TooLarge(why) => Refusal::new(words::TOO_LARGE, why),
    })
}

fn offer_answer(offer: Id, row: &Offer) -> OfferAnswer {
    OfferAnswer { offer, pact: row.terms.pact_id(), epoch: row.terms.epoch, state: row.state }
}

/// Keeps `terms` as an open offer at the call's place. Offering the same terms again writes nothing when they
/// stand open; withdrawn terms are opened again.
fn open(act: &Act, by: Id, terms: PactTerms, origin: OfferOrigin) -> Result<Answer, Refusal> {
    terms_kept(&terms)?;
    let offer = offer_id(&terms);
    let key = key_here(act, &kinds::OFFER, offer);
    if let Some(stands) = own_row::<Offer>(act, &key)?.filter(|row| row.state == OfferState::Open && row.origin == origin) {
        return Ok(done(&offer_answer(offer, &stands), Batch::new()));
    }
    let row = Offer { terms, origin, state: OfferState::Open, by, changed_at: act.cx.at };
    let batch = put(act, key, &kinds::OFFER, &row)?;
    Ok(done(&offer_answer(offer, &row), batch))
}

/// `fed.offer.make`: an act an Owner started prepares terms. Nothing is signed and nothing leaves.
pub fn make(act: &Act, args: OfferArgs) -> Result<Answer, Refusal> {
    let by = owner_started(act)?;
    open(act, by, args.terms, OfferOrigin::MadeHere)
}

/// `fed.offer.withdraw`: the Owner withdraws an offer of this place; withdrawing again writes nothing.
pub fn withdraw(act: &Act, args: OfferRef) -> Result<Answer, Refusal> {
    let by = owner_decided(act)?;
    let key = key_here(act, &kinds::OFFER, args.offer);
    let Some(mut row) = own_row::<Offer>(act, &key)? else {
        return Err(Refusal::new(words::NO_SUCH_OFFER, "no offer by that id at this place"));
    };
    if row.state == OfferState::Withdrawn {
        return Ok(done(&offer_answer(args.offer, &row), Batch::new()));
    }
    (row.state, row.by, row.changed_at) = (OfferState::Withdrawn, by, act.cx.at);
    let batch = put(act, key, &kinds::OFFER, &row)?;
    Ok(done(&offer_answer(args.offer, &row), batch))
}

/// The invite's row written in `state`, unless it stands so already.
fn set_invite(act: &Act, by: Id, link: Id, state: InviteState, stands: Option<Invite>) -> Result<Answer, Refusal> {
    let answer = InviteAnswer { link, state };
    if stands.is_some_and(|row| row.state == state) {
        return Ok(done(&answer, Batch::new()));
    }
    let row = Invite { link, invited_by: by, state, changed_at: act.cx.at };
    Ok(done(&answer, put(act, key_here(act, &kinds::INVITE, link), &kinds::INVITE, &row)?))
}

/// `fed.invite.make`: the Owner keeps the hash of a link's token as an open invite (a revoked one opens again).
pub fn invite(act: &Act, args: InviteRef) -> Result<Answer, Refusal> {
    let by = owner_decided(act)?;
    let stands = own_row::<Invite>(act, &key_here(act, &kinds::INVITE, args.link))?;
    set_invite(act, by, args.link, InviteState::Open, stands)
}

/// `fed.invite.revoke`: the Owner revokes an invite of this place.
pub fn revoke(act: &Act, args: InviteRef) -> Result<Answer, Refusal> {
    let by = owner_decided(act)?;
    let Some(stands) = own_row::<Invite>(act, &key_here(act, &kinds::INVITE, args.link))? else {
        return Err(Refusal::new(words::NO_SUCH_INVITE, "no invite by that link at this place"));
    };
    set_invite(act, by, args.link, InviteState::Revoked, Some(stands))
}

/// `fed.invite.redeem`: the Owner who was handed another vault's link prepares terms in answer: an open offer
/// whose origin names the invite. A link this vault holds as its own invite, open or revoked, is not redeemed
/// here: an invite is for the other vault.
pub fn redeem(act: &Act, args: RedeemArgs) -> Result<Answer, Refusal> {
    let by = owner_decided(act)?;
    if own_row::<Invite>(act, &key_here(act, &kinds::INVITE, args.link))?.is_some() {
        return Err(Refusal::new(words::INVITE_NOT_REDEEMABLE, "this link is an invite this vault made; the other vault redeems it"));
    }
    open(act, by, args.terms, OfferOrigin::Invite(args.link))
}

/// The rows of `kind` inside the call's place, read in their form.
fn rows_here<T: serde::de::DeserializeOwned + Serialize>(act: &Act, kind: &Name) -> Result<Vec<T>, Refusal> {
    let inside = act.view.scan(kind, &[]).into_iter().filter(|(_, row)| row.place.is_inside(&act.cx.place));
    inside.map(|(_, row)| row.read_in_form::<T>().map_err(|_| unreadable("a stored row of the fed pack"))).collect()
}

/// The offers inside the call's place, each with its id.
pub fn offers(act: &Act) -> Result<Vec<(Id, Offer)>, Refusal> {
    Ok(rows_here::<Offer>(act, &kinds::OFFER)?.into_iter().map(|row| (offer_id(&row.terms), row)).collect())
}

/// The invites inside the call's place.
pub fn invites(act: &Act) -> Result<Vec<Invite>, Refusal> {
    rows_here(act, &kinds::INVITE)
}
