//! Wire forms of `dispatch.spawn`, `dispatch.step`, `dispatch.wake`, `dispatch.advance`,
//! `dispatch.inbox`, `dispatch.team.*`, and the `dispatch.seat` port.
//!
//! The forms another pack sends or reads (a start, a wake and the whole port) stand in the crate
//! `forms-dispatch`, written once, and keep their path here. Below them stand this pack's own.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{BlobHash, RowKey};
pub use forms_dispatch::{
    Cause, ChildStart, InboxArgs, InboxMark, InboxShown, MessageClass, Narrowing, RunRef,
    SeatDescribed, SeatEnd, SeatEnded, SeatNote, SeatNoted, SeatRun, SpawnArgs, Spawned,
    StreamLeft, TeamApprovalCard, TeamCallerBounds, TeamConvergence, TeamDecisionMode,
    TeamLaunchArgs, TeamLaunched, TeamOutcomeAnchor, TeamOutcomeArgs, TeamOutcomeInput,
    TeamOutcomeRecorded, TeamPromise, TeamRecipe, TeamRoleCard, TeamRoleSlip, TeamRoleSpawned,
    TeamRoleSpec, TeamValidateArgs, TeamValidationReport, WakeArgs, WakeCarried, WakeShown,
};
use serde::{Deserialize, Serialize};

pub mod names {
    use core_pack_api::base::register::Name;
    pub const SPAWN: Name = Name::new("dispatch.form.spawn");
    pub const SPAWNED: Name = Name::new("dispatch.form.spawned");
    pub const TEAM_VALIDATE: Name = Name::new("dispatch.form.team_validate");
    pub const TEAM_VALIDATION_REPORT: Name = Name::new("dispatch.form.team_validation_report");
    pub const TEAM_LAUNCH: Name = Name::new("dispatch.form.team_launch");
    pub const TEAM_LAUNCHED: Name = Name::new("dispatch.form.team_launched");
    pub const TEAM_RECORD_OUTCOME: Name = Name::new("dispatch.form.team_record_outcome");
    pub const TEAM_OUTCOME_RECORDED: Name = Name::new("dispatch.form.team_outcome_recorded");
    pub const STEP: Name = Name::new("dispatch.form.step");
    pub const NOTHING: Name = Name::new("dispatch.form.nothing");
    pub const WAKE: Name = Name::new("dispatch.form.wake");
    pub const WOKEN: Name = Name::new("dispatch.form.woken");
    pub const ADVANCE: Name = Name::new("dispatch.form.advance");
    pub const ADVANCED: Name = Name::new("dispatch.form.advanced");
    pub const CURSOR_MOVE: Name = Name::new("dispatch.form.cursor_move");
    pub const CURSOR_MOVED: Name = Name::new("dispatch.form.cursor_moved");
    pub const INBOX: Name = Name::new("dispatch.form.inbox");
    pub const INBOX_SHOWN: Name = Name::new("dispatch.form.inbox_shown");
    pub const EXHAUST: Name = Name::new("dispatch.form.exhaust");
    pub const EXHAUST_SHOWN: Name = Name::new("dispatch.form.exhaust_shown");
    pub const SEAT_INFO: Name = Name::new("dispatch.form.seat_info");
    pub const SEAT_NOTHING: Name = Name::new("dispatch.form.seat_nothing");
    pub const SEAT_DESCRIBED: Name = Name::new("dispatch.form.seat_described");
    pub const SEAT_RUN: Name = Name::new("dispatch.form.seat_run");
    pub const SEAT_ENDED: Name = Name::new("dispatch.form.seat_ended");
    pub const SEAT_NOTE: Name = Name::new("dispatch.form.seat_note");
    pub const SEAT_NOTED: Name = Name::new("dispatch.form.seat_noted");
    /// The core's two forms of `checkin.notifier`, as the core declares them.
    pub use core_pack_api::notifier::{DELIVERY as CHECKIN_DELIVERY, NOTICE as CHECKIN_NOTICE};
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
    pub undone: Vec<Id>,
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

/// Durable references only. Neither the prompts nor the promises are copied into a run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TeamRunRecord {
    pub team_run: Id,
    pub asker: Id,
    pub place: Place,
    pub recipe_hash: [u8; 32],
    pub who_decides: TeamDecisionMode,
    pub total_budget_ceiling: Option<u64>,
    pub spawned: Vec<TeamRoleSpawned>,
    pub at: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TeamOutcomeRecord {
    pub outcome: Id,
    pub team_run: Id,
    pub recorded_by: Id,
    pub anchor: TeamOutcomeAnchor,
    pub reliability: u32,
    pub edit_cost: u32,
    pub succeeded: bool,
    pub at: Moment,
}

/// The try number is the count after settlement (`Advanced.landed`), starting at one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExhaustArgs {
    pub agent: Id,
    pub run: Id,
    pub landed: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExhaustShown {
    pub streams: Vec<StreamLeft>,
    pub undone: Vec<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StreamMark {
    pub label: Name,
    pub blob: Option<BlobHash>,
    pub byte_len: u64,
    pub used_a_secret: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ExhaustRow {
    pub attempt: ExhaustArgs,
    pub streams: Vec<StreamMark>,
    pub undone: Vec<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatInfoArgs {
    pub agent: Id,
}

// ---- dispatch.wake & dispatch.advance ----

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Woken {
    pub wake: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Advance {
    pub cause: Cause,
    pub expected: u64,
}

/// Wake target for `dispatch.advance`: a held-task cause, a Talk room HEAD turn, or the delivery of
/// an edit request on a note.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum AdvanceWake {
    Task {
        cause: Cause,
    },
    Room {
        room: Id,
        turn: Id,
    },
    Note {
        delivery_id: Id,
        request: Id,
        note: Id,
    },
}

/// Registered wire form for `dispatch.advance` (`dispatch.form.advance`).
///
/// Accepts `wake: { Room: { room, turn } }`, `wake: { Note: { delivery_id, request, note } }`,
/// `wake: { Task: { cause } }` and legacy
/// held-task `{ cause, expected }` JSON and postcard bytes, while rejecting unknown caller fields
/// (such as caller-supplied words or history).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdvanceRequest {
    pub wake: AdvanceWake,
    pub expected: u64,
    /// The facet whose wake of a room's turn is advanced: each facet has a run of its own. A task has none, nor has an
    /// edit request on a note.
    pub facet_id: Option<String>,
}

const ONLY_A_ROOM_HAS_A_FACET: &str =
    "a held task or a note's edit request is advanced as the agent itself, with no facet_id";

impl From<Advance> for AdvanceRequest {
    fn from(adv: Advance) -> Self {
        Self {
            wake: AdvanceWake::Task { cause: adv.cause },
            expected: adv.expected,
            facet_id: None,
        }
    }
}

impl Serialize for AdvanceRequest {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if self.facet_id.is_some() && !matches!(self.wake, AdvanceWake::Room { .. }) {
            return Err(serde::ser::Error::custom(ONLY_A_ROOM_HAS_A_FACET));
        }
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
                AdvanceWake::Room { .. } | AdvanceWake::Note { .. } => {
                    #[derive(Serialize)]
                    struct WakeJson<'a> {
                        wake: &'a AdvanceWake,
                        expected: u64,
                        #[serde(skip_serializing_if = "Option::is_none")]
                        facet_id: &'a Option<String>,
                    }
                    WakeJson {
                        wake: &self.wake,
                        expected: self.expected,
                        facet_id: &self.facet_id,
                    }
                    .serialize(to)
                }
            }
        } else {
            match &self.wake {
                AdvanceWake::Task { cause } => {
                    (&cause.kind, &cause.row, self.expected).serialize(to)
                }
                AdvanceWake::Room { .. } | AdvanceWake::Note { .. } => match &self.facet_id {
                    None => ("", &self.wake, self.expected).serialize(to),
                    facet_id => ("", &self.wake, self.expected, facet_id).serialize(to),
                },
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
                #[serde(default)]
                facet_id: Option<String>,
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
            if raw.facet_id.is_some() && !matches!(wake, AdvanceWake::Room { .. }) {
                return Err(serde::de::Error::custom(ONLY_A_ROOM_HAS_A_FACET));
            }
            return Ok(Self {
                wake,
                expected: raw.expected,
                facet_id: raw.facet_id,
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
                    if matches!(wake, AdvanceWake::Task { .. }) {
                        return Err(serde::de::Error::custom(
                            "tagged binary dispatch.advance must carry a Room or a Note wake",
                        ));
                    }
                    let expected: u64 = seq
                        .next_element()?
                        .ok_or_else(|| serde::de::Error::invalid_length(2, &self))?;
                    // Nothing after the count: no facet, as before there were any.
                    let facet_id: Option<String> = match seq.size_hint() {
                        None => None,
                        Some(_) => seq
                            .next_element()?
                            .ok_or_else(|| serde::de::Error::invalid_length(3, &self))?,
                    };
                    if facet_id.is_some() && !matches!(wake, AdvanceWake::Room { .. }) {
                        return Err(serde::de::Error::custom(ONLY_A_ROOM_HAS_A_FACET));
                    }
                    return Ok(AdvanceRequest {
                        wake,
                        expected,
                        facet_id,
                    });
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
                    facet_id: None,
                })
            }
        }
        from.deserialize_tuple(4, BinaryAdvance)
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
pub(crate) struct AskNoticeRecord {
    pub ask: Id,
    pub rung: u32,
    pub class: Name,
    pub effect: Id,
    pub held: bool,
    pub place: Place,
}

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facet_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum RunPhase {
    Idle {
        due_at: Moment,
        left: Option<Vec<u8>>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        undone: Vec<Id>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seat: Option<Name>,
    },
    Reserved {
        owner_act: Id,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seat: Option<Name>,
        /// The model of the run's facet, beside its seat: a try resumed is handed over as it was reserved.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model_slot: Option<String>,
        left: Option<Vec<u8>>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        undone: Vec<Id>,
    },
    Terminal {
        end: SeatEnd,
        owner_act: Option<Id>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        undone: Vec<Id>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seat: Option<Name>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facet_id: Option<String>,
}

/// The run of one edit request on a note. Its lineage is the note, whose erase takes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct NoteRunCursor {
    pub run: Id,
    pub agent: Id,
    pub place: Place,
    pub wake: Id,
    pub cause: Cause,
    pub delivery_id: Id,
    pub request: Id,
    pub note: Id,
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
    NoteRun(NoteRunCursor),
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
        #[serde(default)]
        seat: Option<Name>,
    },
    SettleEnded {
        run: Id,
        agent: Id,
        expected_generation: u64,
        owner_act: Id,
        ended: SeatEnded,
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
        #[serde(default)]
        seat: Option<Name>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[serde(deserialize_with = "core_pack_api::room_binding::read_tail")]
        facet_id: Option<String>,
        /// Given only beside `facet_id`, as in `SeatRun`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[serde(deserialize_with = "core_pack_api::room_binding::read_tail")]
        model_slot: Option<String>,
    },
    SettleRoomEnded {
        run: Id,
        agent: Id,
        expected_generation: u64,
        owner_act: Id,
        ended: SeatEnded,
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
    PrepareNote {
        run: Id,
        agent: Id,
        wake: Id,
        cause: Cause,
        delivery_id: Id,
        request: Id,
        note: Id,
        expected: u64,
        owner_act: Id,
        source: RowKey,
        #[serde(default)]
        seat: Option<Name>,
    },
    SettleNoteEnded {
        run: Id,
        agent: Id,
        expected_generation: u64,
        owner_act: Id,
        ended: SeatEnded,
        source: RowKey,
    },
    SettleNoteFailed {
        run: Id,
        agent: Id,
        expected_generation: u64,
        owner_act: Id,
        word: Name,
        source: RowKey,
    },
    SettleNoteUnknown {
        run: Id,
        agent: Id,
        expected_generation: u64,
        owner_act: Id,
        source: RowKey,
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
    w.form::<TeamValidateArgs>(names::TEAM_VALIDATE);
    w.form::<TeamValidationReport>(names::TEAM_VALIDATION_REPORT);
    w.form::<TeamLaunchArgs>(names::TEAM_LAUNCH);
    w.form::<TeamLaunched>(names::TEAM_LAUNCHED);
    w.form::<TeamOutcomeInput>(names::TEAM_RECORD_OUTCOME);
    w.form::<TeamOutcomeRecorded>(names::TEAM_OUTCOME_RECORDED);
    w.form::<StepWork>(names::STEP);
    w.form::<()>(names::NOTHING);
    w.form::<WakeArgs>(names::WAKE);
    w.form::<Woken>(names::WOKEN);
    w.form::<AdvanceRequest>(names::ADVANCE);
    w.form::<Advanced>(names::ADVANCED);
    w.form::<CursorMove>(names::CURSOR_MOVE);
    w.form::<CursorMoved>(names::CURSOR_MOVED);
    w.form::<InboxArgs>(names::INBOX);
    w.form::<InboxShown>(names::INBOX_SHOWN);
    w.form::<ExhaustArgs>(names::EXHAUST);
    w.form::<ExhaustShown>(names::EXHAUST_SHOWN);
    w.form::<SeatInfoArgs>(names::SEAT_INFO);
    w.form::<()>(names::SEAT_NOTHING);
    w.form::<SeatDescribed>(names::SEAT_DESCRIBED);
    w.form::<SeatRun>(names::SEAT_RUN);
    w.form::<SeatEnded>(names::SEAT_ENDED);
    w.form::<SeatNote>(names::SEAT_NOTE);
    w.form::<SeatNoted>(names::SEAT_NOTED);
    w.form::<core_pack_api::notifier::Notice>(names::CHECKIN_NOTICE);
    w.form::<core_pack_api::notifier::Delivery>(names::CHECKIN_DELIVERY);
}
