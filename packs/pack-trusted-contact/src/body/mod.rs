//! The body: [`relation`] for name, accept, end and list (PORT of old `T/trusted_contact.rs`), [`notice`] for the
//! notice's entries (PORT of old `T/trusted_contact_notice.rs`). Helpers every entry shares sit here once.

mod notice;
mod relation;

pub use notice::{notice_key, notice_state_of};
#[cfg(test)]
pub(crate) use notice::asked_for;
pub use relation::relation_key;

use crate::{verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{Writer, WriterClass, WriteContext};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HeldAct, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct TrustBody {
    declaration: Declaration,
}

impl TrustBody {
    pub fn new() -> TrustBody {
        TrustBody { declaration: crate::declaration() }
    }
}

impl Default for TrustBody {
    fn default() -> TrustBody {
        TrustBody::new()
    }
}

impl CompiledBody for TrustBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let d = &self.declaration;
        let act = relation::Act { d, cx, view, core };
        match name {
            n if *n == verbs::NAME => relation::name(&act, args(d, name, cx, input)?),
            n if *n == verbs::ACCEPT => relation::accept(&act, args(d, name, cx, input)?),
            n if *n == verbs::END => relation::end(&act, args(d, name, cx, input)?),
            n if *n == verbs::LIST => relation::list(cx, view),
            n if *n == verbs::PROPOSE => notice::propose(core, args(d, name, cx, input)?),
            n if *n == verbs::HEARD => notice::heard(d, cx, view, input, core),
            n if *n == verbs::NOTIFY => notice::notify(d, cx, view, input, core),
            n if *n == verbs::SETTLE => notice::settle(d, cx, view, input, core),
            _ => Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is no entry of the trust pack"))),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

pub(crate) fn unreadable(what: &str) -> Refusal {
    Refusal::new(words::UNREADABLE, format!("{what} does not read as its form"))
}

/// The arguments of a caller's frame, decoded as the verb's form.
fn args<T: DeserializeOwned>(d: &Declaration, name: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
    let verb = d.verbs.iter().find(|verb| &verb.name == name).expect("an entry of the declaration");
    let frame = read_input(verb, &cx.place, input)?;
    postcard::from_bytes(&frame.args).map_err(|_| unreadable("the input"))
}

/// A done answer: the output encoded, the batch, no word.
pub(crate) fn done<T: Serialize>(output: &T, batch: Batch) -> Answer {
    Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() }
}

/// The writer of a row this act puts: the act's PROVED writer as the Gate's door tells it (a human, an agent, the
/// pack's own job); where a door does not tell it, the proved actor, never called a human unless it is a person.
pub(crate) fn writer(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    use core_pack_api::decls::grant::HolderKind;
    let class = if cx.actor.kind == HolderKind::Person { WriterClass::Human } else { WriterClass::Agent };
    WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class }), at: cx.at }
}

/// A row of a table of this pack's, by key, inside the call's place, in its stored form. A row out of reach reads
/// as one that is not there (the guide, part 3).
pub(crate) fn own_row<T: DeserializeOwned + Serialize>(cx: &ActContext, view: &dyn View, key: &RowKey) -> Result<Option<(Row, T)>, Refusal> {
    let Some(row) = view.get(key).filter(|row| row.place.is_inside(&cx.place)) else { return Ok(None) };
    let value = row.read_in_form::<T>().map_err(|_| unreadable("a stored row of the trust pack"))?;
    Ok(Some((row, value)))
}

/// What a nested call of another pack's verb gave.
pub(crate) enum Nested<T> {
    Done(T),
    /// Done in an earlier run of this act; its answer is not at hand.
    DoneBefore,
    Held(HeldAct),
}

/// Calls another pack's verb with `args` in a frame; `place` only for a verb that takes its place from the input.
pub(crate) fn nested<A: Serialize, T: DeserializeOwned>(core: &dyn CoreCalls, verb: &Name, place: Option<Place>, args: &A) -> Result<Nested<T>, Refusal> {
    let frame = ActInput { place, args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() };
    match core.call_verb(verb, &frame.encode()) {
        InnerCall::Done(bytes) => postcard::from_bytes(&bytes)
            .map(Nested::Done)
            .map_err(|_| Refusal::new(words::ANSWER_UNREADABLE, format!("the answer of {verb} does not read as its published form"))),
        InnerCall::DoneNotAtHand(_) => Ok(Nested::DoneBefore),
        InnerCall::Held(held) => Ok(Nested::Held(held)),
        InnerCall::Refused(refusal) => Err(refusal),
    }
}
