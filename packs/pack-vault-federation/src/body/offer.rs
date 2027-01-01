//! Offers prepare terms without signing or granting them. Invites store a
//! token hash only. Both are keyed by the place where the Gate judged the act.

use super::{Act, done, kept_lineage, not_of_this_vault, own_row, put_from, rows_where};
use crate::forms::{
    Invite, InviteAnswer, InviteRef, InviteState, Offer, OfferAnswer, OfferOrigin, OfferRef,
    OfferState, RedeemArgs,
};
use crate::pact_terms::{OPEN_OFFERS_MAX, TermsFault, check_terms, offer_id, shows_nothing};
use crate::{kinds, others, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::PactTerms;
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY, read_entity};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{Batch, RowKey};
use std::collections::BTreeSet;

const PURPOSE_ROW_AT_PLACE: Purpose = Purpose::new("fed.row_at_place");

fn key_here(act: &Act, kind: &Name, id: Id) -> RowKey {
    let place = postcard::to_allocvec(&act.cx.place).expect("a place is plain data");
    RowKey::by_id(
        kind.clone(),
        Id::of(PURPOSE_ROW_AT_PLACE, &[&place, &id.to_stored()]),
    )
}

fn terms_kept(act: &Act, terms: &PactTerms) -> Result<(), Refusal> {
    check_terms(terms).map_err(|fault| match fault {
        TermsFault::Malformed(why) => Refusal::new(words::TERMS_MALFORMED, why),
        TermsFault::TooLarge(why) => Refusal::new(words::TOO_LARGE, why),
        TermsFault::KeyRecord => Refusal::new(words::KEY_RECORD_NOT_KEPT, "the terms carry a party's key record, and this build keeps no key bytes before the core checks a public-key record; prepare the terms with both key records empty"),
    })?;
    if shows_nothing(terms) {
        return Err(Refusal::new(
            words::TERMS_SHOW_NOTHING,
            "the terms show nothing on either side; this build keeps only terms that show a project of this vault, and nothing was kept",
        ));
    }
    not_of_this_vault(
        act,
        &[
            terms.opening,
            terms.parties[0].vault,
            terms.parties[1].vault,
        ],
    )
}

fn offer_answer(row: &Offer, changed: bool) -> OfferAnswer {
    OfferAnswer {
        offer: row.offer,
        pact: row.terms.pact_id(),
        epoch: row.terms.epoch,
        state: row.state,
        origin: row.origin,
        changed,
    }
}

/// Only a whole, visible project in its own world has erase lineage. Rooms
/// and facets do not, even when the enclosing project exists.
fn project_source(act: &Act, place: &Place) -> Option<RowKey> {
    let Axis::One(project) = place.project else {
        return None;
    };
    let (row, entity) = read_entity(act.view, &EntityId(project))?;
    let whole_project = Place {
        project: Axis::One(project),
        ..Place::whole_world(row.place.world)
    };
    (entity.kind == others::PROJECT && *place == whole_project)
        .then(|| RowKey::by_id(TABLE_ENTITY, project))
}

/// The vault level names no source. A project enclosing an offer or invite
/// must erase the row even if that project is absent from the terms.
fn place_source(act: &Act) -> Result<Option<RowKey>, Refusal> {
    let place = act.cx.place;
    if place == Place::whole_world(place.world) {
        return Ok(None);
    }
    project_source(act, &place).map(Some).ok_or_else(|| {
        Refusal::new(
            words::PLACE_NOT_RESOLVED,
            "an offer or an invite is kept at the vault's own level or at one project this act is shown, nothing finer; nothing was kept",
        )
    })
}

/// The pack cannot tell which party is local, so every share on both sides
/// must resolve to a project in this view.
fn offer_sources(act: &Act, terms: &PactTerms) -> Result<Vec<RowKey>, Refusal> {
    let not_resolved = || {
        Refusal::new(
            words::PLACE_NOT_RESOLVED,
            "a share names a place that is not one project this act is shown (a room, a facet, a project that is not here or not shown); this build keeps only terms whose every place is such a project, and nothing was kept",
        )
    };
    let mut sources = BTreeSet::new();
    for share in terms.shows.iter().flatten() {
        sources.insert(project_source(act, &share.place).ok_or_else(not_resolved)?);
    }
    sources.extend(place_source(act)?);
    Ok(sources.into_iter().collect())
}

/// A repeat leaves the original origin intact, even across make and redeem.
pub(super) fn open(act: &Act, terms: PactTerms, origin: OfferOrigin) -> Result<Answer, Refusal> {
    terms_kept(act, &terms)?;
    let sources = offer_sources(act, &terms)?;
    let offer = offer_id(&terms);
    let key = key_here(act, &kinds::OFFER, offer);
    if let Some(stands) = own_row::<Offer>(act, &key)?.filter(|row| row.state == OfferState::Open) {
        return Ok(done(&offer_answer(&stands, false), Batch::new()));
    }
    let at_this_place: Vec<Offer> = rows_where(act, &kinds::OFFER, |place| *place == act.cx.place)?;
    if at_this_place
        .iter()
        .filter(|row| row.state == OfferState::Open)
        .count()
        >= OPEN_OFFERS_MAX
    {
        return Err(Refusal::new(
            words::TOO_MANY_OPEN_OFFERS,
            "this place holds 64 open offers, the most this build keeps at one place; withdraw one first",
        ));
    }
    let row = Offer {
        offer,
        terms,
        origin,
        state: OfferState::Open,
        changed_at: act.cx.at,
    };
    let batch = put_from(act, key, &kinds::OFFER, &row, &sources)?;
    Ok(done(&offer_answer(&row, true), batch))
}

/// Withdrawal forgets shares but must preserve their original erase lineage,
/// including projects the caller can no longer see.
pub(super) fn withdraw(act: &Act, args: OfferRef) -> Result<Answer, Refusal> {
    let key = key_here(act, &kinds::OFFER, args.offer);
    let Some(mut row) = own_row::<Offer>(act, &key)? else {
        return Err(Refusal::new(
            words::NO_SUCH_OFFER,
            "no offer by that id at this place",
        ));
    };
    if row.state == OfferState::Withdrawn {
        return Ok(done(&offer_answer(&row, false), Batch::new()));
    }
    let names_sources = !shows_nothing(&row.terms);
    let kept = kept_lineage(names_sources, act.core.memory().sources_of(act.view, &key))?;
    (row.state, row.changed_at, row.terms.shows) =
        (OfferState::Withdrawn, act.cx.at, Default::default());
    // Older rows can still carry key records.
    row.terms
        .parties
        .iter_mut()
        .for_each(|party| party.key.clear());
    let batch = put_from(act, key, &kinds::OFFER, &row, &kept)?;
    Ok(done(&offer_answer(&row, true), batch))
}

pub(super) fn invite(
    act: &Act,
    InviteRef { link }: InviteRef,
    state: InviteState,
) -> Result<Answer, Refusal> {
    let key = key_here(act, &kinds::INVITE, link);
    let (standing, sources) = match state {
        InviteState::Open => {
            not_of_this_vault(act, &[link])?;
            let sources: Vec<_> = place_source(act)?.into_iter().collect();
            (own_row::<Invite>(act, &key)?, sources)
        }
        InviteState::Revoked => {
            let standing = own_row::<Invite>(act, &key)?.ok_or_else(|| {
                Refusal::new(
                    words::NO_SUCH_INVITE,
                    "no invite by that link at this place",
                )
            })?;
            // A legacy invite may predate lineage. Its place still has to erase it.
            let mut sources: Vec<_> = place_source(act)?.into_iter().collect();
            if let Some(previous) = act.core.memory().sources_of(act.view, &key) {
                sources.extend(previous.shown);
                sources.sort();
                sources.dedup();
            }
            (Some(standing), sources)
        }
    };
    let changed = standing.is_none_or(|row| row.state != state);
    let batch = if changed {
        let row = Invite {
            link,
            state,
            changed_at: act.cx.at,
        };
        put_from(act, key, &kinds::INVITE, &row, &sources)?
    } else {
        Batch::new()
    };
    Ok(done(
        &InviteAnswer {
            link,
            state,
            changed,
        },
        batch,
    ))
}

/// A redemption prepares an unverified draft. A link this vault made,
/// including a revoked invite at another visible place, cannot be redeemed here.
pub(super) fn redeem(act: &Act, args: RedeemArgs) -> Result<Answer, Refusal> {
    not_of_this_vault(act, &[args.link])?;
    if rows_where::<Invite>(act, &kinds::INVITE, |_| true)?
        .iter()
        .any(|invite| invite.link == args.link)
    {
        return Err(Refusal::new(
            words::INVITE_NOT_REDEEMABLE,
            "this link is an invite this vault made; the other vault redeems it",
        ));
    }
    // NAMES[grant-slate]: slate.draft accepts modes for an actor, not pact terms.
    open(act, args.terms, OfferOrigin::UnverifiedLink(args.link))
}
