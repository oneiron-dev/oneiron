//! One step of one repository: form a batch, stage it, ask for a check, land, find the bad change, queue the
//! survivors again, advance green, roll back. The step runs no command, writes no pointer row and approves
//! nothing: a pointer moves by `code.pointer.advance`, which expects the old value, and a check is answered by the
//! filler the repository's Setting names.

use super::leaned::{self, Called, CommitRecordArgs, CommitRecorded, POINTER_GREEN, POINTER_HEAD, PointerAdvanceArgs, PointerAdvanced};
use super::rows::{batch_key, pace_key, proposal_key, verdict_key};
use super::verdicts::{ITEM_BYTES_CEILING, LOG_BYTES_CEILING, OUTPUTS_CEILING, inputs_of, put_outputs, put_with_log, verdict_id};
use super::{Act, done, encode, order, read};
use crate::batch_split::{self, FollowedBase, FollowedBatch};
use crate::checks::{self, BoundVerdict, OwedCheck, PathsAgree};
use crate::declaration::{
    CHECKS_AT_ONCE, DRIVE_EVERY_MS, REVIEW_LAND_ON_GREEN, REVIEW_REVIEW, SPECULATION_WIDTH,
};
use crate::diagnosis::{self, Diagnosis, PathVerdict};
use crate::forms::{BatchRow, BatchState, CheckAnswer, CheckOutcome, CheckPhase, CheckRequest, Decision, DriveArgs, Driven, Fence, Moved, NamedOutput, Owes, PaceRow, ProposalRef, ProposalRow, ProposalState, Quarantine, StagedPath, Step, VerdictRow};
use crate::staging::{self, MASK_WIDTH};
use crate::survivors::{self, QuarantinedSource, SurvivorCaller, SurvivorFormation, SurvivorLink, SurvivorRefusal};
use crate::{WORK_STEP, check_inputs, jobs, keys, kinds, leaned as names, overlap, port, purposes, words};
use core_pack_api::rows::scope::Moment;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Expected};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::{Answer, HeldAct, PortAnswer, PortCall, WorkTry};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Why a proposal waits for a person: the tokens of `ProposalRow::held_for`.
pub const HELD_NO_CHECK: &str = "no_check";
pub const HELD_REVIEW: &str = "review_held";
/// Held under `review` while `queue.review.filler` names no filler: no verdict is a review vote.
pub const HELD_REVIEW_NO_FILLER: &str = "review_held:queue.review.filler_unset";
pub const HELD_BASE_MOVED: &str = "base_moved";
pub const HELD_FOLLOWED_BATCH_ENDED: &str = "followed_batch_ended";
pub const HELD_NEEDS_NEW_BASE: &str = "needs_new_base";
pub const HELD_COMMIT_REFUSED: &str = "commit_refused";
/// A landing stopped part of the way: the move to the next prefix waits for a person, or was refused.
pub const HELD_LANDING_HELD: &str = "landing_held";
pub const HELD_LANDING_REFUSED: &str = "landing_refused";
/// A person said no to green's move, or to the roll-back of the head: the landed changes say so, and the queue's
/// own work asks no second time. A person's own `queue.drive` makes the move.
pub const HELD_GREEN_REFUSED: &str = "green_refused";
pub const HELD_ROLL_BACK_REFUSED: &str = "roll_back_refused";
/// The start of the reason a check gives for a removed public name (`removed_public_name:<name>`).
pub const REASON_REMOVED_PUBLIC_NAME: &str = "removed_public_name";
/// The ceilings of a filler's answer: how many reasons a person is shown, and the bytes of each.
pub const PERSON_SEES_CEILING: usize = 64;

/// The bytes of one piece of the pack's own work: the repository it drives.
#[derive(Serialize, Deserialize)]
struct StepWork {
    repository: Id,
}

/// What a guarded move of a pointer is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum MoveOf {
    /// The head moves to the next prefix of a batch whose every path passed.
    Prefix,
    /// Green follows a landed batch whose every slow check passed.
    Green,
    /// The head goes back to green: the suffix that is not green is rolled back.
    RollBack,
}

/// The bytes of ONE GUARDED MOVE of a pointer, a piece of work of its own (`WORK_MOVE`). Its key is the
/// repository, the batch, the pointer and the commit it moves to: the same at every try, whatever landed before.
/// The Gate names an inner call of a try by the work, the request and the number of the call in the body, so the
/// entry makes this one move as its FIRST inner call, with these bytes: a move that is held for a person is found
/// again by the same work's next try and resolved from the Gate's own answer (done, refused, still held).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct MoveWork {
    repository: Id,
    batch: Id,
    pointer: String,
    expected: Id,
    to: Id,
    /// For a roll-back after a failed slow check: the batch it failed on and the failing verdict.
    red: Option<(Id, Id)>,
    what: MoveOf,
}

impl MoveWork {
    fn key(&self) -> Vec<u8> {
        [&self.repository.to_stored()[..], &self.batch.to_stored()[..], self.pointer.as_bytes(), &self.to.to_stored()[..]].concat()
    }
}

/// How one step ended.
enum StepEnd {
    /// The queue's own work owes a guarded move of a pointer: it is enqueued as a piece of work of its own, and
    /// the rest of the step goes on.
    Moves(MoveWork),
    /// What it did, the rows it changes, whether another step is owed without anybody's act, and the word the
    /// done act's receipt ends in.
    Did(Driven, Batch, bool, Option<Name>),
    /// A nested act waits for a person; the rows say what was done before it.
    WaitsOn(HeldAct, Batch),
}

fn did(step: Step, batch: Option<Id>, rows: Batch, more: bool) -> Result<StepEnd, Refusal> {
    let word = match step {
        Step::Staged => Some(words::STAGED),
        Step::Landed => Some(words::LANDED),
        Step::Green => Some(words::GREEN),
        Step::RolledBack => Some(words::ROLLED_BACK),
        // The bad change was found and went back to its writer.
        Step::Diagnosed => Some(words::RETURNED),
        _ => None,
    };
    Ok(StepEnd::Did(Driven { step, batch }, rows, more, word))
}

/// A step that waits and whose receipt says why: a change is held for a person, or no check is named.
fn did_waiting(batch: Option<Id>, rows: Batch, word: Name) -> Result<StepEnd, Refusal> {
    Ok(StepEnd::Did(Driven { step: Step::Waiting, batch }, rows, false, Some(word)))
}

/// The same answer, whose receipt ends in the step's word.
fn ending(answer: Answer, word: Option<Name>) -> Answer {
    match word {
        Some(word) => answer.ending_in(word),
        None => answer,
    }
}

/// The answer of a write after which a step of the repository is owed. THE PACE: that step is taken not before
/// `queue.drive.every` has passed. The job `queue.step.due` is armed for the queue's own row of the repository
/// (`queue.pace`) at this act's moment plus the key's value, and its firing enqueues the step. While the row names
/// a moment still to come the job is armed already, and this act arms nothing: several acts inside one wait make
/// ONE step of the repository, and an act that follows another closely does not push the step further away.
pub fn owing_a_step(act: &Act, repository: Id, mut answer: Answer) -> Result<Answer, Refusal> {
    let key = pace_key(repository);
    if act.row::<PaceRow>(&key).is_some_and(|row| row.due_at > act.cx.at) {
        return Ok(answer);
    }
    let due_at = Moment(act.cx.at.0.saturating_add(act.int(&keys::DRIVE_EVERY, DRIVE_EVERY_MS).max(0) as u64));
    answer.batch = answer.batch.and(act.put(kinds::PACE, repository, key.clone(), &PaceRow { repository, due_at })?);
    Ok(answer.arming(jobs::STEP_DUE, key, due_at))
}

/// The firing of the armed job `queue.step.due`, about the queue's own row of one repository: the wait has
/// passed, and ONE step of that repository is enqueued as a piece of work of its own. A row that is gone, or that
/// was armed again for a later moment, enqueues nothing. Only the pack's own act is trusted with the key.
pub fn step_due(act: &Act, input: &[u8]) -> Result<Answer, Refusal> {
    if !act.cx.is_own_act_of(&crate::PACK) {
        return Err(Refusal::new(words::NO_SUCH_ENTRY, "queue.step.due is run by the pack's own armed job alone"));
    }
    let key = core_pack_api::armed_about(input)?;
    let idle = done(&Driven { step: Step::Idle, batch: None }, Batch::new());
    Ok(match act.row::<PaceRow>(&key).filter(|row| row.due_at <= act.cx.at) {
        Some(row) => idle.enqueuing(WORK_STEP, &act.cx.act.to_stored(), encode(&StepWork { repository: row.repository })),
        None => idle,
    })
}

/// The entry of the pack's own work: ONE STEP IS ONE PIECE OF WORK. The Gate names the inner calls and the fills of
/// a try by the work and the request, so that a later try of the same work finds its earlier act and runs nothing
/// twice. A step that owes another one therefore enqueues NEW work and ends. Chained as tries of one piece of
/// work, a check asked again with the same request was answered from its first ask and never reached its filler,
/// and a move of a pointer asked again after a roll-back would have been taken as done.
pub fn work_try(act: &Act, input: &[u8]) -> Result<Answer, Refusal> {
    let handed = WorkTry::read(input)?;
    let work: StepWork = read(&handed.bytes, "the bytes of the queue's work")?;
    // A repository the pack's own act is not shown (a sealed one, or one that is gone) has nothing the queue can
    // drive: the work ends, and it is not refused at every tick.
    if act.repository_here(work.repository).is_err() {
        return Ok(done(&Driven { step: Step::Idle, batch: None }, Batch::new()));
    }
    let (end, moves) = one_step(act, work.repository, false)?;
    let answer = match end {
        StepEnd::Did(driven, rows, more, word) => {
            let answer = ending(done(&driven, rows), word);
            if more { owing_a_step(act, work.repository, answer)? } else { answer }
        }
        // A held commit or check (the default asking policy, need G10): the step waits; what it did is written.
        StepEnd::WaitsOn(_, rows) => done(&Driven { step: Step::Waiting, batch: None }, rows),
        StepEnd::Moves(_) => done(&Driven { step: Step::Waiting, batch: None }, Batch::new()),
    };
    // Each guarded move of a pointer is a piece of work of its own. The same key enqueued again makes nothing: a
    // move that waits for a person, or that a person refused, is asked for once.
    Ok(moves.into_iter().fold(answer, |answer, work| answer.enqueuing(crate::WORK_MOVE, &work.key(), encode(&work))))
}

/// The entry of the work that makes ONE guarded move of a pointer (`MoveWork`). THE MOVE FIRST: the nested
/// `code.pointer.advance` is this body's first inner call at every try, so the Gate finds the act an earlier try
/// made. Held for a person: the try waits on it (the Gate fails it with `gate.work_entry_guarded`, which this kind
/// is taken again on), and no second ask is opened. Done (now, or by the person's yes): the rows are settled and
/// the next step is owed, with no new intake. Refused (the person's no, or an ask that ended): the changes wait
/// for a person and say why; the work is done, so nothing is asked a second time.
pub fn move_try(act: &Act, input: &[u8]) -> Result<Answer, Refusal> {
    let handed = WorkTry::read(input)?;
    let work: MoveWork = read(&handed.bytes, "the bytes of the queue's move")?;
    let args = PointerAdvanceArgs { repository: work.repository, pointer: work.pointer.clone(), expected: Some(work.expected), to: work.to };
    let moved = match leaned::call::<_, PointerAdvanced>(act.cx, act.core, &names::CODE_POINTER_ADVANCE, &args) {
        Ok(Called::Held(held)) => return Ok(Answer::waiting_on(held)),
        other => other,
    };
    let idle = done(&Driven { step: Step::Idle, batch: None }, Batch::new());
    if act.repository_here(work.repository).is_err() {
        return Ok(idle);
    }
    // The move has ended: every row this try writes says that no move of the batch is on its way any more.
    let batches: Vec<BatchRow> = act.batches(work.repository).into_iter().map(|batch| BatchRow { moving: None, ..batch }).collect();
    let Some(batch) = batches.iter().find(|batch| batch.batch == work.batch) else { return Ok(idle) };
    let ended = || put_batch_as_read(act, batch);
    // The reason a refused move leaves with the changes: the token, and the word of the refusal.
    let refused_with = |token: &str, refusal: &Refusal, ids: &[Id]| move_proposals(act, work.repository, ids, |row| ProposalRow { held_for: vec![token.to_owned(), refusal.word.to_string()], ..row });
    let moved_under = |refusal: &Refusal| refusal.word.as_str() == "code.pointer_moved";
    let end = match (work.what, moved) {
        (MoveOf::Prefix, moved) => land(act, batch, Some(moved))?.0,
        (_, Err(refusal)) if moved_under(&refusal) => did(Step::Waiting, Some(batch.batch), ended()?, false)?,
        (MoveOf::Green, Ok(_)) if batch.state == BatchState::Landed => {
            let rows = put_batch_as_read(act, &BatchRow { state: BatchState::Green, ..batch.clone() })?.and(move_proposals(act, work.repository, landed_of(batch), in_state(ProposalState::Green))?);
            did(Step::Green, Some(batch.batch), rows, true)?
        }
        (MoveOf::Green, Err(refusal)) => did_waiting(Some(batch.batch), refused_with(HELD_GREEN_REFUSED, &refusal, landed_of(batch))?.and(ended()?), words::HELD)?,
        (MoveOf::RollBack, Ok(_)) => suffix_rolled_back(act, &batches, work.red, work.batch)?,
        (MoveOf::RollBack, Err(refusal)) => {
            let failed = work.red.and_then(|(of_batch, _)| batches.iter().find(|other| other.batch == of_batch)).unwrap_or(batch);
            did_waiting(Some(batch.batch), refused_with(HELD_ROLL_BACK_REFUSED, &refusal, landed_of(failed))?.and(ended()?), words::HELD)?
        }
        (MoveOf::Green, Ok(_)) => did(Step::Idle, Some(batch.batch), ended()?, false)?,
    };
    match end {
        StepEnd::Did(driven, rows, more, word) => {
            let answer = ending(done(&driven, rows), word);
            if more { owing_a_step(act, work.repository, answer) } else { Ok(answer) }
        }
        StepEnd::WaitsOn(held, _) => Ok(Answer::waiting_on(held)),
        StepEnd::Moves(_) => Ok(idle),
    }
}

/// `queue.drive`: one step by hand.
pub fn drive(act: &Act, args: &[u8]) -> Result<Answer, Refusal> {
    let a: DriveArgs = read(args, "the repository to drive")?;
    match one_step(act, a.repository, a.roll_back_to_green)?.0 {
        StepEnd::Did(driven, rows, more, word) => Ok(ending(if more { owing_a_step(act, a.repository, done(&driven, rows))? } else { done(&driven, rows) }, word)),
        // A person's own step makes its moves itself: none is enqueued.
        StepEnd::Moves(_) => Ok(done(&Driven { step: Step::Waiting, batch: None }, Batch::new())),
        // The same act runs again when the person answered: its nested acts that were applied are not applied twice.
        StepEnd::WaitsOn(held, rows) if rows == Batch::new() => Ok(Answer::waiting_on(held)),
        // What the step did before the held act (a prefix that landed, a verdict) is written first, as the work's
        // entry writes it: a step taken before the person answers starts from where the head stands.
        StepEnd::WaitsOn(_, rows) => Ok(done(&Driven { step: Step::Waiting, batch: None }, rows)),
    }
}

/// The commit a pointer of the repository names now, read from `code-history`: never worked out from the queue's
/// own rows.
pub(crate) fn pointer(act: &Act, repository: Id, which: &str) -> Option<Id> {
    leaned::pointer(act.cx, act.core, repository, which)
}

/// A Setting that is a count (`queue.review.critics`, `queue.review.votes`), read where the step needs it;
/// `default` is what a key that is not set counts. A value that does not fit a count (below zero, or over the
/// largest count) is refused and the refusal names the key: the step fails closed, and no value wraps to zero.
fn count(act: &Act, key: &Name, default: i64) -> Result<u32, Refusal> {
    let value = act.int(key, default);
    u32::try_from(value).map_err(|_| Refusal::new(words::SETTING_OUT_OF_RANGE, format!("{key} is {value}: it is a count from 0 to {}", u32::MAX)))
}

/// The window's width in force for a batch of `changes`: the value of `queue.speculation.width`, at least 1, and one
/// window over the whole batch at most. No number in code stands above the Setting. A value over
/// `queue.speculation.window_max`, where that key is set, refuses the step before a path is committed, and the
/// refusal names both keys; so does a batch it would stage on more paths than this machine has memory for. Nothing
/// is staged narrower than the Owner asked without saying so.
fn width(act: &Act, changes: usize) -> Result<usize, Refusal> {
    let (key, most_key) = (&keys::SPECULATION_WIDTH, &keys::SPECULATION_WINDOW_MAX);
    let refused = |why: String| Err(Refusal::new(words::WIDTH_OVER_CEILING, why));
    let asked = act.int(key, SPECULATION_WIDTH).max(1);
    let most = act.int(most_key, i64::MAX).max(1);
    if asked > most {
        let paths = format!("a window of that many changes stages 2^{asked} - 1 paths");
        return refused(format!("{key} is {asked}: {paths}; {most_key} is {most}"));
    }
    let width = asked.min(MASK_WIDTH as i64) as usize;
    if !staging::paths_fit(changes, width) {
        let why = "this machine has no memory for the paths of a batch of";
        return refused(format!("{key} is {asked}: {why} {changes} changes"));
    }
    Ok(width)
}

/// The batches in one of `states`, in the order they were formed and so the order their commits land in: by the
/// moment, then by how many batches a batch follows (the batches of one split request are formed at one moment and
/// land in the order of their links), then by id. The depth is worked out once for each batch, over a map.
fn in_commit_order<'a>(batches: &'a [BatchRow], states: &[BatchState]) -> Vec<&'a BatchRow> {
    let by_id: BTreeMap<Id, &BatchRow> = batches.iter().map(|batch| (batch.batch, batch)).collect();
    let depth = |batch: &BatchRow| {
        let (mut depth, mut link) = (0, batch.follows);
        while let Some(followed) = link.and_then(|id| by_id.get(&id)).filter(|_| depth <= batches.len()) {
            depth += 1;
            link = followed.follows;
        }
        depth
    };
    let mut of_states: Vec<&BatchRow> = batches.iter().filter(|batch| states.contains(&batch.state)).collect();
    of_states.sort_by_cached_key(|batch| (batch.formed_at, depth(batch), batch.batch));
    of_states
}

fn oldest<'a>(batches: &'a [BatchRow], states: &[BatchState]) -> Option<&'a BatchRow> {
    in_commit_order(batches, states).first().copied()
}

/// The commit the newest batch in one of `states` landed, in the order of commits.
pub(crate) fn newest_landed(batches: &[BatchRow], states: &[BatchState]) -> Option<Id> {
    in_commit_order(batches, states).last().and_then(|batch| batch.landed)
}

/// A batch that is still to be staged, checked or landed: it waits in line. (A quarantined batch is not in line:
/// its survivors are decided by the step before anything is formed, and a quarantine no step can decide must not
/// hold the line.)
pub(crate) fn waits_in_line(batch: &BatchRow) -> bool {
    matches!(batch.state, BatchState::Queued | BatchState::Staged | BatchState::Ready)
}

/// The commit the head stands at by the queue's own rows: the prefix a landing that has not ended reached, else
/// the commit of the newest landed batch.
pub(crate) fn head_by_rows(batches: &[BatchRow]) -> Option<Id> {
    let part_landed = batches.iter().find(|batch| waits_in_line(batch) && batch.landed_through > 0).and_then(|batch| batch.landed);
    part_landed.or_else(|| newest_landed(batches, &[BatchState::Landed, BatchState::Green]))
}

/// The proposals of a batch the head carries, in order.
fn landed_of(batch: &BatchRow) -> &[Id] {
    &batch.proposals[..(batch.landed_through as usize).min(batch.proposals.len())]
}

/// The batch that puts a batch's row and expects it as this act read it.
fn put_batch_as_read(act: &Act, row: &BatchRow) -> Result<Batch, Refusal> {
    let key = batch_key(row.repository, row.batch);
    let expected = act.view.get(&key).map_or(Expected::Absent, |stored| Expected::Version(stored.version()));
    Ok(act.put_batch(row)?.expect(key, expected))
}

/// The batch that moves the proposals `ids` to `state`.
fn move_proposals(act: &Act, repository: Id, ids: &[Id], change: impl Fn(ProposalRow) -> ProposalRow) -> Result<Batch, Refusal> {
    let mut rows = Batch::new();
    for id in ids {
        let key = proposal_key(repository, *id);
        let Some(row) = act.row::<ProposalRow>(&key) else { continue };
        let expected = act.view.get(&key).map_or(Expected::Absent, |stored| Expected::Version(stored.version()));
        rows = rows.and(act.put_proposal(&change(row))?.expect(key, expected));
    }
    Ok(rows)
}

fn held_for(reason: &str) -> impl Fn(ProposalRow) -> ProposalRow + '_ {
    move |row| ProposalRow { state: ProposalState::HeldForPerson, held_for: vec![reason.to_owned()], ..row }
}

fn in_state(state: ProposalState) -> impl Fn(ProposalRow) -> ProposalRow {
    move |row| ProposalRow { state, held_for: Vec::new(), ..row }
}

fn one_step(act: &Act, repository: Id, roll_back: bool) -> Result<(StepEnd, Vec<MoveWork>), Refusal> {
    act.repository_here(repository)?;
    let batches = act.batches(repository);
    if roll_back {
        return Ok((roll_back_to_green(act, &batches)?, Vec::new()));
    }
    let (mut waits, mut moves) = (false, Vec::new());
    // The order of a step: green follows the oldest landed batch; then the oldest staged batch is checked and
    // landed; then a quarantined batch's survivors; then a queued batch is staged; then a batch is formed.
    let attempts: [fn(&Act, Id, &[BatchRow]) -> Result<Option<StepEnd>, Refusal>; 5] = [green_follows, check_or_land, queue_survivors, stage, form];
    // GREEN'S CHECK IS PARKED: a slow check that green asked for in this step (asked for the first time, or asked
    // again because its filler has not decided) keeps nothing else waiting. Its verdict's rows are kept, and the
    // fast work of the step goes on for the later changes: check or land, the survivors, stage, form. What the
    // step answers is that later part's end with these rows beside it, or the check alone when nothing else was
    // done; the next step is owed either way, so an undecided check is asked again at the pace.
    let mut parked: Option<(Driven, Batch, bool)> = None;
    let beside = |rows: Batch, parked: &mut Option<(Driven, Batch, bool)>| parked.take().map_or(rows.clone(), |(_, slow, _)| slow.and(rows));
    for (part, attempt) in attempts.into_iter().enumerate() {
        match attempt(act, repository, &batches)? {
            Some(StepEnd::Did(driven, rows, more, _)) if part == 0 && driven.step == Step::Checked => parked = Some((driven, rows, more)),
            // A part that waits and changes no row lets the next part of the step run.
            Some(StepEnd::Did(driven, rows, _, _)) if driven.step == Step::Waiting && rows == Batch::new() => waits = true,
            // A guarded move the queue's own work owes is a piece of work of its own, and the step ends here, as
            // it ended on a held move before: nothing later in the line is taken past a pointer that is still to
            // move. A move that was refused is not asked for again: the line waits for a person's own step.
            Some(StepEnd::Moves(work)) => {
                let of_the_move = || [Some(work.batch), work.red.map(|(batch, _)| batch)].into_iter().flatten().filter_map(|id| batches.iter().find(|batch| batch.batch == id));
                let refused_before = of_the_move().flat_map(|batch| batch.proposals.iter()).filter_map(|id| act.row::<ProposalRow>(&proposal_key(repository, *id))).any(|row| row.held_for.iter().any(|reason| [HELD_LANDING_REFUSED, HELD_GREEN_REFUSED, HELD_ROLL_BACK_REFUSED].contains(&reason.as_str())));
                if refused_before {
                    let owed = parked.as_ref().is_some_and(|(_, _, more)| *more);
                    return Ok((did(Step::Waiting, Some(work.batch), beside(Batch::new(), &mut parked), owed)?, moves));
                }
                // THE INTENT is written with the enqueue, on the batch's own row: the commit the pointer moves to.
                let rows = match batches.iter().find(|batch| batch.batch == work.batch) {
                    Some(batch) if batch.moving != Some(work.to) => put_batch_as_read(act, &BatchRow { moving: Some(work.to), ..batch.clone() })?,
                    _ => Batch::new(),
                };
                let owed = parked.as_ref().is_some_and(|(_, _, more)| *more);
                let waiting = did(Step::Waiting, Some(work.batch), beside(rows, &mut parked), owed)?;
                moves.push(work);
                return Ok((waiting, moves));
            }
            Some(StepEnd::Did(driven, rows, more, word)) => {
                let owed = more || parked.as_ref().is_some_and(|(_, _, more)| *more);
                return Ok((StepEnd::Did(driven, beside(rows, &mut parked), owed, word), moves));
            }
            Some(StepEnd::WaitsOn(held, rows)) => return Ok((StepEnd::WaitsOn(held, beside(rows, &mut parked)), moves)),
            None => {}
        }
    }
    if let Some((driven, rows, more)) = parked {
        return Ok((StepEnd::Did(driven, rows, more, None), moves));
    }
    Ok((did(if waits { Step::Waiting } else { Step::Idle }, None, Batch::new(), false)?, moves))
}

/// The id of a batch: its repository, its base, its proposals in order and the act that formed it, so that a batch
/// formed again after a roll-back is a row of its own and the rolled-back one stays readable.
fn batch_id(act: &Act, repository: Id, base: Id, members: &[Id]) -> Id {
    let mut parts: Vec<Vec<u8>> = vec![repository.to_stored().to_vec(), base.to_stored().to_vec(), act.cx.act.to_stored().to_vec()];
    parts.extend(members.iter().map(|id| id.to_stored().to_vec()));
    Id::of(purposes::BATCH, &parts.iter().map(Vec::as_slice).collect::<Vec<_>>())
}

/// The queued proposals become batches: in the order the holds give, a line longer than a mask is wide split into
/// consecutive batches, each following the one before it. With no fast check named a batch is formed all the same: it
/// owes no check, waits for no person and lands.
fn form(act: &Act, repository: Id, batches: &[BatchRow]) -> Result<Option<StepEnd>, Refusal> {
    let (queued, taken): (Vec<ProposalRow>, Vec<ProposalRow>) = act.proposals(repository).into_iter().partition(|proposal| proposal.state == ProposalState::Queued);
    if queued.is_empty() {
        return Ok(None);
    }
    // The tries a change of which a batch already took: a hold of such a try keeps nobody waiting any longer.
    let in_front: Vec<Id> = taken.iter().filter(|proposal| matches!(proposal.state, ProposalState::Staged | ProposalState::Landed | ProposalState::Green)).filter_map(|proposal| proposal.made_by_try).collect();
    // A moved base holds for a fresh proposal: a change reviewed on another commit than the one green names is
    // not rebased; it waits for a person. Until green names a tree, every base is taken.
    if let Some(green) = newest_landed(batches, &[BatchState::Green]) {
        let stale: Vec<Id> = queued.iter().filter(|proposal| proposal.base != green).map(|proposal| proposal.proposal).collect();
        if !stale.is_empty() {
            return did(Step::Waiting, None, move_proposals(act, repository, &stale, held_for(HELD_BASE_MOVED))?, true).map(Some);
        }
    }
    let ids: Vec<Id> = queued.iter().map(|proposal| proposal.proposal).collect();
    // THE VERIFIED CHAIN. Once the queue's rows name a landed commit, a batch is formed only on the head those rows
    // know: a head that was moved from outside names a commit no check of the queue saw, and a batch staged on it
    // would carry that commit into green with the batch's own passes. Nothing is formed on it and nothing is
    // rebased: the changes wait for a person and say that the base moved.
    if let (Some(known), Some(live)) = (head_by_rows(batches), pointer(act, repository, POINTER_HEAD)) {
        if live != known && !batches.iter().any(waits_in_line) {
            let waits_already = queued.iter().all(|proposal| proposal.held_for.iter().any(|reason| reason == HELD_BASE_MOVED));
            return did(Step::Waiting, None, if waits_already { Batch::new() } else { move_proposals(act, repository, &ids, held_for(HELD_BASE_MOVED))? }, false).map(Some);
        }
    }
    // Nothing is formed beside a batch that waits: a new batch takes its base from the head the line reached, and
    // a batch formed while an older one is still to land would sit on that older batch's base and could never land.
    // The queued changes are formed at the step after the waiting batch landed or ended.
    if batches.iter().any(waits_in_line) {
        return did(Step::Waiting, None, Batch::new(), false).map(Some);
    }
    let ordered = order::order(queued, &act.holds(repository), &in_front);
    let Some(first) = ordered.staged.first() else { return did(Step::Waiting, None, Batch::new(), false).map(Some) };
    // The base is the head as `code-history` says it stands now: after a move from outside, a base worked out from
    // the queue's own rows would stage every new batch on a commit the head left.
    let base = pointer(act, repository, POINTER_HEAD).unwrap_or(first.base);
    let mut rows = Batch::new();
    let (mut follows, mut first_batch) = (None, None);
    for group in batch_split::split_proposals(ordered.staged, MASK_WIDTH) {
        let members: Vec<Id> = group.iter().map(|proposal| proposal.proposal).collect();
        let batch = batch_id(act, repository, base, &members);
        let row = BatchRow { batch, repository, base, proposals: members.clone(), paths: Vec::new(), state: BatchState::Queued, follows, landed: None, landed_through: 0, decisions: Vec::new(), quarantine: None, survivors: None, formed_at: act.cx.at, owes: Owes::default(), moving: None };
        rows = rows.and(put_batch_as_read(act, &row)?).and(move_proposals(act, repository, &members, |row| ProposalRow { state: ProposalState::Staged, batch: Some(batch), held_for: Vec::new(), ..row })?);
        follows = Some(batch);
        first_batch = first_batch.or(Some(batch));
    }
    did(Step::Staged, first_batch, rows, true).map(Some)
}

/// A queued batch is staged on the head its predecessor reached: one commit for each path, by `code.commit.record`.
fn stage(act: &Act, repository: Id, batches: &[BatchRow]) -> Result<Option<StepEnd>, Refusal> {
    let Some(batch) = oldest(batches, &[BatchState::Queued]) else { return Ok(None) };
    let followed: BTreeMap<Id, FollowedBatch> = batches.iter().map(|other| (other.batch, FollowedBatch { state: other.state, follows: other.follows, landed: other.landed, survivors: other.survivors.map(SurvivorLink::Batch), needs_new_base: false })).collect();
    let base = match batch_split::followed_base(batch.follows, &followed, MASK_WIDTH).map_err(|_| Refusal::new(words::NOT_READY, "the links between the batches of one request do not end"))? {
        FollowedBase::First => batch.base,
        FollowedBase::Landed(head) => head,
        FollowedBase::Waiting => return did(Step::Waiting, Some(batch.batch), Batch::new(), false).map(Some),
        FollowedBase::Ended => {
            // No automatic rebase: the batch never stages, and its changes wait for a person.
            let rows = put_batch_as_read(act, &BatchRow { state: BatchState::Ended, ..batch.clone() })?.and(move_proposals(act, repository, &batch.proposals, held_for(HELD_FOLLOWED_BATCH_ENDED))?);
            return did(Step::Waiting, Some(batch.batch), rows, true).map(Some);
        }
    };
    let changes: Vec<Id> = batch.proposals.iter().filter_map(|id| act.row::<ProposalRow>(&proposal_key(repository, *id))).map(|proposal| proposal.change).collect();
    // WHAT THE BATCH OWES IS PINNED HERE, with its staging (the old plan was frozen with the base: `plan.rs`, and
    // `check_execute.rs` read the frozen plan): the two lists and the width as the Settings give them now. Every
    // later step reads them from the batch's row.
    let fast = act.texts(&keys::CHECKS_FAST);
    // With no fast check named no path is judged: only the prefixes the head moves through are staged.
    let window = if fast.is_empty() {
        1
    } else {
        width(act, batch.proposals.len())?
    };
    let owes = Owes {
        fast,
        slow: act.texts(&keys::CHECKS_SLOW),
        width: window as u32,
    };
    let mut paths = Vec::new();
    for mask in staging::speculative_masks(batch.proposals.len(), owes.width as usize) {
        let of_mask: Vec<Id> = changes.iter().enumerate().filter(|(index, _)| mask & (1 << index) != 0).map(|(_, change)| *change).collect();
        match commit(act, repository, base, of_mask)? {
            Commit::Recorded(tree) => paths.push(StagedPath { mask, tree }),
            Commit::Held(held) => return Ok(Some(StepEnd::WaitsOn(held, Batch::new()))),
            // A path of the batch cannot be committed: nothing of the batch is staged or checked, and the batch
            // ends. The changes of the refused path wait for a person and say why; every other change of the batch
            // touches nothing of it and is queued again, to be formed into a batch without them.
            Commit::Refused(_) => return refused_path(act, batch, mask).map(Some),
        }
    }
    let row = BatchRow { base, paths, state: BatchState::Staged, owes, ..batch.clone() };
    did(Step::Staged, Some(batch.batch), put_batch_as_read(act, &row)?, true).map(Some)
}

/// The path `mask` of a queued batch would not commit. When changes of the path overlap (they name one file), the
/// overlap is handed off ONCE as one task of the pack `tasks`, in this act: the batch ends in the same commit, so
/// no later step meets this refusal again, and an act that runs again is given the Gate's first answer and makes
/// no second task (a hand-off that is held for a person is asked once too: the rows do not wait for the answer).
/// The overlapping changes wait for a person and name the task; a change of the path that
/// overlaps nothing, like every change outside the path, is queued again. A refused path with no overlap (a
/// change that is not there) holds its changes `commit_refused`, as before.
// NAMES[code-history]: `code.conflict.record` (the base, the two trees, the paths) is called here once its form
// is published; until then the overlap is read from the files each change names in the queue's own rows.
fn refused_path(act: &Act, batch: &BatchRow, mask: u64) -> Result<StepEnd, Refusal> {
    let repository = batch.repository;
    let (of_path, outside): (Vec<(usize, Id)>, Vec<(usize, Id)>) = batch.proposals.iter().copied().enumerate().partition(|(index, _)| mask & (1 << index) != 0);
    let path: Vec<ProposalRow> = of_path.iter().filter_map(|(_, id)| act.row::<ProposalRow>(&proposal_key(repository, *id))).collect();
    let overlapping = overlap::overlapping(&path);
    let mut again: Vec<Id> = outside.into_iter().map(|(_, id)| id).collect();
    let ended = put_batch_as_read(act, &BatchRow { state: BatchState::Ended, ..batch.clone() })?;
    if overlapping.is_empty() {
        let held: Vec<Id> = path.iter().map(|proposal| proposal.proposal).collect();
        let rows = ended.and(move_proposals(act, repository, &held, held_for(HELD_COMMIT_REFUSED))?).and(move_proposals(act, repository, &again, in_state(ProposalState::Queued))?);
        return did(Step::Waiting, Some(batch.batch), rows, true);
    }
    let members: Vec<ProposalRow> = path.iter().filter(|proposal| overlapping.contains(&proposal.proposal)).cloned().collect();
    again.extend(path.iter().map(|proposal| proposal.proposal).filter(|id| !overlapping.contains(id)));
    // A verb of `tasks` acts at the call's place: the frame names none, so the same call goes through from the
    // pack's own work and from a person's `queue.drive`.
    let task = match leaned::call_at_the_calls_place::<_, overlap::Created>(act.core, &names::TASKS_CREATE, &overlap::task_for(repository, &members), None)? {
        Called::Done(created) => Some(created.task),
        // Made before by this act, its answer not at hand; or held for a person (the default asking policy): the
        // ask stands with that person and is the one ask of this overlap. The rows are written all the same, so no
        // later step meets this refusal and asks for a second task; the changes say `overlap` and name no task.
        Called::DoneBefore | Called::Held(_) => None,
    };
    let waits = |row: ProposalRow| ProposalRow { state: ProposalState::HeldForPerson, held_for: overlap::held_for(task), ..row };
    let rows = ended.and(move_proposals(act, repository, &overlapping, waits)?).and(move_proposals(act, repository, &again, in_state(ProposalState::Queued))?);
    did_waiting(Some(batch.batch), rows, words::HELD).map(|end| match end {
        // The changes queued again owe a step.
        StepEnd::Did(driven, rows, _, word) => StepEnd::Did(driven, rows, true, word),
        other => other,
    })
}

/// How the recording of one staged commit ended.
enum Commit {
    Recorded(Id),
    Held(HeldAct),
    /// `code-history` refused the commit: the changes do not apply on the parent, or one is not there.
    Refused(Refusal),
}

/// A commit of `changes` on `parent`, recorded by `code-history`. Called again in an act that ran before, the
/// nested act is done once and its answer is not at hand: the step is refused and its next try reads the row.
fn commit(act: &Act, repository: Id, parent: Id, changes: Vec<Id>) -> Result<Commit, Refusal> {
    match leaned::call::<_, CommitRecorded>(act.cx, act.core, &names::CODE_COMMIT_RECORD, &CommitRecordArgs { repository, parent, changes, evidence: Vec::new() }) {
        Ok(Called::Done(recorded)) => Ok(Commit::Recorded(recorded.commit)),
        Ok(Called::Held(held)) => Ok(Commit::Held(held)),
        Ok(Called::DoneBefore) => Err(Refusal::new(words::NOT_READY, "the commit was recorded before and its answer is not at hand")),
        Err(refusal) => Ok(Commit::Refused(refusal)),
    }
}

/// The checks one phase owes on the paths of a batch, each with the digest of its exact inputs. The lists are the
/// ones pinned with the batch's staging: a list emptied or changed since turns no standing work green.
fn owed_checks(act: &Act, batches: &[BatchRow], batch: &BatchRow, paths: &[StagedPath], phase: CheckPhase, green: Option<Id>) -> Vec<OwedCheck> {
    // The batch of the request: a batch of survivors stands for the quarantined batch it came from.
    let mut request = batch.batch;
    for _ in 0..batches.len() {
        match batches.iter().find(|source| source.survivors == Some(request)) {
            Some(source) => request = source.batch,
            None => break,
        }
    }
    let items = if phase == CheckPhase::Fast { &batch.owes.fast } else { &batch.owes.slow };
    let unfenced = Fence { name: String::new(), proved: false };
    paths
        .iter()
        .flat_map(|path| items.iter().map(move |item| (path, item)))
        // Bound to THIS request, as the old inputs named their candidate's batch: a verdict another request asked
        // for on the same tree is not found again for this one's landing.
        .map(|(path, item)| OwedCheck { mask: path.mask, tree: path.tree, item: item.clone(), phase, inputs: check_inputs::digest(&check_inputs::CheckInputs { asked_for: Some(request), ..inputs_of(act, batch.repository, path.tree, batch.base, green, item, phase, &unfenced, &[], [0; 32], false) }) })
        .collect()
}

/// The queue's own verdicts of a repository, as the agreement of paths reads them.
// CHOICE[MQ-11]: a check a run recorded in its own work area (`queue.check.record`) is evidence for a reuse by
// another run and not for a landing: only the queue's own run counts.
fn own_verdicts(act: &Act, repository: Id) -> Vec<VerdictRow> {
    act.verdicts(repository).into_iter().filter(|row| row.ran_by_try.is_none()).collect()
}

/// The queue's own verdicts of the checks `owed`, each read by its key: a verdict's id is made from what it
/// judged, so a step reads the verdicts it asks about and not every verdict the repository ever had.
fn verdicts_of(act: &Act, repository: Id, owed: &[OwedCheck]) -> Vec<VerdictRow> {
    owed.iter().filter_map(|check| act.row::<VerdictRow>(&verdict_key(repository, verdict_id(repository, check.tree, &check.item, check.phase, check.inputs, None)))).collect()
}

fn bound(rows: &[VerdictRow]) -> Vec<BoundVerdict> {
    rows.iter().map(|row| BoundVerdict { verdict: row.verdict, tree: row.tree, item: row.item.clone(), phase: row.phase, inputs: row.inputs, outcome: row.outcome, stands: row.stands }).collect()
}

/// The owed checks whose standing verdict is "no verdict": the filler ran or was asked and has not decided. They
/// are asked again at the next step, the wait between two steps being `queue.drive.every`.
fn undecided(owed: &[OwedCheck], verdicts: &[VerdictRow]) -> Vec<OwedCheck> {
    let bound = bound(verdicts);
    owed.iter().filter(|check| checks::verdict_for(check, &bound).is_some_and(|verdict| verdict.outcome == CheckOutcome::NoVerdict)).cloned().collect()
}

/// Asks for the first `queue.checks_at_once` of the missing checks and keeps each answer as a verdict.
fn ask(act: &Act, batch: &BatchRow, missing: &[OwedCheck], green: Option<Id>) -> Result<StepEnd, Refusal> {
    let at_once = act.int(&keys::CHECKS_AT_ONCE, CHECKS_AT_ONCE).max(1) as usize;
    let mut rows = Batch::new();
    for owed in missing.iter().take(at_once) {
        match check(act, batch, owed, green)? {
            // Only a check that decided leaves named outputs: one that could not run or gave no verdict writes
            // over nothing an earlier check of the tree observed.
            Ok((row, log, outputs)) => rows = rows.and(put_with_log(act, &row, &log)?).and(put_outputs(act, &row, if matches!(row.outcome, CheckOutcome::Pass | CheckOutcome::Fail) { &outputs } else { &[] })?),
            Err(held) => return Ok(StepEnd::WaitsOn(held, rows)),
        }
    }
    did(Step::Checked, Some(batch.batch), rows, true)
}

/// One check of one tree, answered by the filler its item names. Whatever is not a bound answer is "could not
/// run": never a pass, never a failure.
fn check(act: &Act, batch: &BatchRow, owed: &OwedCheck, green: Option<Id>) -> Result<Result<(VerdictRow, Vec<u8>, Vec<NamedOutput>), HeldAct>, Refusal> {
    let (filler, check) = owed.item.split_once(':').unwrap_or((&owed.item, ""));
    let could_not_run = CheckAnswer { tree: owed.tree, inputs: owed.inputs, outcome: CheckOutcome::CouldNotRun, machine: None, fence: Fence { name: String::new(), proved: false }, log: Vec::new(), outputs: Vec::new(), person_sees: Vec::new(), accepts: 0, votes: 0 };
    let review = act.text(&keys::REVIEW) == Some(REVIEW_REVIEW);
    let answer = match (filler, Name::parse(filler)) {
        // NAMES[code-history]: the contract check reads the tree's files through `code.read`; until that pack is
        // built it could not run. NAMES[sandbox-runner]: a repository's own command runs behind that pack's fence.
        (port::OWN_CONTRACT | port::OWN_COMMAND, _) | (_, Err(_)) => could_not_run,
        (_, Ok(pack)) => {
            let request = CheckRequest {
                repository: batch.repository,
                tree: owed.tree,
                base: batch.base,
                green,
                inputs: owed.inputs,
                phase: owed.phase,
                check: check.to_owned(),
                fast: batch.owes.fast.clone(),
                slow: batch.owes.slow.clone(),
                network: Name::parse(act.text(&keys::CHECK_NETWORK).unwrap_or(crate::declaration::NETWORK_NONE)).unwrap_or(Name::new(crate::declaration::NETWORK_NONE)),
                critics: if review { count(act, &keys::REVIEW_CRITICS, crate::declaration::REVIEW_CRITICS)? } else { 0 },
                // Not set: any number of votes.
                votes: count(act, &keys::REVIEW_VOTES, i64::from(u32::MAX))?,
            };
            match act.core.call_port(&PortCall::new(port::CHECK, port::RUN).filled_by(pack), &encode(&request), None) {
                PortAnswer::Answered(bytes) => match read::<CheckAnswer>(&bytes, "the filler's answer") {
                    // A verdict is bound to its tree and inputs, and its reasons and named outputs to their ceilings.
                    // A review's count is bound too: no more accepting votes than votes, no more votes than asked for.
                    Ok(answer) if answer.tree == owed.tree && answer.inputs == owed.inputs && answer.person_sees.len() <= PERSON_SEES_CEILING && answer.person_sees.iter().all(|reason| reason.len() <= PERSON_SEES_CEILING) && outputs_within_ceilings(&answer.outputs) && answer.accepts <= answer.votes && answer.votes <= request.votes => answer,
                    _ => could_not_run,
                },
                PortAnswer::Held(held) => return Ok(Err(held)),
                // The filler's act was applied before and its answer is not at hand: that is no sign that the check
                // still runs, and no leave to run it again at every step. It could not be read: the check waits for
                // a person's `queue.recheck`, and the verdict's log says why.
                PortAnswer::DoneNotAtHand(_) => CheckAnswer { log: b"the filler's act was applied before and its answer is not at hand".to_vec(), ..could_not_run },
                // The filler is not installed, is switched off or refused: the verdict's log says why, in the
                // Gate's own words.
                PortAnswer::Refused(refusal) => CheckAnswer { log: format!("{}: {}", refusal.word, refusal.why).into_bytes(), ..could_not_run },
                _ => could_not_run,
            }
        }
    };
    let mut log = answer.log;
    if log.len() > LOG_BYTES_CEILING {
        log.drain(..log.len() - LOG_BYTES_CEILING);
    }
    let row = VerdictRow {
        verdict: verdict_id(batch.repository, owed.tree, &owed.item, owed.phase, owed.inputs, None),
        repository: batch.repository,
        tree: owed.tree,
        item: owed.item.clone(),
        phase: owed.phase,
        inputs: owed.inputs,
        outcome: answer.outcome,
        machine: answer.machine,
        // A filler's word that its fence was proved is data, as a recorded check's is (`verdicts::record`): nothing
        // here authenticates a fence until the runner's own answer does (NAMES[sandbox-runner]). The row keeps the
        // name the filler gave and says "not proved".
        fence: Fence { name: answer.fence.name, proved: false },
        ran_by_try: None,
        reused_from: None,
        reused_from_try: None,
        environment_names: Vec::new(),
        environment_digest: [0; 32],
        reads_world: false,
        person_sees: answer.person_sees,
        accepts: answer.accepts,
        votes: answer.votes,
        log_bytes: log.len() as u64,
        log_record: None,
        stands: true,
        at: act.cx.at,
    };
    Ok(Ok((row, log, answer.outputs)))
}

/// Within the ceilings, and no name twice: of two outputs of one answer under one name, neither is the output.
fn outputs_within_ceilings(outputs: &[NamedOutput]) -> bool {
    let names: std::collections::BTreeSet<&str> = outputs.iter().map(|output| output.name.as_str()).collect();
    outputs.len() <= OUTPUTS_CEILING && names.len() == outputs.len() && outputs.iter().all(|output| !output.name.is_empty() && output.name.len() <= ITEM_BYTES_CEILING && output.bytes.len() <= LOG_BYTES_CEILING)
}

/// A staged batch: its fast checks are asked for; when every path passed it lands or waits for a person; when a
/// path failed the bad change is found and goes back to its writer.
fn check_or_land(act: &Act, repository: Id, batches: &[BatchRow]) -> Result<Option<StepEnd>, Refusal> {
    // A ready batch that waits for a person is read again too: a verdict a recheck was asked for is owed again.
    let Some(batch) = oldest(batches, &[BatchState::Staged, BatchState::Ready]) else { return Ok(None) };
    let green = newest_landed(batches, &[BatchState::Green]);
    let staged: Vec<u64> = batch.paths.iter().map(|path| path.mask).collect();
    let owed = owed_checks(act, batches, batch, &batch.paths, CheckPhase::Fast, green);
    let verdicts = verdicts_of(act, repository, &owed);
    let end = match checks::all_paths_pass(batch.proposals.len(), batch.owes.width as usize, &staged, &owed, &bound(&verdicts)) {
        PathsAgree::Waiting { missing } if missing.is_empty() => did(Step::Waiting, Some(batch.batch), Batch::new(), false)?,
        PathsAgree::Waiting { missing } => ask(act, batch, &missing, green)?,
        // Could not run, or no verdict: nothing lands, and nothing is a failure. A check that gave no verdict is
        // asked again at the next step (its filler has not decided yet); one that could not run waits for a recheck.
        PathsAgree::NotJudged { .. } => match undecided(&owed, &verdicts) {
            again if again.is_empty() => did(Step::Waiting, Some(batch.batch), Batch::new(), false)?,
            again => ask(act, batch, &again, green)?,
        },
        PathsAgree::AllPass => {
            let mut reasons: Vec<String> = verdicts.iter().filter(|row| row.stands && owed.iter().any(|check| check.tree == row.tree && check.item == row.item && check.inputs == row.inputs)).flat_map(|row| row.person_sees.clone()).collect();
            // A removed public name holds a change for a person only while the Setting says so (on, the default
            // and what an unreadable value reads as).
            if act.cx.settings.get(&keys::PERSON_SEES_REMOVED_PUBLIC_NAME).and_then(|value| value.as_bool()) == Some(false) {
                reasons.retain(|reason| !reason.starts_with(REASON_REMOVED_PUBLIC_NAME));
            }
            // `review`: the critics' verdict is needed before a landing: a standing verdict on the batch's full path
            // whose accepting votes reach `queue.review.critics`. Without one the change waits for a person. A
            // value of `queue.review` that does not read is `held`.
            // Only the filler `queue.review.filler` names gives review votes (old `merge_queue/review_policy.rs`:
            // the vault's policy names what inherited work must pass); none named, none counts.
            let critics = count(act, &keys::REVIEW_CRITICS, crate::declaration::REVIEW_CRITICS)?;
            let full_path = staged.iter().copied().max();
            let reviewer = act.text(&keys::REVIEW_FILLER).filter(|name| !name.is_empty());
            let from_reviewer = |item: &str| reviewer.is_some_and(|name| item.split(':').next() == Some(name));
            let accepted = verdicts.iter().any(|row| row.stands && row.accepts >= critics && from_reviewer(&row.item) && owed.iter().any(|check| Some(check.mask) == full_path && check.tree == row.tree && check.item == row.item && check.inputs == row.inputs));
            match act.text(&keys::REVIEW) {
                Some(REVIEW_LAND_ON_GREEN) => {}
                Some(REVIEW_REVIEW) if accepted => {}
                Some(REVIEW_REVIEW) if reviewer.is_none() => reasons.extend([HELD_REVIEW.to_owned(), HELD_REVIEW_NO_FILLER.to_owned()]),
                _ => reasons.push(HELD_REVIEW.to_owned()),
            }
            reasons.sort();
            reasons.dedup();
            let waits_as_it_did = batch.state == BatchState::Ready && batch.proposals.iter().filter_map(|id| act.row::<ProposalRow>(&proposal_key(repository, *id))).all(|row| row.state == ProposalState::HeldForPerson && reasons.iter().all(|reason| row.held_for.contains(reason)));
            if reasons.is_empty() {
                land(act, batch, None)?.0
            } else if waits_as_it_did {
                did(Step::Waiting, Some(batch.batch), Batch::new(), false)?
            } else {
                let rows = put_batch_as_read(act, &BatchRow { state: BatchState::Ready, ..batch.clone() })?.and(move_proposals(act, repository, &batch.proposals, |row| ProposalRow { state: ProposalState::HeldForPerson, held_for: reasons.clone(), ..row })?);
                did_waiting(Some(batch.batch), rows, words::HELD)?
            }
        }
        // THE REVIEW OF A REMOVED PUBLIC NAME COMES BEFORE THE DIAGNOSIS (the old `contract_review.rs`, fix 4365:
        // a red staged batch is held before its diagnosis while a removed public name on one of its paths waits
        // for a person). The queue's own work finds no bad change of such a batch: the changes of the paths whose
        // standing verdict names a removed public name wait for a person and say which name, bound to the
        // verdicts as they stand in this act. A person's own step (`queue.drive`) is the decision that lets the
        // diagnosis run, in that same act and on those same verdicts; it turns no verdict: the batch stays red
        // and the bad change goes back with its failing verdict.
        PathsAgree::Red { .. } => match removed_names_to_review(act, batch, &owed, &verdicts) {
            Some((reasons, on_paths)) if act.cx.is_own_act_of(&crate::PACK) => {
                let waits_as_it_did = on_paths.iter().filter_map(|id| act.row::<ProposalRow>(&proposal_key(repository, *id))).all(|row| row.state == ProposalState::HeldForPerson && row.held_for == reasons);
                if waits_as_it_did {
                    did(Step::Waiting, Some(batch.batch), Batch::new(), false)?
                } else {
                    did_waiting(Some(batch.batch), move_proposals(act, repository, &on_paths, |row| ProposalRow { state: ProposalState::HeldForPerson, held_for: reasons.clone(), ..row })?, words::HELD)?
                }
            }
            _ => find_the_bad_change(act, batch, &owed, &verdicts, green)?,
        },
    };
    Ok(Some(end))
}

/// The removed public names a person must see before a red batch is diagnosed, and the changes they are asked
/// about: the names the standing verdicts of the batch's owed checks list, sorted, and the proposals of the paths
/// those verdicts judged, in batch order. `None` when no verdict names one, or the Setting says a person does not
/// see them.
fn removed_names_to_review(act: &Act, batch: &BatchRow, owed: &[OwedCheck], verdicts: &[VerdictRow]) -> Option<(Vec<String>, Vec<Id>)> {
    if act.cx.settings.get(&keys::PERSON_SEES_REMOVED_PUBLIC_NAME).and_then(|value| value.as_bool()) == Some(false) {
        return None;
    }
    let (mut reasons, mut paths) = (Vec::new(), 0_u64);
    for row in verdicts.iter().filter(|row| row.stands) {
        let removed: Vec<String> = row.person_sees.iter().filter(|reason| reason.starts_with(REASON_REMOVED_PUBLIC_NAME)).cloned().collect();
        if let Some(check) = owed.iter().find(|check| check.tree == row.tree && check.item == row.item && check.inputs == row.inputs).filter(|_| !removed.is_empty()) {
            reasons.extend(removed);
            paths |= check.mask;
        }
    }
    reasons.sort();
    reasons.dedup();
    let on_paths: Vec<Id> = batch.proposals.iter().enumerate().filter(|(index, _)| *index < MASK_WIDTH && paths & (1 << index) != 0).map(|(_, id)| *id).collect();
    (!reasons.is_empty()).then_some((reasons, on_paths))
}

/// Only a batch whose every path passed comes here. The head moves from the batch's base through each landed
/// prefix of the batch in order (one change at a time, each prefix a staged path that passed) to its full path, by
/// `code.pointer.advance`, which expects the value before. Each move is a nested act that is applied apart from
/// this one, so the rows say how far the head got: a landing that stops at prefix k (the move is held or refused)
/// writes that the head carries k-1 changes and why the rest wait, and the next step starts from there: no prefix
/// is landed twice and none is forgotten.
///
/// THE POINTER FIRST. The exact intent of every move is in the batch's own row since its staging, under the
/// batch's key: the base, and each prefix's commit in order. A move is a nested act that is applied apart from
/// this step's rows, so a stop between the two, or a person's yes to a held move, leaves the head on a prefix the
/// rows do not know. Before it asks for anything, the step reads the real head from `code-history` and settles
/// from it: a prefix whose commit the head names is carried, whatever the rows say, and no move is asked for it
/// again.
///
/// THE QUEUE'S OWN WORK makes no move here: the move to the next prefix is a piece of work of its own
/// (`MoveWork`, one for each prefix), and the try of that work hands its move's end in as `moved` after it made
/// it: a done move is settled from the pointer like any other, a refused one stops the landing here.
fn land(act: &Act, batch: &BatchRow, moved: Option<Result<Called<PointerAdvanced>, Refusal>>) -> Result<(StepEnd, usize), Refusal> {
    let total = batch.proposals.len().min(MASK_WIDTH);
    let mut trees = Vec::new();
    for count in 1..=total {
        let prefix = (1_u64 << count) - 1;
        trees.push(batch.paths.iter().find(|path| path.mask == prefix).ok_or_else(|| Refusal::new(words::NOT_READY, "a prefix of the batch is not staged"))?.tree);
    }
    let recorded = (batch.landed_through as usize).min(total);
    let carried_by_the_head = pointer(act, batch.repository, POINTER_HEAD).and_then(|at| trees.iter().position(|tree| *tree == at)).map_or(0, |index| index + 1);
    let before = recorded.max(carried_by_the_head);
    let (mut through, mut head) = (before, if before > 0 { trees[before - 1] } else { batch.base });
    let own = act.cx.is_own_act_of(&crate::PACK);
    let mut stopped = None;
    match moved {
        Some(Err(refusal)) => stopped = Some(Err(refusal)),
        Some(Ok(_)) => {}
        // The rows know what the head carries and a prefix is still to land: its move is asked for as work.
        None if own && before == recorded && before < total => {
            let work = MoveWork { repository: batch.repository, batch: batch.batch, pointer: POINTER_HEAD.to_owned(), expected: head, to: trees[before], red: None, what: MoveOf::Prefix };
            return Ok((StepEnd::Moves(work), before));
        }
        None => {}
    }
    for (count, tree) in trees.iter().enumerate().skip(if own { total } else { before }).map(|(index, tree)| (index + 1, *tree)) {
        let args = PointerAdvanceArgs { repository: batch.repository, pointer: POINTER_HEAD.to_owned(), expected: Some(head), to: tree };
        match leaned::call::<_, PointerAdvanced>(act.cx, act.core, &names::CODE_POINTER_ADVANCE, &args) {
            // Done now, or done before by this same act (a stop between the advance and this commit): landed once.
            Ok(Called::Done(_) | Called::DoneBefore) => (through, head) = (count, tree),
            other => {
                stopped = Some(other);
                break;
            }
        }
    }
    let (carried, rest) = batch.proposals.split_at(through);
    // The batch's row and its changes the head carries, as far as the landing got.
    let as_far_as_it_got = |state: BatchState| -> Result<Batch, Refusal> {
        let row = BatchRow { state, landed: (through > 0).then_some(head), landed_through: through as u32, ..batch.clone() };
        Ok(put_batch_as_read(act, &row)?.and(move_proposals(act, batch.repository, carried, |row| ProposalRow { state: ProposalState::Landed, batch: Some(batch.batch), held_for: Vec::new(), ..row })?))
    };
    let end = match stopped {
        None if through == total => did(Step::Landed, Some(batch.batch), as_far_as_it_got(BatchState::Landed)?, true),
        // A prefix landed and the rows are settled from the pointer: the next step asks for the next prefix.
        None => did(Step::Waiting, Some(batch.batch), as_far_as_it_got(batch.state)?, true),
        // The move to the next prefix waits for a person. What landed before it in this act is written.
        Some(Ok(Called::Held(held))) => {
            // A batch a person's landing formed in this act and that no row holds is not written: the person's
            // own act waits on the held move and runs again.
            let stored = act.view.get(&batch_key(batch.repository, batch.batch)).is_some();
            let rows = if stored { as_far_as_it_got(batch.state)?.and(move_proposals(act, batch.repository, rest, held_for(HELD_LANDING_HELD))?) } else { Batch::new() };
            Ok(StepEnd::WaitsOn(held, rows))
        }
        // The head moved under the batch: nothing more lands, nothing is reset and nothing is rebased. The old
        // driver's rule: such a batch needs a new base. What the head carries of it landed; the rest of its changes
        // wait for a person and say so; the batch is out of the line, so the next step goes on with the next one.
        Some(Err(refusal)) if refusal.word.as_str() == "code.pointer_moved" => {
            let stored = act.view.get(&batch_key(batch.repository, batch.batch)).is_some();
            if through > 0 {
                did(Step::Landed, Some(batch.batch), as_far_as_it_got(BatchState::Landed)?.and(move_proposals(act, batch.repository, rest, held_for(HELD_NEEDS_NEW_BASE))?), true)
            } else if stored {
                did(Step::Waiting, Some(batch.batch), as_far_as_it_got(BatchState::Ended)?.and(move_proposals(act, batch.repository, rest, held_for(HELD_NEEDS_NEW_BASE))?), true)
            } else {
                // A batch of one change that a person's landing formed in this act and that no row holds: nothing
                // of it is written, and its change goes on waiting and says that the base moved.
                let waits = |row: ProposalRow| {
                    let mut held_for = row.held_for.clone();
                    if !held_for.iter().any(|reason| reason == HELD_BASE_MOVED) {
                        held_for.push(HELD_BASE_MOVED.to_owned());
                    }
                    ProposalRow { state: ProposalState::HeldForPerson, held_for, ..row }
                };
                did(Step::Waiting, Some(batch.batch), move_proposals(act, batch.repository, rest, waits)?, false)
            }
        }
        // Another refusal after a prefix landed: the rows say how far the head got and that the rest was refused.
        Some(Err(_)) if through > 0 && !own => did(Step::Waiting, Some(batch.batch), as_far_as_it_got(batch.state)?.and(move_proposals(act, batch.repository, rest, held_for(HELD_LANDING_REFUSED))?), false),
        // A person's no to the move the queue's own work asked for (or an ask that ended): the batch is ready for
        // a person's own landing, its changes the head does not carry wait and say why, with the refusal's word.
        // The work of that move is done: the queue asks no second time.
        Some(Err(refusal)) if own => {
            let waits = |row: ProposalRow| ProposalRow { state: ProposalState::HeldForPerson, held_for: vec![HELD_LANDING_REFUSED.to_owned(), refusal.word.to_string()], ..row };
            did_waiting(Some(batch.batch), as_far_as_it_got(BatchState::Ready)?.and(move_proposals(act, batch.repository, rest, waits)?), words::HELD)
        }
        Some(Err(refusal)) => Err(refusal),
        Some(Ok(Called::Done(_) | Called::DoneBefore)) => did(Step::Waiting, Some(batch.batch), Batch::new(), false),
    };
    Ok((end?, through))
}

/// A red batch: the halving over the verdicts at hand, every decision kept in order and saved with the quarantine
/// in one commit. The bad change goes back to its writer with its failing verdict.
fn find_the_bad_change(act: &Act, batch: &BatchRow, owed: &[OwedCheck], verdicts: &[VerdictRow], green: Option<Id>) -> Result<StepEnd, Refusal> {
    let bound = bound(verdicts);
    // A path is red when one of its checks failed, passed when every one of them passed, and not judged otherwise
    // (a check is missing, could not run or gave no verdict): the halving then asks for it and waits.
    let judged = batch.paths.iter().filter_map(|path| {
        let of_path: Vec<Option<&BoundVerdict>> = owed.iter().filter(|check| check.mask == path.mask).map(|check| checks::verdict_for(check, &bound)).collect();
        let failed = of_path.iter().flatten().find(|verdict| verdict.outcome == CheckOutcome::Fail);
        let all_passed = of_path.iter().all(|verdict| verdict.is_some_and(|verdict| verdict.outcome == CheckOutcome::Pass));
        match (failed, of_path.first().copied().flatten()) {
            (Some(failed), _) => Some((path.mask, PathVerdict { verdict: failed.verdict, red: true })),
            (None, Some(first)) if all_passed => Some((path.mask, PathVerdict { verdict: first.verdict, red: false })),
            _ => None,
        }
    });
    match diagnosis::diagnose_red(batch.proposals.len(), batch.owes.width as usize, &batch.paths.iter().map(|path| path.mask).collect::<Vec<_>>(), &judged.collect::<BTreeMap<u64, PathVerdict>>()) {
        Diagnosis::Found { members, failing_mask, verdict, decisions } => {
            let returned: Vec<Id> = members.iter().filter_map(|index| batch.proposals.get(*index).copied()).collect();
            let tree_of = |mask: u64| batch.paths.iter().find(|path| path.mask == mask).map(|path| path.tree);
            let decisions = decisions.iter().filter_map(|made| tree_of(made.checked_mask).map(|tree| Decision { parent_mask: made.parent_mask, checked_mask: made.checked_mask, tree, verdict: made.verdict })).collect();
            let row = BatchRow { state: BatchState::Quarantined, decisions, quarantine: Some(Quarantine { proposals: returned.clone(), failing_mask, verdict }), ..batch.clone() };
            // A removed public name is routed to a person on a RED verdict too (the old `contract_review.rs`, fix
            // 4365: "the verdict stays red"): the returned change carries the reason beside its failing verdict,
            // while the Setting says a person sees it. Nothing of the red result changes.
            let sees_removed = act.cx.settings.get(&keys::PERSON_SEES_REMOVED_PUBLIC_NAME).and_then(|value| value.as_bool()) != Some(false);
            let failing_tree = tree_of(failing_mask);
            let mut removed: Vec<String> = verdicts.iter().filter(|row| sees_removed && row.stands && Some(row.tree) == failing_tree).flat_map(|row| row.person_sees.iter().filter(|reason| reason.starts_with(REASON_REMOVED_PUBLIC_NAME)).cloned()).collect();
            removed.sort();
            removed.dedup();
            let rows = put_batch_as_read(act, &row)?.and(move_proposals(act, batch.repository, &returned, |row| ProposalRow { state: ProposalState::Returned, returned_with: Some(verdict), held_for: removed.clone(), ..row })?);
            did(Step::Diagnosed, Some(batch.batch), rows, true)
        }
        Diagnosis::PathNotStaged { mask } => Err(Refusal::new(words::NOT_READY, format!("the path {mask} of the batch is not staged"))),
        // The halving needs the verdict of one more path: its missing checks are asked for, and no other.
        Diagnosis::Needs { checked_mask, .. } => {
            let missing: Vec<OwedCheck> = owed.iter().filter(|check| check.mask == checked_mask && checks::verdict_for(check, &bound).is_none()).cloned().collect();
            let again: Vec<OwedCheck> = undecided(owed, verdicts).into_iter().filter(|check| check.mask == checked_mask).collect();
            match (missing.is_empty(), again.is_empty()) {
                (false, _) => ask(act, batch, &missing, green),
                (true, false) => ask(act, batch, &again, green),
                (true, true) => did(Step::Waiting, Some(batch.batch), Batch::new(), false),
            }
        }
        Diagnosis::NoRedPath { .. } => did(Step::Waiting, Some(batch.batch), Batch::new(), false),
    }
}

/// The survivors of a quarantined batch are decided once and queued again as a batch of their own.
fn queue_survivors(act: &Act, repository: Id, batches: &[BatchRow]) -> Result<Option<StepEnd>, Refusal> {
    let Some(batch) = batches.iter().filter(|batch| batch.state == BatchState::Quarantined && batch.survivors.is_none()).min_by_key(|batch| (batch.formed_at, batch.batch)) else { return Ok(None) };
    let quarantined = batch.quarantine.as_ref().map(|quarantine| quarantine.proposals.clone()).unwrap_or_default();
    // The green each member was reviewed on. A later batch of a split request stays pinned to its request's
    // green, the one its members were reviewed on, while green moves on.
    let reviewed_green: Vec<Id> = batch.proposals.iter().filter_map(|id| act.row::<ProposalRow>(&proposal_key(repository, *id))).map(|proposal| proposal.base).collect();
    let pinned_green = batch.follows.and(reviewed_green.first().copied());
    let source = QuarantinedSource { state: batch.state, base: batch.base, pinned_green, proposals: batch.proposals.clone(), reviewed_green: reviewed_green.clone(), quarantined, disposition: None, effect_in_flight: batches.iter().any(|other| waits_in_line(other) && other.landed_through > 0) };
    // The old `survivors.rs` held while a landing's intent was open and compared the LIVE head: a landing that
    // began and has not ended is such an intent (its batch waits in line and the head carries a prefix of it), and
    // the head is read from `code-history`.
    let head = pointer(act, repository, POINTER_HEAD).unwrap_or(batch.base);
    // Until green names a tree the queue knows no pin of its own: the first member's reviewed green stands for it.
    let green = newest_landed(batches, &[BatchState::Green]).or(reviewed_green.first().copied()).unwrap_or(batch.base);
    let survivors_batch = Id::of(purposes::BATCH, &[&repository.to_stored(), b"survivors", &batch.batch.to_stored()]);
    let end = match survivors::form_survivors(&source, SurvivorCaller::Step, head, green, survivors_batch) {
        SurvivorFormation::Decided { link: SurvivorLink::Batch(id), survivors, .. } => {
            // The survivors take their source's place in its request AND IN THE LINE (the old `survivors.rs` kept the
            // source's sequence, and `batch_split.rs` follows the survivor link): they follow what it followed and
            // carry the moment it was formed at, so the group that follows the source in a split request, formed
            // before these survivors were, is not taken first and left waiting for them for ever.
            let formed = BatchRow { batch: id, repository, base: batch.base, proposals: survivors.clone(), paths: Vec::new(), state: BatchState::Queued, follows: batch.follows, landed: None, landed_through: 0, decisions: Vec::new(), quarantine: None, survivors: None, formed_at: batch.formed_at, owes: Owes::default(), moving: None };
            let rows = put_batch_as_read(act, &BatchRow { survivors: Some(id), ..batch.clone() })?.and(put_batch_as_read(act, &formed)?).and(move_proposals(act, repository, &survivors, |row| ProposalRow { batch: Some(id), ..row })?);
            did(Step::Requeued, Some(id), rows, true)?
        }
        // Every member was quarantined: the batch ended without landing.
        SurvivorFormation::Decided { link: SurvivorLink::Empty, .. } => did(Step::Requeued, Some(batch.batch), put_batch_as_read(act, &BatchRow { state: BatchState::Ended, ..batch.clone() })?, true)?,
        // The head or green moved past the base: nothing rebases, the survivors wait for a person.
        SurvivorFormation::Refused(SurvivorRefusal::NeedsNewBase) => {
            let waiting: Vec<Id> = batch.proposals.iter().filter(|id| !source.quarantined.contains(id)).copied().collect();
            let rows = put_batch_as_read(act, &BatchRow { state: BatchState::Ended, ..batch.clone() })?.and(move_proposals(act, repository, &waiting, held_for(HELD_NEEDS_NEW_BASE))?);
            did(Step::Waiting, Some(batch.batch), rows, true)?
        }
        SurvivorFormation::Refused(_) => did(Step::Waiting, Some(batch.batch), Batch::new(), false)?,
    };
    Ok(Some(end))
}

/// Green follows the OLDEST landed batch: in the order of commits, with no gap; a later success waits for the
/// earlier results. With slow checks named, green names only a tree whose every slow check passed; a missing
/// verdict holds green and is not a red verdict; a failed one on ANY landed batch rolls the whole suffix that is
/// not green back to green.
fn green_follows(act: &Act, repository: Id, batches: &[BatchRow]) -> Result<Option<StepEnd>, Refusal> {
    let pending = in_commit_order(batches, &[BatchState::Landed]);
    let Some(batch) = pending.first().copied() else { return Ok(None) };
    let green = newest_landed(batches, &[BatchState::Green]);
    let mut slow = Vec::new();
    for landed_batch in &pending {
        // A landed batch that pins nothing says nothing of its slow checks: green waits, it does not follow.
        if landed_batch.owes.is_unpinned() {
            return did(Step::Waiting, Some(landed_batch.batch), Batch::new(), false).map(Some);
        }
        let landed = landed_batch.landed.ok_or_else(|| Refusal::new(words::NOT_READY, "a landed batch names no head"))?;
        let owed = owed_checks(act, batches, landed_batch, &[StagedPath { mask: u64::MAX, tree: landed }], CheckPhase::Slow, green);
        let verdicts = verdicts_of(act, repository, &owed);
        let bound = bound(&verdicts);
        let judged: Vec<Option<BoundVerdict>> = owed.iter().map(|check| checks::verdict_for(check, &bound).cloned()).collect();
        if let Some(failed) = judged.iter().flatten().find(|verdict| verdict.outcome == CheckOutcome::Fail) {
            return or_waits_on_a_moved_pointer(roll_back_the_suffix(act, batches, Some((landed_batch.batch, failed.verdict))), batch.batch).map(Some);
        }
        slow.push((landed, owed, judged, verdicts));
    }
    // The pointer first for a roll-back with no failed check (one by hand whose rows did not land): the live head
    // names the commit this batch was staged on, so the head does not carry the suffix the rows call landed.
    // Nothing of it turns green: it is settled as rolled back, once.
    if pointer(act, repository, POINTER_HEAD) == Some(batch.base) {
        return roll_back_the_suffix(act, batches, None).map(Some);
    }
    let (landed, owed, judged, verdicts) = slow.swap_remove(0);
    let missing: Vec<OwedCheck> = owed.iter().zip(&judged).filter(|(_, verdict)| verdict.is_none()).map(|(check, _)| check.clone()).collect();
    if !missing.is_empty() {
        return ask(act, batch, &missing, green).map(Some);
    }
    if judged.iter().flatten().any(|verdict| verdict.outcome != CheckOutcome::Pass) {
        return match undecided(&owed, &verdicts) {
            again if again.is_empty() => did(Step::Waiting, Some(batch.batch), Batch::new(), false).map(Some),
            again => ask(act, batch, &again, green).map(Some),
        };
    }
    // THE POINTER FIRST, as for the head: green's move is a nested act applied apart from this step's rows. After a
    // stop between the two, or a person's yes to a held move, green already names this batch's commit and the rows
    // do not know: the step settles from the real pointer and asks for no second move. Only here, after every
    // slow check of the tree passed: the pointer's word alone turns nothing green.
    let args = PointerAdvanceArgs { repository, pointer: POINTER_GREEN.to_owned(), expected: Some(green.unwrap_or(batch.base)), to: landed };
    let live = pointer(act, repository, POINTER_GREEN);
    let advanced = if live == Some(landed) {
        Called::DoneBefore
    } else if act.cx.is_own_act_of(&crate::PACK) {
        // A green pointer that names neither the commit the move expects nor this batch's moved under the queue:
        // green waits and the step goes on, and no move that can only be refused is asked for.
        if live.is_some_and(|at| at != green.unwrap_or(batch.base)) {
            return did(Step::Waiting, Some(batch.batch), Batch::new(), false).map(Some);
        }
        // Green's move by the queue's own work is a piece of work of its own.
        return Ok(Some(StepEnd::Moves(MoveWork { repository, batch: batch.batch, pointer: POINTER_GREEN.to_owned(), expected: green.unwrap_or(batch.base), to: landed, red: None, what: MoveOf::Green })));
    } else {
        match leaned::call::<_, PointerAdvanced>(act.cx, act.core, &names::CODE_POINTER_ADVANCE, &args) {
            Ok(advanced) => advanced,
            Err(refusal) => return or_waits_on_a_moved_pointer(Err(refusal), batch.batch).map(Some),
        }
    };
    match advanced {
        Called::Held(held) => Ok(Some(StepEnd::WaitsOn(held, Batch::new()))),
        Called::Done(_) | Called::DoneBefore => {
            let rows = put_batch_as_read(act, &BatchRow { state: BatchState::Green, ..batch.clone() })?.and(move_proposals(act, repository, landed_of(batch), in_state(ProposalState::Green))?);
            did(Step::Green, Some(batch.batch), rows, true).map(Some)
        }
    }
}

/// A pointer that moved under the queue stops green, not the step: green waits (the batch stays landed, which is
/// what the head carries), and the rest of the step goes on, so the line is not stopped by a pointer the queue
/// cannot read. Where the pointer stands is `code-history`'s to tell (NAMES[code-history]: a pointer's read verb).
fn or_waits_on_a_moved_pointer(end: Result<StepEnd, Refusal>, batch: Id) -> Result<StepEnd, Refusal> {
    match end {
        Err(refusal) if refusal.word.as_str() == "code.pointer_moved" => did(Step::Waiting, Some(batch), Batch::new(), false),
        other => other,
    }
}

/// The whole suffix of landed batches that green does not carry is rolled back: the head moves from where the
/// queue's rows say it stands to the base of the oldest such batch, which is the commit green names. No commit is
/// deleted. The changes of the batch a slow check failed on go back to their writers with that verdict; every
/// other change the head carried is queued again. A batch that waits in line was formed on a head that is no
/// longer the head: it ends in the same commit and its changes are queued again, to be staged on the head the
/// roll-back left (a landing that had begun is rolled back with the rest).
// CHOICE[MQ-8]: a roll-back to green is a pointer move by the queue under its own Grant, with no ask of its own.
fn roll_back_the_suffix(act: &Act, batches: &[BatchRow], red: Option<(Id, Id)>) -> Result<StepEnd, Refusal> {
    let mut suffix = in_commit_order(batches, &[BatchState::Landed]);
    suffix.extend(batches.iter().filter(|batch| waits_in_line(batch) && batch.landed_through > 0));
    let (Some(oldest), Some(stands)) = (suffix.first(), head_by_rows(batches)) else { return did(Step::Idle, None, Batch::new(), false) };
    let own = act.cx.is_own_act_of(&crate::PACK);
    // THE EXACT INTENT of a roll-back is the commit it goes to: the base of the oldest batch green does not carry,
    // which is the commit green names. It is checked against the LIVE green pointer before anything moves: where
    // green names another commit, nothing is rolled back onto a commit green does not name.
    if pointer(act, oldest.repository, POINTER_GREEN).is_some_and(|green| green != oldest.base) {
        return if own { did(Step::Waiting, Some(oldest.batch), Batch::new(), false) } else { Err(Refusal::new(words::NOT_READY, "the green pointer does not name the base of the oldest landed batch: nothing is rolled back onto a commit green does not name")) };
    }
    // THE POINTER FIRST, as for a landing: the move of a roll-back is a nested act applied apart from this step's
    // rows. Where the live head already names the commit the roll-back goes to and the rows still say the suffix
    // is landed, the move landed and its rows did not: the suffix is settled here, once, and no move that expects
    // the abandoned head is asked for.
    if pointer(act, oldest.repository, POINTER_HEAD) == Some(oldest.base) {
        return suffix_rolled_back(act, batches, red, oldest.batch);
    }
    if own {
        // The roll-back by the queue's own work is a piece of work of its own, like every guarded move.
        return Ok(StepEnd::Moves(MoveWork { repository: oldest.repository, batch: oldest.batch, pointer: POINTER_HEAD.to_owned(), expected: stands, to: oldest.base, red, what: MoveOf::RollBack }));
    }
    let args = PointerAdvanceArgs { repository: oldest.repository, pointer: POINTER_HEAD.to_owned(), expected: Some(stands), to: oldest.base };
    match leaned::call::<_, PointerAdvanced>(act.cx, act.core, &names::CODE_POINTER_ADVANCE, &args)? {
        Called::Held(held) => Ok(StepEnd::WaitsOn(held, Batch::new())),
        Called::Done(_) | Called::DoneBefore => suffix_rolled_back(act, batches, red, oldest.batch),
    }
}

/// The rows of a roll-back whose move of the head is done: see [`roll_back_the_suffix`].
fn suffix_rolled_back(act: &Act, batches: &[BatchRow], red: Option<(Id, Id)>, oldest: Id) -> Result<StepEnd, Refusal> {
    {
        {
            let mut rows = Batch::new();
            for batch in batches.iter().filter(|batch| batch.state == BatchState::Landed || waits_in_line(batch)) {
                let failed = red.filter(|(of_batch, _)| *of_batch == batch.batch).map(|(_, verdict)| verdict);
                let change = |row: ProposalRow| match (failed, row.state) {
                    (Some(verdict), _) => ProposalRow { state: ProposalState::Returned, returned_with: Some(verdict), held_for: Vec::new(), ..row },
                    (None, ProposalState::Staged | ProposalState::Landed | ProposalState::HeldForPerson) => ProposalRow { state: ProposalState::Queued, held_for: Vec::new(), ..row },
                    (None, _) => row,
                };
                let (state, changes) = match batch.state {
                    BatchState::Landed => (BatchState::RolledBack, landed_of(batch)),
                    _ if batch.landed_through > 0 => (BatchState::RolledBack, &batch.proposals[..]),
                    _ => (BatchState::Ended, &batch.proposals[..]),
                };
                rows = rows.and(put_batch_as_read(act, &BatchRow { state, ..batch.clone() })?).and(move_proposals(act, batch.repository, changes, change)?);
            }
            did(Step::RolledBack, Some(oldest), rows, true)
        }
    }
}

/// `queue.drive` with `roll_back_to_green`: every landed batch that green does not carry is rolled back and its
/// changes are queued again.
fn roll_back_to_green(act: &Act, batches: &[BatchRow]) -> Result<StepEnd, Refusal> {
    roll_back_the_suffix(act, batches, None)
}

/// `queue.land_reviewed`: a person lands a change that waits for a person. It reads the verdicts: a failed one on
/// the change's tree answers `queue.red`, whoever asks. The head moves by the nested `code.pointer.advance`, which
/// the Gate judges under the caller's Grant too.
pub fn land_reviewed(act: &Act, args: &[u8]) -> Result<Answer, Refusal> {
    let a: ProposalRef = read(args, "the proposal")?;
    // A person's own act: the proved caller is a person, at the door. A pack's act, a machine's and a call another
    // body makes inside someone's act land nothing by this verb.
    if act.cx.actor.kind != HolderKind::Person || act.core.called_by_a_body() {
        return Err(Refusal::new(words::NOT_READY, "queue.land_reviewed is a person's own act: it is not called by a pack, a machine or another body"));
    }
    act.repository_here(a.repository)?;
    let row: ProposalRow = act.row(&proposal_key(a.repository, a.proposal)).ok_or_else(|| Refusal::new(words::NO_SUCH_ROW, "no such proposal here"))?;
    if row.state != ProposalState::HeldForPerson {
        return Err(Refusal::new(words::NOT_READY, "the proposal does not wait for a person"));
    }
    let batches = act.batches(a.repository);
    // The change's batch is ready, or its landing began and stopped part of the way.
    let ready = row.batch.and_then(|id| batches.iter().find(|batch| batch.batch == id && (batch.state == BatchState::Ready || (waits_in_line(batch) && batch.landed_through > 0)))).cloned();
    let fast_named = !act.texts(&keys::CHECKS_FAST).is_empty();
    let batch = match ready {
        // Only a batch whose every path passed lands: the agreement is read again from the stored verdicts, so a
        // verdict a recheck was asked for since, or a failed one, lands nothing.
        Some(batch) => {
            let owed = owed_checks(act, &batches, &batch, &batch.paths, CheckPhase::Fast, newest_landed(&batches, &[BatchState::Green]));
            let staged: Vec<u64> = batch.paths.iter().map(|path| path.mask).collect();
            match checks::all_paths_pass(batch.proposals.len(), batch.owes.width as usize, &staged, &owed, &bound(&verdicts_of(act, a.repository, &owed))) {
                PathsAgree::AllPass => batch,
                PathsAgree::Red { .. } => return Err(Refusal::new(words::RED, "a check of this change's batch failed: nobody's yes lands it")),
                _ => return Err(Refusal::new(words::NOT_READY, "a check of this change's batch has no standing pass")),
            }
        }
        // Checks were named since the change began to wait: it is queued again and checked like any other.
        None if fast_named && row.held_for.iter().any(|reason| reason == HELD_NO_CHECK) => {
            let rows = move_proposals(act, a.repository, &[row.proposal], in_state(ProposalState::Queued))?;
            return owing_a_step(act, a.repository, done(&Moved { proposal: row.proposal, state: ProposalState::Queued }, rows));
        }
        // A row that waits since the days a change with no check named was held (nothing holds one so any more), and
        // still none is named: one batch of this change alone, staged on the head.
        None if row.held_for.iter().any(|reason| reason == HELD_NO_CHECK) => {
            // Nothing is formed beside a batch that waits.
            if batches.iter().any(waits_in_line) {
                return Err(Refusal::new(words::NOT_READY, "a batch of this repository waits in line: this change lands after it"));
            }
            let base = pointer(act, a.repository, POINTER_HEAD).unwrap_or(row.base);
            // The verified chain, as in `form`: a head moved from outside is no base of a landing.
            if head_by_rows(&batches).is_some_and(|known| known != base) {
                return Err(Refusal::new(words::NOT_READY, "the head was moved from outside the queue: it names a commit the queue's rows do not know, and nothing lands on it"));
            }
            let tree = match commit(act, a.repository, base, vec![row.change])? {
                Commit::Recorded(tree) => tree,
                Commit::Held(held) => return Ok(Answer::waiting_on(held)),
                Commit::Refused(refusal) => return Err(refusal),
            };
            let batch = batch_id(act, a.repository, base, &[row.proposal]);
            BatchRow { batch, repository: a.repository, base, proposals: vec![row.proposal], paths: vec![StagedPath { mask: 1, tree }], state: BatchState::Ready, follows: None, landed: None, landed_through: 0, decisions: Vec::new(), quarantine: None, survivors: None, formed_at: act.cx.at, owes: Owes { fast: Vec::new(), slow: act.texts(&keys::CHECKS_SLOW), width: 1 }, moving: None }
        }
        None => return Err(Refusal::new(words::NOT_READY, "the proposal's batch is not ready: its changes are entered again on the head")),
    };
    // A person's yes does not turn a failed check into a pass. The queue's own verdicts count: a check a run
    // recorded on its caller's word ends nothing.
    let trees: Vec<Id> = batch.paths.iter().map(|path| path.tree).collect();
    if own_verdicts(act, a.repository).iter().any(|verdict| verdict.stands && verdict.outcome == CheckOutcome::Fail && trees.contains(&verdict.tree)) {
        return Err(Refusal::new(words::RED, "a check of this change's tree failed: nobody's yes lands it"));
    }
    // The answer says where THIS change stands: landed only when the head carries it. A landing that stopped
    // before it (the move to its prefix is held or was refused) leaves it waiting, whatever landed before it.
    let (end, through) = land(act, &batch, None)?;
    let carried = batch.proposals.iter().position(|id| *id == row.proposal).is_some_and(|index| index < through);
    let state = if carried { ProposalState::Landed } else { ProposalState::HeldForPerson };
    match end {
        StepEnd::WaitsOn(held, rows) if rows == Batch::new() => Ok(Answer::waiting_on(held)),
        // What landed before the held move is written first, as the work's entry writes it.
        StepEnd::WaitsOn(_, rows) => Ok(done(&Moved { proposal: row.proposal, state }, rows)),
        StepEnd::Moves(_) => Ok(done(&Moved { proposal: row.proposal, state }, Batch::new())),
        StepEnd::Did(_, rows, _, word) => Ok(ending(owing_a_step(act, a.repository, done(&Moved { proposal: row.proposal, state }, rows))?, if carried { word } else { None })),
    }
}
