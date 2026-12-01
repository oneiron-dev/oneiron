//! The compiled body of the mail pack: every entry is called by the Gate with one context, a view of one moment
//! and the input's frame, and answers with output bytes and a `Batch`. A body does not write, judges no permission
//! and starts nothing.
//!
//! One module per group of verbs: [`account`] (connect, list, disconnect), [`fetch`] (the job and the landing of
//! a message), [`read`] (find and the reads of threads), [`send`] (draft, send and the outcome of a send),
//! [`import`] (a mail archive).

mod account;
mod fetch;
mod import;
mod read;
mod send;

use crate::declaration::declaration;
use crate::{JOB_FETCH, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InputRead, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The compiled body. It holds its own declaration: its kinds and the defaults of its keys are read from the one
/// source the core carries the pack by.
#[derive(Clone, Debug)]
pub struct MailBody {
    declaration: Declaration,
    pin: Pin,
}

impl MailBody {
    pub fn new() -> MailBody {
        let declaration = declaration();
        let pin = declaration.pin();
        MailBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }

    /// The frame of an input, read as the verb's declaration says.
    fn frame(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<InputRead, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        read_input(decl, &cx.place, input)
    }

    /// The verb's own form: the arguments of the frame.
    fn args<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        decode(verb, &self.frame(verb, cx, input)?.args)
    }
}

impl Default for MailBody {
    fn default() -> MailBody {
        MailBody::new()
    }
}

impl CompiledBody for MailBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &verbs::ACCOUNT_CONNECT {
            account::connect(cx, view, self.args(name, cx, input)?)
        } else if name == &verbs::ACCOUNT_DISCONNECT {
            account::disconnect(cx, view, self.args(name, cx, input)?)
        } else if name == &verbs::ACCOUNT_LIST {
            account::list(cx, view)
        } else if name == &JOB_FETCH {
            fetch::run(self, cx, view, core)
        } else if name == &verbs::MESSAGE_FIND {
            read::find(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::THREAD_LIST {
            read::thread_list(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::THREAD_READ {
            read::thread_read(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::DRAFT_PUT {
            send::draft_put(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::DRAFT_READ {
            send::draft_read(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::DRAFT_DISCARD {
            send::draft_discard(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::MESSAGE_SEND {
            let frame = self.frame(name, cx, input)?;
            send::send(cx, view, core, decode(name, &frame.args)?, &frame.recipients)
        } else if name == &verbs::MESSAGE_OUTCOME {
            send::outcome(cx, view, self.args(name, cx, input)?)
        } else if name == &verbs::ARCHIVE_IMPORT {
            import::run(self, cx, view, core, self.args(name, cx, input)?)
        } else {
            Err(no_such_entry(name))
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

fn decode<T: DeserializeOwned>(verb: &Name, args: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(args).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {verb} do not read as its input form")))
}

fn encode<T: Serialize>(output: &T) -> Vec<u8> {
    postcard::to_allocvec(output).expect("an output form encodes: every field is plain data")
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the mail pack has no verb, job or hook {name}"))
}

/// An entry of the skeleton that is not built yet.
fn not_built(name: &Name) -> Refusal {
    no_such_entry(name)
}
