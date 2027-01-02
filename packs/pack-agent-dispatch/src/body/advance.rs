//! A task holder, a room wake or a note's edit request can advance one reserved try. Reconcile an earlier
//! fill first, then recheck the live wake before any new hand-over.

mod cursor;
mod movement;
mod note;

use super::seat::{self, RunsOn, SeatHandover};
use super::wake::{
    TaskFact, TaskFactRow, memory_writer, message_class_from_u8, parse_task_fact_cause, read_wake,
    run_key,
};
use super::{decode_exact, encode, wake};
use crate::forms::{
    AdvanceRequest, AdvanceWake, Advanced, Cause, CursorMove, CursorMoved, MessageClass, RunPhase,
    RunRef, SeatEnd, SeatEnded, SeatRun, WakeCarried,
};
use crate::room::{RoomProofOutcome, prove_room_wake, turn_row_key};
use crate::{
    facet_room_run_id, facet_wake_id, holder_run_id, kinds, outside, verbs, wake_id, words,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::conversation::TABLE_TURN;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::{Batch, KindDecl, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, InnerCall};
use cursor::{Cursor, Origin, Run, Settlement};
use forms_tasks::{TaskRef, TaskSeen, TaskState};
use movement::Sources;
use serde::{Serialize, de::DeserializeOwned};
use std::borrow::Cow;

struct Visit<'a> {
    cx: &'a ActContext,
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
    cursor_kind: &'a KindDecl,
    agent: Id,
}

struct Reservation {
    generation: u64,
    landed: u64,
    left: Option<Vec<u8>>,
    runs_on: RunsOn,
}

struct Delivery {
    class: MessageClass,
    caused_by: Id,
    line: Option<RowKey>,
}

enum Attempt {
    New(u64),
    Recorded(Cursor),
}

enum Start {
    Send(Option<Cursor>),
    Replay(Answer),
}

impl RunPhase {
    pub(super) fn seat(&self) -> Option<Name> {
        match self {
            Self::Reserved { seat, .. } | Self::Idle { seat, .. } | Self::Terminal { seat, .. } => {
                seat.clone()
            }
            Self::Unknown => None,
        }
    }

    // A settled try can be replayed even if its definition no longer allows a new try.
    fn replay_fill(&self, core: &dyn CoreCalls, agent: Id) -> Option<SeatHandover> {
        let filler = self
            .seat()
            .unwrap_or_else(|| seat::resolve(core, agent).unwrap_or(outside::LOOP_PACK));
        seat::prior_seat_outcome(core, filler)
    }

    fn pending(&self) -> &[Id] {
        match self {
            Self::Idle { undone, .. }
            | Self::Reserved { undone, .. }
            | Self::Terminal { undone, .. } => undone,
            Self::Unknown => &[],
        }
    }
}

/// The Gate can keep an advance answer for replay. Only dispatch.exhaust
/// returns stream content; the advance answer names labels and secret flags.
fn advanced(run: Id, landed: u64, mut seat: SeatEnded) -> Vec<u8> {
    for stream in &mut seat.streams {
        stream.bytes.clear();
    }
    encode(&Advanced { run, landed, seat })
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

    Visit {
        cx,
        view,
        core,
        cursor_kind,
        agent: actor_id,
    }
    .move_cursor(mov)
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

/// One read of another pack's, as the caller: its answer may hold more than `T` at its end.
fn call_read<T: DeserializeOwned>(
    core: &dyn CoreCalls,
    verb: &Name,
    args: &impl Serialize,
) -> Result<T, Refusal> {
    let input = ActInput {
        args: encode(args),
        ..ActInput::default()
    }
    .encode();
    let bytes = match core.call_verb(verb, &input) {
        InnerCall::Done(bytes) => bytes,
        InnerCall::Refused(refusal) => return Err(refusal),
        InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => {
            return Err(Refusal::new(
                words::UNREADABLE,
                format!("{verb} did not return a live answer"),
            ));
        }
    };
    let (seen, _) = postcard::take_from_bytes(&bytes).map_err(|_| {
        Refusal::new(
            words::UNREADABLE,
            format!("the answer of {verb} does not decode"),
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
    let mut matches = 0usize;
    let mut found = false;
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
            matches += 1;
            found |= key == expected_cause_key;
        }
    }
    if matches != 1 || !found {
        return Err(Refusal::new(
            words::AMBIGUOUS_FACT,
            "tasks.fact does not uniquely match the live accepted attempt",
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

    let visit = Visit {
        cx,
        view,
        core,
        cursor_kind,
        agent: actor_id,
    };
    match req.wake {
        // The form refuses a facet of a task and of a note's edit request, so none is passed over here.
        AdvanceWake::Task { cause } => run_advance_task(&visit, cause, req.expected),
        AdvanceWake::Room { room, turn } => {
            run_advance_room(&visit, room, turn, req.facet_id, req.expected)
        }
        AdvanceWake::Note {
            delivery_id,
            request,
            note,
        } => note::run_advance_note(&visit, delivery_id, request, note, req.expected),
    }
}

fn run_advance_task(visit: &Visit<'_>, cause: Cause, expected: u64) -> Result<Answer, Refusal> {
    let Visit {
        cx,
        view,
        core,
        agent: actor_id,
        ..
    } = *visit;
    if cause.kind == kinds::CHILD || cause.row.table == kinds::CHILD {
        return Err(Refusal::new(
            words::CUT_RUN_REFUSED,
            "a cut run opened by dispatch.spawn moves only by dispatch.step",
        ));
    }

    let parsed = parse_task_fact_cause(&cause)?;

    // Require that `(actor, cause)` was recorded due via `dispatch.wake` before inspecting any
    // run cursor state (reveals no cursor key or progress to an unwoken caller).
    let wake = wake_id(&actor_id, &cause);
    let wake_rec = read_wake(view, wake)?.ok_or_else(|| {
        Refusal::new(
            words::NOT_WOKEN,
            "no wake stands for this agent and cause; call dispatch.wake first",
        )
    })?;
    if wake_rec.wake != wake
        || wake_rec.agent != actor_id
        || wake_rec.cause != cause
        || wake_rec.place != cx.place
    {
        return Err(Refusal::new(
            words::NOT_WOKEN,
            "stored wake record does not match this agent, cause, and place",
        ));
    }
    let wake_class = message_class_from_u8(wake_rec.class)?;

    let fact_row_raw = view.get(&cause.row).ok_or_else(|| {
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

    let run = Run {
        id: run_id,
        agent: actor_id,
        place: cx.place,
        wake,
        cause,
        origin: Origin::Task {
            task: parsed.task,
            attempt,
        },
        facet_id: None,
    };
    let existing = match visit.begin(&run, expected)? {
        Start::Replay(answer) => return Ok(answer),
        Start::Send(existing) => existing,
    };
    let source = RowKey::by_id(TABLE_ENTITY, parsed.task);
    let task = TaskRef { task: parsed.task };
    let seen: TaskSeen = call_read(core, &outside::TASKS_GET, &task)?;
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
    verify_unique_accepted_fact(cx, view, parsed.task, attempt, &run.cause.row.key)?;
    if view.get(&source).is_none() {
        return Err(Refusal::new(
            words::NOT_HOLDER,
            "the task entity is not shown to this caller",
        ));
    }

    let delivery = Delivery {
        class: wake_class,
        caused_by: wake_rec.woken_by,
        line: wake_rec.line,
    };
    visit.send(run, existing, expected, Sources::Task(&source), delivery)
}

fn run_advance_room(
    visit: &Visit<'_>,
    room: Id,
    turn: Id,
    facet_id: Option<String>,
    expected: u64,
) -> Result<Answer, Refusal> {
    let Visit {
        cx,
        view,
        core,
        agent,
        ..
    } = *visit;
    let facet = facet_id.as_deref();
    wake::facet_named(facet)?;
    let cause = Cause {
        kind: TABLE_TURN,
        row: turn_row_key(room, turn),
    };
    let run = Run {
        id: facet_room_run_id(&agent, &cx.place, &room, &turn, facet),
        agent,
        place: cx.place,
        wake: facet_wake_id(&agent, &cause, facet),
        cause,
        origin: Origin::Room { room, turn },
        facet_id,
    };
    let existing = match visit.begin(&run, expected)? {
        Start::Replay(answer) => return Ok(answer),
        Start::Send(existing) => existing,
    };
    // The turn names the agent and not its facet (`talk` keeps those beside the turn), so that this facet was asked for
    // is proved by the wake the room recorded of it.
    if run.facet_id.is_some() {
        let woken = read_wake(view, run.wake)?.is_some_and(|woken| {
            woken.agent == run.agent
                && woken.cause == run.cause
                && woken.facet_id == run.facet_id
                && woken.place == run.place
        });
        if !woken {
            return Err(Refusal::new(
                words::NOT_WOKEN,
                "no wake of this facet stands for this turn",
            ));
        }
    }
    // Only a new run must start at the head. Every send must still prove visibility.
    let proved = match prove_room_wake(cx, view, core, room, turn, existing.is_none())? {
        RoomProofOutcome::Proved(proved) => proved,
        RoomProofOutcome::Held(held) => return Ok(Answer::waiting_on(held)),
    };
    let delivery = Delivery {
        class: MessageClass::FollowUp,
        caused_by: proved.author,
        line: None,
    };
    let sources = room_sources(existing.as_ref(), &proved.sources);
    visit.send(run, existing, expected, Sources::Room(&sources), delivery)
}

/// The sources a room run's cursor is written from. A run that stands keeps the ones it began with, when all that is
/// new is a note of the turn this reader is shown only now: every source it began with must still be proved.
fn room_sources<'a>(existing: Option<&Cursor>, proved: &'a [RowKey]) -> Cow<'a, [RowKey]> {
    if let Some(cursor) = existing
        && cursor.sources.iter().all(|key| proved.contains(key))
        && proved
            .iter()
            .all(|key| key.table == TABLE_ENTITY || cursor.sources.contains(key))
    {
        return Cow::Owned(cursor.sources.clone());
    }
    Cow::Borrowed(proved)
}

impl Visit<'_> {
    // A prior fill belongs to the reserved seat, even after rebinding or retirement.
    // Only when there is no fill may the caller re-prove the wake and send.
    fn begin(&self, run: &Run, expected: u64) -> Result<Start, Refusal> {
        if self
            .view
            .get(&RowKey::by_id(kinds::CHILD, run.id))
            .is_some()
        {
            return Err(Refusal::new(
                words::CUT_RUN_REFUSED,
                "a cut run recorded under dispatch.child cannot be advanced through dispatch.advance",
            ));
        }
        let kind = run.origin.kind();
        let prefix = kind.prefix();
        let Some(cursor) = kind.read(self.view, run.id)? else {
            return Ok(Start::Send(None));
        };
        let prior_try = expected.checked_add(1) == Some(cursor.landed);
        let replay = |ended| {
            Start::Replay(Answer {
                output: advanced(run.id, cursor.landed, ended),
                ..Answer::default()
            })
        };
        match &cursor.phase {
            RunPhase::Reserved {
                owner_act, seat, ..
            } => {
                if *owner_act != self.cx.act {
                    return Err(Refusal::new(
                        words::RUN_BUSY,
                        format!(
                            "another act holds an active single-use reservation for this {prefix}run"
                        ),
                    ));
                }
                let filler = seat.clone().unwrap_or(outside::LOOP_PACK);
                if let Some(outcome) = seat::prior_seat_outcome(self.core, filler) {
                    return self.reconcile(run, cursor, outcome).map(Start::Replay);
                }
                cursor.check_resume(run, expected)?;
            }
            RunPhase::Unknown => {
                if let Some(SeatHandover::Undecodable(err)) =
                    cursor.phase.replay_fill(self.core, self.agent)
                {
                    return Err(Refusal::new(words::SEAT_UNREADABLE, err.to_string()));
                }
                return Err(Refusal::new(
                    words::OUTCOME_UNKNOWN,
                    format!(
                        "a prior reserved {prefix}attempt ended with an unknown outcome; refusing auto-resend"
                    ),
                ));
            }
            RunPhase::Terminal { end, owner_act, .. } => {
                match cursor.phase.replay_fill(self.core, self.agent) {
                    Some(SeatHandover::Ended(ended)) if prior_try => return Ok(replay(ended)),
                    Some(SeatHandover::Refused(refusal)) => return Err(refusal),
                    _ => {}
                }
                if *owner_act == Some(self.cx.act)
                    && let SeatEnd::Failed { word } = end
                {
                    return Err(Refusal::new(
                        word.clone(),
                        format!("dispatch.seat.run refused this reserved {prefix}try"),
                    ));
                }
                return Err(kind.ended());
            }
            RunPhase::Idle { .. } => {
                if prior_try
                    && let Some(SeatHandover::Ended(ended)) =
                        cursor.phase.replay_fill(self.core, self.agent)
                {
                    return Ok(replay(ended));
                }
            }
        }
        Ok(Start::Send(Some(cursor)))
    }

    fn reconcile(
        &self,
        run: &Run,
        cursor: Cursor,
        outcome: SeatHandover,
    ) -> Result<Answer, Refusal> {
        let source;
        let keys;
        let sources = match run.origin {
            Origin::Task { task, .. } => {
                source = RowKey::by_id(TABLE_ENTITY, task);
                Sources::Task(&source)
            }
            Origin::Note { note, .. } => {
                source = RowKey::by_id(TABLE_ENTITY, note);
                Sources::Note(&source)
            }
            Origin::Room { .. } => {
                keys = cursor.sources.clone();
                Sources::Room(&keys)
            }
        };
        self.complete(run.id, Attempt::Recorded(cursor), sources, outcome)
    }

    fn send(
        &self,
        run: Run,
        existing: Option<Cursor>,
        expected: u64,
        sources: Sources<'_>,
        delivery: Delivery,
    ) -> Result<Answer, Refusal> {
        let reservation = match existing.as_ref() {
            Some(Cursor {
                generation,
                landed,
                phase:
                    RunPhase::Reserved {
                        seat,
                        model_slot,
                        left,
                        ..
                    },
                ..
            }) => Reservation {
                generation: *generation,
                landed: *landed,
                left: left.clone(),
                runs_on: RunsOn {
                    agent: self.agent,
                    seat: seat.clone().unwrap_or(outside::LOOP_PACK),
                    model_slot: model_slot.clone(),
                },
            },
            _ => match self.reserve(&run, existing.as_ref(), sources, expected)? {
                Ok(reserved) => reserved,
                Err(held) => return Ok(Answer::waiting_on(held)),
            },
        };
        let prefix = run.origin.kind().prefix();
        let landed = u32::try_from(reservation.landed).map_err(|_| {
            Refusal::new(
                words::RUN_ENDED,
                format!("{prefix}run landed count exceeds seat limit"),
            )
        })?;
        let mut wakes = vec![WakeCarried {
            wake: run.wake,
            cause: run.cause,
            class: delivery.class,
            caused_by: delivery.caused_by,
        }];
        if let Some(cursor) = existing {
            wake::redeliver(
                self.cx,
                self.view,
                self.agent,
                run.facet_id.as_deref(),
                cursor.phase.pending(),
                &mut wakes,
            )?;
        }
        let request = SeatRun {
            run: RunRef::OfAgent {
                agent: self.agent,
                n: 0,
            },
            id: run.id,
            agent: self.agent,
            landed,
            wakes,
            line: delivery.line,
            recipe: None,
            wrap_at: None,
            child: None,
            left: reservation.left,
            facet_id: run.facet_id,
            model_slot: reservation.runs_on.model_slot,
        };
        let outcome = seat::run_seat(self.core, reservation.runs_on.seat, &request);
        self.complete(
            run.id,
            Attempt::New(reservation.generation),
            sources,
            outcome,
        )
    }

    fn complete(
        &self,
        run: Id,
        attempt: Attempt,
        sources: Sources<'_>,
        outcome: SeatHandover,
    ) -> Result<Answer, Refusal> {
        let generation = match &attempt {
            Attempt::New(generation) => *generation,
            Attempt::Recorded(cursor) => cursor.generation,
        };
        let prefix = sources.kind().prefix();
        let (moved, refusal) = match outcome {
            SeatHandover::Held(held) => return Ok(Answer::waiting_on(held)),
            SeatHandover::Ended(ended) => {
                let settlement = Settlement::Ended(&ended);
                let (landed, batch) = match attempt {
                    Attempt::Recorded(cursor) => {
                        self.record(cursor, run, sources, generation, self.cx.act, settlement)?
                    }
                    Attempt::New(_) => match self.finish(run, generation, sources, settlement)? {
                        Ok(CursorMoved::Settled { landed }) => (landed, Batch::new()),
                        Ok(CursorMoved::Prepared { .. }) => {
                            return Err(Refusal::new(
                                words::UNREADABLE,
                                format!(
                                    "{prefix}cursor settlement returned an unexpected response"
                                ),
                            ));
                        }
                        Err(held) => return Ok(Answer::waiting_on(held)),
                    },
                };
                return Ok(Answer {
                    output: advanced(run, landed, ended),
                    batch,
                    ..Answer::default()
                });
            }
            SeatHandover::Refused(refusal) => {
                let moved =
                    self.finish(run, generation, sources, Settlement::Failed(&refusal.word))?;
                (moved, refusal)
            }
            SeatHandover::Undecodable(_) | SeatHandover::Unrecoverable => {
                let moved = self.finish(run, generation, sources, Settlement::Unknown)?;
                let why = match attempt {
                    Attempt::New(_) => format!(
                        "dispatch.seat.run returned an unrecoverable {prefix}outcome; refusing auto-resend"
                    ),
                    Attempt::Recorded(_) => format!(
                        "reserved {prefix}attempt has no recoverable Gate outcome; refusing auto-resend"
                    ),
                };
                (moved, Refusal::new(words::OUTCOME_UNKNOWN, why))
            }
        };
        match moved {
            Ok(_) => Err(refusal),
            Err(held) => Ok(Answer::waiting_on(held)),
        }
    }
}
