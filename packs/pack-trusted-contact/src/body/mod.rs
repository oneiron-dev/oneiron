//! The body: [`relation`] for name, accept, end and list (PORT of old `T/trusted_contact.rs`), [`notice`] for the
//! closed `trust.propose` and the entry that hears a route to help. Helpers every entry shares sit here once.

mod notice;
mod relation;

pub use relation::relation_key;

use crate::forms::{AcceptArgs, NameArgs, ProposeById, RelationRef};
use crate::{verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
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
            n if *n == verbs::PROPOSE => notice::propose(args(d, name, cx, input)?),
            n if *n == verbs::HEARD => notice::heard(view, input),
            _ => Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is no entry of the trust pack"))),
        }
    }

    /// TRUST-N7: a frame whose arguments do not read WHOLE as the verb's input form (an old form, a text where an
    /// id stands) is refused by the Gate before any hold, so no held row ever keeps it. The same reading as `args`.
    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        let Ok(frame) = postcard::from_bytes::<ActInput>(input) else { return false };
        match verb {
            n if *n == verbs::NAME => whole::<NameArgs>(&frame.args).is_some(),
            n if *n == verbs::ACCEPT => whole::<AcceptArgs>(&frame.args).is_some(),
            n if *n == verbs::END => whole::<RelationRef>(&frame.args).is_some(),
            n if *n == verbs::PROPOSE => whole::<ProposeById>(&frame.args).is_some(),
            _ => true,
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

pub(crate) fn unreadable(what: &str) -> Refusal {
    Refusal::new(words::UNREADABLE, format!("{what} does not read as its form"))
}

/// The arguments of a caller's frame, decoded as the verb's form WHOLE: a frame with a byte past the form (an old
/// form, a text where an id stands) is refused before anything is read or written.
fn args<T: DeserializeOwned>(d: &Declaration, name: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
    let verb = d.verbs.iter().find(|verb| &verb.name == name).expect("an entry of the declaration");
    let frame = read_input(verb, &cx.place, input)?;
    whole(&frame.args).ok_or_else(|| unreadable("the input"))
}

/// `bytes` decoded as `T` with no byte left over.
fn whole<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    match postcard::take_from_bytes(bytes) {
        Ok((value, [])) => Some(value),
        _ => None,
    }
}

/// A done answer: the output encoded, the batch, no word.
pub(crate) fn done<T: Serialize>(output: &T, batch: Batch) -> Answer {
    Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() }
}

/// A row of a table of this pack's, by key, inside the call's place, in its stored form. A row out of reach reads
/// as one that is not there (the guide, part 3).
pub(crate) fn own_row<T: DeserializeOwned + Serialize>(cx: &ActContext, view: &dyn View, key: &RowKey) -> Result<Option<(Row, T)>, Refusal> {
    let Some(row) = view.get(key).filter(|row| row.place.is_inside(&cx.place)) else { return Ok(None) };
    let value = row.read_in_form::<T>().map_err(|_| unreadable("a stored row of the trust pack"))?;
    Ok(Some((row, value)))
}
