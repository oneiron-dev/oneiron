//! The forms of the pack (postcard, fields in the order written). The forms of the port `dispatch.seat`, which this
//! seat fills, are written once, in `forms-dispatch`; their path here is this module.

use core_pack_api::FormWalker;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::BlobHash;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub use forms_dispatch::{
    CareEffort, Cause, ChildStart, CloneArchetype, ForkAnchor, ForkSettlePolicy, ForkSpec,
    HarnessWant, LaneId, LaneKey, MessageClass, Narrowing, RunRef, SeatDescribed, SeatEnd,
    SeatEnded, SeatNote, SeatNoted, SeatRun, SettleDelivery, StreamLeft, WakeCarried,
};
use core_pack_api::room_binding::read_tail;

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
    pub const CANCEL_ARGS: Name = Name::new("seatattach.form.cancel_args");
    pub const CANCELLED: Name = Name::new("seatattach.form.cancelled");
    // NAMES[agent-dispatch]: the forms of the port `dispatch.seat`.
    pub const SEAT_NOTHING: Name = Name::new("dispatch.form.seat_nothing");
    pub const SEAT_DESCRIBED: Name = Name::new("dispatch.form.seat_described");
    pub const SEAT_RUN: Name = Name::new("dispatch.form.seat_run");
    pub const SEAT_ENDED: Name = Name::new("dispatch.form.seat_ended");
    pub const SEAT_NOTE: Name = Name::new("dispatch.form.seat_note");
    pub const SEAT_NOTED: Name = Name::new("dispatch.form.seat_noted");
}

// ---- the seven verbs ----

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
    /// What kind of fork the carried try is and what it would like to run on, where its start said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "read_tail")]
    pub fork_spec: Option<ForkSpec>,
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
    /// Above 0 once the try was cancelled: its harness stops the program that works on it.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[serde(deserialize_with = "read_tail")]
    pub stop_rev: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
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
/// The first result ends the try; its bytes live in blobs, not the attachment body.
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

/// The most bytes of a cancel's reason.
pub const REASON_MAX_BYTES: usize = 200;

/// `seatattach.cancel`: the try to stop, and why in a few words (at most [`REASON_MAX_BYTES`]), which the vault keeps
/// with the try while it is carried and nowhere else.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelArgs {
    pub agent: Id,
    pub run: Id,
    pub reason: String,
}

/// `first`: false when the try had ended already, by its result or an earlier cancel (nothing changed). `stop_rev`:
/// what the try's own count of stops says now, 0 for a try that ended by itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cancelled {
    pub run: Id,
    pub first: bool,
    pub stop_rev: u64,
}

// ---- the stored row ----

/// One attachment. `by`: the person who attached (the "harness" today is that person's own calls), bound while an
/// Owner; `handed`: wakes of tries before the carried one (the cursor's base); `ended`: the last try this seat
/// ANSWERED with an end through the entry, so a repeat of its try is answered the same (its own commit was lost);
/// `unanswered`: the tries that ended here with no try of the dispatcher answered so yet (a detach ended it, or a try
/// of another run came), each kept with its end until its run's next try is answered with it, oldest first; never
/// dropped: where `seatattach.ended_kept` is set, they and the carried try stay within it, and while they fill it no new run is
/// carried. A run whose end was answered needs no id here: the dispatcher's record holds
/// it over once that try landed, and a try of the same bytes that did not land is handed the earlier answer by the
/// core (`agent-dispatch`'s names, CHANGED-6). No vault holds a row of an earlier form: the move has not shipped.
/// A field added since is left out of a row that does not use it, so a row written before reads as it did.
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
    /// The newest scheduled occurrence that ended on this seat, by where its wake stands in the inbox. Nobody retires
    /// the wake of a job's firing, so the seat remembers how far it has come: an occurrence up to here is offered no
    /// more. One place, however many occurrences ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occurrences_to: Option<InboxPlace>,
}

/// Where a wake stands in its agent's inbox, which gives the oldest first and those of one moment by their ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct InboxPlace {
    pub at: Moment,
    pub wake: Id,
}

/// The try the attachment carries: the dispatcher's request (its wakes by id alone: no cause, no waker), the wakes
/// marked taken, the harness's end and its streams' marks. `last_call`: the newest of the harness's last recorded
/// `alive` (copied in at a hand-over or a detach), ack or result, or the hand-over of the try; the lease runs from it.
/// `wrap_at`: the run's own end as the dispatcher handed it (`SeatRun::wrap_at`); once it passes with no result, the
/// next hand-over ends the try as "seat gone" whatever `alive` calls came (an ack or a result before it lands).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarriedTry {
    /// A port hand-over names its run. A child pulled from the inbox gives just its
    /// authenticated id, not the identity of its asker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<RunRef>,
    pub id: Id,
    pub wakes: Vec<Id>,
    pub taken: BTreeSet<Id>,
    pub last_call: Moment,
    pub end: Option<HarnessEnd>,
    pub streams: Vec<StreamMark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrap_at: Option<Moment>,
    /// What the dispatcher said of the fork this try is, and the lane that fork is driven on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork_spec: Option<ForkSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lane_key: Option<LaneKey>,
    /// 1 once the try was cancelled, with the reason given.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub stop_rev: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<String>,
    /// Set for a scheduled occurrence (the `run.work` wake of a job's firing, pulled from the inbox): when its wake
    /// was recorded. Nobody asked for such a try, so no dispatcher hears its end: the seat closes it itself, where
    /// its result, a cancel or a detach lands, and keeps no end of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occurrence: Option<Moment>,
}

/// An empty stream has no blob. No stream content can enter a stored answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamMark {
    pub label: Name,
    pub blob: Option<BlobHash>,
    pub byte_len: u64,
    pub used_a_secret: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkedEnd {
    pub end: SeatEnd,
    pub undone: Vec<Id>,
    pub streams: Vec<StreamMark>,
}

/// A try that ended on this seat, and its answer (ids and marks alone): every hand-over of run `id` with `landed` or
/// more is answered so. While the end is UNHEARD (in `unanswered`) `landed` is 0 and read by nobody: the run's next
/// try, whatever its `landed`, is answered with the end, which then moves to `ended` with that try's `landed`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndedTry {
    pub id: Id,
    pub landed: u32,
    pub answer: MarkedEnd,
    /// Only a child's end can be retired by the disappearance of its spawn wake.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub child: bool,
}

/// Every form the declaration names, once each.
pub fn walk<W: FormWalker>(w: &mut W) {
    w.form::<AttachArgs>(names::ATTACH_ARGS);
    w.form::<Attached>(names::ATTACHED);
    w.form::<AgentArgs>(names::AGENT_ARGS);
    w.form::<Detached>(names::DETACHED);
    w.form::<TakeArgs>(names::TAKE_ARGS);
    w.form::<WakesTaken>(names::WAKES_TAKEN);
    w.form::<AliveArgs>(names::ALIVE_ARGS);
    w.form::<Alive>(names::ALIVE);
    w.form::<AckArgs>(names::ACK_ARGS);
    w.form::<Acked>(names::ACKED);
    w.form::<ResultArgs>(names::RESULT_ARGS);
    w.form::<ResultTaken>(names::RESULT_TAKEN);
    w.form::<CancelArgs>(names::CANCEL_ARGS);
    w.form::<Cancelled>(names::CANCELLED);
    w.form::<()>(names::SEAT_NOTHING);
    w.form::<SeatDescribed>(names::SEAT_DESCRIBED);
    w.form::<SeatRun>(names::SEAT_RUN);
    w.form::<SeatEnded>(names::SEAT_ENDED);
    w.form::<SeatNote>(names::SEAT_NOTE);
    w.form::<SeatNoted>(names::SEAT_NOTED);
}

#[cfg(test)]
mod tests {
    #[test]
    fn seat_attach_form_walker_covers_every_declared_verb() {
        let mut probe = core_pack_api::FormNames::default();
        crate::forms(&mut probe);
        probe.against(&crate::declaration()).unwrap();
    }
}
