//! The forms the verbs name. Inside they are postcard, fields in the order written here; at the door they are JSON by
//! name, and an input that holds a field its form does not have is refused.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::rows::memory::{TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ArmersProgramLanguage, FormWalker};
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;

    pub const ARM_ARGS: Name = Name::new("timers.form.arm_args");
    pub const ARM_WATCH_ARGS: Name = Name::new("timers.form.arm_watch_args");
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

/// The program a watch runs at each firing: a kept program (Memory record) or a callable skill
/// (`pack-skills`) written by its armer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WatchProgram {
    Record { record: Id },
    Skill { skill: Id },
}

impl WatchProgram {
    /// The Store row key that holds this program (pinned on the due row by the Gate at arming).
    pub fn row_key(&self) -> RowKey {
        match *self {
            WatchProgram::Record { record } => RowKey::by_id(TABLE_RECORD, record),
            WatchProgram::Skill { skill } => RowKey::by_id(TABLE_ENTITY, skill),
        }
    }
}

/// The language of a watch's program.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WatchLanguage {
    Python,
    JavaScript,
    #[default]
    TypeScript,
}

impl From<WatchLanguage> for ArmersProgramLanguage {
    fn from(lang: WatchLanguage) -> Self {
        match lang {
            WatchLanguage::Python => ArmersProgramLanguage::Python,
            WatchLanguage::JavaScript => ArmersProgramLanguage::JavaScript,
            WatchLanguage::TypeScript => ArmersProgramLanguage::TypeScript,
        }
    }
}

/// What a watch last answered when it ran.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WatchAnswer {
    /// Nothing to wake for.
    Nothing,
    /// Wake the armer with these words.
    Wake { words: String },
    /// The watch's program failed or was refused with this error.
    Failed { error: String },
}

/// The input of `timers.arm_watch`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArmWatchArgs {
    /// A short label for this watch (kept on its entity row).
    pub words: String,
    /// Once, every period, or at a wall time in a zone. An `Every` with no `first` is first due one period from now.
    pub when: Trigger,
    /// The skill or kept program of the armer that runs at each firing.
    pub program: WatchProgram,
    /// The verbs the program may call, judged under the armer's Grant at each firing.
    #[serde(default)]
    pub imports: Vec<Name>,
    /// The language of the program.
    #[serde(default)]
    pub language: WatchLanguage,
    /// Optional initial value handed to the first firing.
    #[serde(default)]
    pub value: Option<String>,
}

/// The watch fields shown by `timers.read` and `timers.list`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchSeen {
    pub program: WatchProgram,
    pub language: WatchLanguage,
    pub imports: Vec<Name>,
    /// The one value carried from firing to firing (what it saw last).
    pub value: Option<String>,
    /// What the watch last answered.
    pub last_answer: Option<WatchAnswer>,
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
    /// Watch state (program, carried value, last answer); `None` for a plain timer.
    #[serde(default)]
    pub watch: Option<WatchSeen>,
    /// When it entered its `state`: the moment of the act that armed, paused, resumed or disarmed it. `None`: it did so
    /// before timers kept that moment.
    #[serde(default)]
    pub since: Option<Moment>,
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
    w.form::<ArmWatchArgs>(names::ARM_WATCH_ARGS);
    w.form::<ChangeArgs>(names::CHANGE_ARGS);
    w.form::<TimerRef>(names::TIMER_REF);
    w.form::<TimerSet>(names::TIMER_SET);
    w.form::<TimerSeen>(names::TIMER_SEEN);
    w.form::<TimerList>(names::TIMER_LIST);
    w.form::<RowKey>(names::OCCURRENCE);
    w.form::<()>(names::NOTHING);
}
