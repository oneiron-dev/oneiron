//! The forms of the pack (postcard, fields in the order written), and the forms of the port `dispatch.seat` spelt
//! again exactly as `agent-dispatch`'s names file writes them (its CHANGED-6 `SeatRun` with `landed`, its CHANGED-7
//! `SeatNote` with `wake`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub mod names {
    use core_pack_api::base::register::Name;
    pub const ATTACH_ARGS: Name = Name::new("seatattach.form.attach_args");
    pub const ATTACHED: Name = Name::new("seatattach.form.attached");
    pub const AGENT_ARGS: Name = Name::new("seatattach.form.agent_args");
    pub const DETACHED: Name = Name::new("seatattach.form.detached");
    pub const TAKE_ARGS: Name = Name::new("seatattach.form.take_args");
    pub const WAKES_TAKEN: Name = Name::new("seatattach.form.wakes_taken");
    pub const ALIVE_ARGS: Name = Name::new("seatattach.form.alive_args");
    pub const ALIVE: Name = Name::new("seatattach.form.alive");
    pub const ACK_ARGS: Name = Name::new("seatattach.form.ack_args");
    pub const ACKED: Name = Name::new("seatattach.form.acked");
    pub const RESULT_ARGS: Name = Name::new("seatattach.form.result_args");
    pub const RESULT_TAKEN: Name = Name::new("seatattach.form.result_taken");
    // NAMES[agent-dispatch]: the forms of the port `dispatch.seat`.
    pub const SEAT_NOTHING: Name = Name::new("dispatch.form.seat_nothing");
    pub const SEAT_DESCRIBED: Name = Name::new("dispatch.form.seat_described");
    pub const SEAT_RUN: Name = Name::new("dispatch.form.seat_run");
    pub const SEAT_ENDED: Name = Name::new("dispatch.form.seat_ended");
    pub const SEAT_NOTE: Name = Name::new("dispatch.form.seat_note");
    pub const SEAT_NOTED: Name = Name::new("dispatch.form.seat_noted");
}

// ---- the six verbs ----

/// `seatattach.attach`: the agent (its person id), and the harness's name as the harness says it (no check of the
/// vendor or the plan, ruling (b)).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachArgs {
    pub agent: Id,
    pub harness: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attached {
    pub agent: Id,
    pub at: Moment,
}

/// `seatattach.detach`: the agent whose attachment here ends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentArgs {
    pub agent: Id,
}

/// `ended`: the run id of the try that ended as "seat gone" with the detach, if one was carried.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Detached {
    pub agent: Id,
    pub ended: Option<Id>,
}

/// `seatattach.wakes.take`: the agent, and the cursor the last take answered (0 at first).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakeArgs {
    pub agent: Id,
    pub cursor: u64,
}

/// The carried try (its run id), the ids of its wakes from the cursor on (at most `seatattach.wakes.page`), oldest
/// first, and the cursor to read on from. No try carried, or none past the cursor: no wakes, the cursor unchanged.
/// A wake's cause and class are read with `dispatch.inbox`, under its own rules of who reads: the seat keeps ids.
/// A take is a plain read: it keeps no lease (that is `seatattach.alive`) and leaves no row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakesTaken {
    pub run: Option<Id>,
    pub wakes: Vec<Id>,
    pub cursor: u64,
}

/// `seatattach.alive`: the agent, and the try (its run id) the harness works on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AliveArgs {
    pub agent: Id,
    pub run: Id,
}

/// The try is carried; `result`: whether its result has landed (a harness whose result call was HELD keeps calling
/// `alive` until this is true); `wrap_at`: the run's own deadline, from a job's wake alone. Past it an `alive` renews
/// nothing, and the next hand-over ends a try with no result as "seat gone"; a result or an ack before that hand-over
/// still lands. `None`: an ordinary run, kept alive as long as its harness calls in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alive {
    pub run: Id,
    pub result: bool,
    pub wrap_at: Option<Moment>,
}

/// `seatattach.wakes.ack`: the try (its run id) and the wakes the harness took. Before the try's result every ack
/// is a write that renews the lease (`last_call`), a repeat included; after the result an ack changes nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AckArgs {
    pub agent: Id,
    pub run: Id,
    pub wakes: Vec<Id>,
}

/// `marked`: wakes this ack marked; `taken`: wakes of the try marked in all.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Acked {
    pub run: Id,
    pub marked: u32,
    pub taken: u32,
}

/// How the harness's try ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HarnessEnd {
    Ended,
    Failed { word: Name },
}

/// `seatattach.result`: the try, how it ended, and what it left (each stream's bytes, and whether a secret was used).
/// The first result is a write that ends the try (the lease runs no more); the seat keeps each stream's mark, no
/// byte of it, until the dispatcher keeps streams (`dispatch.exhaust`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultArgs {
    pub agent: Id,
    pub run: Id,
    pub end: HarnessEnd,
    pub streams: Vec<StreamLeft>,
}

/// `first`: false when the try already held a result (a repeat changes nothing).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultTaken {
    pub run: Id,
    pub first: bool,
}

// ---- the stored row ----

/// One attachment. `by`: the person who attached (the "harness" today is that person's own calls), bound while an
/// Owner; `handed`: wakes of tries before the carried one (the cursor's base); `ended`: the last try this seat
/// ANSWERED with an end through the entry, so a repeat of its try is answered the same (its own commit was lost);
/// `unanswered`: the tries that ended here with no try of the dispatcher answered so yet (a detach ended it, or a try
/// of another run came), each kept with its end until its run's next try is answered with it, oldest first; never
/// dropped: with the carried try they stay within `seatattach.ended_kept`, and while they fill it no new run is
/// carried. A run whose end was answered needs no id here: the dispatcher's record holds
/// it over once that try landed, and a try of the same bytes that did not land is handed the earlier answer by the
/// core (`agent-dispatch`'s names, CHANGED-6). No vault holds a row of an earlier form: the move has not shipped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentRow {
    pub agent: Id,
    pub by: Id,
    pub harness: String,
    pub place: Place,
    pub attached: bool,
    pub at: Moment,
    pub handed: u64,
    pub carried: Option<CarriedTry>,
    pub ended: Option<EndedTry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unanswered: Vec<EndedTry>,
}

/// The try the attachment carries: the dispatcher's request (its wakes by id alone: no cause, no waker), the wakes
/// marked taken, the harness's end and its streams' marks. `last_call`: the newest of the harness's last recorded
/// `alive` (copied in at a hand-over or a detach), ack or result, or the hand-over of the try; the lease runs from it.
/// `wrap_at`: the run's own end as the dispatcher handed it (`SeatRun::wrap_at`); once it passes with no result, the
/// next hand-over ends the try as "seat gone" whatever `alive` calls came (an ack or a result before it lands).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarriedTry {
    pub run: RunRef,
    pub id: Id,
    pub wakes: Vec<Id>,
    pub taken: BTreeSet<Id>,
    pub last_call: Moment,
    pub end: Option<HarnessEnd>,
    pub streams: Vec<StreamMark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrap_at: Option<Moment>,
}

/// What stays of one stream the harness handed in: whether it used a secret. No byte: the dispatcher keeps no
/// stream until `dispatch.exhaust` is built, and a row of this table holds no word of content.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamMark {
    pub used_a_secret: bool,
}

/// A try that ended on this seat, and its answer (ids and marks alone): every hand-over of run `id` with `landed` or
/// more is answered so. While the end is UNHEARD (in `unanswered`) `landed` is 0 and read by nobody: the run's next
/// try, whatever its `landed`, is answered with the end, which then moves to `ended` with that try's `landed`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndedTry {
    pub id: Id,
    pub landed: u32,
    pub answer: SeatEnded,
}

// ---- NAMES[agent-dispatch]: the port `dispatch.seat` ----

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
pub struct Narrowing {
    pub verbs: Vec<Name>,
    pub places: Vec<Place>,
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

/// CHANGED-6 of `agent-dispatch`: `landed` (tries of the run that landed before this one) replaces `number`.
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

/// CHANGED-7 of `agent-dispatch`: `wake`, the wake this note is, or None for a steer by hand.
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
