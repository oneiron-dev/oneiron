//! The jobs (rewrite of `commitment_schedule/projection.rs`, `projection/doors.rs` and `commitment/lapse_batch.rs`;
//! the due index and its sweep, `store/commitment_due.rs`, are dropped: the Schedule is the vault's one clock).
//! `commitments.project` makes a promise's next occurrences; `commitments.phase` writes the phase of an
//! occurrence that came due, once; the entry that hears `tasks.result` keeps the open occurrence of a promise
//! whose task was done by the one whose accept counts.

use super::writes::arm_all;
use super::{CommitmentsBody, due_key, encode, occurrences_of, read_promise, state_key, writer};
use crate::forms::{DueRow, OccurrenceRow, Phase, Stated, StateRow};
use crate::{jobs, kinds, schedule, tasks};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::TABLE_RECORD;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, HeardChanges, HeardHow, InnerCall, armed_about};
use serde::{Deserialize, Serialize};

/// The length of an id's stored bytes: a key under a promise or a task begins with them.
const STORED_ID: usize = 33;

impl CommitmentsBody {
    /// The row a firing is about, of the table it must be in. A call by hand carries the caller's own key: it is
    /// read through the act's view and cut to the call's place like any other key.
    fn about(&self, input: &[u8], table: &Name) -> Result<(RowKey, Id), Refusal> {
        let key = armed_about(input)?;
        let promise = key.key.get(..STORED_ID).and_then(Id::from_stored).filter(|_| &key.table == table);
        promise.map(|id| (key, id)).ok_or_else(|| super::unreadable("the row a firing is about"))
    }

    pub(crate) fn project(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let (_, id) = self.about(input, &TABLE_RECORD)?;
        let held = read_promise(cx, view, id)?;
        // A promise no longer open makes no occurrence (its deadline was disarmed with the move that closed it).
        if held.state.state != Stated::Open {
            return Ok(Answer { output: encode(&0u64), ..Answer::default() });
        }
        let o = self.open_slots(cx, view, id, held.row.place, &held.promise, held.state.opened_at, held.state.next_slot, false);
        let made = o.next_slot - held.state.next_slot;
        let state = StateRow { next_slot: o.next_slot, ..held.state.clone() };
        let batch = o.batch.put(Draft::in_form(state_key(id), kinds::STATE, held.row.place, &state).expect("a state row encodes"));
        Ok(Answer { output: encode(&made), batch, ..arm_all(Answer::default(), o.arms) })
    }

    pub(crate) fn phase(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let (key, id) = self.about(input, &kinds::OCCURRENCE)?;
        let held = read_promise(cx, view, id)?;
        let occurrence = key.key.get(STORED_ID + 3..).and_then(Id::from_stored).ok_or_else(|| super::unreadable("the occurrence's key"))?;
        let row = view.get(&key).and_then(|row| row.read_in_form::<OccurrenceRow>().ok());
        let nothing = Answer { output: encode(&0u64), ..Answer::default() };
        // An occurrence kept, or of a promise released or replaced, acts no more; one with no due time never fires.
        let Some((row, due)) = row.and_then(|row| row.due.map(|due| (row, due))) else { return Ok(nothing) };
        if row.settled.is_some() || matches!(held.state.state, Stated::Released | Stated::Replaced) {
            return Ok(nothing);
        }
        let lead = self.lead_ms(cx);
        let mut batch = Batch::new();
        let mut written = 0u64;
        let mut next = None;
        for phase in [Phase::ComingDue, Phase::Due, Phase::Lapsed] {
            let at = schedule::phase_at(due, row.to, phase, lead);
            if at > cx.at {
                next = Some(at);
                break;
            }
            // Each phase is committed once: its row's key is the occurrence's and the phase's.
            let due_row = due_key(id, occurrence, phase);
            if view.get(&due_row).is_none() {
                let draft = Draft::in_form(due_row, kinds::DUE, held.row.place, &DueRow { promise: id, occurrence, phase, at }).expect("a due row encodes");
                batch = batch.and(core.memory().put_table_row(view, self.kind(&kinds::DUE), &writer(cx), draft, std::slice::from_ref(&held.key))?);
                written += 1;
            }
        }
        // CHOICE[lapse-row]: a lapse is a due row beside the promise; the promise's claim is not moved.
        let answer = Answer { output: encode(&written), batch, ..Answer::default() };
        Ok(match next {
            Some(at) => answer.arming(jobs::PHASE, key, at),
            None => answer,
        })
    }

    /// The entry that hears `tasks.result`. For a result of a task that an open promise names, it calls
    /// `tasks.get`; when the task reads as done and the result was written by the one assigned (whose accept
    /// counts), the promise's earliest open occurrence is kept, with the result as its evidence.
    pub(crate) fn heard(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let heard = HeardChanges::read(input)?;
        let mut answer = Answer::default();
        let mut kept = 0u64;
        // A result is told once as written; a later change of it keeps nothing a second time.
        for change in heard.changes.iter().filter(|c| c.kind == tasks::RESULT && c.how == HeardHow::Written) {
            let Some(result) = view.get(&change.key) else { continue };
            let Some(task) = change.key.key.get(..STORED_ID).and_then(Id::from_stored) else { continue };
            // NAMES[tasks]: `tasks.get` with `TaskRef { task }` answers `TaskSeen`; its head is read below.
            let seen = match core.call_verb(&tasks::GET, &ActInput { args: encode(&TaskRef { task }), ..ActInput::default() }.encode()) {
                InnerCall::Done(bytes) => postcard::from_bytes::<TaskSeenHead>(&bytes).ok(),
                _ => None,
            };
            let Some(seen) = seen.filter(|seen| seen.state == TASK_DONE && seen.assignee == Some(result.stamp.who)) else { continue };
            for (state_row_key, row) in view.scan(&kinds::STATE, &[]) {
                let Some(id) = state_row_key.get(..STORED_ID).and_then(Id::from_stored) else { continue };
                let Some(state) = row.read_in_form::<StateRow>().ok().filter(|s| s.task == Some(seen.task) && s.state == Stated::Open) else { continue };
                let _ = state;
                let Ok(held) = read_promise(cx, view, id) else { continue };
                let open = occurrences_of(view, id).into_iter().filter(|(_, _, o)| o.settled.is_none()).min_by_key(|(_, _, o)| o.due.map_or(u64::MAX, |d| d.0));
                let Some((occurrence_key, _, mut occurrence)) = open else { continue };
                let (evidence, batch) = self.put_evidence(cx, view, core, &held, &change.key, "kept")?;
                occurrence.settled = Some(evidence);
                let batch = batch.put(Draft::in_form(occurrence_key.clone(), kinds::OCCURRENCE, held.row.place, &occurrence).expect("an occurrence row encodes"));
                answer.batch = std::mem::take(&mut answer.batch).and(batch);
                answer = answer.disarming(jobs::PHASE, occurrence_key);
                kept += 1;
            }
        }
        // Answering acknowledges the stretch.
        Ok(Answer { output: encode(&kept), ..answer })
    }
}

/// `tasks.get`'s input, as `tasks` publishes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct TaskRef {
    task: Id,
}

/// The variant number of `TaskState::Done` in `tasks`' published order (Open, Assigned, Taken, Blocked,
/// Unconfirmed, Done, ...).
const TASK_DONE: u32 = 5;

/// The head of `tasks.get`'s answer `TaskSeen`, in its published order up to the assignee (postcard reads a
/// unit enum's variant as its number; the fields after are not read).
#[derive(Clone, Debug, Deserialize)]
struct TaskSeenHead {
    task: Id,
    _line: String,
    _role: u32,
    state: u32,
    _ready: bool,
    _parent: Option<Id>,
    _waits_on: Vec<Id>,
    _due: Option<core_pack_api::rows::scope::Moment>,
    _type_ref: Option<Id>,
    _owner: Option<Id>,
    assignee: Option<Id>,
}
