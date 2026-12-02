//! The compiled body of the channels pack: every entry is called by the Gate with one context, a view of one
//! moment and the input's frame, and answers with output bytes and a `Batch`. A body does not write, judges no
//! permission and starts nothing.
//!
//! One module per group of verbs: [`send`] (a send and the look-up of its outcome),
//! [`read`] (the binding of a thread and the reads).

pub(crate) mod read;
mod send;

use crate::declaration::declaration;
use crate::forms::{Delivery, Described, SelectArgs, Selected, Thread};
use crate::{identity, kinds, port, purposes, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordBody, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, KindDecl, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InnerCall, Pin, PortAnswer, PortCall, Recipient, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The pack's body. It holds its own declaration: its kinds, its verbs' frames and the defaults of its keys are
/// read from the one source the core carries the pack by.
pub struct ChannelsBody {
    declaration: Declaration,
    pin: Pin,
}

impl ChannelsBody {
    pub fn new() -> ChannelsBody {
        let declaration = declaration();
        let pin = declaration.pin();
        ChannelsBody { declaration, pin }
    }

    /// The verb's own form: the arguments of the frame, read as the verb's declaration says.
    fn args<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        decode(&read_input(decl, &cx.place, input)?.args, "the arguments")
    }

    /// The verb's own form with the recipients its frame names.
    fn args_and_recipients<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<(T, Vec<Recipient>), Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        let read = read_input(decl, &cx.place, input)?;
        Ok((decode(&read.args, "the arguments")?, read.recipients))
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|k| &k.name == name).expect("the declaration this body is made from holds every kind of the pack")
    }

    /// A whole-number Setting in force; a value that is no number, or below zero, reads as the key's default.
    fn number(&self, cx: &ActContext, key: &Name) -> u64 {
        let declared = || self.declaration.keys.iter().find(|k| &k.name == key).and_then(|k| k.default.as_int());
        cx.settings.get(key).and_then(Value::as_int).or_else(declared).and_then(|n| u64::try_from(n).ok()).unwrap_or(0)
    }
}

impl Default for ChannelsBody {
    fn default() -> ChannelsBody {
        ChannelsBody::new()
    }
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the channels pack has no entry {name}"))
}

fn unreadable(what: &str) -> Refusal {
    Refusal::new(words::UNREADABLE, format!("{what} does not read as its form"))
}

fn decode<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| unreadable(what))
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn done<T: Serialize>(output: &T, batch: Batch) -> Answer {
    Answer { output: encode(output), batch, ..Answer::default() }
}

/// Who writes a row of Memory's in this act: the act's PROVED writer as the Gate's door tells it (a human, an
/// agent, or outside: a machine, the pack's own job). The body never says `Human` of its own: where no writer is
/// proved (a stand-in of a test) the row claims no person.
fn writer(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    let writer = core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Outside });
    WriteContext { writer, at: cx.at }
}

/// Who speaks in the thread at `key`: the answer of `identity.select`, asked at the thread's own place. Never data
/// a binder wrote: an admitted binding does not prove that an account may speak in a conversation. No answer (none
/// fits, the pack is not installed, the caller may not ask) is no identity: nothing is sent.
// NAMES[channel-identity]: the verb and its forms as its brief's section 2 describes them.
fn speaker(core: &dyn CoreCalls, place: Place, key: &RowKey, thread: &Thread) -> Result<Selected, Refusal> {
    let none = |why: &str| Refusal::new(words::NO_IDENTITY, format!("no identity speaks in this thread: {} answered {why}", identity::SELECT));
    let args = encode(&SelectArgs { thread: key.clone(), platform: thread.platform.clone() });
    let selected: Selected = match core.call_verb(&identity::SELECT, &ActInput { place: Some(place), args, ..ActInput::default() }.encode()) {
        InnerCall::Done(bytes) => decode(&bytes, "the answer of identity.select")?,
        InnerCall::Refused(refusal) => return Err(none(refusal.word.as_str())),
        InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => return Err(none("nothing at hand")),
    };
    // What another pack answers is data: an address reads as one, within the ceiling of an outside id.
    if selected.address.trim().is_empty() || selected.address.len() > crate::event_check::MAX_OUTSIDE_ID_BYTES || selected.address.chars().any(char::is_control) {
        return Err(unreadable("the address identity.select answered"));
    }
    Ok(selected)
}

/// The thread at `key`, as this act's view gives it, with THE THREAD'S OWN PLACE: the place its row sits at. A
/// row that is not a thread, is not shown or sits outside the call's place, and a thread whose binding row is not
/// there (it was unbound), answers as a thread that is not bound.
/// Everything a send reads and writes is cut to the thread's own place, not to the call's: a call judged at a
/// place that holds two rooms does not carry a turn of one room into the thread of the other.
/// The third answer is the version of the binding row as this act reads it: what a send's fill is bound to and
/// what its delivery keeps as its route.
fn thread_at(cx: &ActContext, view: &dyn View, key: &RowKey) -> Result<(Thread, Place, Id), Refusal> {
    let not_bound = || Refusal::new(words::NOT_BOUND, format!("no outside conversation is bound here under that key: call {} first", verbs::THREAD_BIND));
    let row = view.get(key).filter(|row| row.kind == kinds::THREAD && row.place.is_inside(&cx.place)).ok_or_else(not_bound)?;
    let contacts = read::contacts_of(&row.read::<RecordBody>().ok_or_else(not_bound)?.fields).ok_or_else(not_bound)?;
    let (to, binding) = read::binding_at(view, key, &row.place).ok_or_else(not_bound)?;
    Ok((Thread { platform: to.platform, outside: to.outside, contacts }, row.place, binding))
}

/// The delivery at `key` with the version it was read at and the place its row sits at, cut to the call's place:
/// a row out of reach answers as one that is not there.
fn delivery_at(cx: &ActContext, view: &dyn View, key: &RowKey) -> Result<(Delivery, Id, Place), Refusal> {
    let none = || Refusal::new(words::NO_SUCH_DELIVERY, "no delivery stands here under that key");
    let row = view.get(key).filter(|row| key.table == kinds::TABLE_DELIVERY && row.kind == kinds::DELIVERY && row.place.is_inside(&cx.place)).ok_or_else(none)?;
    Ok((row.read_in_form::<Delivery>().map_err(|_| unreadable("the delivery row"))?, row.version(), row.place))
}

/// The bytes of one stored id (`Id::to_stored`).
const STORED_ID_BYTES: usize = 33;

/// The fingerprint a delivery's key holds of the key of its turn or of its thread.
fn under(row: &RowKey) -> Vec<u8> {
    Id::of(purposes::DELIVERY_KEY, &[row.table.as_str().as_bytes(), &row.key]).to_stored().to_vec()
}

/// The prefix of the keys of every delivery of `turn`, or of `turn` into `thread`.
pub(crate) fn deliveries_under(turn: &RowKey, thread: Option<&RowKey>) -> Vec<u8> {
    [under(turn), thread.map(under).unwrap_or_default()].concat()
}

/// The key of the delivery of the send `act` of `turn` into `thread`.
fn delivery_key(turn: &RowKey, thread: &RowKey, act: Id) -> RowKey {
    RowKey::new(kinds::TABLE_DELIVERY, [deliveries_under(turn, Some(thread)).as_slice(), &act.to_stored()].concat())
}

/// The send's key of a delivery: the id of the act of its send, the last of the three ids of its row's key.
fn send_key(delivery: &RowKey) -> Result<Id, Refusal> {
    // A key of this table is exactly three stored ids; the act's is the last.
    let (ids, last) = (delivery.key.chunks_exact(STORED_ID_BYTES), delivery.key.rchunks_exact(STORED_ID_BYTES).next());
    last.filter(|_| ids.len() == 3 && ids.remainder().is_empty()).and_then(Id::from_stored).ok_or_else(|| unreadable("the delivery's key"))
}

/// One operation of the port, filled by `platform`.
fn platform_call(operation: Name, platform: &Name) -> PortCall {
    PortCall::new(port::PLATFORM, operation).filled_by(platform.clone())
}

/// What `platform` carries. A platform that is not installed, or is switched off, answers as no platform.
fn describe(core: &dyn CoreCalls, platform: &Name) -> Result<Described, Refusal> {
    match core.call_port(&platform_call(port::DESCRIBE, platform), &[], None) {
        PortAnswer::Answered(bytes) => decode(&bytes, "the platform's description"),
        other => Err(no_platform(platform, other.answered().err())),
    }
}

fn no_platform(platform: &Name, why: Option<Refusal>) -> Refusal {
    let why = why.map(|refusal| format!(" ({})", refusal.word)).unwrap_or_default();
    Refusal::new(words::NO_PLATFORM, format!("the platform {platform} does not answer here: its pack is not installed or is switched off{why}"))
}

impl CompiledBody for ChannelsBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &verbs::SEND {
            let (args, recipients) = self.args_and_recipients(name, cx, input)?;
            send::send(self, cx, view, core, args, &recipients)
        } else if name == &verbs::LOOK_UP {
            send::look_up(self, cx, view, core, input)
        } else if name == &verbs::THREAD_BIND {
            read::bind(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::READ {
            read::read(cx, view, core, self.args(name, cx, input)?)
        } else {
            Err(no_such_entry(name))
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
