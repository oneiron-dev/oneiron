//! The body of the calendar pack: one module per group of verbs. Every verb acts at the place its act was judged
//! at (`cx.place`): it reads the rows the act's view gives inside that place and writes nowhere else.

mod event;
mod import;
mod invite;
mod push;
pub(crate) mod window;
mod wire;

use crate::calendar_error::CalendarError;
use crate::declaration::declaration;
use crate::{verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, KindDecl, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The compiled body. It holds the declaration it was built with and nothing else.
pub struct CalendarBody(pub(crate) Declaration);

impl CalendarBody {
    pub fn new() -> CalendarBody {
        CalendarBody(declaration())
    }
}

impl Default for CalendarBody {
    fn default() -> Self {
        Self::new()
    }
}

/// What one call is handed.
pub(crate) struct Call<'a> {
    pub declaration: &'a Declaration,
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
}

impl Call<'_> {
    pub fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|kind| &kind.name == name).expect("a kind this pack declares")
    }

    /// The act's proved writer; a Memory that proves none (a stand-in) writes as the actor.
    pub fn writer(&self) -> WriteContext {
        let writer = self.core.memory().writer().unwrap_or(Writer { id: self.cx.actor.id, class: WriterClass::Human });
        WriteContext { writer, at: self.cx.at }
    }

    /// The act's moment in UNIX seconds.
    pub fn now_secs(&self) -> u64 {
        self.cx.at.0 / 1000
    }
}

pub(crate) fn refuse(word: Name, why: impl Into<String>) -> Refusal {
    Refusal::new(word, why.into())
}

/// A value that does not keep the rules of its claim.
pub(crate) fn bad_value(error: CalendarError) -> Refusal {
    refuse(words::BAD_VALUE, error.to_string())
}

pub(crate) fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() })
}

pub(crate) fn args<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| refuse(words::INPUT_UNREADABLE, "the arguments do not read as the verb's input form"))
}

impl CompiledBody for CalendarBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| refuse(words::NO_SUCH_ENTRY, format!("the calendar pack has no entry {name}")))?;
        let frame = read_input(verb, &cx.place, input)?;
        let call = Call { declaration: &self.0, cx, view, core };
        if name == &verbs::EVENT_PUT {
            event::put(&call, args(&frame.args)?)
        } else if name == &verbs::READ {
            event::read(&call, args(&frame.args)?)
        } else if name == &verbs::PASSPORT_READ {
            event::passports(&call, args(&frame.args)?)
        } else if name == &verbs::EVENT_CANCEL {
            event::cancel(&call, args(&frame.args)?)
        } else if name == &verbs::IMPORT {
            import::import(&call, args(&frame.args)?)
        } else if name == &verbs::REVIEW_LIST {
            import::review_list(&call, args(&frame.args)?)
        } else if name == &verbs::REVIEW_SETTLE {
            import::settle(&call, args(&frame.args)?)
        } else if name == &verbs::ACCOUNT_ATTACH {
            wire::attach(&call, args(&frame.args)?)
        } else if name == &verbs::ACCOUNT_DETACH {
            wire::detach(&call, args(&frame.args)?)
        } else if name == &verbs::ACCOUNT_PAUSE {
            wire::pause(&call, args(&frame.args)?)
        } else if name == &verbs::PULL {
            wire::pull(&call, input, &frame.args)
        } else if name == &verbs::INVITE_SEND {
            invite::send(&call, args(&frame.args)?, &frame.recipients)
        } else if name == &verbs::PUSH {
            push::push(&call, args(&frame.args)?)
        } else if name == &verbs::PUSH_WRITE {
            push::write(&call, input)
        } else if name == &verbs::PULL_SETTLE {
            import::settle_approved(&call, input)
        } else if name == &verbs::PUSH_SETTLE {
            push::settle(&call, input, &frame.args)
        } else if name == &verbs::OCCURRENCES {
            window::occurrences_in(&call, args(&frame.args)?)
        } else if name == &verbs::BUSY {
            window::busy_in(&call, args(&frame.args)?)
        } else if name == &verbs::TITLES {
            window::titles_in(&call, args(&frame.args)?)
        } else {
            Err(refuse(words::NO_SUCH_ENTRY, format!("the calendar pack has no entry {name} yet")))
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
