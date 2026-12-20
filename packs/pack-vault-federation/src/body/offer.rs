//! Offers and invites: rows of the pack's own two tables. An offer is terms a caller PREPARED: it is signed by
//! nobody, sent nowhere and grants nothing (the old `crates/oneiron/src/federation/connect_proposal.rs` kept a
//! proposal the same way: data until both Owners signed). An invite is the hash of a link's token and its state.
//! Every row sits at the call's place and is keyed under it: an act reads and writes where it was judged.

use super::{
    Act, done, kept_lineage, not_of_this_vault, own_row, put_from, require_access, rows_here,
    rows_where,
};
use crate::forms::{
    Invite, InviteAnswer, InviteRef, InviteState, Offer, OfferAnswer, OfferArgs, OfferOrigin,
    OfferRef, OfferState, RedeemArgs,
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

/// The key of a row of the pack's at a place: of the place and the row's own id.
const PURPOSE_ROW_AT_PLACE: Purpose = Purpose::new("fed.row_at_place");

/// The key of the row of `kind` with the id `id` at the call's place.
fn key_here(act: &Act, kind: &Name, id: Id) -> RowKey {
    let place = postcard::to_allocvec(&act.cx.place).expect("a place is plain data");
    RowKey::by_id(
        kind.clone(),
        Id::of(PURPOSE_ROW_AT_PLACE, &[&place, &id.to_stored()]),
    )
}

/// The terms hold on their own, show something (terms that show nothing name no place, so no erase would reach
/// their row), and name no project or person of this vault as their opening or a party.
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

/// The rows the offer of `terms` is WRITTEN FROM: the row of each project its shares name. FAIL CLOSED: every
/// share, on either side (the pack is not told which party this vault is), must name exactly one project whose row
/// the act's view shows, in that project's world, and nothing finer. A share that names a room or a facet (no
/// lineage reaches those yet), a project the view does not show and a project that is not there (erased, or the
/// other vault's) are refused, so no id of a place is kept in a row that no erase reaches.
fn sources_of_terms(act: &Act, terms: &PactTerms) -> Result<Vec<RowKey>, Refusal> {
    let not_resolved = || {
        Refusal::new(
            words::PLACE_NOT_RESOLVED,
            "a share names a place that is not one project this act is shown (a room, a facet, a project that is not here or not shown); this build keeps only terms whose every place is such a project, and nothing was kept",
        )
    };
    let mut sources = BTreeSet::new();
    for share in terms.shows.iter().flatten() {
        let Axis::One(project) = share.place.project else {
            return Err(not_resolved());
        };
        let shown = read_entity(act.view, &EntityId(project))
            .filter(|(_, entity)| entity.kind == others::PROJECT);
        let Some((row, _)) = shown else {
            return Err(not_resolved());
        };
        if share.place
            != (Place {
                project: Axis::One(project),
                ..Place::whole_world(row.place.world)
            })
        {
            return Err(not_resolved());
        }
        sources.insert(RowKey::by_id(TABLE_ENTITY, project));
    }
    Ok(sources.into_iter().collect())
}

/// Writes the offer's row from `places`, the rows of the projects it goes with.
fn put_offer(act: &Act, key: RowKey, row: &Offer, places: &[RowKey]) -> Result<Batch, Refusal> {
    put_from(act, key, &kinds::OFFER, row, places)
}

/// Keeps `terms` as an open offer at the call's place, written from the projects its shares name; terms that show
/// nothing, with a place that does not resolve, with a key record, or with an opening or a party that is an id of
/// this vault, are refused before anything is read of the pack's rows.
/// Withdrawn terms are opened again. Terms that stand open are LEFT AS THEY STAND, whoever asks: the answer gives
/// the row's own origin and says that nothing changed, so a redeem never takes over an offer the Owner made, nor a
/// make a draft. The bound counts the open offers AT the call's place, the place this row is written to.
fn open(act: &Act, terms: PactTerms, origin: OfferOrigin) -> Result<Answer, Refusal> {
    terms_kept(act, &terms)?;
    let mut sources = sources_of_terms(act, &terms)?;
    // The project the offer is made AT, too: its erase takes the row that sits at its place.
    sources.extend(sources_of_place(act)?);
    sources.sort();
    sources.dedup();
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
    let batch = put_offer(act, key, &row, &sources)?;
    Ok(done(&offer_answer(&row, true), batch))
}

/// `fed.offer.make`: prepare terms. Nothing is signed and nothing leaves.
pub fn make(act: &Act, args: OfferArgs) -> Result<Answer, Refusal> {
    require_access(act)?;
    open(act, args.terms, OfferOrigin::MadeHere)
}

/// `fed.offer.withdraw`: withdraw an offer of this place; withdrawing again writes nothing. The
/// withdrawn row drops what each side shows: it keeps the offer's id, the two vaults' ids, the opening and the
/// epoch, and names no place any more (no row of this build holds a key record). It KEEPS THE LINEAGE THE ROW HAS:
/// it is written from the sources Memory names for the row as it stands, not from what the terms would resolve to
/// now; a source this act is not shown stays in the lineage by Memory's own rule (or Memory refuses the move). So
/// an erase of a project the offer showed takes the withdrawn row too, whoever withdrew it.
pub fn withdraw(act: &Act, args: OfferRef) -> Result<Answer, Refusal> {
    require_access(act)?;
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
    // An open row's terms show something (a make refuses terms that show nothing), each share a project it was
    // written from; a withdrawn row returned early above.
    let names_sources = !shows_nothing(&row.terms);
    let kept = kept_lineage(names_sources, act.core.memory().sources_of(act.view, &key))?;
    (row.state, row.changed_at, row.terms.shows) =
        (OfferState::Withdrawn, act.cx.at, Default::default());
    // A row written before this build kept no key record may hold one: it goes with the shares.
    row.terms
        .parties
        .iter_mut()
        .for_each(|party| party.key.clear());
    let batch = put_offer(act, key, &row, &kept)?;
    Ok(done(&offer_answer(&row, true), batch))
}

/// The rows a row of the pack AT the call's place is written from for that place. At ONE project (that project's
/// place in its world, nothing finer) the project's row, which the act must be shown: the project's erase takes
/// the row that sits there. At the whole of a world (the vault's own level) nothing: the row's place names no
/// project (an invite's key is a fingerprint of the place). Any other place (a room, a facet, a project the act
/// is not shown) is refused, so no offer or invite sits at a place no erase reaches.
fn sources_of_place(act: &Act) -> Result<Vec<RowKey>, Refusal> {
    let place = act.cx.place;
    if place == Place::whole_world(place.world) {
        return Ok(Vec::new());
    }
    let not_resolved = || {
        Refusal::new(
            words::PLACE_NOT_RESOLVED,
            "an offer or an invite is kept at the vault's own level or at one project this act is shown, nothing finer; nothing was kept",
        )
    };
    let Axis::One(project) = place.project else {
        return Err(not_resolved());
    };
    let shown = read_entity(act.view, &EntityId(project))
        .filter(|(row, entity)| entity.kind == others::PROJECT && row.place.world == place.world);
    if shown.is_none()
        || place
            != (Place {
                project: Axis::One(project),
                ..Place::whole_world(place.world)
            })
    {
        return Err(not_resolved());
    }
    Ok(vec![RowKey::by_id(TABLE_ENTITY, project)])
}

/// The invite's row written in `state` from `sources`, unless it stands so already.
fn set_invite(
    act: &Act,
    link: Id,
    state: InviteState,
    stands: Option<Invite>,
    sources: &[RowKey],
) -> Result<Answer, Refusal> {
    if stands.is_some_and(|row| row.state == state) {
        return Ok(done(
            &InviteAnswer {
                link,
                state,
                changed: false,
            },
            Batch::new(),
        ));
    }
    let row = Invite {
        link,
        state,
        changed_at: act.cx.at,
    };
    let batch = put_from(
        act,
        key_here(act, &kinds::INVITE, link),
        &kinds::INVITE,
        &row,
        sources,
    )?;
    Ok(done(
        &InviteAnswer {
            link,
            state,
            changed: true,
        },
        batch,
    ))
}

/// `fed.invite.make`: keep the hash of a link's token as an open invite (a revoked one opens again),
/// written from the place it is made at ([`sources_of_place`]). A link that is an id of this vault is refused.
pub fn invite(act: &Act, args: InviteRef) -> Result<Answer, Refusal> {
    require_access(act)?;
    not_of_this_vault(act, &[args.link])?;
    let sources = sources_of_place(act)?;
    let stands = own_row::<Invite>(act, &key_here(act, &kinds::INVITE, args.link))?;
    set_invite(act, args.link, InviteState::Open, stands, &sources)
}

/// `fed.invite.revoke`: revoke an invite of this place. It KEEPS THE LINEAGE THE ROW HAS: written from
/// the sources Memory names for the row as it stands, AND from the project of its place, as at the make. An
/// invite's one source is that project, named here whatever Memory answers, so no lineage is dropped; and an invite
/// an earlier build wrote at a project from nothing is not refused for ever: its revoke ties it to the project.
pub fn revoke(act: &Act, args: InviteRef) -> Result<Answer, Refusal> {
    require_access(act)?;
    let key = key_here(act, &kinds::INVITE, args.link);
    let Some(stands) = own_row::<Invite>(act, &key)? else {
        return Err(Refusal::new(
            words::NO_SUCH_INVITE,
            "no invite by that link at this place",
        ));
    };
    let mut kept = sources_of_place(act)?;
    kept.extend(
        act.core
            .memory()
            .sources_of(act.view, &key)
            .into_iter()
            .flat_map(|sources| sources.shown),
    );
    kept.sort();
    kept.dedup();
    set_invite(act, args.link, InviteState::Revoked, Some(stands), &kept)
}

/// `fed.invite.redeem`: the PREPARATION of a local draft. The caller who was handed a link prepares terms in
/// answer: an open offer whose origin names the link, UNVERIFIED. This build verifies neither where the link came
/// from nor that its invite lives in the other vault (no row of another vault arrives before the brief's need
/// G59): the only check is local, that the link is not an invite this vault holds as its own, open or revoked, AT
/// ANY PLACE the act's view gives (an invite's key holds its place, so the link is looked for among the rows, not by
/// one key). Terms that stand open already are left as they stand, and the answer says so.
pub fn redeem(act: &Act, args: RedeemArgs) -> Result<Answer, Refusal> {
    require_access(act)?;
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
