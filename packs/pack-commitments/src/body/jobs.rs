//! The jobs (rewrite of `commitment_schedule/projection.rs`, `projection/doors.rs` and `commitment/lapse_batch.rs`;
//! the due index and its sweep, `store/commitment_due.rs`, are dropped: the Schedule is the vault's one clock).
//! `commitments.project` makes a promise's next occurrences; `commitments.phase` writes the phase of an
//! occurrence that came due, once; the entry that hears `tasks.result` keeps the occurrence that was open WHEN THE
//! RESULT THAT CLOSED THE TASK WAS WRITTEN, of every open promise linked to the task, whoever did the work.

use super::writes::{Act, arm_all};
use super::{CommitmentsBody, Held, derived, encode, id_then_rest, kept, occurrence_of_key, occurrences_of, open_at, read_promise, state_draft, writer};
use crate::forms::{DueRow, OccurrenceRow, Phase, Stated, StateRow};
use crate::{PACK, jobs, kinds, receipts, schedule, tasks};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{NewRecord, RecordId, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, HeardChanges, HeardHow, InnerCall, armed_about};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

impl CommitmentsBody {
    /// The promise a firing is about, from the key of the row it was armed for (a row of `table`). `Ok(None)`: the
    /// promise is not given to the pack's OWN firing: it was archived or withdrawn while open (FIX 22383 and
    /// FIX 23511 of the old `commitment_lifecycle.rs`), so it never lapses, its series makes nothing more, and the
    /// firing ends quietly, arming nothing. A call by hand carries the caller's own key: it is read through the
    /// act's view and cut to the call's place like any other key, and a promise it is not shown is refused.
    fn about(&self, cx: &ActContext, view: &dyn View, input: &[u8], table: &Name) -> Result<(RowKey, Option<Held>), Refusal> {
        let key = armed_about(input)?;
        let (id, _) = id_then_rest(&key.key).filter(|_| &key.table == table).ok_or_else(|| super::unreadable("the row a firing is about"))?;
        match read_promise(cx, view, id) {
            Ok(held) => Ok((key, Some(held))),
            Err(_) if cx.is_own_act_of(&PACK) => Ok((key, None)),
            Err(refusal) => Err(refusal),
        }
    }

    pub(crate) fn project(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let nothing = Answer { output: encode(&0u64), ..Answer::default() };
        // A promise no longer open makes no occurrence (its deadline was disarmed with the move that closed it).
        let (_, Some(held)) = self.about(cx, view, input, &TABLE_RECORD)? else { return Ok(nothing) };
        if held.reads_as != Stated::Open {
            return Ok(nothing);
        }
        let o = self.open_slots(cx, view, (held.id, held.row.place), &held.promise, &held.state, false);
        let state = StateRow { next_slot: o.next_slot, ..held.state.clone() };
        let batch = o.batch.put(state_draft(held.id, held.row.place, &state));
        Ok(Answer { output: encode(&o.put), batch, ..arm_all(Answer::default(), o.arms) })
    }

    pub(crate) fn phase(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let nothing = Answer { output: encode(&0u64), ..Answer::default() };
        let (key, Some(held)) = self.about(cx, view, input, &kinds::OCCURRENCE)? else { return Ok(nothing) };
        let (_, occurrence) = occurrence_of_key(&key).ok_or_else(|| super::unreadable("the occurrence's key"))?;
        let row = view.get(&key).and_then(|row| row.read_in_form::<OccurrenceRow>().ok());
        // An occurrence kept, or of a promise released or replaced, acts no more; one with no due time never fires.
        let Some((mut row, due)) = row.and_then(|row| row.due.map(|due| (row, due))) else { return Ok(nothing) };
        if kept(view, &row) || matches!(held.reads_as, Stated::Released | Stated::Replaced) {
            return Ok(nothing);
        }
        let lead = self.lead_ms(cx, &held.promise);
        let (mut batch, mut written, mut next, mut lapsed) = (Batch::new(), 0u64, None, false);
        for phase in [Phase::ComingDue, Phase::Due, Phase::Lapsed] {
            let at = schedule::phase_at(due, row.to, phase, lead);
            if at > cx.at {
                next = Some(at);
                break;
            }
            // Each phase is committed once: the occurrence names the due record of every phase it passed, and
            // the record's id comes from the occurrence and the phase.
            if row.committed.iter().all(|(passed, _)| *passed != phase) {
                let (id, put) = self.put_due(cx, view, core, &held, &DueRow { promise: held.id, occurrence, phase, at })?;
                batch = batch.and(put);
                row.committed.push((phase, id));
                written += 1;
                lapsed = phase == Phase::Lapsed;
            }
        }
        if written > 0 {
            batch = batch.put(Draft::in_form(key.clone(), kinds::OCCURRENCE, held.row.place, &row).expect("an occurrence row encodes"));
        }
        // CHOICE[lapse-row]: a lapse is a due row beside the promise; the promise's claim is not moved.
        let answer = Answer { output: encode(&written), batch, ..Answer::default() };
        let answer = if lapsed { answer.ending_in(receipts::LAPSED) } else { answer };
        Ok(match next {
            Some(at) => answer.arming(jobs::PHASE, key, at),
            None => answer,
        })
    }

    /// One `commitments.due` record: a derived record of Memory's whose source is the promise, so that its readers
    /// are the promise's, an erase of the promise takes it, and a pack that hears the kind is told it. It holds
    /// ids, a phase and a moment, and no word of the promise.
    fn put_due(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, held: &Held, due: &DueRow) -> Result<(Id, Batch), Refusal> {
        let origin = [held.id.to_stored().as_slice(), &due.occurrence.to_stored(), &[due.phase as u8]].concat();
        let fields = BTreeMap::from([(DueRow::FIELD.to_string(), serde_json::to_string(due).expect("a due row encodes as JSON"))]);
        let writer = writer(cx, core);
        let new = NewRecord { place: held.row.place, text: String::new(), fields, source: derived(&writer), level: level::PRIVATE, written_from: vec![held.key.clone()], origin };
        let (RecordId(id), batch) = core.memory().put_record(view, self.kind(&kinds::DUE), &writer, new)?;
        Ok((id, batch))
    }

    /// The entry that hears `tasks.result` and `tasks.fact`. The task's id is read from the heard key and the task
    /// is asked of `tasks.get`, the read verb `tasks` publishes, at the heard row's place. When the task reads as done
    /// by the result of the holder whose accept counts, WHOEVER that is, every open promise linked to it is settled
    /// at the earliest occurrence that was open when the result that closed the task was written, by the one
    /// mechanism a keep by hand uses (the old `fulfill_commitments_for_brief`: a finished brief discharged every open
    /// promise it fulfils, whoever finished it; what guards it is the link, the act of the one who owes or of the one
    /// it is owed to). A keep is judged again whenever the stretch tells of its task: one whose task no longer reads
    /// as done by its holder (the owner's redo set the closing result aside, a fork), or whose task was closed since
    /// by a later result, keeps nothing, and its occurrence is open again (the old code is silent: a fulfilled promise
    /// never reopened, and nothing in it set a brief's completion aside). The entry reads the view AFTER the whole
    /// stretch, so the order of two changes inside one stretch changes nothing. The evidence rests on THE TASK ("a
    /// task with a result", the brief): the task is an Entity of Memory's, so an erase of the task takes the
    /// evidence; a row of a plain table, as the result is, can be no source of a record.
    pub(crate) fn heard(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let heard = HeardChanges::read(input)?;
        let mut answer = Answer::default();
        let (mut settled, mut kept_now) = (Vec::new(), Vec::new());
        // A result or a fact is told once as written; a later change of it keeps nothing a second time.
        let of_tasks: Vec<_> = heard.changes.iter().filter(|c| (c.kind == tasks::RESULT || c.kind == tasks::FACT) && c.how == HeardHow::Written).collect();
        // NEEDS THE CORE (C-6): the promises that name a task are found by a scan of the pack's state rows, ONE
        // scan for a stretch however many changes it tells. An index row `<task>/<promise>` must go with its
        // promise in an erase, so it must name the promise as its source, and a row cannot name a source put
        // in the same batch (the make).
        let named = if of_tasks.is_empty() { Vec::new() } else { promises_naming_a_task(view) };
        // Each task a promise names, once: as `tasks.get` shows it, and the moment of the result that closed it.
        let mut told: Vec<(Id, Option<TaskSeen>, Moment)> = Vec::new();
        for change in of_tasks {
            let Some((task, _)) = id_then_rest(&change.key.key) else { continue };
            if told.iter().any(|(seen, ..)| *seen == task) || !named.iter().any(|(_, names)| *names == task) {
                continue;
            }
            // NAMES[tasks]: the task is the Entity of Memory's whose id is the task's. A task that has gone since,
            // or that this act is not shown, can be no source and settles nothing. (Skipped, not refused: one
            // refusal would stop the whole stretch.) The entry runs at the vault's level and `tasks.get` shows a
            // task only inside the call's place: the inner call names the place of the heard row, which is the
            // task's (C-9, landed).
            let Some(heard_row) = view.get(&change.key) else { continue };
            let seen = task_seen(core, task, Some(heard_row.place)).filter(|_| view.get(&RowKey::by_id(TABLE_ENTITY, task)).is_some());
            // WHETHER the task is done is read from the task as it stands; WHEN, from the result that CLOSED it:
            // the latest Gate's stamp of the task's result rows the view gives (a result row before it is a try
            // that was set aside), whichever of them this stretch tells. Which occurrence it keeps is judged at that
            // moment, never at the moment this entry happens to run (a late tick, a vault that was closed, a result
            // from another machine): the same rows give the same state.
            let results = view.scan(&tasks::RESULT, &task.to_stored());
            told.push((task, seen, results.iter().map(|(_, row)| row.stamp.when).max().unwrap_or(heard_row.stamp.when)));
        }
        // The evidence of a keep went (an erase of the row it rested on took it), or no longer stands for the
        // result that closes its task (written before that result, or the task no longer reads as done by its
        // holder): the occurrence that named it is open again. The evidence record stays, as a row of what was
        // once said.
        let mut gone: Vec<Id> = heard.changes.iter().filter(|c| c.kind == kinds::EVIDENCE && c.how == HeardHow::Erased).filter_map(|c| Id::from_stored(&c.key.key)).collect();
        for (task, seen, closed_at) in &told {
            let Some(seen) = seen else { continue };
            let done = seen.done_by_its_holder();
            for evidence in core.memory().rows_written_from(view, &RowKey::by_id(TABLE_ENTITY, *task)) {
                if !(done && view.get(&evidence).is_some_and(|row| row.stamp.when >= *closed_at)) {
                    gone.extend(Id::from_stored(&evidence.key));
                }
            }
        }
        // (C-6: the occurrences are found by one scan of the occurrence rows.)
        let reopened: Vec<(RowKey, Place, OccurrenceRow)> = match gone.is_empty() {
            true => Vec::new(),
            false => view.scan(&kinds::OCCURRENCE, &[]).into_iter().filter_map(|(key, row)| {
                let occurrence = row.read_in_form::<OccurrenceRow>().ok().filter(|o| o.settled.is_some_and(|evidence| gone.contains(&evidence)))?;
                Some((RowKey::new(kinds::OCCURRENCE, key), row.place, OccurrenceRow { settled: None, ..occurrence }))
            }).collect(),
        };
        for (task, seen, written) in &told {
            if !seen.as_ref().is_some_and(TaskSeen::done_by_its_holder) {
                continue;
            }
            let rests_on = RowKey::by_id(TABLE_ENTITY, *task);
            for id in named.iter().filter(|(_, names)| names == task).map(|(id, _)| *id) {
                // One result settles a promise once, also when the stretch tells two changes of its task. "Kept"
                // is read from the occurrences, so a promise whose keep this stretch set aside is open again.
                let Some(held) = read_promise(cx, view, id).ok().filter(|held| held.state.state == Stated::Open && !settled.contains(&id)) else { continue };
                // The earliest occurrence that was OPEN as the result was written: one whose lapse moment came
                // later, also when a late tick has since committed its lapsed record (evidence stands over a
                // lapse that did not see it); never one that had lapsed before (an old lapsed one stays lapsed
                // while the current one is kept), and none when every one had lapsed.
                let lead = self.lead_ms(cx, &held.promise);
                let lapses = |o: &OccurrenceRow| o.due.map(|due| schedule::phase_at(due, o.to, Phase::Lapsed, lead));
                let as_it_stands = |(key, n, o): (RowKey, Id, OccurrenceRow)| match reopened.iter().find(|(opened, ..)| *opened == key) {
                    Some((_, _, open)) => (key, n, open.clone()),
                    None => (key, n, o),
                };
                let open = occurrences_of(view, id).into_iter().map(as_it_stands).filter(|(_, _, o)| open_at(view, o, lapses(o), *written)).min_by_key(|(_, _, o)| o.due.map_or(u64::MAX, |d| d.0));
                let Some((occurrence_key, _, occurrence)) = open else { continue };
                kept_now.push(occurrence_key.clone());
                (_, answer) = self.settle(&Act { cx, view, core }, &held, (occurrence_key, occurrence), &rests_on, answer)?;
                settled.push(id);
            }
        }
        // An occurrence open again is written without the evidence, and its phases, which the keep disarmed, are
        // armed again for now: the firing commits each phase whose moment passed, once, and arms the next. One a
        // result of this same stretch has just kept is settled by what stands, and is not opened.
        for (key, place, occurrence) in reopened.into_iter().filter(|(key, ..)| !kept_now.contains(key)) {
            let open_again = Draft::in_form(key.clone(), kinds::OCCURRENCE, place, &occurrence).expect("an occurrence row encodes");
            answer.batch = std::mem::take(&mut answer.batch).put(open_again);
            answer = answer.arming(jobs::PHASE, key, cx.at);
        }
        // Answering acknowledges the stretch.
        let answer = Answer { output: encode(&(settled.len() as u64)), ..answer };
        Ok(if settled.is_empty() { answer } else { answer.ending_in(receipts::KEPT) })
    }
}

/// Every promise that names a task, with the task: one scan of the pack's state rows.
fn promises_naming_a_task(view: &dyn View) -> Vec<(Id, Id)> {
    let of_row = |(key, row): (Vec<u8>, Row)| Some((id_then_rest(&key)?.0, row.read_in_form::<StateRow>().ok()?.task?));
    view.scan(&kinds::STATE, &[]).into_iter().filter_map(of_row).collect()
}

/// The task `task` as `tasks.get` shows it to this act's caller, at `place` (none: the call's own place); `None`
/// when it answers no task.
// NAMES[tasks]: `tasks.get` with `TaskRef { task }` answers `TaskSeen`; the forms below are its published ones.
pub(crate) fn task_seen(core: &dyn CoreCalls, task: Id, place: Option<Place>) -> Option<TaskSeen> {
    match core.call_verb(&tasks::GET, &ActInput { place, args: encode(&TaskRef { task }), ..ActInput::default() }.encode()) {
        InnerCall::Done(bytes) => postcard::from_bytes(&bytes).ok(),
        _ => None,
    }
}

/// `tasks.get`'s input, as `tasks` publishes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct TaskRef {
    task: Id,
}

/// `tasks.get`'s answer `TaskSeen`, as `tasks` publishes it, in its order, through `result`: every field up to
/// the result that closed the task is read as published (`role` a unit enum of six, read as its number; the one
/// field after `result`, `ask`, is for the role "ask" and is not read).
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct TaskSeen {
    _task: Id,
    _line: String,
    _role: u32,
    state: TaskState,
    _ready: bool,
    _parent: Option<Id>,
    _waits_on: Vec<Id>,
    _due: Option<Moment>,
    _type_ref: Option<Id>,
    _owner: Option<Id>,
    assignee: Option<Id>,
    /// The holder of the open try, and the try.
    holder: Option<Id>,
    _attempt: Option<Id>,
    _partner: Option<Id>,
    _open_to_take: bool,
    _watch: bool,
    _blocked_on: Vec<Id>,
    fork: Option<(Id, Id)>,
    _brief: Option<Brief>,
    result: Option<ResultSeen>,
}

impl TaskSeen {
    /// Whether the task was done by "the holder whose accept counts": it reads as done, nobody disputes who holds
    /// it, and the result that closed it says done and is its holder's own (of the open try where one still reads
    /// as open, else of the one assigned, where the task names one).
    pub(crate) fn done_by_its_holder(&self) -> bool {
        let holder = self.holder.or(self.assignee);
        let by_the_holder = |result: &ResultSeen| result.outcome == Outcome::Done && holder.is_none_or(|holder| holder == result.by);
        self.state == TaskState::Done && self.fork.is_none() && self.result.as_ref().is_some_and(by_the_holder)
    }
}

/// `TaskState`, `Outcome`, `Judged`, `Brief` and `ResultSeen`, as `tasks` publishes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
enum Outcome {
    Done,
    Failed,
}

#[derive(Clone, Copy, Debug, Deserialize)]
struct Judged {
    _brief_revision: u32,
    _by: Id,
}

#[derive(Clone, Debug, Deserialize)]
struct Brief {
    _objective: String,
    _intent: String,
    _limits: Vec<String>,
    _read_first: Vec<String>,
    _done_means: Vec<String>,
    _ask_when: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct ResultSeen {
    outcome: Outcome,
    _text: String,
    _attempt: Option<Id>,
    by: Id,
    _behind: Option<Id>,
    _judged: Option<Judged>,
}
