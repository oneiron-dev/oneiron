//! The forms the verbs name. Inside they are postcard, fields in the order written here; at the door they are JSON by
//! name, and an input that holds a field its form does not have is refused.

use core_pack_api::FormWalker;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;

    pub const ARM_ARGS: Name = Name::new("timers.form.arm_args");
    pub const CHANGE_ARGS: Name = Name::new("timers.form.change_args");
    pub const TIMER_REF: Name = Name::new("timers.form.timer_ref");
    pub const TIMER_SET: Name = Name::new("timers.form.timer_set");
    pub const TIMER_SEEN: Name = Name::new("timers.form.timer_seen");
    pub const TIMER_LIST: Name = Name::new("timers.form.timer_list");
    /// The input of a firing, which the core makes: the key of the occurrence it is about.
    pub const OCCURRENCE: Name = Name::new("timers.form.occurrence");
    pub const NOTHING: Name = Name::new("timers.form.nothing");
}

/// The input of `timers.arm`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArmArgs {
    /// What the one who arms it wants to be told then.
    pub words: String,
    /// Once, every period, or at a wall time in a zone. An `Every` with no `first` is first due one period from now.
    pub when: Trigger,
}

/// The input of `timers.change`. What is left out stays as it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangeArgs {
    pub timer: Id,
    pub words: Option<String>,
    pub when: Option<Trigger>,
}

/// The input of `timers.pause`, `timers.resume`, `timers.disarm` and `timers.read`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimerRef {
    pub timer: Id,
}

/// What a timer does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    /// It fires when it is due. One that has fired for the last time stays armed, with nothing due.
    Armed,
    /// It does not fire until it is resumed.
    Paused,
    /// It does not fire, and is on no list.
    Disarmed,
}

/// What every write of a timer answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimerSet {
    pub timer: Id,
    pub state: State,
    pub next_due: Option<Moment>,
}

/// The last time a timer fired.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastFiring {
    /// When it was due.
    pub due: Moment,
    /// When it fired.
    pub at: Moment,
    /// False when the Owner said no to the wake.
    pub woken: bool,
}

/// One timer as a read shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimerSeen {
    pub timer: Id,
    /// Who armed it, and is woken.
    pub armer: Id,
    pub place: Place,
    pub words: String,
    pub when: Trigger,
    pub state: State,
    /// `None`: nothing more is due.
    pub next_due: Option<Moment>,
    /// `None`: it has not fired yet.
    pub last: Option<LastFiring>,
}

/// The output of `timers.list`: the timers of a place, the next due first and those with nothing due last. A form of
/// its own and no bare list, so that what else a place may arm can be listed beside its timers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimerList {
    pub timers: Vec<TimerSeen>,
}

/// Walks every form the declaration names, once each.
pub fn walk<W: FormWalker>(w: &mut W) {
    w.form::<ArmArgs>(names::ARM_ARGS);
    w.form::<ChangeArgs>(names::CHANGE_ARGS);
    w.form::<TimerRef>(names::TIMER_REF);
    w.form::<TimerSet>(names::TIMER_SET);
    w.form::<TimerSeen>(names::TIMER_SEEN);
    w.form::<TimerList>(names::TIMER_LIST);
    w.form::<RowKey>(names::OCCURRENCE);
    w.form::<()>(names::NOTHING);
}
