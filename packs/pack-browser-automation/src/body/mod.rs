//! The compiled body of the pack `browser`: the client of a guest's driver.
//!
//! `seat`: the seat, the takeover, the site actions and the trail's read. `page`: what an agent is shown and what
//! it does on the page, each act through the port the driver answers.

mod page;
mod seat;

use crate::forms::{SeatHolder, SeatRow};
use crate::{declaration, kinds, ports, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, FarAnswer, HookOutcome, HookPoint, InputRead, LookUpVerdict, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct BrowserBody {
    declaration: Declaration,
    pin: Pin,
}

impl BrowserBody {
    pub fn new() -> BrowserBody {
        let declaration = declaration();
        let pin = declaration.pin();
        BrowserBody { declaration, pin }
    }

    fn frame(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<InputRead, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        read_input(decl, &cx.place, input)
    }

    fn args<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        decode(verb, &self.frame(verb, cx, input)?.args)
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|k| &k.name == name).expect("the declaration this body is made from holds every kind of the pack")
    }

    /// The value in force of a key of the pack: the act's, else the declared default.
    fn setting(&self, cx: &ActContext, key: &Name) -> Value {
        let declared = || self.declaration.keys.iter().find(|k| &k.name == key).map(|k| k.default.clone());
        cx.settings.get(key).cloned().or_else(declared).expect("a key the body reads is a key the pack declares")
    }

    fn switch(&self, cx: &ActContext, key: &Name) -> bool {
        self.setting(cx, key).as_bool().unwrap_or(false)
    }
}

impl Default for BrowserBody {
    fn default() -> Self {
        Self::new()
    }
}

impl CompiledBody for BrowserBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        use crate::verbs::*;
        if name == &OPEN {
            seat::open(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &CLOSE {
            seat::close(cx, view, self.args(name, cx, input)?)
        } else if name == &SEAT_READ {
            seat::read(cx, view, self.args(name, cx, input)?)
        } else if name == &TAKEOVER_OFFER {
            seat::offer(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &TAKEOVER_ASK {
            seat::show_ask(view, core, input)
        } else if name == &TAKEOVER_TAKE {
            seat::take(cx, view, core, self.args(name, cx, input)?)
        } else if name == &TAKEOVER_RELEASE {
            seat::release(cx, view, core, self.args(name, cx, input)?)
        } else if name == &SITE_ACTION_PUT {
            seat::site_action_put(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &STEP_LIST {
            seat::step_list(cx, view, core, self.args(name, cx, input)?)
        } else if name == &OBSERVE {
            page::observe(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &PICTURE_READ {
            page::picture(cx, view, core, self.args(name, cx, input)?)
        } else if name == &ACT {
            page::act(self, cx, view, core, self.args(name, cx, input)?)
        } else if PRESSES.contains(name) {
            let frame = self.frame(name, cx, input)?;
            page::press(self, name, cx, view, core, decode(name, &frame.args)?, frame.money.is_some())
        } else if name == &FILL_SECRET {
            page::fill_secret(cx, view, core, self.args(name, cx, input)?)
        } else if name == &STEP_SETTLE {
            page::settle(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &WEB_RENDER {
            page::render(core, self.args(name, cx, input)?)
        } else if name == &RECORDED_READ {
            page::recorded(cx, view, core, self.args(name, cx, input)?)
        } else {
            Err(no_such_entry(name))
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }

    /// What became of an act or a press nobody heard the answer of: the driver is asked for the receipt of that
    /// act. A receipt proves it was made. Anything else proves nothing: an input that was sent is never sent again
    /// (the old rule of the unknown outcome, FIX 8010 and FIX 10426), so this never answers "not there".
    fn read_look_up(&self, operation: &Name, answer: &FarAnswer) -> LookUpVerdict {
        let effect = operation == &ports::DRIVER_ACT || operation == &ports::DRIVER_PRESS;
        match page::receipt_of(answer).filter(|receipt| effect && receipt.outcome.is_none()) {
            Some(_) => LookUpVerdict::Taken(answer.clone()),
            None => LookUpVerdict::CannotTell,
        }
    }
}

/// The key of a seat's row: the stored id of its run's opening step, then `/seat`, so an erase of that step takes it.
fn seat_key(seat: Id) -> RowKey {
    RowKey::new(kinds::TABLE_SEAT, [&seat.to_stored()[..], b"/seat"].concat())
}

/// The keys of a seat's step states start with this: the stored id of its run, then `/step/`.
fn step_state_prefix(seat: Id) -> Vec<u8> {
    [&seat.to_stored()[..], b"/step/"].concat()
}

fn step_state_key(seat: Id, sequence: u64) -> RowKey {
    RowKey::new(kinds::TABLE_STEP_STATE, [step_state_prefix(seat), sequence.to_be_bytes().to_vec()].concat())
}

/// A seat by its id, cut to the call's place: a seat out of reach is one that is not there.
fn seat_row(cx: &ActContext, view: &dyn View, seat: Id) -> Result<(Row, SeatRow), Refusal> {
    let row = view.get(&seat_key(seat)).filter(|row| row.kind == kinds::SEAT && row.place.is_inside(&cx.place));
    row.and_then(|row| row.read_in_form::<SeatRow>().ok().map(|read| (row, read))).ok_or_else(|| Refusal::new(words::NO_SUCH_SEAT, "no browser seat with that id is shown here"))
}

/// An agent verb's first check (the old `agent_has`): the agent has the guest. While a person is awaited or
/// holds it, the verb is refused; the person who holds it is let through.
fn agent_has(cx: &ActContext, seat: &SeatRow) -> Result<(), Refusal> {
    match seat.holder {
        SeatHolder::Agent => Ok(()),
        SeatHolder::Person(person) if cx.actor.kind == HolderKind::Person && cx.actor.id == person => Ok(()),
        SeatHolder::Awaited => Err(Refusal::new(words::HELD_BY_PERSON, "a person was asked to take the browser (asked); it answers again once they hand it back")),
        SeatHolder::Person(_) => Err(Refusal::new(words::HELD_BY_PERSON, "a person has the browser (held); it answers again once they hand it back")),
        SeatHolder::Nobody => Err(Refusal::new(words::SEAT_ENDED, "the browser seat has ended")),
    }
}

/// The proved writer of the act; where Memory names none, the actor: a person as a human, anything else as an agent.
fn write_context(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    let class = if cx.actor.kind == HolderKind::Person { WriterClass::Human } else { WriterClass::Agent };
    WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class }), at: cx.at }
}

fn decode<T: DeserializeOwned>(verb: &Name, args: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(args).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {verb} do not read as its input form")))
}

fn encode<T: Serialize>(output: &T) -> Vec<u8> {
    postcard::to_allocvec(output).expect("an output form encodes: every field is plain data")
}

fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: encode(output), batch, ..Answer::default() })
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the pack browser has no verb, job or hook {name}"))
}
