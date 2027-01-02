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
    CareEffort, ClaimFence, CloneArchetype, DrivenBy, FORK_KEY, ForkAnchor, ForkKey, ForkLifecycle,
    ForkLifecycleArgs, ForkLifecycleMoved, ForkSettlePolicy, ForkSpec, ForkState, ForkSummary,
    ForksListArgs, ForksListed, HarnessWant, LaneClaimArgs, LaneClaimed, LaneId, LaneKey,
    LaneRenewArgs, LaneRenewed, LaneSettleArgs, LaneSettled, NAME_MAX_BYTES, NATIVE_REF_MAX_BYTES,
    SettleDelivery, TAKEAWAY_MAX_BYTES, WakeStrategy, fork_key, this_vault,
};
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
    pub const FORKS_LIST: Name = Name::new("dispatch.form.forks_list");
    pub const FORKS_LISTED: Name = Name::new("dispatch.form.forks_listed");
    pub const LANE_CLAIM: Name = Name::new("dispatch.form.lane_claim");
    pub const LANE_CLAIMED: Name = Name::new("dispatch.form.lane_claimed");
    pub const LANE_RENEW: Name = Name::new("dispatch.form.lane_renew");
    pub const LANE_RENEWED: Name = Name::new("dispatch.form.lane_renewed");
    pub const LANE_SETTLE: Name = Name::new("dispatch.form.lane_settle");
    pub const LANE_SETTLED: Name = Name::new("dispatch.form.lane_settled");
    pub const FORK_TRANSITION: Name = Name::new("dispatch.form.fork_transition");
    pub const FORK_MOVED: Name = Name::new("dispatch.form.fork_moved");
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
    /// Queued after the fork's seal, past the bytes of this form (`StepWork::queued`).
    #[serde(skip)]
    pub fork_spec: Option<ForkSpec>,
}

impl StepWork {
    /// The bytes of the queue. Work that names no fork keeps the bytes it always had, and so does a fork without a
    /// spec. A spec comes only with a sealed fork.
    pub(crate) fn queued(&self, seal: Option<&crate::fork_forms::ForkSeal>) -> Vec<u8> {
        use crate::body::encode;
        match (seal, &self.fork_spec) {
            (None, _) => encode(self),
            (Some(seal), None) => encode(&(self, seal)),
            (Some(seal), Some(spec)) => encode(&(self, seal, spec)),
        }
    }

    pub(crate) fn of_queue(
        bytes: &[u8],
    ) -> Result<StepWork, core_pack_api::base::register::Refusal> {
        use crate::body::decode_exact;
        use crate::fork_forms::ForkSeal;
        let what = "the queued bytes of dispatch.step";
        decode_exact::<StepWork>(bytes, what)
            .or_else(|_| decode_exact::<(StepWork, ForkSeal)>(bytes, what).map(|(work, _)| work))
            .or_else(|_| {
                let (mut work, _, spec): (StepWork, ForkSeal, ForkSpec) =
                    decode_exact(bytes, what)?;
                work.fork_spec = Some(spec);
                Ok(work)
            })
    }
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork_spec: Option<ForkSpec>,
}

/// One lane of a being and the fork that stands on it. It is made by the first claim of the lane, or by the first try
/// of the child that is the fork. Only its takeaway is anybody's words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ForkRecord {
    pub fork: ForkKey,
    pub lane: LaneKey,
    pub child: Option<Id>,
    pub parent: Option<Id>,
    pub spec: ForkSpec,
    pub state: ForkState,
    pub home_term: u64,
    /// One more each time the lane changes hands.
    pub generation: u64,
    /// One more each time somebody stops whoever drives it.
    pub stop_rev: u64,
    /// One more for each arrival while another drives it.
    pub queue_rev: u64,
    pub claim: Option<LaneClaim>,
    pub woken_by: Option<WakeStrategy>,
    pub native_thread_ref: Option<String>,
    pub cursor: Option<String>,
    pub takeaway: Option<String>,
    pub deliverable: Option<RowKey>,
    pub at: Moment,
}

/// `queue_rev` is the lane's at the claim: what came after it is due when the claim settles.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LaneClaim {
    pub run_id: Id,
    pub fork_incarnation: u64,
    pub queue_rev: u64,
    pub expires_at: Moment,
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
    w.form::<ForksListArgs>(names::FORKS_LIST);
    w.form::<ForksListed>(names::FORKS_LISTED);
    w.form::<LaneClaimArgs>(names::LANE_CLAIM);
    w.form::<LaneClaimed>(names::LANE_CLAIMED);
    w.form::<LaneRenewArgs>(names::LANE_RENEW);
    w.form::<LaneRenewed>(names::LANE_RENEWED);
    w.form::<LaneSettleArgs>(names::LANE_SETTLE);
    w.form::<LaneSettled>(names::LANE_SETTLED);
    w.form::<ForkLifecycleArgs>(names::FORK_TRANSITION);
    w.form::<ForkLifecycleMoved>(names::FORK_MOVED);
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
