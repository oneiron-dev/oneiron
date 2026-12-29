//! The forms of a run: how it is spawned and woken, and the port `dispatch.seat` (the run a seat is handed, its notes,
//! its end). Every other crate that sends or reads one names this crate: `pack-agent-dispatch` is the publisher, and
//! no other crate spells a type of it. Postcard, the fields and the cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

mod fork_forms;

pub use fork_forms::{ForkArgs, SpawnInput};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Narrowing {
    pub verbs: Vec<Name>,
    pub places: Vec<Place>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpawnArgs {
    pub definition: Id,
    pub version: Option<u32>,
    pub need: Name,
    pub prompt: RowKey,
    pub narrowing: Option<Narrowing>,
    pub id: Option<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spawned {
    pub child: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MessageClass {
    Interrupt,
    Steer,
    FollowUp,
    Digest,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cause {
    pub kind: Name,
    pub row: RowKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunRef {
    OfAgent { agent: Id, n: u64 },
    Child { asker: Id, child: Id },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakeCarried {
    pub wake: Id,
    pub cause: Cause,
    pub class: MessageClass,
    pub caused_by: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChildStart {
    pub definition: Id,
    pub version: u32,
    pub need: Name,
    pub prompt: RowKey,
    pub narrowing: Option<Narrowing>,
    pub parent: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatDescribed {
    pub outside: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatRun {
    pub run: RunRef,
    pub id: Id,
    pub agent: Id,
    pub landed: u32,
    pub wakes: Vec<WakeCarried>,
    pub line: Option<RowKey>,
    pub recipe: Option<RowKey>,
    pub wrap_at: Option<Moment>,
    pub child: Option<ChildStart>,
    pub left: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SeatEnd {
    Ended,
    Parked { after_ms: u64, left: Vec<u8> },
    GaveBack,
    Failed { word: Name },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamLeft {
    pub label: Name,
    pub bytes: Vec<u8>,
    pub used_a_secret: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatEnded {
    pub end: SeatEnd,
    pub undone: Vec<Id>,
    pub streams: Vec<StreamLeft>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatNote {
    pub run: RunRef,
    pub id: Id,
    pub note: RowKey,
    pub class: MessageClass,
    pub wake: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatNoted {
    pub taken: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakeArgs {
    pub agent: Id,
    pub cause: Cause,
    pub line: Option<RowKey>,
    pub class: Option<u8>,
    pub job: Option<u8>,
    pub from: Option<RowKey>,
}

// ---- dispatch.inbox ----

/// `dispatch.inbox`: the agent whose wakes are read, the cursor the last read of them answered (none
/// at first), and how many wakes this page holds at the most (none: as many as a page takes).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InboxArgs {
    pub agent: Id,
    #[serde(default)]
    pub cursor: Vec<InboxMark>,
    pub size: Option<u32>,
}

/// How far a reader came in the wakes that one machine recorded: the moment of the last one it was
/// given, and each wake of that very moment it was given. A cursor holds one mark for each machine,
/// for a wake of another machine arrives here later than its moment: what a machine records stands in
/// the order of that machine's own clock.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InboxMark {
    pub machine: Id,
    pub at: Moment,
    pub given: Vec<Id>,
}

/// The wakes past the cursor, the oldest first, and the cursor to read on from. No wake waits: none,
/// and the cursor as it was.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InboxShown {
    pub wakes: Vec<WakeShown>,
    pub cursor: Vec<InboxMark>,
}

/// A wake that waits: its cause, how it is meant to reach the agent (`class`, a follow-up where
/// whoever asked for it said none), the row it stands on where that is not the cause's own (`from`: the
/// task of a report, the timer of a firing), and when and at which place it was recorded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakeShown {
    pub wake: Id,
    pub cause: Cause,
    pub class: MessageClass,
    pub from: Option<RowKey>,
    pub at: Moment,
    pub place: Place,
}
