//! Wire forms of `dispatch.spawn`, `dispatch.step`, `dispatch.wake`, `dispatch.advance`, and the
//! `dispatch.seat` port.
//!
//! Field names, types, and order match the published client copies in `pack-critic-review`,
//! `pack-work-planning`, `pack-room-participation`, and `pack-agent-loop` byte for byte under
//! postcard encoding.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

pub mod names {
    use core_pack_api::base::register::Name;
    pub const SPAWN: Name = Name::new("dispatch.form.spawn");
    pub const SPAWNED: Name = Name::new("dispatch.form.spawned");
    pub const STEP: Name = Name::new("dispatch.form.step");
    pub const NOTHING: Name = Name::new("dispatch.form.nothing");
    pub const WAKE: Name = Name::new("dispatch.form.wake");
    pub const WOKEN: Name = Name::new("dispatch.form.woken");
    pub const ADVANCE: Name = Name::new("dispatch.form.advance");
    pub const ADVANCED: Name = Name::new("dispatch.form.advanced");
    pub const CURSOR_MOVE: Name = Name::new("dispatch.form.cursor_move");
    pub const CURSOR_MOVED: Name = Name::new("dispatch.form.cursor_moved");
    pub const SEAT_NOTHING: Name = Name::new("dispatch.form.seat_nothing");
    pub const SEAT_DESCRIBED: Name = Name::new("dispatch.form.seat_described");
    pub const SEAT_RUN: Name = Name::new("dispatch.form.seat_run");
    pub const SEAT_ENDED: Name = Name::new("dispatch.form.seat_ended");
    pub const SEAT_NOTE: Name = Name::new("dispatch.form.seat_note");
    pub const SEAT_NOTED: Name = Name::new("dispatch.form.seat_noted");
}

// ---- dispatch.spawn ----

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

// ---- dispatch.step work payload & private repeat record ----

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepWork {
    pub child: Id,
    pub asker: Id,
    pub agent: Id,
    pub seat: Name,
    pub definition: Id,
    pub version: u32,
    pub need: Name,
    pub prompt: RowKey,
    pub narrowing: Option<Narrowing>,
    pub parent: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StepLeft {
    pub landed: u32,
    pub seat_left: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ChildRecord {
    pub child: Id,
    pub asker: Id,
    pub parent: Option<Id>,
    pub place: Place,
    pub definition: Id,
    pub requested_version: Option<u32>,
    pub resolved_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork: Option<crate::fork_forms::ForkSeal>,
    pub agent: Id,
    pub seat: Name,
    pub need: Name,
    pub prompt: RowKey,
    pub narrowing: Option<Narrowing>,
}

// ---- dispatch.seat port forms (exact match with pack-agent-loop) ----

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

// ---- dispatch.wake & dispatch.advance ----

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakeArgs {
    pub agent: Id,
    pub cause: Cause,
    pub line: Option<RowKey>,
    pub class: Option<u8>,
    pub job: Option<u8>,
    pub from: Option<RowKey>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Woken {
    pub wake: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Advance {
    pub cause: Cause,
    pub expected: u64,
}

/// Wake target for `dispatch.advance`: either a held-task cause or a Talk room HEAD turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum AdvanceWake {
    Task { cause: Cause },
    Room { room: Id, turn: Id },
}

/// Registered wire form for `dispatch.advance` (`dispatch.form.advance`).
///
/// Accepts both `wake: { Room: { room, turn } }` / `wake: { Task: { cause } }` and legacy
/// held-task `{ cause, expected }` JSON and postcard bytes, while rejecting unknown caller fields
/// (such as caller-supplied words or history).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdvanceRequest {
    pub wake: AdvanceWake,
    pub expected: u64,
}

impl From<Advance> for AdvanceRequest {
    fn from(adv: Advance) -> Self {
        Self {
            wake: AdvanceWake::Task { cause: adv.cause },
            expected: adv.expected,
        }
    }
}

impl Serialize for AdvanceRequest {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if to.is_human_readable() {
            match &self.wake {
                AdvanceWake::Task { cause } => {
                    #[derive(Serialize)]
                    struct TaskJson<'a> {
                        cause: &'a Cause,
                        expected: u64,
                    }
                    TaskJson {
                        cause,
                        expected: self.expected,
                    }
                    .serialize(to)
                }
                AdvanceWake::Room { .. } => {
                    #[derive(Serialize)]
                    struct WakeJson<'a> {
                        wake: &'a AdvanceWake,
                        expected: u64,
                    }
                    WakeJson {
                        wake: &self.wake,
                        expected: self.expected,
                    }
                    .serialize(to)
                }
            }
        } else {
            match &self.wake {
                AdvanceWake::Task { cause } => {
                    (&cause.kind, &cause.row, self.expected).serialize(to)
                }
                AdvanceWake::Room { .. } => ("", &self.wake, self.expected).serialize(to),
            }
        }
    }
}

impl<'de> Deserialize<'de> for AdvanceRequest {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if from.is_human_readable() {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct AdvanceJson {
                #[serde(default)]
                cause: Option<Cause>,
                #[serde(default)]
                wake: Option<AdvanceWake>,
                expected: u64,
            }
            let raw = AdvanceJson::deserialize(from)?;
            let wake = match (raw.cause, raw.wake) {
                (Some(cause), None) => AdvanceWake::Task { cause },
                (None, Some(wake)) => wake,
                (Some(_), Some(_)) => {
                    return Err(serde::de::Error::custom(
                        "provide either cause or wake, not both",
                    ));
                }
                (None, None) => {
                    return Err(serde::de::Error::custom("provide either cause or wake"));
                }
            };
            return Ok(Self {
                wake,
                expected: raw.expected,
            });
        }
        struct BinaryAdvance;
        impl<'de> serde::de::Visitor<'de> for BinaryAdvance {
            type Value = AdvanceRequest;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a binary dispatch.advance request")
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                let head: String = seq
                    .next_element()?
                    .ok_or_else(|| serde::de::Error::invalid_length(0, &self))?;
                if head.is_empty() {
                    let wake: AdvanceWake = seq
                        .next_element()?
                        .ok_or_else(|| serde::de::Error::invalid_length(1, &self))?;
                    if !matches!(wake, AdvanceWake::Room { .. }) {
                        return Err(serde::de::Error::custom(
                            "tagged binary dispatch.advance must carry a Room wake",
                        ));
                    }
                    let expected: u64 = seq
                        .next_element()?
                        .ok_or_else(|| serde::de::Error::invalid_length(2, &self))?;
                    return Ok(AdvanceRequest { wake, expected });
                }
                let kind = Name::parse(&head).map_err(serde::de::Error::custom)?;
                let row: RowKey = seq
                    .next_element()?
                    .ok_or_else(|| serde::de::Error::invalid_length(1, &self))?;
                let expected: u64 = seq
                    .next_element()?
                    .ok_or_else(|| serde::de::Error::invalid_length(2, &self))?;
                Ok(AdvanceRequest {
                    wake: AdvanceWake::Task {
                        cause: Cause { kind, row },
                    },
                    expected,
                })
            }
        }
        from.deserialize_tuple(3, BinaryAdvance)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Advanced {
    pub run: Id,
    pub landed: u64,
    pub seat: SeatEnded,
}

// ---- Content-free durable cursor records and internal cursor transition forms ----

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct WakeRecord {
    pub wake: Id,
    pub agent: Id,
    pub cause: Cause,
    pub line: Option<RowKey>,
    pub class: Option<u8>,
    pub job: Option<u8>,
    pub from: Option<RowKey>,
    pub woken_by: Id,
    pub woken_at: Moment,
    pub place: Place,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum RunPhase {
    Idle {
        due_at: Moment,
        left: Option<Vec<u8>>,
    },
    Reserved {
        owner_act: Id,
        left: Option<Vec<u8>>,
    },
    Terminal {
        end: SeatEnd,
        owner_act: Option<Id>,
    },
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RunCursor {
    pub run: Id,
    pub agent: Id,
    pub place: Place,
    pub wake: Id,
    pub cause: Cause,
    pub task: Id,
    pub attempt: Id,
    pub generation: u64,
    pub landed: u64,
    pub sequence_fence: u64,
    pub phase: RunPhase,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RoomRunCursor {
    pub run: Id,
    pub agent: Id,
    pub place: Place,
    pub wake: Id,
    pub cause: Cause,
    pub room: Id,
    pub turn: Id,
    pub sources: Vec<RowKey>,
    pub generation: u64,
    pub landed: u64,
    pub sequence_fence: u64,
    pub phase: RunPhase,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum CursorRow {
    Wake(WakeRecord),
    Run(RunCursor),
    RoomRun(RoomRunCursor),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum CursorMove {
    Prepare {
        run: Id,
        agent: Id,
        wake: Id,
        cause: Cause,
        task: Id,
        attempt: Id,
        expected: u64,
        owner_act: Id,
        source: RowKey,
    },
    SettleEnded {
        run: Id,
        agent: Id,
        expected_generation: u64,
        owner_act: Id,
        end: SeatEnd,
        source: RowKey,
    },
    SettleFailed {
        run: Id,
        agent: Id,
        expected_generation: u64,
        owner_act: Id,
        word: Name,
        source: RowKey,
    },
    SettleUnknown {
        run: Id,
        agent: Id,
        expected_generation: u64,
        owner_act: Id,
        source: RowKey,
    },
    PrepareRoom {
        run: Id,
        agent: Id,
        wake: Id,
        cause: Cause,
        room: Id,
        turn: Id,
        expected: u64,
        owner_act: Id,
        sources: Vec<RowKey>,
    },
    SettleRoomEnded {
        run: Id,
        agent: Id,
        expected_generation: u64,
        owner_act: Id,
        end: SeatEnd,
        sources: Vec<RowKey>,
    },
    SettleRoomFailed {
        run: Id,
        agent: Id,
        expected_generation: u64,
        owner_act: Id,
        word: Name,
        sources: Vec<RowKey>,
    },
    SettleRoomUnknown {
        run: Id,
        agent: Id,
        expected_generation: u64,
        owner_act: Id,
        sources: Vec<RowKey>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum CursorMoved {
    Prepared {
        generation: u64,
        landed: u64,
        left: Option<Vec<u8>>,
    },
    Settled {
        landed: u64,
    },
}

pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<crate::fork_forms::SpawnInput>(names::SPAWN);
    w.form::<Spawned>(names::SPAWNED);
    w.form::<StepWork>(names::STEP);
    w.form::<()>(names::NOTHING);
    w.form::<WakeArgs>(names::WAKE);
    w.form::<Woken>(names::WOKEN);
    w.form::<AdvanceRequest>(names::ADVANCE);
    w.form::<Advanced>(names::ADVANCED);
    w.form::<CursorMove>(names::CURSOR_MOVE);
    w.form::<CursorMoved>(names::CURSOR_MOVED);
    w.form::<()>(names::SEAT_NOTHING);
    w.form::<SeatDescribed>(names::SEAT_DESCRIBED);
    w.form::<SeatRun>(names::SEAT_RUN);
    w.form::<SeatEnded>(names::SEAT_ENDED);
    w.form::<SeatNote>(names::SEAT_NOTE);
    w.form::<SeatNoted>(names::SEAT_NOTED);
}
