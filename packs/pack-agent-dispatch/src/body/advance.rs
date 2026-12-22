//! `dispatch.advance`: lets a real task's current holder advance its own inside seat (`loop`) by
//! one expected try through the shared `seat` hand-over, backed by a content-free durable cursor
//! and a single-use reservation persisted in `dispatch.cursor` before hand-over.

use super::seat::{self, SeatHandover};
use super::wake::{
    TaskFact, TaskFactRow, memory_writer, message_class_from_u8, parse_task_fact_cause, read_wake,
    run_key,
};
use super::{decode_exact, encode};
use crate::forms::{
    Advance, AdvanceRequest, AdvanceWake, Advanced, Cause, CursorMove, CursorMoved, CursorRow,
    MessageClass, RoomRunCursor, RunCursor, RunPhase, RunRef, SeatEnd, SeatEnded, SeatRun,
    WakeCarried,
};
use crate::room::{RoomProofOutcome, prove_room_wake, turn_row_key};
use crate::{holder_run_id, kinds, outside, room_run_id, verbs, wake_id, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::conversation::TABLE_TURN;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Draft, KindDecl, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, InnerCall};
use serde::{Deserialize, Serialize};

// Exact wire projections of `tasks.get` input (`TaskRef`) and output prefix (`TaskSeen`).

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct TaskRef {
    task: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum TaskRole {
    Task,
    Goal,
    Milestone,
    Habit,
    Checkin,
    Ask,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum TaskState {
    Open,
    Assigned,
    Taken,
    Blocked,
    Unconfirmed,
    Done,
    Failed,
    Cancelled,
    Forked,
    Asked,
    Settled,
    Withdrawn,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct TaskSeenHead {
    task: Id,
    line: String,
    role: TaskRole,
    state: TaskState,
    ready: bool,
    parent: Option<Id>,
    waits_on: Vec<Id>,
    due: Option<Moment>,
    type_ref: Option<Id>,
    owner: Option<Id>,
    assignee: Option<Id>,
    holder: Option<Id>,
    attempt: Option<Id>,
}

/// Pure parameters for reserving the next try of a holder run cursor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PrepareParams {
    pub run: Id,
    pub agent: Id,
    pub place: Place,
    pub wake: Id,
    pub cause: Cause,
    pub task: Id,
    pub attempt: Id,
    pub expected: u64,
    pub owner_act: Id,
}

/// Pure single-use reservation transition on `RunCursor`.
pub(crate) fn prepare_cursor(
    existing: Option<&RunCursor>,
    params: &PrepareParams,
    now: Moment,
) -> Result<RunCursor, Refusal> {
    match existing {
        None => {
            if params.expected != 0 {
                return Err(Refusal::new(
                    words::EXPECTED_MISMATCH,
                    "first advance of a run must pass expected == 0",
                ));
            }
            Ok(RunCursor {
                run: params.run,
                agent: params.agent,
                place: params.place,
                wake: params.wake,
                cause: params.cause.clone(),
                task: params.task,
                attempt: params.attempt,
                generation: 1,
                landed: 0,
                sequence_fence: 1,
                phase: RunPhase::Reserved {
                    owner_act: params.owner_act,
                    left: None,
                },
            })
        }
        Some(cur) => {
            if cur.run != params.run
                || cur.agent != params.agent
                || cur.place != params.place
                || cur.wake != params.wake
                || cur.cause != params.cause
                || cur.task != params.task
                || cur.attempt != params.attempt
            {
                return Err(Refusal::new(
                    words::UNREADABLE,
                    "stored run cursor identity does not match the proved run",
                ));
            }
            match &cur.phase {
                RunPhase::Idle { due_at, left } => {
                    if params.expected != cur.landed || params.expected != cur.sequence_fence {
                        return Err(Refusal::new(
                            words::EXPECTED_MISMATCH,
                            "expected try count does not match the run cursor",
                        ));
                    }
                    if now < *due_at {
                        return Err(Refusal::new(
                            words::NOT_DUE,
                            "the parked run is not due yet",
                        ));
                    }
                    let next_gen = cur.generation.checked_add(1).ok_or_else(|| {
                        Refusal::new(words::RUN_ENDED, "run cursor generation exhausted")
                    })?;
                    let next_fence = cur.sequence_fence.checked_add(1).ok_or_else(|| {
                        Refusal::new(words::RUN_ENDED, "run cursor sequence fence exhausted")
                    })?;
                    Ok(RunCursor {
                        generation: next_gen,
                        sequence_fence: next_fence,
                        phase: RunPhase::Reserved {
                            owner_act: params.owner_act,
                            left: left.clone(),
                        },
                        ..cur.clone()
                    })
                }
                RunPhase::Reserved { .. } => Err(Refusal::new(
                    words::RUN_BUSY,
                    "a single-use try reservation is already active for this run",
                )),
                RunPhase::Terminal { .. } => {
                    Err(Refusal::new(words::RUN_ENDED, "this run has already ended"))
                }
                RunPhase::Unknown => Err(Refusal::new(
                    words::OUTCOME_UNKNOWN,
                    "a prior reserved attempt has an unknown outcome; refusing auto-resend",
                )),
            }
        }
    }
}

/// Pure settlement transition after `dispatch.seat.run` answered with `SeatEnded`.
pub(crate) fn settle_cursor_ended(
    cur: &RunCursor,
    expected_generation: u64,
    owner_act: Id,
    end: SeatEnd,
    now: Moment,
) -> Result<RunCursor, Refusal> {
    if cur.generation != expected_generation {
        return Err(Refusal::new(
            words::RUN_BUSY,
            "run cursor generation changed before settlement",
        ));
    }
    if !matches!(cur.phase, RunPhase::Reserved { owner_act: o, .. } if o == owner_act) {
        return Err(Refusal::new(
            words::RUN_BUSY,
            "run cursor is not reserved by this act",
        ));
    }
    let next_gen = cur
        .generation
        .checked_add(1)
        .ok_or_else(|| Refusal::new(words::RUN_ENDED, "run cursor generation exhausted"))?;
    let next_landed = cur
        .landed
        .checked_add(1)
        .ok_or_else(|| Refusal::new(words::RUN_ENDED, "run cursor landed count exhausted"))?;
    if cur.sequence_fence != next_landed {
        return Err(Refusal::new(
            words::UNREADABLE,
            "run cursor sequence fence disagrees with reserved landed count",
        ));
    }
    let phase = match end {
        SeatEnd::Parked { after_ms, left } => RunPhase::Idle {
            due_at: Moment(now.0.saturating_add(after_ms)),
            left: Some(left),
        },
        terminal @ (SeatEnd::Ended | SeatEnd::GaveBack | SeatEnd::Failed { .. }) => {
            RunPhase::Terminal {
                end: terminal,
                owner_act: None,
            }
        }
    };
    Ok(RunCursor {
        generation: next_gen,
        landed: next_landed,
        phase,
        ..cur.clone()
    })
}

/// Pure settlement transition after `dispatch.seat.run` returned a refusal.
pub(crate) fn settle_cursor_failed(
    cur: &RunCursor,
    expected_generation: u64,
    owner_act: Id,
    word: Name,
) -> Result<RunCursor, Refusal> {
    if cur.generation != expected_generation {
        return Err(Refusal::new(
            words::RUN_BUSY,
            "run cursor generation changed before failure settlement",
        ));
    }
    if !matches!(cur.phase, RunPhase::Reserved { owner_act: o, .. } if o == owner_act) {
        return Err(Refusal::new(
            words::RUN_BUSY,
            "run cursor is not reserved by this act",
        ));
    }
    let next_gen = cur
        .generation
        .checked_add(1)
        .ok_or_else(|| Refusal::new(words::RUN_ENDED, "run cursor generation exhausted"))?;
    Ok(RunCursor {
        generation: next_gen,
        phase: RunPhase::Terminal {
            end: SeatEnd::Failed { word },
            owner_act: Some(owner_act),
        },
        ..cur.clone()
    })
}

/// Pure settlement transition when a reserved attempt has no recoverable outcome.
pub(crate) fn settle_cursor_unknown(
    cur: &RunCursor,
    expected_generation: u64,
    owner_act: Id,
) -> Result<RunCursor, Refusal> {
    if cur.generation != expected_generation {
        return Err(Refusal::new(
            words::RUN_BUSY,
            "run cursor generation changed before unknown settlement",
        ));
    }
    if !matches!(cur.phase, RunPhase::Reserved { owner_act: o, .. } if o == owner_act) {
        return Err(Refusal::new(
            words::RUN_BUSY,
            "run cursor is not reserved by this act",
        ));
    }
    let next_gen = cur
        .generation
        .checked_add(1)
        .ok_or_else(|| Refusal::new(words::RUN_ENDED, "run cursor generation exhausted"))?;
    Ok(RunCursor {
        generation: next_gen,
        phase: RunPhase::Unknown,
        ..cur.clone()
    })
}

/// Pure parameters for reserving the next try of a Talk room-wake run cursor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PrepareRoomParams {
    pub run: Id,
    pub agent: Id,
    pub place: Place,
    pub wake: Id,
    pub cause: Cause,
    pub room: Id,
    pub turn: Id,
    pub sources: Vec<RowKey>,
    pub expected: u64,
    pub owner_act: Id,
}

/// Pure single-use reservation transition on `RoomRunCursor`.
pub(crate) fn prepare_room_cursor(
    existing: Option<&RoomRunCursor>,
    params: &PrepareRoomParams,
    now: Moment,
) -> Result<RoomRunCursor, Refusal> {
    if params.sources.is_empty() {
        return Err(Refusal::new(
            words::UNREADABLE,
            "room run cursor requires at least one source key",
        ));
    }
    match existing {
        None => {
            if params.expected != 0 {
                return Err(Refusal::new(
                    words::EXPECTED_MISMATCH,
                    "first advance of a run must pass expected == 0",
                ));
            }
            Ok(RoomRunCursor {
                run: params.run,
                agent: params.agent,
                place: params.place,
                wake: params.wake,
                cause: params.cause.clone(),
                room: params.room,
                turn: params.turn,
                sources: params.sources.clone(),
                generation: 1,
                landed: 0,
                sequence_fence: 1,
                phase: RunPhase::Reserved {
                    owner_act: params.owner_act,
                    left: None,
                },
            })
        }
        Some(cur) => {
            if cur.run != params.run
                || cur.agent != params.agent
                || cur.place != params.place
                || cur.wake != params.wake
                || cur.cause != params.cause
                || cur.room != params.room
                || cur.turn != params.turn
                || cur.sources != params.sources
            {
                return Err(Refusal::new(
                    words::UNREADABLE,
                    "stored room run cursor identity does not match the proved wake",
                ));
            }
            match &cur.phase {
                RunPhase::Idle { due_at, left } => {
                    if params.expected != cur.landed || params.expected != cur.sequence_fence {
                        return Err(Refusal::new(
                            words::EXPECTED_MISMATCH,
                            "expected try count does not match the room run cursor",
                        ));
                    }
                    if now < *due_at {
                        return Err(Refusal::new(
                            words::NOT_DUE,
                            "the parked room run is not due yet",
                        ));
                    }
                    let next_gen = cur.generation.checked_add(1).ok_or_else(|| {
                        Refusal::new(words::RUN_ENDED, "room run cursor generation exhausted")
                    })?;
                    let next_fence = cur.sequence_fence.checked_add(1).ok_or_else(|| {
                        Refusal::new(words::RUN_ENDED, "room run cursor sequence fence exhausted")
                    })?;
                    Ok(RoomRunCursor {
                        generation: next_gen,
                        sequence_fence: next_fence,
                        phase: RunPhase::Reserved {
                            owner_act: params.owner_act,
                            left: left.clone(),
                        },
                        ..cur.clone()
                    })
                }
                RunPhase::Reserved { .. } => Err(Refusal::new(
                    words::RUN_BUSY,
                    "a single-use try reservation is already active for this room run",
                )),
                RunPhase::Terminal { .. } => Err(Refusal::new(
                    words::RUN_ENDED,
                    "this room run has already ended",
                )),
                RunPhase::Unknown => Err(Refusal::new(
                    words::OUTCOME_UNKNOWN,
                    "a prior reserved room attempt has an unknown outcome; refusing auto-resend",
                )),
            }
        }
    }
}

/// Pure settlement transition on `RoomRunCursor` after `dispatch.seat.run` answered `SeatEnded`.
pub(crate) fn settle_room_cursor_ended(
    cur: &RoomRunCursor,
    expected_generation: u64,
    owner_act: Id,
    end: SeatEnd,
    now: Moment,
) -> Result<RoomRunCursor, Refusal> {
    if cur.generation != expected_generation {
        return Err(Refusal::new(
            words::RUN_BUSY,
            "room run cursor generation changed before settlement",
        ));
    }
    if !matches!(cur.phase, RunPhase::Reserved { owner_act: o, .. } if o == owner_act) {
        return Err(Refusal::new(
            words::RUN_BUSY,
            "room run cursor is not reserved by this act",
        ));
    }
    let next_gen = cur
        .generation
        .checked_add(1)
        .ok_or_else(|| Refusal::new(words::RUN_ENDED, "room run cursor generation exhausted"))?;
    let next_landed = cur
        .landed
        .checked_add(1)
        .ok_or_else(|| Refusal::new(words::RUN_ENDED, "room run cursor landed count exhausted"))?;
    if cur.sequence_fence != next_landed {
        return Err(Refusal::new(
            words::UNREADABLE,
            "room run cursor sequence fence disagrees with reserved landed count",
        ));
    }
    let phase = match end {
        SeatEnd::Parked { after_ms, left } => RunPhase::Idle {
            due_at: Moment(now.0.saturating_add(after_ms)),
            left: Some(left),
        },
        terminal @ (SeatEnd::Ended | SeatEnd::GaveBack | SeatEnd::Failed { .. }) => {
            RunPhase::Terminal {
                end: terminal,
                owner_act: None,
            }
        }
    };
    Ok(RoomRunCursor {
        generation: next_gen,
        landed: next_landed,
        phase,
        ..cur.clone()
    })
}

/// Pure settlement transition on `RoomRunCursor` after `dispatch.seat.run` returned a refusal.
pub(crate) fn settle_room_cursor_failed(
    cur: &RoomRunCursor,
    expected_generation: u64,
    owner_act: Id,
    word: Name,
) -> Result<RoomRunCursor, Refusal> {
    if cur.generation != expected_generation {
        return Err(Refusal::new(
            words::RUN_BUSY,
            "room run cursor generation changed before failure settlement",
        ));
    }
    if !matches!(cur.phase, RunPhase::Reserved { owner_act: o, .. } if o == owner_act) {
        return Err(Refusal::new(
            words::RUN_BUSY,
            "room run cursor is not reserved by this act",
        ));
    }
    let next_gen = cur
        .generation
        .checked_add(1)
        .ok_or_else(|| Refusal::new(words::RUN_ENDED, "room run cursor generation exhausted"))?;
    Ok(RoomRunCursor {
        generation: next_gen,
        phase: RunPhase::Terminal {
            end: SeatEnd::Failed { word },
            owner_act: Some(owner_act),
        },
        ..cur.clone()
    })
}

/// Pure settlement transition on `RoomRunCursor` when a reserved attempt has an unknown outcome.
pub(crate) fn settle_room_cursor_unknown(
    cur: &RoomRunCursor,
    expected_generation: u64,
    owner_act: Id,
) -> Result<RoomRunCursor, Refusal> {
    if cur.generation != expected_generation {
        return Err(Refusal::new(
            words::RUN_BUSY,
            "room run cursor generation changed before unknown settlement",
        ));
    }
    if !matches!(cur.phase, RunPhase::Reserved { owner_act: o, .. } if o == owner_act) {
        return Err(Refusal::new(
            words::RUN_BUSY,
            "room run cursor is not reserved by this act",
        ));
    }
    let next_gen = cur
        .generation
        .checked_add(1)
        .ok_or_else(|| Refusal::new(words::RUN_ENDED, "room run cursor generation exhausted"))?;
    Ok(RoomRunCursor {
        generation: next_gen,
        phase: RunPhase::Unknown,
        ..cur.clone()
    })
}

fn read_room_run_cursor(view: &dyn View, run: Id) -> Result<Option<RoomRunCursor>, Refusal> {
    let Some(row) = view.get(&run_key(run)) else {
        return Ok(None);
    };
    match row.read_in_form::<CursorRow>() {
        Ok(CursorRow::RoomRun(cursor)) => Ok(Some(cursor)),
        _ => Err(Refusal::new(
            words::UNREADABLE,
            "stored room run cursor in dispatch.cursor does not decode",
        )),
    }
}

fn put_room_cursor_batch(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    cursor_kind: &KindDecl,
    cursor: &RoomRunCursor,
    sources: &[RowKey],
) -> Result<core_pack_api::rows::store::Batch, Refusal> {
    if sources.is_empty() {
        return Err(Refusal::new(
            words::UNREADABLE,
            "room run cursor requires source keys",
        ));
    }
    let row = CursorRow::RoomRun(cursor.clone());
    let draft =
        Draft::in_form(run_key(cursor.run), kinds::CURSOR, cx.place, &row).map_err(|_| {
            Refusal::new(
                words::UNREADABLE,
                "room run cursor does not encode in its stored form",
            )
        })?;
    core.memory()
        .put_table_row(view, cursor_kind, &memory_writer(cx, core), draft, sources)
}

fn read_run_cursor(view: &dyn View, run: Id) -> Result<Option<RunCursor>, Refusal> {
    let Some(row) = view.get(&run_key(run)) else {
        return Ok(None);
    };
    match row.read_in_form::<CursorRow>() {
        Ok(CursorRow::Run(cursor)) => Ok(Some(cursor)),
        _ => Err(Refusal::new(
            words::UNREADABLE,
            "stored run cursor in dispatch.cursor does not decode",
        )),
    }
}

fn put_cursor_batch(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    cursor_kind: &KindDecl,
    cursor: &RunCursor,
    source: &RowKey,
) -> Result<core_pack_api::rows::store::Batch, Refusal> {
    let row = CursorRow::Run(cursor.clone());
    let draft =
        Draft::in_form(run_key(cursor.run), kinds::CURSOR, cx.place, &row).map_err(|_| {
            Refusal::new(
                words::UNREADABLE,
                "run cursor does not encode in its stored form",
            )
        })?;
    core.memory().put_table_row(
        view,
        cursor_kind,
        &memory_writer(cx, core),
        draft,
        std::slice::from_ref(source),
    )
}

/// Self-only internal cursor transition verb (`dispatch.cursor.move`).
/// External callers (agents, owners, other packs) are always refused.
pub(crate) fn run_cursor_move(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    cursor_kind: &KindDecl,
    args_bytes: &[u8],
) -> Result<Answer, Refusal> {
    if core.calling_pack().as_ref() != Some(&crate::PACK) {
        return Err(Refusal::new(
            words::NOT_ALLOWED,
            "dispatch.cursor.move may only be called internally by dispatch",
        ));
    }
    let mov: CursorMove = decode_exact(args_bytes, "the arguments of dispatch.cursor.move")?;
    let actor_id = cx.actor.person_id().ok_or_else(|| {
        Refusal::new(
            words::NOT_ALLOWED,
            "dispatch.cursor.move requires a proved person actor",
        )
    })?;
    if cx.for_whom != cx.actor {
        return Err(Refusal::new(
            words::NOT_ALLOWED,
            "dispatch.cursor.move requires actor == for_whom",
        ));
    }

    match mov {
        CursorMove::Prepare {
            run,
            agent,
            wake,
            cause,
            task,
            attempt,
            expected,
            owner_act,
            source,
        } => {
            if agent != actor_id {
                return Err(Refusal::new(
                    words::NOT_HOLDER,
                    "cursor preparation actor does not match target agent",
                ));
            }
            let existing = read_run_cursor(view, run)?;
            let params = PrepareParams {
                run,
                agent,
                place: cx.place,
                wake,
                cause,
                task,
                attempt,
                expected,
                owner_act,
            };
            let next = prepare_cursor(existing.as_ref(), &params, cx.at)?;
            let left = match &next.phase {
                RunPhase::Reserved { left, .. } => left.clone(),
                _ => None,
            };
            let batch = put_cursor_batch(cx, view, core, cursor_kind, &next, &source)?;
            Ok(Answer {
                output: encode(&CursorMoved::Prepared {
                    generation: next.generation,
                    landed: next.landed,
                    left,
                }),
                batch,
                ..Answer::default()
            })
        }
        CursorMove::SettleEnded {
            run,
            agent,
            expected_generation,
            owner_act,
            end,
            source,
        } => {
            if agent != actor_id {
                return Err(Refusal::new(
                    words::NOT_HOLDER,
                    "cursor settlement actor does not match target agent",
                ));
            }
            let cur = read_run_cursor(view, run)?
                .ok_or_else(|| Refusal::new(words::UNREADABLE, "reserved run cursor is absent"))?;
            let next = settle_cursor_ended(&cur, expected_generation, owner_act, end, cx.at)?;
            let batch = put_cursor_batch(cx, view, core, cursor_kind, &next, &source)?;
            Ok(Answer {
                output: encode(&CursorMoved::Settled {
                    landed: next.landed,
                }),
                batch,
                ..Answer::default()
            })
        }
        CursorMove::SettleFailed {
            run,
            agent,
            expected_generation,
            owner_act,
            word,
            source,
        } => {
            if agent != actor_id {
                return Err(Refusal::new(
                    words::NOT_HOLDER,
                    "cursor failure settlement actor does not match target agent",
                ));
            }
            let cur = read_run_cursor(view, run)?
                .ok_or_else(|| Refusal::new(words::UNREADABLE, "reserved run cursor is absent"))?;
            let next = settle_cursor_failed(&cur, expected_generation, owner_act, word)?;
            let batch = put_cursor_batch(cx, view, core, cursor_kind, &next, &source)?;
            Ok(Answer {
                output: encode(&CursorMoved::Settled {
                    landed: next.landed,
                }),
                batch,
                ..Answer::default()
            })
        }
        CursorMove::SettleUnknown {
            run,
            agent,
            expected_generation,
            owner_act,
            source,
        } => {
            if agent != actor_id {
                return Err(Refusal::new(
                    words::NOT_HOLDER,
                    "cursor unknown settlement actor does not match target agent",
                ));
            }
            let cur = read_run_cursor(view, run)?
                .ok_or_else(|| Refusal::new(words::UNREADABLE, "reserved run cursor is absent"))?;
            let next = settle_cursor_unknown(&cur, expected_generation, owner_act)?;
            let batch = put_cursor_batch(cx, view, core, cursor_kind, &next, &source)?;
            Ok(Answer {
                output: encode(&CursorMoved::Settled {
                    landed: next.landed,
                }),
                batch,
                ..Answer::default()
            })
        }
        CursorMove::PrepareRoom {
            run,
            agent,
            wake,
            cause,
            room,
            turn,
            expected,
            owner_act,
            sources,
        } => {
            if agent != actor_id {
                return Err(Refusal::new(
                    words::NOT_HOLDER,
                    "room cursor preparation actor does not match target agent",
                ));
            }
            let existing = read_room_run_cursor(view, run)?;
            let params = PrepareRoomParams {
                run,
                agent,
                place: cx.place,
                wake,
                cause,
                room,
                turn,
                sources: sources.clone(),
                expected,
                owner_act,
            };
            let next = prepare_room_cursor(existing.as_ref(), &params, cx.at)?;
            let left = match &next.phase {
                RunPhase::Reserved { left, .. } => left.clone(),
                _ => None,
            };
            let batch = put_room_cursor_batch(cx, view, core, cursor_kind, &next, &sources)?;
            Ok(Answer {
                output: encode(&CursorMoved::Prepared {
                    generation: next.generation,
                    landed: next.landed,
                    left,
                }),
                batch,
                ..Answer::default()
            })
        }
        CursorMove::SettleRoomEnded {
            run,
            agent,
            expected_generation,
            owner_act,
            end,
            sources,
        } => {
            if agent != actor_id {
                return Err(Refusal::new(
                    words::NOT_HOLDER,
                    "room cursor settlement actor does not match target agent",
                ));
            }
            let cur = read_room_run_cursor(view, run)?.ok_or_else(|| {
                Refusal::new(words::UNREADABLE, "reserved room run cursor is absent")
            })?;
            let next = settle_room_cursor_ended(&cur, expected_generation, owner_act, end, cx.at)?;
            let batch = put_room_cursor_batch(cx, view, core, cursor_kind, &next, &sources)?;
            Ok(Answer {
                output: encode(&CursorMoved::Settled {
                    landed: next.landed,
                }),
                batch,
                ..Answer::default()
            })
        }
        CursorMove::SettleRoomFailed {
            run,
            agent,
            expected_generation,
            owner_act,
            word,
            sources,
        } => {
            if agent != actor_id {
                return Err(Refusal::new(
                    words::NOT_HOLDER,
                    "room cursor failure settlement actor does not match target agent",
                ));
            }
            let cur = read_room_run_cursor(view, run)?.ok_or_else(|| {
                Refusal::new(words::UNREADABLE, "reserved room run cursor is absent")
            })?;
            let next = settle_room_cursor_failed(&cur, expected_generation, owner_act, word)?;
            let batch = put_room_cursor_batch(cx, view, core, cursor_kind, &next, &sources)?;
            Ok(Answer {
                output: encode(&CursorMoved::Settled {
                    landed: next.landed,
                }),
                batch,
                ..Answer::default()
            })
        }
        CursorMove::SettleRoomUnknown {
            run,
            agent,
            expected_generation,
            owner_act,
            sources,
        } => {
            if agent != actor_id {
                return Err(Refusal::new(
                    words::NOT_HOLDER,
                    "room cursor unknown settlement actor does not match target agent",
                ));
            }
            let cur = read_room_run_cursor(view, run)?.ok_or_else(|| {
                Refusal::new(words::UNREADABLE, "reserved room run cursor is absent")
            })?;
            let next = settle_room_cursor_unknown(&cur, expected_generation, owner_act)?;
            let batch = put_room_cursor_batch(cx, view, core, cursor_kind, &next, &sources)?;
            Ok(Answer {
                output: encode(&CursorMoved::Settled {
                    landed: next.landed,
                }),
                batch,
                ..Answer::default()
            })
        }
    }
}

fn call_cursor_move(
    core: &dyn CoreCalls,
    mov: &CursorMove,
) -> Result<Result<CursorMoved, core_pack_api::HeldAct>, Refusal> {
    let input = ActInput {
        args: encode(mov),
        ..ActInput::default()
    }
    .encode();
    match core.call_verb(&verbs::CURSOR_MOVE, &input) {
        InnerCall::Done(bytes) => Ok(Ok(decode_exact(
            &bytes,
            "the answer of dispatch.cursor.move",
        )?)),
        InnerCall::Held(held) => Ok(Err(held)),
        InnerCall::Refused(refusal) => Err(refusal),
        InnerCall::DoneNotAtHand(_) => Err(Refusal::new(
            words::OUTCOME_UNKNOWN,
            "dispatch.cursor.move answer is not at hand",
        )),
    }
}

fn call_tasks_get(core: &dyn CoreCalls, task: Id) -> Result<TaskSeenHead, Refusal> {
    let input = ActInput {
        args: encode(&TaskRef { task }),
        ..ActInput::default()
    }
    .encode();
    let bytes = match core.call_verb(&outside::TASKS_GET, &input) {
        InnerCall::Done(bytes) => bytes,
        InnerCall::Refused(refusal) => return Err(refusal),
        InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => {
            return Err(Refusal::new(
                words::UNREADABLE,
                "tasks.get did not return a live answer",
            ));
        }
    };
    let (seen, _) = postcard::take_from_bytes::<TaskSeenHead>(&bytes).map_err(|_| {
        Refusal::new(
            words::UNREADABLE,
            "the answer of tasks.get does not decode as TaskSeen",
        )
    })?;
    Ok(seen)
}

fn verify_unique_accepted_fact(
    cx: &ActContext,
    view: &dyn View,
    task: Id,
    attempt: Id,
    expected_cause_key: &[u8],
) -> Result<(), Refusal> {
    let prefix = [task.to_stored().as_slice(), b"/"].concat();
    let mut matches = Vec::new();
    for (key, row) in view.scan(&outside::TASKS_FACT, &prefix) {
        if row.place != cx.place {
            continue;
        }
        if row.kind != outside::TASKS_FACT {
            return Err(Refusal::new(
                words::AMBIGUOUS_FACT,
                "unexpected row kind under tasks.fact prefix",
            ));
        }
        let fact_row: TaskFactRow = row.read_in_form().map_err(|_| {
            Refusal::new(
                words::AMBIGUOUS_FACT,
                "a tasks.fact row for this task does not decode",
            )
        })?;
        if fact_row.task != task {
            return Err(Refusal::new(
                words::AMBIGUOUS_FACT,
                "a tasks.fact row under this task prefix names another task",
            ));
        }
        if let TaskFact::Accepted {
            by,
            attempt: fact_attempt,
            ..
        } = fact_row.fact
            && by == row.stamp.who
            && fact_attempt == attempt
        {
            matches.push(key);
        }
    }
    if matches.len() != 1 || matches[0].as_slice() != expected_cause_key {
        return Err(Refusal::new(
            words::AMBIGUOUS_FACT,
            "tasks.fact does not uniquely match the live accepted attempt",
        ));
    }
    Ok(())
}

fn validate_seat_ended(ended: &SeatEnded) -> Result<(), Refusal> {
    if !ended.streams.is_empty() || !ended.undone.is_empty() {
        return Err(Refusal::new(
            words::SEAT_UNREADABLE,
            "dispatch.seat.run returned unsupported streams or undone acts",
        ));
    }
    Ok(())
}

pub(crate) fn run_advance(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    cursor_kind: &KindDecl,
    args_bytes: &[u8],
) -> Result<Answer, Refusal> {
    let req: AdvanceRequest = decode_exact(args_bytes, "the arguments of dispatch.advance")?;

    // Only the agent person (or carrier keeping that person on the whole chain) may call directly —
    // never a nested body proxy, carry session, cut run, or vault-wide work actor.
    if core.called_by_a_body() || core.carry_session().is_some() || core.agent_run().is_some() {
        return Err(Refusal::new(
            words::NOT_ALLOWED,
            "dispatch.advance cannot be called from a nested body, carry session, or cut run",
        ));
    }
    let actor_id = cx.actor.person_id().ok_or_else(|| {
        Refusal::new(
            words::NOT_ALLOWED,
            "dispatch.advance must be called by a proved agent person",
        )
    })?;
    if cx.for_whom != cx.actor {
        return Err(Refusal::new(
            words::NOT_ALLOWED,
            "dispatch.advance must keep the agent person on the whole chain",
        ));
    }

    match req.wake {
        AdvanceWake::Task { cause } => run_advance_task(
            cx,
            view,
            core,
            cursor_kind,
            actor_id,
            Advance {
                cause,
                expected: req.expected,
            },
        ),
        AdvanceWake::Room { room, turn } => run_advance_room(
            cx,
            view,
            core,
            cursor_kind,
            actor_id,
            room,
            turn,
            req.expected,
        ),
    }
}

fn run_advance_task(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    cursor_kind: &KindDecl,
    actor_id: Id,
    args: Advance,
) -> Result<Answer, Refusal> {
    // Cut-run boundary: never advance a run recorded under `dispatch.child`.
    if args.cause.kind == kinds::CHILD || args.cause.row.table == kinds::CHILD {
        return Err(Refusal::new(
            words::CUT_RUN_REFUSED,
            "a cut run opened by dispatch.spawn moves only by dispatch.step",
        ));
    }

    let parsed = parse_task_fact_cause(&args.cause)?;

    // Require that `(actor, cause)` was recorded due via `dispatch.wake` before inspecting any
    // run cursor state (reveals no cursor key or progress to an unwoken caller).
    let wake = wake_id(&actor_id, &args.cause);
    let wake_rec = read_wake(view, wake)?.ok_or_else(|| {
        Refusal::new(
            words::NOT_WOKEN,
            "no wake stands for this agent and cause; call dispatch.wake first",
        )
    })?;
    if wake_rec.wake != wake
        || wake_rec.agent != actor_id
        || wake_rec.cause != args.cause
        || wake_rec.place != cx.place
    {
        return Err(Refusal::new(
            words::NOT_WOKEN,
            "stored wake record does not match this agent, cause, and place",
        ));
    }
    let wake_class = message_class_from_u8(wake_rec.class)?;

    // Verify the named `tasks.fact` row directly through the heard `tasks.fact` view.
    let fact_row_raw = view.get(&args.cause.row).ok_or_else(|| {
        Refusal::new(
            words::NOT_HOLDER,
            "the named tasks.fact row is not shown at this place",
        )
    })?;
    if fact_row_raw.kind != outside::TASKS_FACT || fact_row_raw.place != cx.place {
        return Err(Refusal::new(
            words::NOT_HOLDER,
            "the named tasks.fact row does not stand at this call place",
        ));
    }
    let fact_row: TaskFactRow = fact_row_raw.read_in_form().map_err(|_| {
        Refusal::new(
            words::UNREADABLE,
            "the named tasks.fact row does not decode",
        )
    })?;
    if fact_row.task != parsed.task {
        return Err(Refusal::new(
            words::AMBIGUOUS_FACT,
            "the named tasks.fact row does not match its key task id",
        ));
    }
    let attempt = match fact_row.fact {
        TaskFact::Accepted { by, attempt, .. }
            if by == actor_id && by == fact_row_raw.stamp.who =>
        {
            attempt
        }
        _ => {
            return Err(Refusal::new(
                words::NOT_HOLDER,
                "the named tasks.fact row is not an authentic Accepted fact for this caller",
            ));
        }
    };

    let run_id = holder_run_id(&actor_id, &fact_row_raw.place, &attempt);
    if view.get(&RowKey::by_id(kinds::CHILD, run_id)).is_some() {
        return Err(Refusal::new(
            words::CUT_RUN_REFUSED,
            "a cut run recorded under dispatch.child cannot be advanced through dispatch.advance",
        ));
    }
    let source = RowKey::by_id(TABLE_ENTITY, parsed.task);

    // Reconcile any already-committed reservation and Gate fill outcome before minting a new send.
    let prior_fill = seat::prior_seat_outcome(core, outside::LOOP_PACK)?;
    let existing = read_run_cursor(view, run_id)?;
    let resumed_reservation = if let Some(cur) = &existing {
        match &cur.phase {
            RunPhase::Reserved { owner_act, left } => {
                if *owner_act != cx.act {
                    return Err(Refusal::new(
                        words::RUN_BUSY,
                        "another act holds an active single-use reservation for this run",
                    ));
                }
                match prior_fill {
                    Some(SeatHandover::Held(held)) => return Ok(Answer::waiting_on(held)),
                    Some(SeatHandover::Ended(ended)) => {
                        if let Err(err) = validate_seat_ended(&ended) {
                            return match call_cursor_move(
                                core,
                                &CursorMove::SettleUnknown {
                                    run: run_id,
                                    agent: actor_id,
                                    expected_generation: cur.generation,
                                    owner_act: cx.act,
                                    source,
                                },
                            )? {
                                Ok(_) => Err(err),
                                Err(held) => Ok(Answer::waiting_on(held)),
                            };
                        }
                        let next = settle_cursor_ended(
                            cur,
                            cur.generation,
                            cx.act,
                            ended.end.clone(),
                            cx.at,
                        )?;
                        let batch = put_cursor_batch(cx, view, core, cursor_kind, &next, &source)?;
                        return Ok(Answer {
                            output: encode(&Advanced {
                                run: run_id,
                                landed: next.landed,
                                seat: ended,
                            }),
                            batch,
                            ..Answer::default()
                        });
                    }
                    Some(SeatHandover::Refused(refusal)) => {
                        return match call_cursor_move(
                            core,
                            &CursorMove::SettleFailed {
                                run: run_id,
                                agent: actor_id,
                                expected_generation: cur.generation,
                                owner_act: cx.act,
                                word: refusal.word.clone(),
                                source,
                            },
                        )? {
                            Ok(_) => Err(refusal),
                            Err(held) => Ok(Answer::waiting_on(held)),
                        };
                    }
                    Some(SeatHandover::Unrecoverable) => {
                        return match call_cursor_move(
                            core,
                            &CursorMove::SettleUnknown {
                                run: run_id,
                                agent: actor_id,
                                expected_generation: cur.generation,
                                owner_act: cx.act,
                                source,
                            },
                        )? {
                            Ok(_) => Err(Refusal::new(
                                words::OUTCOME_UNKNOWN,
                                "reserved attempt has no recoverable Gate outcome; refusing auto-resend",
                            )),
                            Err(held) => Ok(Answer::waiting_on(held)),
                        };
                    }
                    None => {
                        if cur.run != run_id
                            || cur.agent != actor_id
                            || cur.place != fact_row_raw.place
                            || cur.wake != wake
                            || cur.cause != args.cause
                            || cur.task != parsed.task
                            || cur.attempt != attempt
                        {
                            return Err(Refusal::new(
                                words::UNREADABLE,
                                "stored run cursor identity does not match the proved run",
                            ));
                        }
                        if cur.landed != args.expected {
                            return Err(Refusal::new(
                                words::EXPECTED_MISMATCH,
                                "expected try count does not match the reserved run cursor",
                            ));
                        }
                        if cur.landed.checked_add(1) != Some(cur.sequence_fence) {
                            return Err(Refusal::new(
                                words::UNREADABLE,
                                "reserved run cursor sequence fence disagrees with landed count",
                            ));
                        }
                        Some((cur.generation, cur.landed, left.clone()))
                    }
                }
            }
            RunPhase::Unknown => {
                if let Some(SeatHandover::Ended(ended)) = prior_fill
                    && let Err(err) = validate_seat_ended(&ended)
                {
                    return Err(err);
                }
                return Err(Refusal::new(
                    words::OUTCOME_UNKNOWN,
                    "a prior reserved attempt ended with an unknown outcome; refusing auto-resend",
                ));
            }
            RunPhase::Terminal { end, owner_act } => {
                match prior_fill {
                    Some(SeatHandover::Ended(ended))
                        if args.expected.checked_add(1) == Some(cur.landed) =>
                    {
                        validate_seat_ended(&ended)?;
                        return Ok(Answer {
                            output: encode(&Advanced {
                                run: run_id,
                                landed: cur.landed,
                                seat: ended,
                            }),
                            ..Answer::default()
                        });
                    }
                    Some(SeatHandover::Refused(refusal)) => return Err(refusal),
                    _ => {}
                }
                if *owner_act == Some(cx.act)
                    && let SeatEnd::Failed { word } = end
                {
                    return Err(Refusal::new(
                        word.clone(),
                        "dispatch.seat.run refused this reserved try",
                    ));
                }
                return Err(Refusal::new(words::RUN_ENDED, "this run has already ended"));
            }
            RunPhase::Idle { .. } => {
                if let Some(SeatHandover::Ended(ended)) = prior_fill
                    && args.expected.checked_add(1) == Some(cur.landed)
                {
                    validate_seat_ended(&ended)?;
                    return Ok(Answer {
                        output: encode(&Advanced {
                            run: run_id,
                            landed: cur.landed,
                            seat: ended,
                        }),
                        ..Answer::default()
                    });
                }
                None
            }
        }
    } else {
        None
    };

    // Fresh visit: re-read live `tasks.get` holder + attempt and verify exact unique `Accepted` fact.
    let seen = call_tasks_get(core, parsed.task)?;
    if seen.task != parsed.task {
        return Err(Refusal::new(
            words::AMBIGUOUS_FACT,
            "tasks.get returned a different task id",
        ));
    }
    if !matches!(seen.state, TaskState::Taken | TaskState::Blocked) {
        return Err(Refusal::new(
            words::STALE_ATTEMPT,
            "task is not currently held in an active attempt",
        ));
    }
    if seen.holder != Some(actor_id) {
        return Err(Refusal::new(
            words::NOT_HOLDER,
            "caller is not the current holder of this task",
        ));
    }
    if seen.attempt != Some(attempt) {
        return Err(Refusal::new(
            words::STALE_ATTEMPT,
            "cause does not match the task's current live attempt",
        ));
    }
    verify_unique_accepted_fact(cx, view, parsed.task, attempt, &args.cause.row.key)?;
    if view.get(&source).is_none() {
        return Err(Refusal::new(
            words::NOT_HOLDER,
            "the task entity is not shown to this caller",
        ));
    }

    let (reserved_generation, reserved_landed, seat_left) =
        if let Some(reserved) = resumed_reservation {
            reserved
        } else {
            // Fail fast on expected/due checks before making any write inner call.
            let preview_params = PrepareParams {
                run: run_id,
                agent: actor_id,
                place: fact_row_raw.place,
                wake,
                cause: args.cause.clone(),
                task: parsed.task,
                attempt,
                expected: args.expected,
                owner_act: cx.act,
            };
            let _ = prepare_cursor(existing.as_ref(), &preview_params, cx.at)?;

            // Persist the single-use reservation in its own committed act BEFORE handing over to the seat.
            match call_cursor_move(
                core,
                &CursorMove::Prepare {
                    run: run_id,
                    agent: actor_id,
                    wake,
                    cause: args.cause.clone(),
                    task: parsed.task,
                    attempt,
                    expected: args.expected,
                    owner_act: cx.act,
                    source: source.clone(),
                },
            )? {
                Ok(CursorMoved::Prepared {
                    generation,
                    landed,
                    left,
                }) => (generation, landed, left),
                Ok(CursorMoved::Settled { .. }) => {
                    return Err(Refusal::new(
                        words::UNREADABLE,
                        "cursor preparation returned an unexpected response",
                    ));
                }
                Err(held) => return Ok(Answer::waiting_on(held)),
            }
        };

    let seat_landed = u32::try_from(reserved_landed)
        .map_err(|_| Refusal::new(words::RUN_ENDED, "run landed count exceeds seat limit"))?;
    let seat_request = SeatRun {
        run: RunRef::OfAgent {
            agent: actor_id,
            n: 0,
        },
        id: run_id,
        agent: actor_id,
        landed: seat_landed,
        wakes: vec![WakeCarried {
            wake,
            cause: args.cause,
            class: wake_class,
            caused_by: wake_rec.woken_by,
        }],
        line: wake_rec.line,
        recipe: None,
        wrap_at: None,
        child: None,
        left: seat_left,
    };

    // Single shared private hand-over to `dispatch.seat.run`.
    match seat::run_seat(core, outside::LOOP_PACK, &seat_request)? {
        SeatHandover::Held(held) => Ok(Answer::waiting_on(held)),
        SeatHandover::Ended(ended) => {
            if let Err(err) = validate_seat_ended(&ended) {
                return match call_cursor_move(
                    core,
                    &CursorMove::SettleUnknown {
                        run: run_id,
                        agent: actor_id,
                        expected_generation: reserved_generation,
                        owner_act: cx.act,
                        source,
                    },
                )? {
                    Ok(_) => Err(err),
                    Err(held) => Ok(Answer::waiting_on(held)),
                };
            }
            match call_cursor_move(
                core,
                &CursorMove::SettleEnded {
                    run: run_id,
                    agent: actor_id,
                    expected_generation: reserved_generation,
                    owner_act: cx.act,
                    end: ended.end.clone(),
                    source,
                },
            )? {
                Ok(CursorMoved::Settled { landed }) => Ok(Answer {
                    output: encode(&Advanced {
                        run: run_id,
                        landed,
                        seat: ended,
                    }),
                    ..Answer::default()
                }),
                Ok(CursorMoved::Prepared { .. }) => Err(Refusal::new(
                    words::UNREADABLE,
                    "cursor settlement returned an unexpected response",
                )),
                Err(held) => Ok(Answer::waiting_on(held)),
            }
        }
        SeatHandover::Refused(refusal) => {
            match call_cursor_move(
                core,
                &CursorMove::SettleFailed {
                    run: run_id,
                    agent: actor_id,
                    expected_generation: reserved_generation,
                    owner_act: cx.act,
                    word: refusal.word.clone(),
                    source,
                },
            )? {
                Ok(_) => Err(refusal),
                Err(held) => Ok(Answer::waiting_on(held)),
            }
        }
        SeatHandover::Unrecoverable => {
            match call_cursor_move(
                core,
                &CursorMove::SettleUnknown {
                    run: run_id,
                    agent: actor_id,
                    expected_generation: reserved_generation,
                    owner_act: cx.act,
                    source,
                },
            )? {
                Ok(_) => Err(Refusal::new(
                    words::OUTCOME_UNKNOWN,
                    "dispatch.seat.run returned an unrecoverable outcome; refusing auto-resend",
                )),
                Err(held) => Ok(Answer::waiting_on(held)),
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_advance_room(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    cursor_kind: &KindDecl,
    actor_id: Id,
    room: Id,
    turn: Id,
    expected: u64,
) -> Result<Answer, Refusal> {
    let cause = Cause {
        kind: TABLE_TURN,
        row: turn_row_key(room, turn),
    };
    let wake = wake_id(&actor_id, &cause);
    let run_id = room_run_id(&actor_id, &cx.place, &room, &turn);
    if view.get(&RowKey::by_id(kinds::CHILD, run_id)).is_some() {
        return Err(Refusal::new(
            words::CUT_RUN_REFUSED,
            "a cut run recorded under dispatch.child cannot be advanced through dispatch.advance",
        ));
    }

    // Reconcile any already-committed reservation and Gate fill outcome before minting a new send.
    let prior_fill = seat::prior_seat_outcome(core, outside::LOOP_PACK)?;
    let existing = read_room_run_cursor(view, run_id)?;
    let resumed_reservation = if let Some(cur) = &existing {
        match &cur.phase {
            RunPhase::Reserved { owner_act, left } => {
                if *owner_act != cx.act {
                    return Err(Refusal::new(
                        words::RUN_BUSY,
                        "another act holds an active single-use reservation for this room run",
                    ));
                }
                match prior_fill {
                    Some(SeatHandover::Held(held)) => return Ok(Answer::waiting_on(held)),
                    Some(SeatHandover::Ended(ended)) => {
                        if let Err(err) = validate_seat_ended(&ended) {
                            return match call_cursor_move(
                                core,
                                &CursorMove::SettleRoomUnknown {
                                    run: run_id,
                                    agent: actor_id,
                                    expected_generation: cur.generation,
                                    owner_act: cx.act,
                                    sources: cur.sources.clone(),
                                },
                            )? {
                                Ok(_) => Err(err),
                                Err(held) => Ok(Answer::waiting_on(held)),
                            };
                        }
                        let next = settle_room_cursor_ended(
                            cur,
                            cur.generation,
                            cx.act,
                            ended.end.clone(),
                            cx.at,
                        )?;
                        let batch = put_room_cursor_batch(
                            cx,
                            view,
                            core,
                            cursor_kind,
                            &next,
                            &cur.sources,
                        )?;
                        return Ok(Answer {
                            output: encode(&Advanced {
                                run: run_id,
                                landed: next.landed,
                                seat: ended,
                            }),
                            batch,
                            ..Answer::default()
                        });
                    }
                    Some(SeatHandover::Refused(refusal)) => {
                        return match call_cursor_move(
                            core,
                            &CursorMove::SettleRoomFailed {
                                run: run_id,
                                agent: actor_id,
                                expected_generation: cur.generation,
                                owner_act: cx.act,
                                word: refusal.word.clone(),
                                sources: cur.sources.clone(),
                            },
                        )? {
                            Ok(_) => Err(refusal),
                            Err(held) => Ok(Answer::waiting_on(held)),
                        };
                    }
                    Some(SeatHandover::Unrecoverable) => {
                        return match call_cursor_move(
                            core,
                            &CursorMove::SettleRoomUnknown {
                                run: run_id,
                                agent: actor_id,
                                expected_generation: cur.generation,
                                owner_act: cx.act,
                                sources: cur.sources.clone(),
                            },
                        )? {
                            Ok(_) => Err(Refusal::new(
                                words::OUTCOME_UNKNOWN,
                                "reserved room attempt has no recoverable Gate outcome; refusing auto-resend",
                            )),
                            Err(held) => Ok(Answer::waiting_on(held)),
                        };
                    }
                    None => {
                        if cur.run != run_id
                            || cur.agent != actor_id
                            || cur.place != cx.place
                            || cur.wake != wake
                            || cur.cause != cause
                            || cur.room != room
                            || cur.turn != turn
                        {
                            return Err(Refusal::new(
                                words::UNREADABLE,
                                "stored room run cursor identity does not match the proved wake",
                            ));
                        }
                        if cur.landed != expected {
                            return Err(Refusal::new(
                                words::EXPECTED_MISMATCH,
                                "expected try count does not match the reserved room run cursor",
                            ));
                        }
                        if cur.landed.checked_add(1) != Some(cur.sequence_fence) {
                            return Err(Refusal::new(
                                words::UNREADABLE,
                                "reserved room run cursor sequence fence disagrees with landed count",
                            ));
                        }
                        Some((cur.generation, cur.landed, left.clone()))
                    }
                }
            }
            RunPhase::Unknown => {
                if let Some(SeatHandover::Ended(ended)) = prior_fill
                    && let Err(err) = validate_seat_ended(&ended)
                {
                    return Err(err);
                }
                return Err(Refusal::new(
                    words::OUTCOME_UNKNOWN,
                    "a prior reserved room attempt ended with an unknown outcome; refusing auto-resend",
                ));
            }
            RunPhase::Terminal { end, owner_act } => {
                match prior_fill {
                    Some(SeatHandover::Ended(ended))
                        if expected.checked_add(1) == Some(cur.landed) =>
                    {
                        validate_seat_ended(&ended)?;
                        return Ok(Answer {
                            output: encode(&Advanced {
                                run: run_id,
                                landed: cur.landed,
                                seat: ended,
                            }),
                            ..Answer::default()
                        });
                    }
                    Some(SeatHandover::Refused(refusal)) => return Err(refusal),
                    _ => {}
                }
                if *owner_act == Some(cx.act)
                    && let SeatEnd::Failed { word } = end
                {
                    return Err(Refusal::new(
                        word.clone(),
                        "dispatch.seat.run refused this reserved room try",
                    ));
                }
                return Err(Refusal::new(
                    words::RUN_ENDED,
                    "this room run has already ended",
                ));
            }
            RunPhase::Idle { .. } => {
                if let Some(SeatHandover::Ended(ended)) = prior_fill
                    && expected.checked_add(1) == Some(cur.landed)
                {
                    validate_seat_ended(&ended)?;
                    return Ok(Answer {
                        output: encode(&Advanced {
                            run: run_id,
                            landed: cur.landed,
                            seat: ended,
                        }),
                        ..Answer::default()
                    });
                }
                None
            }
        }
    } else {
        None
    };

    // Prove room, active HEAD (at fresh start), ordered complete messages, place, and branch via
    // Talk reads under this act. Subsequent tries stay anchored to the accepted wake while still
    // refusing hidden or withdrawn causes.
    let require_active_head = existing.is_none();
    let proved = match prove_room_wake(cx, view, core, room, turn, require_active_head)? {
        RoomProofOutcome::Proved(proved) => proved,
        RoomProofOutcome::Held(held) => return Ok(Answer::waiting_on(held)),
    };

    let (reserved_generation, reserved_landed, seat_left) =
        if let Some(reserved) = resumed_reservation {
            reserved
        } else {
            let preview_params = PrepareRoomParams {
                run: run_id,
                agent: actor_id,
                place: cx.place,
                wake,
                cause: cause.clone(),
                room,
                turn,
                sources: proved.sources.clone(),
                expected,
                owner_act: cx.act,
            };
            let _ = prepare_room_cursor(existing.as_ref(), &preview_params, cx.at)?;

            match call_cursor_move(
                core,
                &CursorMove::PrepareRoom {
                    run: run_id,
                    agent: actor_id,
                    wake,
                    cause: cause.clone(),
                    room,
                    turn,
                    expected,
                    owner_act: cx.act,
                    sources: proved.sources.clone(),
                },
            )? {
                Ok(CursorMoved::Prepared {
                    generation,
                    landed,
                    left,
                }) => (generation, landed, left),
                Ok(CursorMoved::Settled { .. }) => {
                    return Err(Refusal::new(
                        words::UNREADABLE,
                        "room cursor preparation returned an unexpected response",
                    ));
                }
                Err(held) => return Ok(Answer::waiting_on(held)),
            }
        };

    let seat_landed = u32::try_from(reserved_landed)
        .map_err(|_| Refusal::new(words::RUN_ENDED, "room run landed count exceeds seat limit"))?;
    let seat_request = SeatRun {
        run: RunRef::OfAgent {
            agent: actor_id,
            n: 0,
        },
        id: run_id,
        agent: actor_id,
        landed: seat_landed,
        wakes: vec![WakeCarried {
            wake,
            cause,
            class: MessageClass::FollowUp,
            caused_by: proved.author,
        }],
        line: None,
        recipe: None,
        wrap_at: None,
        child: None,
        left: seat_left,
    };

    // Single shared private hand-over to `dispatch.seat.run`.
    match seat::run_seat(core, outside::LOOP_PACK, &seat_request)? {
        SeatHandover::Held(held) => Ok(Answer::waiting_on(held)),
        SeatHandover::Ended(ended) => {
            if let Err(err) = validate_seat_ended(&ended) {
                return match call_cursor_move(
                    core,
                    &CursorMove::SettleRoomUnknown {
                        run: run_id,
                        agent: actor_id,
                        expected_generation: reserved_generation,
                        owner_act: cx.act,
                        sources: proved.sources,
                    },
                )? {
                    Ok(_) => Err(err),
                    Err(held) => Ok(Answer::waiting_on(held)),
                };
            }
            match call_cursor_move(
                core,
                &CursorMove::SettleRoomEnded {
                    run: run_id,
                    agent: actor_id,
                    expected_generation: reserved_generation,
                    owner_act: cx.act,
                    end: ended.end.clone(),
                    sources: proved.sources,
                },
            )? {
                Ok(CursorMoved::Settled { landed }) => Ok(Answer {
                    output: encode(&Advanced {
                        run: run_id,
                        landed,
                        seat: ended,
                    }),
                    ..Answer::default()
                }),
                Ok(CursorMoved::Prepared { .. }) => Err(Refusal::new(
                    words::UNREADABLE,
                    "room cursor settlement returned an unexpected response",
                )),
                Err(held) => Ok(Answer::waiting_on(held)),
            }
        }
        SeatHandover::Refused(refusal) => {
            match call_cursor_move(
                core,
                &CursorMove::SettleRoomFailed {
                    run: run_id,
                    agent: actor_id,
                    expected_generation: reserved_generation,
                    owner_act: cx.act,
                    word: refusal.word.clone(),
                    sources: proved.sources,
                },
            )? {
                Ok(_) => Err(refusal),
                Err(held) => Ok(Answer::waiting_on(held)),
            }
        }
        SeatHandover::Unrecoverable => {
            match call_cursor_move(
                core,
                &CursorMove::SettleRoomUnknown {
                    run: run_id,
                    agent: actor_id,
                    expected_generation: reserved_generation,
                    owner_act: cx.act,
                    sources: proved.sources,
                },
            )? {
                Ok(_) => Err(Refusal::new(
                    words::OUTCOME_UNKNOWN,
                    "dispatch.seat.run returned an unrecoverable room outcome; refusing auto-resend",
                )),
                Err(held) => Ok(Answer::waiting_on(held)),
            }
        }
    }
}
