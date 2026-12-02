//! The body: one module per group of verbs. A body judges no permission and writes nothing itself: it
//! answers output bytes and a batch, inside the place the Gate judged for its act.

mod coping;
mod rating;
mod readings;

#[cfg(test)]
pub(crate) use readings::tag_answer;

use crate::{declaration, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, KindDecl, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HeldAct, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The compiled body of the affect pack.
pub struct AffectBody {
    decl: Declaration,
}

impl AffectBody {
    pub fn new() -> AffectBody {
        AffectBody { decl: declaration() }
    }

    /// The declared kind of this name (every kind the body writes is declared).
    fn kind(&self, name: &Name) -> &KindDecl {
        self.decl.kinds.iter().find(|k| k.name == *name).expect("a kind of this pack's declaration")
    }

    /// An Int Setting's value in force for this act, else the declared default.
    fn int(&self, cx: &ActContext, key: &Name) -> i64 {
        use core_pack_api::decls::setting::Value;
        let declared = || self.decl.keys.iter().find(|k| k.name == *key).map(|k| k.default.clone());
        match cx.settings.get(key).cloned().or_else(declared) {
            Some(Value::Int(n)) => n,
            _ => 0,
        }
    }

    /// The verb's arguments, decoded from the core's frame as the verb's form.
    fn args<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.decl.verbs.iter().find(|v| v.name == *verb).ok_or_else(|| no_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|_| refuse(words::INPUT_UNREADABLE, format!("the arguments of {verb} do not decode")))
    }
}

impl Default for AffectBody {
    fn default() -> Self {
        AffectBody::new()
    }
}

/// Why a body stops short of done: a refusal, or an inner act it waits on (a held `tag.read`, a held supersede).
#[derive(Debug)]
pub(crate) enum Stop {
    Refused(Refusal),
    Waits(HeldAct),
}

impl From<Refusal> for Stop {
    fn from(refusal: Refusal) -> Stop {
        Stop::Refused(refusal)
    }
}

/// The answer of a body that may wait: an inner act it waits on is answered as waiting on it.
fn settled(answer: Result<Answer, Stop>) -> Result<Answer, Refusal> {
    match answer {
        Ok(answer) => Ok(answer),
        Err(Stop::Waits(held)) => Ok(Answer::waiting_on(held)),
        Err(Stop::Refused(refusal)) => Err(refusal),
    }
}

/// A refusal with one of the pack's words.
fn refuse(word: Name, why: String) -> Refusal {
    Refusal::new(word, why)
}

fn no_entry(name: &Name) -> Refusal {
    refuse(words::NO_SUCH_ENTRY, format!("{name} is none of this pack's entries"))
}

/// An answer with this output and batch.
fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() })
}

/// Who writes: the proved writer of this act, as the Gate filled it (FIX 8222: a reading is written as the caller
/// who made it; an agent's act writes as an agent, the pack's own job as outside the vault's people). A Memory
/// made for no act (a stand-in of a test) names none: the actor then writes as outside, which claims no person.
fn writer(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    let writer = core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Outside });
    WriteContext { writer, at: cx.at }
}

impl CompiledBody for AffectBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let is = |verb: &Name| name == verb;
        if is(&verbs::ANNOTATE) {
            self.annotate(cx, view, input, core)
        } else if is(&verbs::ANNOTATE_REMOVE) {
            self.annotate_remove(cx, view, input)
        } else if is(&verbs::READ) {
            self.read(cx, view, input, core)
        } else if is(&verbs::PROCESSED_MARK) {
            self.processed_mark(cx, view, input, core)
        } else if is(&verbs::RATE_PAY) {
            settled(self.rate_pay(cx, view, input, core))
        } else if is(&verbs::COPING_RECORD) {
            settled(self.coping_record(cx, view, input, core))
        } else if is(&verbs::COPING_LOOKUP) {
            settled(self.coping_lookup(cx, view, input, core))
        } else if is(&verbs::COPING_UPDATE) {
            settled(self.coping_update(cx, view, input, core))
        } else if is(&verbs::COPING_WITHDRAW) {
            self.coping_withdraw(cx, view, input, core)
        } else {
            Err(no_entry(name))
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_entry(hook))
    }
}
