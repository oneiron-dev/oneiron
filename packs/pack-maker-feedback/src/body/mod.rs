//! The compiled body of the maker-feedback pack: one module per group of verbs. A body does not write (it answers
//! a batch), judges no permission and starts nothing; every row it reads is cut to the call's place.

use crate::declaration::declaration;
use crate::{kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordId, Writer, WriterClass, WriteContext, record_key};
use core_pack_api::rows::store::{Batch, KindDecl, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InputRead, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The compiled body. It holds its own declaration: its kinds and the defaults of its keys are read from the one
/// source the core carries the pack by.
#[derive(Clone, Debug)]
pub struct FeedbackBody {
    declaration: Declaration,
    pin: Pin,
}

impl FeedbackBody {
    pub fn new() -> FeedbackBody {
        let declaration = declaration();
        let pin = declaration.pin();
        FeedbackBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }

    /// The frame of an input, read as the verb's declaration says.
    fn frame(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<InputRead, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        read_input(decl, &cx.place, input)
    }

    /// The verb's own form: the arguments of the frame, read in exactly their bytes.
    fn args<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        decode(verb, &self.frame(verb, cx, input)?.args)
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|k| &k.name == name).expect("the declaration this body is made from holds every kind of the pack")
    }

    /// A Setting in force: the value the Gate handed in, else the key's default.
    fn setting(&self, cx: &ActContext, key: &Name) -> Value {
        let declared = || self.declaration.keys.iter().find(|k| &k.name == key).map(|k| k.default.clone());
        cx.settings.get(key).cloned().or_else(declared).expect("a key the body reads is a key the pack declares")
    }

    /// A switch: a value that is no Bool reads as off, the stricter side of every switch of the pack.
    fn switch(&self, cx: &ActContext, key: &Name) -> bool {
        matches!(self.setting(cx, key), Value::Bool(true))
    }

    /// A whole-number Setting; a value that is no number, or below zero, reads as the key's default.
    fn number(&self, cx: &ActContext, key: &Name) -> u64 {
        let declared = || self.declaration.keys.iter().find(|k| &k.name == key).and_then(|k| k.default.as_int());
        self.setting(cx, key).as_int().filter(|n| *n >= 0).or_else(declared).and_then(|n| u64::try_from(n).ok()).unwrap_or(0)
    }
}

impl Default for FeedbackBody {
    fn default() -> FeedbackBody {
        FeedbackBody::new()
    }
}

impl CompiledBody for FeedbackBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(no_such_entry(name))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

/// A maker's id: the hub its things come from (`hubs.origin` names the hub of a package). An Owner binds an
/// address to this id with `feedback.maker.bind`.
pub fn maker_of_hub(hub: Id) -> Id {
    Id::of(purposes::MAKER, &[&hub.to_stored()])
}

/// The key of a bundle's (a batch's) record: the row a caller that may be held names in `ActInput::binds`.
pub fn bundle_record_key(bundle: Id) -> RowKey {
    record_key(RecordId(bundle))
}

/// The key of the state of a record's send: the record's own key, then `/delivery`, so the record's erase and
/// delete take it (the kind's `erased_with`).
pub fn delivery_key(record: &RowKey) -> RowKey {
    RowKey::new(kinds::TABLE_DELIVERY, [record.key.as_slice(), b"/delivery"].concat())
}

/// What Memory's write is told of the writer: the proved writer where the core tells one, else the proved actor.
fn write_context(cx: &ActContext, core: &dyn CoreCalls, class: WriterClass) -> WriteContext {
    WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class }), at: cx.at }
}

fn decode<T: DeserializeOwned>(verb: &Name, args: &[u8]) -> Result<T, Refusal> {
    let unreadable = || Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {verb} do not read as its input form"));
    let (read, rest) = postcard::take_from_bytes::<T>(args).map_err(|_| unreadable())?;
    if rest.is_empty() { Ok(read) } else { Err(unreadable()) }
}

fn encode<T: Serialize>(output: &T) -> Vec<u8> {
    postcard::to_allocvec(output).expect("an output form encodes: every field is plain data")
}

fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: encode(output), batch, ..Answer::default() })
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the feedback pack has no verb, job or hook {name}"))
}
