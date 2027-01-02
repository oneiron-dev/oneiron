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
mod team_recipe;

pub use fork_forms::{ForkArgs, SpawnInput};
pub use team_recipe::*;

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
    /// The facet of the agent this run is of (`lab` of `@mira:lab`); `None`: the agent with no facet named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "core_pack_api::room_binding::read_tail")]
    pub facet_id: Option<String>,
    /// The model that facet names. Given only beside `facet_id`: the two are the end of the form, in this order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "core_pack_api::room_binding::read_tail")]
    pub model_slot: Option<String>,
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
    /// The facet the agent is woken as: a slug, as `talk.read.turn_facets` gives it. Two facets of one agent are two
    /// wakes of one cause; `None` is the wake of the agent itself, as before there were facets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "core_pack_api::room_binding::read_tail")]
    pub facet_id: Option<String>,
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InboxShown {
    pub wakes: Vec<WakeShown>,
    pub cursor: Vec<InboxMark>,
}

/// A wake that waits: its cause, how it is meant to reach the agent (`class`, a follow-up where
/// whoever asked for it said none), the row it stands on where that is not the cause's own (`from`: the
/// task of a report, the timer of a firing), and when and at which place it was recorded.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct WakeShown {
    pub wake: Id,
    pub cause: Cause,
    pub class: MessageClass,
    pub from: Option<RowKey>,
    pub at: Moment,
    pub place: Place,
    /// The job recorded by `dispatch.wake`, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "core_pack_api::room_binding::read_tail")]
    pub job: Option<u8>,
    /// The facet of the agent it wakes, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "core_pack_api::room_binding::read_tail")]
    pub facet_id: Option<String>,
}

impl Serialize for WakeShown {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Shown<'a> {
            wake: &'a Id,
            cause: &'a Cause,
            class: MessageClass,
            from: &'a Option<RowKey>,
            at: Moment,
            place: &'a Place,
            #[serde(skip_serializing_if = "Option::is_none")]
            job: Option<u8>,
            #[serde(skip_serializing_if = "Option::is_none")]
            facet_id: &'a Option<String>,
        }
        if self.facet_id.is_some() && !to.is_human_readable() {
            // Bytes name no field: before a facet the job is written also where there is none.
            let shown = (
                &self.wake,
                &self.cause,
                self.class,
                &self.from,
                self.at,
                &self.place,
            );
            return (shown, self.job, &self.facet_id).serialize(to);
        }
        Shown {
            wake: &self.wake,
            cause: &self.cause,
            class: self.class,
            from: &self.from,
            at: self.at,
            place: &self.place,
            job: self.job,
            facet_id: &self.facet_id,
        }
        .serialize(to)
    }
}

// Postcard has no boundary between wakes, or between the last wake and the cursor. Only a
// standalone wake can read its own tail. Keep the page's original bytes and append the jobs
// in wake order after the cursor, only if at least one wake has a job or a facet, and then the
// facets in the same way, only if at least one wake has a facet.
#[derive(Serialize, Deserialize)]
#[serde(remote = "InboxShown")]
struct InboxFields {
    wakes: Vec<WakeShown>,
    cursor: Vec<InboxMark>,
}

impl Serialize for InboxShown {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let facets = self.wakes.iter().any(|w| w.facet_id.is_some());
        let jobs = self.wakes.iter().any(|w| w.job.is_some());
        if to.is_human_readable() || !(facets || jobs) {
            return InboxFields::serialize(self, to);
        }
        let wakes: Vec<_> = self
            .wakes
            .iter()
            .map(|w| (&w.wake, &w.cause, w.class, &w.from, w.at, &w.place))
            .collect();
        let jobs: Vec<_> = self.wakes.iter().map(|w| w.job).collect();
        if !facets {
            return (wakes, &self.cursor, jobs).serialize(to);
        }
        let facets: Vec<_> = self.wakes.iter().map(|w| &w.facet_id).collect();
        (wakes, &self.cursor, jobs, facets).serialize(to)
    }
}

impl<'de> Deserialize<'de> for InboxShown {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if from.is_human_readable() {
            return InboxFields::deserialize(from);
        }
        #[derive(Deserialize)]
        struct Page {
            wakes: Vec<(Id, Cause, MessageClass, Option<RowKey>, Moment, Place)>,
            cursor: Vec<InboxMark>,
            #[serde(deserialize_with = "core_pack_api::room_binding::read_tail")]
            jobs: Vec<Option<u8>>,
            #[serde(deserialize_with = "core_pack_api::room_binding::read_tail")]
            facets: Vec<Option<String>>,
        }
        let Page {
            wakes,
            cursor,
            jobs,
            facets,
        } = Page::deserialize(from)?;
        if !jobs.is_empty() && jobs.len() != wakes.len() {
            return Err(serde::de::Error::custom("expected one job option per wake"));
        }
        if !facets.is_empty() && facets.len() != wakes.len() {
            return Err(serde::de::Error::custom(
                "expected one facet option per wake",
            ));
        }
        let mut wakes: Vec<_> = wakes
            .into_iter()
            .map(|(wake, cause, class, from, at, place)| WakeShown {
                wake,
                cause,
                class,
                from,
                at,
                place,
                job: None,
                facet_id: None,
            })
            .collect();
        for (wake, job) in wakes.iter_mut().zip(jobs) {
            wake.job = job;
        }
        for (wake, facet_id) in wakes.iter_mut().zip(facets) {
            wake.facet_id = facet_id;
        }
        Ok(Self { wakes, cursor })
    }
}
