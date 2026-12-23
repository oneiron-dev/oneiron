//! The case of a failed try: opened by the entry that hears `tasks.result`, read by `heal.case.get`, moved by a
//! diagnoser (`note`, `hand`, `close`, `reopen`), grouped by `heal.failures.review` and ranked by `heal.residue`.

use super::{Act, done, field_of, read_field, refuse};
use crate::forms::{CaseHandArgs, CaseMoved, CaseNoteArgs, CaseRef, CaseRow, CaseSeen, CaseState, Diagnosis, FailureGroup, FailureGroups, IssueState, JobDone, Mended, Residue, ResidueArgs, ResidueSeen, ReviewArgs};
use crate::residue::{ImpactScore, RankedSource, ResidueSource, rank_residue};
use crate::tasks_forms::{
    AskArgs, AskOption, AskSpec, Asked, DefaultBranch, Outcome, TaskRef, TaskSeen,
};
use crate::{calls, heard, kinds, purposes, receipts, words};
use crate::diagnostic::check_token;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, RowKey};
use core_pack_api::{Answer, HeardChanges, HeardHow, InnerCall};
use std::collections::BTreeMap;

/// The field of a case entity that holds its stored form.
const FIELD: &str = "case";
/// The label a case entity is shown by: no word of the try.
const LABEL: &str = "a failed try";
/// The class of a case the pack opens itself: the try ended failed. A diagnoser's cause is its note.
pub const CLASS_TRY_FAILED: &str = "try_failed";

/// The origin of the case of one try: the same failed try is one case.
pub fn case_origin(try_id: Id) -> Vec<u8> {
    Id::of(purposes::CASE, &[&try_id.to_stored()]).to_stored().to_vec()
}

/// The id of the case of one try.
pub fn case_id(try_id: Id) -> Id {
    Act::entity_id(&kinds::CASE, &case_origin(try_id))
}

/// The task and the result a key of `tasks.result` names (`<task stored id>/<result stored id>`). A stored id is
/// 33 bytes and may hold the byte `/` itself: the key is cut at the id's length, never at the first `/`.
pub fn task_and_result_of(key: &[u8]) -> Option<(Id, Id)> {
    const STORED: usize = 33;
    (key.get(STORED) == Some(&b'/')).then_some(())?;
    Some((Id::from_stored(key.get(..STORED)?)?, Id::from_stored(key.get(STORED + 1..)?)?))
}

impl Act<'_> {
    pub fn case(&self, case: Id) -> Option<(Place, CaseRow)> {
        let (row, body) = self.entity(&kinds::CASE, case)?;
        Some((row.place, read_field(&body, FIELD)?))
    }

    fn known_case(&self, case: Id) -> Result<(Place, CaseRow), Refusal> {
        self.case(case).ok_or_else(|| refuse(words::NO_SUCH_CASE, "no case with that id at this place"))
    }

    /// Writes a case again in place (its origin from its try); Memory keeps the sources it was made from.
    fn write_case(&self, place: Place, row: &CaseRow, written_from: Vec<RowKey>) -> Result<(Id, Batch), Refusal> {
        self.put_entity(&kinds::CASE, case_origin(row.try_id), place, LABEL, vec![(FIELD, field_of(row))], None, written_from)
    }

    fn moved(&self, case: Id, place: Place, row: CaseRow, ask: Option<Id>) -> Result<Answer, Refusal> {
        let (_, batch) = self.write_case(place, &row, Vec::new())?;
        done(&CaseMoved { case, state: row.state, ask }, batch)
    }

    /// The entry that hears `tasks.result`: a try that ended failed opens ONE case, made from the task's entity (so
    /// it goes with the task's erase). The task is read through `tasks.get` at the result's place (JUDGE-N1, C-9).
    /// A change that does not read, or a task the pack's Grant does not show (`tasks.get` refused), is acknowledged
    /// and skipped; a `tasks.get` held or not at hand refuses the stretch, so it is handed again.
    pub fn open_cases(&self, input: &[u8]) -> Result<Answer, Refusal> {
        let heard = HeardChanges::read(input)?;
        let (mut batch, mut out, mut opened) = (Batch::new(), JobDone::default(), false);
        for change in &heard.changes {
            if change.kind != heard::TASKS_RESULT || change.how != HeardHow::Written {
                continue;
            }
            let Some(row) = self.view.get(&change.key) else { continue };
            let Some((task, result)) = task_and_result_of(&change.key.key) else { continue };
            // Skipped ONLY when refused (a task the pack's Grant does not show stays unshown). Held, or an answer not
            // at hand, refuses the stretch, so the change is handed again after the back-off and the case is owed.
            let output = match self.call_at(&calls::TASKS_GET, row.place, &TaskRef { task }) {
                InnerCall::Done(output) => output,
                InnerCall::Refused(_) => continue,
                InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => return Err(refuse(words::INNER_REFUSED, "tasks.get did not answer at hand: the stretch is handed again")),
            };
            let Ok((seen, _)) = postcard::take_from_bytes::<TaskSeen>(&output) else { continue };
            let Some(ended) = seen.result.filter(|result| result.outcome == Outcome::Failed) else { continue };
            // `tasks.fail` (the owner's) writes its failed result with no try named: the result that ended the try
            // stands for it, so the same failed end is still one case (a line for the lead: HEAL-TRY-OF-FAIL).
            let try_id = ended.attempt.unwrap_or(result);
            let case = case_id(try_id);
            if self.case(case).is_some() {
                out.already_stood += 1;
                continue;
            }
            // NOT BUILT: the checkpoint and the count of transient failures are the record of the try (G15); what
            // it blocks is the walk of tasks that wait on it (no read verb of `tasks` gives it); the wake of the one
            // `heal.case.route` names waits for `agent-dispatch` in the build.
            let stored = CaseRow { task, try_id, result, class: CLASS_TRY_FAILED.into(), evidence: vec![result], blocks: Vec::new(), checkpoint: None, transient_before: 0, diagnosis: None, state: CaseState::Open, opened_at: self.cx.at, woken: None, assignee: seen.assignee };
            // A case Memory will not write (its task erased meanwhile) is skipped, never a refusal of the stretch.
            let Ok((_, put)) = self.write_case(row.place, &stored, vec![RowKey::by_id(TABLE_ENTITY, task)]) else { continue };
            batch = batch.and(put);
            out.written += 1;
            opened = true;
        }
        let answer = done(&out, batch)?;
        Ok(if opened { answer.ending_in(receipts::CASE_OPENED) } else { answer })
    }

    pub fn case_get(&self, args: CaseRef) -> Result<Answer, Refusal> {
        let (_, row) = self.known_case(args.case)?;
        let seen = CaseSeen { case: args.case, task: row.task, try_id: row.try_id, result: row.result, class: row.class, evidence: row.evidence, blocks: row.blocks, checkpoint: row.checkpoint, transient_before: row.transient_before, diagnosis: row.diagnosis, state: row.state, opened_at: row.opened_at, woken: row.woken, assignee: row.assignee };
        done(&seen, Batch::new())
    }

    /// `heal.case.note`: the diagnoser records the cause, a word, and the refs behind it.
    pub fn case_note(&self, args: CaseNoteArgs) -> Result<Answer, Refusal> {
        let (place, mut row) = self.known_case(args.case)?;
        check_token(&args.cause, "the cause is not a bounded word").map_err(|why| refuse(words::DRAFT_REFUSED, why.0))?;
        if args.refs.len() > super::ceilings::IDS {
            return Err(refuse(words::DRAFT_REFUSED, "more refs than the ceiling of 65,536"));
        }
        if row.state == CaseState::Closed {
            return Err(refuse(words::WRONG_STATE, "the case is closed: reopen it first"));
        }
        row.diagnosis = Some(Diagnosis { cause: args.cause, refs: args.refs, by: self.cx.actor.id, at: self.cx.at });
        if row.state == CaseState::Open {
            row.state = CaseState::Diagnosed;
        }
        self.moved(args.case, place, row, None)
    }

    /// `heal.case.hand`: asks the named person through `tasks.ask` at the case's place; the case reads handed.
    pub fn case_hand(&self, args: CaseHandArgs) -> Result<Answer, Refusal> {
        let (place, mut row) = self.known_case(args.case)?;
        if row.state == CaseState::Closed {
            return Err(refuse(words::WRONG_STATE, "the case is closed: reopen it first"));
        }
        let spec = AskSpec {
            what: "A failed try was handed to you: read the case and say when you have seen it.".into(),
            options: vec![AskOption { id: "seen".into(), then: "the case stays as it is".into() }],
            rec: None,
            who: vec![args.to],
            need: 1,
            decide: None,
            until: None,
            default: DefaultBranch::Hold,
            consult: false,
            about: None,
        };
        let asked = match self.call_at(&calls::TASKS_ASK, place, &AskArgs { task: None, spec }) {
            InnerCall::Done(output) => postcard::from_bytes::<Asked>(&output).map_err(|_| refuse(words::INNER_REFUSED, "tasks.ask answered a form this pack does not read"))?.ask,
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            InnerCall::DoneNotAtHand(_) => return Err(refuse(words::INNER_REFUSED, "tasks.ask ran before and its handle is not at hand")),
            InnerCall::Refused(refusal) => return Err(refuse(words::INNER_REFUSED, format!("tasks.ask was refused: {}", refusal.word))),
        };
        row.state = CaseState::Handed;
        self.moved(args.case, place, row, Some(asked))
    }

    pub fn case_close(&self, args: CaseRef) -> Result<Answer, Refusal> {
        let (place, mut row) = self.known_case(args.case)?;
        if row.state == CaseState::Closed {
            return Err(refuse(words::WRONG_STATE, "the case is closed already"));
        }
        row.state = CaseState::Closed;
        self.moved(args.case, place, row, None)
    }

    pub fn case_reopen(&self, args: CaseRef) -> Result<Answer, Refusal> {
        let (place, mut row) = self.known_case(args.case)?;
        if row.state != CaseState::Closed {
            return Err(refuse(words::WRONG_STATE, "only a closed case is reopened"));
        }
        row.state = if row.diagnosis.is_some() { CaseState::Diagnosed } else { CaseState::Open };
        self.moved(args.case, place, row, None)
    }

    /// Every case within reach, with its id.
    fn cases(&self) -> Vec<(Id, CaseRow)> {
        self.entities(&kinds::CASE).into_iter().filter_map(|(id, _, body)| Some((id, read_field::<CaseRow>(&body, FIELD)?))).collect()
    }

    /// `heal.failures.review`: ended failures by class, from the committed cases only; no content. `agent` narrows to
    /// the cases of tries that agent held (the task's assignee when the try ended). Which agents are the CALLER'S own
    /// is the agents' definitions' (no read of them here): the view narrows what the caller is shown.
    pub fn failures_review(&self, args: ReviewArgs) -> Result<Answer, Refusal> {
        let cases = self.cases().into_iter().filter(|(_, row)| args.agent.is_none_or(|agent| row.assignee == Some(agent)));
        let groups = crate::residue::group_failures_by_class(cases.map(|(id, row)| (row.class, id)));
        let groups = groups.into_iter().map(|group| FailureGroup { class: group.class, count: group.count as u32, cases: group.members }).collect();
        done(&FailureGroups { groups }, Batch::new())
    }

    /// `heal.residue`: open cases and issues, ranked by the work they block, then the oldest first. What a case
    /// blocks is the walk of the tasks that wait on it (no read verb of `tasks` gives it yet): every score is
    /// "nothing proved" until then, and the order is the oldest first.
    pub fn residue(&self, _args: ResidueArgs) -> Result<Answer, Refusal> {
        let mut since = BTreeMap::new();
        let mut ranked: Vec<RankedSource> = Vec::new();
        for (id, row) in self.cases().into_iter().filter(|(_, row)| row.state != CaseState::Closed) {
            since.insert(id, (Mended::Case(id), row.opened_at));
            ranked.push(RankedSource { source: ResidueSource::Case(id), source_time: Some(row.opened_at.0), score: ImpactScore::default() });
        }
        for (id, row) in self.issues().into_iter().filter(|(_, row, _)| row.state == IssueState::Open).map(|(id, row, _)| (id, row)) {
            since.insert(id, (Mended::Issue(id), row.filed_at));
            ranked.push(RankedSource { source: ResidueSource::Issue(id), source_time: Some(row.filed_at.0), score: ImpactScore::default() });
        }
        rank_residue(&mut ranked);
        let items = ranked
            .into_iter()
            .filter_map(|ranked| {
                let id = match ranked.source {
                    ResidueSource::Case(id) | ResidueSource::Issue(id) | ResidueSource::Report(id) | ResidueSource::Unproved(id) => id,
                };
                let (source, at) = since.get(&id)?.clone();
                Some(ResidueSeen { source, since: at, chain: u32::from(ranked.score.chain), dependents: ranked.score.dependents as u32, parked_or_stuck: ranked.score.parked_or_stuck })
            })
            .collect();
        done(&Residue { items }, Batch::new())
    }
}
