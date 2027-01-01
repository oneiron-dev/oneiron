mod link;
mod offer;

use crate::delivery_ledger::parse_guest_entity;
use crate::forms::{
    AcceptArgs, EndArgs, GuestActorSeen, InviteRef, InviteState, LinkArgs, LinkStateSeen,
    OfferArgs, OfferOrigin, OfferRef, ReadAnswer, RedeemArgs,
};
use crate::pact_terms::{carries_key_record, shows_nothing};
use crate::{kinds, verbs, words};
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

struct Act<'a> {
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
        let frame = read_input(verb, &cx.place, input)?;
        if *name == verbs::READ && Command::decode(name, &frame.args).is_none() {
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
        let verb = d
            .verbs
            .iter()
            .find(|verb| &verb.name == name)
            .ok_or_else(|| {
                Refusal::new(
                    words::NO_SUCH_ENTRY,
                    format!("{name} is no entry of the fed pack"),
                )
            })?;
        let basis = access(&act);
        // Even malformed attempts to sign a pact reveal nothing to a non-Owner.
        if (*name == verbs::ACCEPT || *name == verbs::END) && !basis.is_direct_owner() {
            return Err(owner_only());
        }
        let frame = read_input(verb, &cx.place, input)?;
        let command = Command::decode(name, &frame.args).ok_or_else(|| unreadable("the input"))?;
        if !basis.is_granted() {
            return Err(owner_only());
        }
        match command {
            Command::Offer(args) => offer::open(&act, args.terms, OfferOrigin::MadeHere),
            Command::Withdraw(args) => offer::withdraw(&act, args),
            Command::Invite(args, state) => offer::invite(&act, args, state),
            Command::Redeem(args) => offer::redeem(&act, args),
            Command::Link(args, state) => link::change(&act, args, state),
            Command::Read => read(&act),
            Command::Closed => Err(Refusal::new(
                words::PACT_ACT_NOT_JOINED,
                "a pact is matched and ended by Grant's signed acts, which the Gate does not offer to a pack yet; nothing was written",
            )),
        }
    }

    /// A held frame must never retain party key records or empty terms.
    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        postcard::from_bytes::<ActInput>(input)
            .ok()
            .and_then(|frame| Command::decode(verb, &frame.args))
            .is_some_and(|command| command.may_hold())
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

/// Postcard permits trailing bytes. The Gate and the body both require an exact form.
fn whole<T: DeserializeOwned>(args: &[u8]) -> Option<T> {
    match postcard::take_from_bytes(args) {
        Ok((value, [])) => Some(value),
        _ => None,
    }
}

enum Command {
    Offer(OfferArgs),
    Withdraw(OfferRef),
    Invite(InviteRef, InviteState),
    Redeem(RedeemArgs),
    Link(LinkArgs, LinkStateSeen),
    Read,
    Closed,
}

impl Command {
    fn decode(verb: &Name, args: &[u8]) -> Option<Self> {
        match verb {
            v if *v == verbs::OFFER_MAKE => whole(args).map(Self::Offer),
            v if *v == verbs::OFFER_WITHDRAW => whole(args).map(Self::Withdraw),
            v if *v == verbs::INVITE_MAKE => {
                whole(args).map(|args| Self::Invite(args, InviteState::Open))
            }
            v if *v == verbs::INVITE_REVOKE => {
                whole(args).map(|args| Self::Invite(args, InviteState::Revoked))
            }
            v if *v == verbs::INVITE_REDEEM => whole(args).map(Self::Redeem),
            v if *v == verbs::LINK_PUT => {
                whole(args).map(|args| Self::Link(args, LinkStateSeen::Proposed))
            }
            v if *v == verbs::LINK_CONFIRM => {
                whole(args).map(|args| Self::Link(args, LinkStateSeen::ConfirmedHere))
            }
            v if *v == verbs::LINK_REMOVE => {
                whole(args).map(|args| Self::Link(args, LinkStateSeen::Removed))
            }
            v if *v == verbs::READ => whole::<()>(args).map(|()| Self::Read),
            v if *v == verbs::ACCEPT => whole::<AcceptArgs>(args).map(|_| Self::Closed),
            v if *v == verbs::END => whole::<EndArgs>(args).map(|_| Self::Closed),
            _ => None,
        }
    }

    fn may_hold(&self) -> bool {
        let terms = match self {
            Self::Offer(args) => &args.terms,
            Self::Redeem(args) => &args.terms,
            _ => return true,
        };
        !carries_key_record(terms) && !shows_nothing(terms)
    }
}

fn read(act: &Act) -> Result<Answer, Refusal> {
    let answer = ReadAnswer {
        offers: rows_here(act, &kinds::OFFER)?,
        invites: rows_here(act, &kinds::INVITE)?,
        links: rows_here(act, &kinds::PERSON_LINK)?,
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

fn owner_only() -> Refusal {
    Refusal::new(
        words::OWNER_ONLY,
        "offers, invites and links with another vault are the Owner's own call",
    )
}

fn unreadable(what: &str) -> Refusal {
    Refusal::new(
        words::UNREADABLE,
        format!("{what} does not read as its form"),
    )
}

fn done<T: Serialize>(output: &T, batch: Batch) -> Answer {
    Answer {
        output: postcard::to_allocvec(output).expect("plain data"),
        batch,
        ..Answer::default()
    }
}

/// A row outside the call's place is indistinguishable from an absent row.
fn own_row<T: DeserializeOwned + Serialize>(act: &Act, key: &RowKey) -> Result<Option<T>, Refusal> {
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

fn rows_here<T: DeserializeOwned + Serialize>(act: &Act, kind: &Name) -> Result<Vec<T>, Refusal> {
    rows_where(act, kind, |place| place.is_inside(&act.cx.place))
}

fn rows_where<T: DeserializeOwned + Serialize>(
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

/// Memory replaces visible sources only. It retains hidden lineage or refuses
/// the write, so erasure still reaches this row with the pack disabled.
fn put_from<T: Serialize>(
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

/// An unanswered lineage query cannot justify dropping the sources of a withdrawal.
fn kept_lineage(names_sources: bool, answer: Option<SourcesOf>) -> Result<Vec<RowKey>, Refusal> {
    match answer {
        Some(sources) => Ok(sources.shown),
        None if names_sources => Err(Refusal::new(
            words::SOURCES_NOT_ANSWERED,
            "the row was written from a place and Memory gave no answer for its sources; it is not written again without them, and nothing changed",
        )),
        None => Ok(Vec::new()),
    }
}

/// A local entity ID in a pact or vault field would escape that entity's erase.
fn not_of_this_vault(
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
