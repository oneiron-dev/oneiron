//! The body: [`offer`] for offers and invites (rows of the pack's own tables), [`link`] for the link between one
//! person in both vaults (a table of the pack's own, written from the person's row), and the read. Helpers every entry shares sit here once.

mod link;
mod offer;

use crate::delivery_ledger::parse_guest_entity;
use crate::forms::{
    AcceptArgs, EndArgs, GuestActorSeen, InviteRef, LinkArgs, OfferArgs, OfferRef, ReadAnswer,
    RedeemArgs,
};
use crate::pact_terms::{carries_key_record, shows_nothing};
use crate::{verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::GrantBasis;
use core_pack_api::rows::memory::{EntityBody, EntityId, SourcesOf, TABLE_ENTITY, WriteContext};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    Pin, read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct FedBody {
    declaration: Declaration,
}

impl FedBody {
    pub fn new() -> FedBody {
        FedBody {
            declaration: crate::declaration(),
        }
    }
}

impl Default for FedBody {
    fn default() -> FedBody {
        FedBody::new()
    }
}

/// What an entry needs: the declaration (its kinds), the act, its view and the core's calls.
pub(crate) struct Act<'a> {
    pub d: &'a Declaration,
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
}

impl CompiledBody for FedBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        if pick.called_by_a_body() {
            return Err(owner_only());
        }
        let Some(verb) = self.declaration.verbs.iter().find(|v| &v.name == name) else {
            return Err(Refusal::new(words::UNREADABLE, "unknown federation verb"));
        };
        let _ = read_input(verb, &cx.place, input)?;
        if *name == verbs::READ && !self.reads_input(name, input) {
            return Err(unreadable("federation arguments"));
        }
        Ok(core_pack_api::PowerRequirement::act_power())
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let d = &self.declaration;
        let act = Act { d, cx, view, core };
        match name {
            n if *n == verbs::OFFER_MAKE => offer::make(&act, args(&act, name, input)?),
            n if *n == verbs::OFFER_WITHDRAW => offer::withdraw(&act, args(&act, name, input)?),
            n if *n == verbs::INVITE_MAKE => offer::invite(&act, args(&act, name, input)?),
            n if *n == verbs::INVITE_REVOKE => offer::revoke(&act, args(&act, name, input)?),
            n if *n == verbs::INVITE_REDEEM => offer::redeem(&act, args(&act, name, input)?),
            n if *n == verbs::ACCEPT => {
                closed(&act, args::<AcceptArgs>(&act, name, input).map(drop))
            }
            n if *n == verbs::END => closed(&act, args::<EndArgs>(&act, name, input).map(drop)),
            n if *n == verbs::LINK_PUT => link::put(&act, args(&act, name, input)?),
            n if *n == verbs::LINK_CONFIRM => link::confirm(&act, args(&act, name, input)?),
            n if *n == verbs::LINK_REMOVE => link::remove(&act, args(&act, name, input)?),
            n if *n == verbs::READ => read(&act, args(&act, name, input)?),
            _ => Err(Refusal::new(
                words::NO_SUCH_ENTRY,
                format!("{name} is no entry of the fed pack"),
            )),
        }
    }

    /// The Gate's question before it HOLDS an act: a frame whose arguments do not read whole as the verb's form
    /// (the body's own decoder, [`whole`]), and terms that carry a key record or show nothing, are refused there and never held, so
    /// no held call keeps bytes the body would refuse.
    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        postcard::from_bytes::<ActInput>(input).is_ok_and(|frame| reads(verb, &frame.args))
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The arguments of a verb read WHOLE as the form `T`: a byte past the form is no reading. The ONE decoder of the
/// pack's inputs, pure: the body reads through it ([`args`]) and so does the Gate's question before a hold.
fn whole<T: DeserializeOwned>(args: &[u8]) -> Option<T> {
    match postcard::take_from_bytes(args) {
        Ok((value, [])) => Some(value),
        _ => None,
    }
}

/// Terms a make or a redeem could keep: no key record, and something shown. The Gate asks it before a hold.
fn terms_read(terms: &core_pack_api::decls::grant::PactTerms) -> bool {
    !carries_key_record(terms) && !shows_nothing(terms)
}

/// Whether `args` read as the input form of `verb`, and, for the two verbs that keep terms, carry no key record
/// and show something.
/// A name that is no verb of the pack reads as nothing.
fn reads(verb: &Name, args: &[u8]) -> bool {
    match verb {
        v if *v == verbs::OFFER_MAKE => {
            whole::<OfferArgs>(args).is_some_and(|a| terms_read(&a.terms))
        }
        v if *v == verbs::INVITE_REDEEM => {
            whole::<RedeemArgs>(args).is_some_and(|a| terms_read(&a.terms))
        }
        v if *v == verbs::OFFER_WITHDRAW => whole::<OfferRef>(args).is_some(),
        v if *v == verbs::INVITE_MAKE || *v == verbs::INVITE_REVOKE => {
            whole::<InviteRef>(args).is_some()
        }
        v if *v == verbs::ACCEPT => whole::<AcceptArgs>(args).is_some(),
        v if *v == verbs::END => whole::<EndArgs>(args).is_some(),
        v if *v == verbs::LINK_PUT || *v == verbs::LINK_CONFIRM || *v == verbs::LINK_REMOVE => {
            whole::<LinkArgs>(args).is_some()
        }
        v if *v == verbs::READ => whole::<()>(args).is_some(),
        _ => false,
    }
}

/// `fed.accept` and `fed.end`: closed. Each needs one of Grant's signed acts of a pact (the match, the end), and
/// the Gate offers none to a pack yet. The pack signs nothing and keeps no state of a pact, so there is nothing
/// it could write in their place: the Owner is told so, and anyone else is told it is the Owner's.
fn closed(act: &Act, input: Result<(), Refusal>) -> Result<Answer, Refusal> {
    if !access(act).is_direct_owner() {
        return Err(owner_only());
    }
    input?;
    Err(Refusal::new(
        words::PACT_ACT_NOT_JOINED,
        "a pact is matched and ended by Grant's signed acts, which the Gate does not offer to a pack yet; nothing was written",
    ))
}

/// `fed.read`: check access before scanning any table, including guest entities.
fn read(act: &Act, (): ()) -> Result<Answer, Refusal> {
    require_access(act)?;
    let answer = ReadAnswer {
        offers: offer::offers(act)?,
        invites: offer::invites(act)?,
        links: link::links(act)?,
        guests: guests(act),
    };
    Ok(done(&answer, Batch::new()))
}

/// Read each guest from its own entity, independently of links and live pact terms.
fn guests(act: &Act) -> Vec<GuestActorSeen> {
    let mut guests: Vec<_> = act
        .view
        .scan(&TABLE_ENTITY, &[])
        .into_iter()
        .filter(|(_, row)| row.place.is_inside(&act.cx.place))
        .filter_map(|(key, row)| {
            let body = row.read::<EntityBody>()?;
            let id = EntityId(Id::from_stored(&key)?);
            parse_guest_entity(id, row.place, &body)
        })
        .collect();
    guests.sort_by_key(|guest| (guest.origin, guest.actor_id));
    guests
}

/// Only the caller can exercise the Gate's decision for this verb. A nested pack
/// would supply its own arguments, even when acting inside an Owner's call.
fn access(act: &Act) -> GrantBasis {
    if act.core.called_by_a_body() {
        return GrantBasis::None;
    }
    act.core.grant_basis()
}

fn require_access(act: &Act) -> Result<(), Refusal> {
    if access(act).is_granted() {
        return Ok(());
    }
    Err(owner_only())
}

fn owner_only() -> Refusal {
    Refusal::new(
        words::OWNER_ONLY,
        "offers, invites and links with another vault are the Owner's own call",
    )
}

pub(crate) fn unreadable(what: &str) -> Refusal {
    Refusal::new(
        words::UNREADABLE,
        format!("{what} does not read as its form"),
    )
}

/// The arguments of a caller's frame, decoded as the verb's form WHOLE: a frame with a byte past the form is
/// refused before anything is read or written.
fn args<T: DeserializeOwned>(act: &Act, name: &Name, input: &[u8]) -> Result<T, Refusal> {
    let verb = act
        .d
        .verbs
        .iter()
        .find(|verb| &verb.name == name)
        .expect("an entry of the declaration");
    let frame = read_input(verb, &act.cx.place, input)?;
    whole(&frame.args).ok_or_else(|| unreadable("the input"))
}

/// A done answer: the output encoded, the batch, no word.
pub(crate) fn done<T: Serialize>(output: &T, batch: Batch) -> Answer {
    Answer {
        output: postcard::to_allocvec(output).expect("plain data"),
        batch,
        ..Answer::default()
    }
}

/// A row of a table of this pack's, by key, inside the call's place, in its stored form. A row out of reach reads
/// as one that is not there.
pub(crate) fn own_row<T: DeserializeOwned + Serialize>(
    act: &Act,
    key: &RowKey,
) -> Result<Option<T>, Refusal> {
    let Some(row) = act
        .view
        .get(key)
        .filter(|row| row.place.is_inside(&act.cx.place))
    else {
        return Ok(None);
    };
    row.read_in_form::<T>()
        .map(Some)
        .map_err(|_| unreadable("a stored row of the fed pack"))
}

/// The rows of `kind` inside the call's place, read in their form: the one place-filtered scan of the pack.
pub(crate) fn rows_here<T: DeserializeOwned + Serialize>(
    act: &Act,
    kind: &Name,
) -> Result<Vec<T>, Refusal> {
    rows_where(act, kind, |place| place.is_inside(&act.cx.place))
}

/// The rows of `kind` the act's view gives at the places `at` takes, read in their form.
pub(crate) fn rows_where<T: DeserializeOwned + Serialize>(
    act: &Act,
    kind: &Name,
    at: impl Fn(&Place) -> bool,
) -> Result<Vec<T>, Refusal> {
    let taken = act
        .view
        .scan(kind, &[])
        .into_iter()
        .filter(|(_, row)| at(&row.place));
    taken
        .map(|(_, row)| {
            row.read_in_form::<T>()
                .map_err(|_| unreadable("a stored row of the fed pack"))
        })
        .collect()
}

/// Puts `row` at `key`, at the call's place, WRITTEN FROM `sources` through Memory's own move: the lineage brings an
/// erase of any source to the row with the body switched off. A put again replaces the sources the row had THAT
/// THE ACT IS SHOWN; a source of the row the act is not shown stays in the lineage (Memory keeps it, or refuses the
/// move), so its erase still takes the row. A source named here that the act is not shown refuses the move.
pub(crate) fn put_from<T: Serialize>(
    act: &Act,
    key: RowKey,
    kind: &Name,
    row: &T,
    sources: &[RowKey],
) -> Result<Batch, Refusal> {
    let writer = act.core.memory().writer().ok_or_else(|| {
        Refusal::new(
            words::OWNER_ONLY,
            "a row of the fed pack is written by the Owner, and this act has no proved writer",
        )
    })?;
    let draft = Draft::in_form(key, kind.clone(), act.cx.place, row)
        .map_err(|_| unreadable("a row of the fed pack"))?;
    let decl = act
        .d
        .kinds
        .iter()
        .find(|decl| &decl.name == kind)
        .expect("a kind of the pack");
    act.core.memory().put_table_row(
        act.view,
        decl,
        &WriteContext {
            writer,
            at: act.cx.at,
        },
        draft,
        sources,
    )
}

/// The sources a row is written AGAIN from (a withdrawal): those Memory names for the row as it stands,
/// the ones the act is shown (a source it is not shown stays in the lineage by Memory's own rule, or Memory
/// refuses the move). A row that was written from a place (`names_sources`) for which Memory gives no answer is
/// REFUSED, nothing changed: an unanswered question is never read as "no source", so the row is never written
/// again without its lineage.
pub(crate) fn kept_lineage(
    names_sources: bool,
    answer: Option<SourcesOf>,
) -> Result<Vec<RowKey>, Refusal> {
    match answer {
        Some(sources) => Ok(sources.shown),
        None if names_sources => Err(Refusal::new(
            words::SOURCES_NOT_ANSWERED,
            "the row was written from a place and Memory gave no answer for its sources; it is not written again without them, and nothing changed",
        )),
        None => Ok(Vec::new()),
    }
}

/// Refuses an id handed in as the pact's or a vault's (an opening, a party, a link) that IS the id of a row of
/// Memory's entities the act is shown (a project, a person): kept in a row, it would name a place or a person of
/// this vault where no erase reaches it. Refused, not written from that row: such an id is the caller's mistake,
/// and a row written from it would go with an erase by the accident of an id.
pub(crate) fn not_of_this_vault(
    act: &Act,
    ids: &[core_pack_api::base::fingerprint::Id],
) -> Result<(), Refusal> {
    use core_pack_api::rows::memory::{EntityId, read_entity};
    if ids
        .iter()
        .any(|id| read_entity(act.view, &EntityId(*id)).is_some())
    {
        return Err(Refusal::new(
            words::ID_OF_THIS_VAULT,
            "an opening, a party's vault or a link names a project or a person of this vault; those ids name the pact and vaults, and nothing was kept",
        ));
    }
    Ok(())
}
