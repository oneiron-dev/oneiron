//! The rows beside a timer's own: how it is set, and its occurrences. They hold ids, moments, a zone's name and a
//! state, and no word of the timer. Each is keyed under its timer, so an erase of the timer takes them.
//!
//! They are two tables because two hands write them: people's acts write how a timer is set, a firing writes what
//! became of an occurrence. So a firing on one machine never writes over a pause made on another.

use crate::forms::{State, WatchAnswer, WatchLanguage, WatchProgram};
use crate::kinds;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// How a timer is set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Plan {
    /// What the timer's id was made of: new words are written to the same entity by it.
    pub origin: Id,
    pub armer: Id,
    pub when: Trigger,
    pub state: State,
    /// The act that set it so. Each occurrence names it: one that an earlier plan left armed on another machine wakes
    /// nobody.
    pub act: Id,
    /// Watch configuration pinned at arming time; `None` for a plain timer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watch: Option<WatchSpec>,
    /// The moment of the act that brought it into `state`; a new `when` leaves it. `None`: the timer entered its state
    /// before this was kept, and its row stands as it was written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<Moment>,
}

/// Watch configuration kept on [`Plan`]: the armer's program, language and declared imports.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct WatchSpec {
    pub program: WatchProgram,
    pub language: WatchLanguage,
    pub imports: Vec<Name>,
}

/// The watch's own row (`timers.watch`): the one value carried from firing to firing, its last
/// answer, and the length of the current failure streak (woken once at the first failure).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct WatchRow {
    pub value: Option<String>,
    pub last_answer: Option<WatchAnswer>,
    pub consecutive_failures: u32,
}

/// One occurrence of a timer. It is the cause its wake names, and `dispatch` keeps one wake for one cause: however
/// often an occurrence is tried, and on whichever machine, its armer is woken once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Occurrence {
    pub due: Moment,
    /// [`Plan::act`] of the plan it comes from.
    pub plan: Id,
    /// `None`: still to come.
    pub fired: Option<Fired>,
}

/// What became of an occurrence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Fired {
    pub at: Moment,
    pub woken: bool,
}

pub(crate) fn timer_key(timer: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, timer)
}

pub(crate) fn plan_key(timer: Id) -> RowKey {
    RowKey::new(kinds::PLAN, under(timer, b"plan"))
}

pub(crate) fn watch_key(timer: Id) -> RowKey {
    RowKey::new(kinds::WATCH, under(timer, b"watch"))
}

/// The key of the occurrence due at `due`. The keys of one timer stand in the order they are due.
pub(crate) fn occurrence_key(timer: Id, due: Moment) -> RowKey {
    RowKey::new(kinds::OCCURRENCE, under(timer, &due.0.to_be_bytes()))
}

/// `<timer>/<part>`: a key under a timer, and with no part the beginning of them all.
pub(crate) fn under(timer: Id, part: &[u8]) -> Vec<u8> {
    [timer.to_stored().as_slice(), b"/", part].concat()
}
