//! The compiled body of the room pack. Every entry is called by the Gate after it judged the call; a body answers
//! output bytes and a batch, and judges no permission.
//!
//! - [`claim`]: the claim line, `room.claim` and `room.release` (REWRITE of the old `rooms/mod.rs` and
//!   `retry_claim.rs`: rows that are never changed and meet as a set).
//! - [`offer`]: the offer card's five verbs and its age (REWRITE of the old `rooms/offers.rs`, `offer_settle.rs`,
//!   `offer_activity.rs`, `offer_reopen.rs`).
//! - [`hear`]: the entry that hears each new turn and asks the wakes, and the hook before `talk`'s two post verbs
//!   (REWRITE of the old `rooms/witness.rs`).
//! - [`who`]: `room.who` (REWRITE of the old `context_board/room_verbs/projection.rs`).
//! - [`turn`]: the one reading of a turn as `talk` writes it, for the four above.
//! - [`threads`]: `room.threads`, the room's threads by the rule of when a thread is live.

pub(crate) mod claim;
mod hear;
mod offer;
mod roster;
mod task;
mod threads;
mod turn;
pub(crate) mod who;

pub use offer::{card_id, card_key};
pub use turn::{StampedTurn, stamped_turn};

use crate::declaration::declaration;
use crate::posture::{Posture, PostureBar, PostureMode};
use crate::{HOOK_GUARD_SPEECH, keys, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{KindDecl, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The compiled body; it holds its own declaration.
#[derive(Clone, Debug)]
pub struct RoomBody {
    declaration: Declaration,
    pin: Pin,
}

impl RoomBody {
    pub fn new() -> RoomBody {
        let declaration = declaration();
        let pin = declaration.pin();
        RoomBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|kind| &kind.name == name).expect("the declaration holds the pack's four kinds")
    }

    /// The arguments of a verb, read strictly: a byte past the form refuses the call.
    fn args<T: DeserializeOwned>(&self, name: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let verb = self.declaration.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| no_such_entry(name))?;
        strict_decode(&read_input(verb, &cx.place, input)?.args)
    }

    /// A Setting of the pack's from the values in force; a key not handed in reads as its default.
    fn setting(&self, cx: &ActContext, key: &Name) -> Value {
        let default = || self.declaration.keys.iter().find(|decl| &decl.name == key).map_or(Value::Absent, |decl| decl.default.clone());
        cx.settings.get(key).cloned().unwrap_or_else(default)
    }

    /// A whole-number Setting; a value that does not read as a number of 0 or more reads as the default.
    fn seconds(&self, cx: &ActContext, key: &Name, default: i64) -> u64 {
        self.setting(cx, key).as_int().filter(|value| *value >= 0).unwrap_or(default) as u64
    }

    fn read_posture(mode: Value, bar: Value) -> Posture {
        Posture {
            mode: mode
                .as_name()
                .and_then(|n| PostureMode::from_setting(n.as_str()))
                .unwrap_or_default(),
            bar: bar
                .as_name()
                .and_then(|n| PostureBar::from_setting(n.as_str()))
                .unwrap_or_default(),
        }
    }

    fn posture_here(&self, cx: &ActContext) -> Posture {
        Self::read_posture(
            self.setting(cx, &keys::POSTURE),
            self.setting(cx, &keys::BAR),
        )
    }

    /// A person's value this act may not read leaves the place's value.
    fn posture(&self, cx: &ActContext, core: &dyn CoreCalls, agent: Id) -> Posture {
        let own = |key: &Name| core.setting_of_person(key, agent).unwrap_or(Value::Absent);
        self.posture_here(cx)
            .stricter(Self::read_posture(own(&keys::POSTURE), own(&keys::BAR)))
    }
}

impl Default for RoomBody {
    fn default() -> RoomBody {
        RoomBody::new()
    }
}

impl CompiledBody for RoomBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &verbs::CLAIM {
            claim::claim(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::RELEASE {
            claim::release(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::OFFER_POST {
            offer::post(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::OFFER_ANSWER {
            offer::answer(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::OFFER_VOTE {
            offer::vote(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::OFFER_REOPEN {
            offer::reopen(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::OFFER_WITHDRAW {
            offer::withdraw(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::OFFER_AGE {
            offer::age(self, cx, view, core, input)
        } else if name == &verbs::WHO {
            who::read(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::THREADS {
            threads::threads(self, cx, core, self.args(name, cx, input)?)
        } else if name == &verbs::HEARD {
            hear::heard(self, cx, view, core, input)
        } else {
            Err(no_such_entry(name))
        }
    }

    fn hook(&self, hook: &Name, cx: &ActContext, view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        if hook == &HOOK_GUARD_SPEECH { Ok(vec![hear::guard_speech(self, cx, view, point)]) } else { Err(no_such_entry(hook)) }
    }
}

/// Decodes a form and refuses any byte past it.
pub(crate) fn strict_decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    match postcard::take_from_bytes::<T>(bytes) {
        Ok((value, [])) => Ok(value),
        Ok((_, rest)) => Err(Refusal::new(words::INPUT_UNREADABLE, format!("{} bytes past the form; a caller hands in no size", rest.len()))),
        Err(_) => Err(Refusal::new(words::INPUT_UNREADABLE, "the arguments do not decode as the verb's form")),
    }
}

pub(crate) fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("the pack's forms are plain data")
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the room pack has no entry {name}"))
}

pub(crate) fn over_bound(what: &str) -> Refusal {
    Refusal::new(words::OVER_BOUND, what)
}

pub(crate) fn unreadable(what: &str) -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, what)
}

/// The id a row's key ends in: the row's own, after the ids it hangs on (a turn's key is its conversation's id and then
/// the turn's; a record's key is its id alone). `None` for a key that ends in none.
pub(crate) fn id_of_key(key: &RowKey) -> Option<Id> {
    let own = key.key.len().checked_sub(33)?;
    Id::from_stored(&key.key[own..])
}

/// Whether this act's view still shows the row of `agent` (a person or an agent is one row of Memory's entity table):
/// an existence check, which decodes nothing. An answer names the holder of a line only while it does: an agent
/// that was erased, or that this reader is not shown, is named by no answer (the old claim scrub, FIX 3520 and
/// FIX 4870, as far as a read can keep it; the stored claim row itself waits for need ROOM-N1).
pub(crate) fn shown(view: &dyn View, agent: Id) -> bool {
    view.get(&RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, agent)).is_some()
}

/// The agent a verb acts for: the PROVED ACTOR of the act, never a name from the input (a body trusts no input for
/// whose act it is). The input still names the agent; a name that is not the actor's is refused, the Owner's call
/// included: the old door let a claim go only by its own actor, and filed an offer only for the agent's own actor.
// NEED[G34]: an agent that acts through a seat is not the proved actor today (the act proves the seat's holder),
// so such an act is refused here; no agent id is read from the input "for a seat".
pub(crate) fn acts_for(cx: &ActContext, named: Id) -> Result<Id, Refusal> {
    if cx.actor.kind == HolderKind::Person && cx.actor.id == named {
        return Ok(named);
    }
    Err(Refusal::new(words::NOT_THE_ACTOR, "the input names another agent than the proved actor of this act: an agent takes and frees its own line and posts and withdraws its own card"))
}

/// Refuses a read that came back longer than its ceiling: `rows` is what a read of at most one more than
/// [`crate::forms::ROWS_READ_CEILING`] gave.
pub(crate) fn within_ceiling(rows: usize, what: &str) -> Result<(), Refusal> {
    if rows > crate::forms::ROWS_READ_CEILING { Err(over_bound(what)) } else { Ok(()) }
}

/// The writer of a row: the proved caller, by its kind.
pub(crate) fn write_context(cx: &ActContext) -> WriteContext {
    let class = match cx.actor.kind {
        HolderKind::Person => WriterClass::Human,
        HolderKind::Machine => WriterClass::Machine,
        HolderKind::Pack => WriterClass::Agent,
    };
    WriteContext { writer: Writer { id: cx.actor.id, class }, at: cx.at }
}
