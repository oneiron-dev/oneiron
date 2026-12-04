//! The body: [`offer`] for offers and invites (rows of the pack's own tables), [`link`] for the link between one
//! person in both vaults (a table of the pack's own, written from the person's row), and the read. Helpers every entry shares sit here once.

mod link;
mod offer;

use crate::forms::{AcceptArgs, EndArgs, ReadAnswer};
use crate::{verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct FedBody {
    declaration: Declaration,
}

impl FedBody {
    pub fn new() -> FedBody {
        FedBody { declaration: crate::declaration() }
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

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let d = &self.declaration;
        let act = Act { d, cx, view, core };
        match name {
            n if *n == verbs::OFFER_MAKE => offer::make(&act, args(&act, name, input)?),
            n if *n == verbs::OFFER_WITHDRAW => offer::withdraw(&act, args(&act, name, input)?),
            n if *n == verbs::INVITE_MAKE => offer::invite(&act, args(&act, name, input)?),
            n if *n == verbs::INVITE_REVOKE => offer::revoke(&act, args(&act, name, input)?),
            n if *n == verbs::INVITE_REDEEM => offer::redeem(&act, args(&act, name, input)?),
            n if *n == verbs::ACCEPT => closed(&act, args::<AcceptArgs>(&act, name, input).map(drop)),
            n if *n == verbs::END => closed(&act, args::<EndArgs>(&act, name, input).map(drop)),
            n if *n == verbs::LINK_PUT => link::put(&act, args(&act, name, input)?),
            n if *n == verbs::LINK_CONFIRM => link::confirm(&act, args(&act, name, input)?),
            n if *n == verbs::LINK_REMOVE => link::remove(&act, args(&act, name, input)?),
            n if *n == verbs::READ => read(&act, args(&act, name, input)?),
            _ => Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is no entry of the fed pack"))),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// `fed.accept` and `fed.end`: closed. Each needs one of Grant's signed acts of a pact (the match, the end), and
/// the Gate offers none to a pack yet. The pack signs nothing and keeps no state of a pact, so there is nothing
/// it could write in their place: the Owner is told so, and anyone else is told it is the Owner's.
fn closed(act: &Act, input: Result<(), Refusal>) -> Result<Answer, Refusal> {
    owner_decided(act)?;
    input?;
    Err(Refusal::new(words::PACT_ACT_NOT_JOINED, "a pact is matched and ended by Grant's signed acts, which the Gate does not offer to a pack yet; nothing was written"))
}

/// `fed.read`: the offers, the invites and the links at the call's place, for the Owner's own call.
fn read(act: &Act, (): ()) -> Result<Answer, Refusal> {
    owner_decided(act)?;
    Ok(done(&ReadAnswer { offers: offer::offers(act)?, invites: offer::invites(act)?, links: link::links(act)? }, Batch::new()))
}

/// The Owner decided THIS call: the proved actor is a person among the vault's Owners, and the call was not made
/// by another pack's body inside his act (its arguments would be that body's). Offers, invites and links with
/// another vault are the Owner's own, as every move of a pact is in Grant's fold; a power given by name does not
/// make them a member's.
pub(crate) fn owner_decided(act: &Act) -> Result<(), Refusal> {
    let owners = act.core.owners()?;
    if act.cx.actor_is_owner(&owners) && !act.core.called_by_a_body() {
        return Ok(());
    }
    Err(Refusal::new(words::OWNER_ONLY, "offers, invites and links with another vault are the Owner's own call"))
}

pub(crate) fn unreadable(what: &str) -> Refusal {
    Refusal::new(words::UNREADABLE, format!("{what} does not read as its form"))
}

/// The arguments of a caller's frame, decoded as the verb's form WHOLE: a frame with a byte past the form is
/// refused before anything is read or written.
fn args<T: DeserializeOwned>(act: &Act, name: &Name, input: &[u8]) -> Result<T, Refusal> {
    let verb = act.d.verbs.iter().find(|verb| &verb.name == name).expect("an entry of the declaration");
    let frame = read_input(verb, &act.cx.place, input)?;
    match postcard::take_from_bytes(&frame.args) {
        Ok((value, [])) => Ok(value),
        _ => Err(unreadable("the input")),
    }
}

/// A done answer: the output encoded, the batch, no word.
pub(crate) fn done<T: Serialize>(output: &T, batch: Batch) -> Answer {
    Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() }
}

/// A row of a table of this pack's, by key, inside the call's place, in its stored form. A row out of reach reads
/// as one that is not there.
pub(crate) fn own_row<T: DeserializeOwned + Serialize>(act: &Act, key: &RowKey) -> Result<Option<T>, Refusal> {
    let Some(row) = act.view.get(key).filter(|row| row.place.is_inside(&act.cx.place)) else { return Ok(None) };
    row.read_in_form::<T>().map(Some).map_err(|_| unreadable("a stored row of the fed pack"))
}
