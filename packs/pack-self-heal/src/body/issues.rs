//! `heal.report`, `heal.report_blocked`, `heal.issue.close`, `heal.issues.list`: a filed problem. A report is a row
//! of the vault whether or not anything is sent (sending stays with `maker-feedback`); filing one fails no task.

use super::{Act, ceilings, done, field_of, read_field, refuse};
use crate::forms::{BlockedArgs, DiagnosticRow, IssueMoved, IssueRef, IssueRow, IssueSeen, IssueState, Issues, IssuesArgs, ReportArgs, Reported};
use crate::issue::{blocked_finding, check_report, report_issue_id};
use crate::tasks_forms::{TaskRef, TaskSeenHead};
use crate::{calls, kinds, words};
use crate::diagnostic::{canonical_draft, diagnostic_id};
use core_pack_api::{Answer, InnerCall};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::Batch;

/// The origin of the one follow-up of a closed issue under a recurrence key: the key's first issue and the closed one.
pub fn follow_up_origin(first: Id, closed: Id) -> Vec<u8> {
    Id::of(crate::issue::REPORT_ISSUE_PURPOSE, &[&first.to_stored(), &closed.to_stored()]).to_stored().to_vec()
}

/// The field of an issue entity that holds its stored form.
const FIELD: &str = "issue";
/// The label an issue entity is shown by: the words are its document.
const LABEL: &str = "an issue";

impl Act<'_> {
    pub fn issue(&self, issue: Id) -> Option<(Place, IssueRow)> {
        let (row, body) = self.entity(&kinds::ISSUE, issue)?;
        Some((row.place, read_field(&body, FIELD)?))
    }

    /// Every issue within reach, with its id and its note.
    pub fn issues(&self) -> Vec<(Id, IssueRow, String)> {
        self.entities(&kinds::ISSUE)
            .into_iter()
            .filter_map(|(id, _, body)| {
                let row: IssueRow = read_field(&body, FIELD)?;
                let note = self.core.memory().read_document(self.view, EntityId(id)).unwrap_or_default();
                Some((id, row, note))
            })
            .collect()
    }

    /// Files one issue under its recurrence key (the same report by the same reporter AT THE SAME PLACE): the OPEN
    /// issue of the key is the same issue (nothing written); a closed one is followed by ONE follow-up, keyed by the
    /// first issue and the closed one it follows (never by the act), so every later report while that follow-up
    /// stands open lands on it; when it is closed too, the walk goes on to its own follow-up (the old recurrence
    /// index, OLD `self_heal/issue_work/recurrence_index.rs`). The place is in the key, so a report at another place
    /// never lands on an issue this act is not shown.
    fn file(&self, row: IssueRow, note: String) -> Result<(Id, IssueState, bool, Batch), Refusal> {
        let place = postcard::to_allocvec(&self.cx.place).expect("a place encodes: plain data");
        let first = Id::of(crate::issue::REPORT_ISSUE_PURPOSE, &[&report_issue_id(row.reporter, &row.subject, row.category).to_stored(), &place]);
        let mut origin = first.to_stored().to_vec();
        let mut follows = row.follows;
        for _ in 0..ceilings::FOLLOW_UPS {
            let standing = Act::entity_id(&kinds::ISSUE, &origin);
            match self.issue(standing) {
                Some((_, stood)) if stood.state == IssueState::Open => return Ok((standing, IssueState::Open, true, Batch::new())),
                Some(_) => {
                    follows = Some(standing);
                    origin = follow_up_origin(first, standing);
                }
                None => {
                    let row = IssueRow { origin: origin.clone(), follows, ..row };
                    let (id, batch) = self.put_entity(&kinds::ISSUE, origin, self.cx.place, LABEL, vec![(FIELD, field_of(&row))], Some(note), Vec::new())?;
                    return Ok((id, IssueState::Open, false, batch));
                }
            }
        }
        Err(refuse(words::REPORT_REFUSED, format!("more closed issues follow one another under this report than the ceiling of {}", ceilings::FOLLOW_UPS)))
    }

    /// `heal.report`: open to every role, a Guest too. The reporter is the proved actor.
    pub fn report(&self, args: ReportArgs) -> Result<Answer, Refusal> {
        let texts = [args.note.as_str()];
        check_report(&args.subject, &args.refs, &texts, args.fix.is_some(), args.fix.as_ref()).map_err(|why| refuse(words::REPORT_REFUSED, why.0))?;
        let row = IssueRow { category: args.category, subject: args.subject, fix: args.fix, refs: args.refs, reporter: self.cx.actor.id, state: IssueState::Open, follows: args.follows, task: None, try_id: None, filed_at: self.cx.at, origin: Vec::new() };
        let (issue, state, already_stood, batch) = self.file(row, args.note)?;
        done(&Reported { issue, state, already_stood, diagnostic: None }, batch)
    }

    /// `heal.report_blocked`: an agent in a live try names the try and what blocks it; the detail is the issue's
    /// document, and a diagnostic of class `agent_blocked` with no word of the detail is filed beside it.
    pub fn report_blocked(&self, args: BlockedArgs) -> Result<Answer, Refusal> {
        let texts = [args.detail.as_str()];
        check_report(&args.subject, &args.refs, &texts, false, None).map_err(|why| refuse(words::REPORT_REFUSED, why.0))?;
        let reporter = self.cx.actor.id;
        // The task and the try are the caller's word until `tasks.get`, judged at the call's place for the caller,
        // shows the task with that try live and held by the caller. A task not there, not shown, or another try: one
        // refusal, the same for each.
        let no_such_try = || refuse(words::NO_SUCH_TRY, "no live try of that task held by the caller at this place");
        let seen = match self.call_at(&calls::TASKS_GET, self.cx.place, &TaskRef { task: args.task }) {
            InnerCall::Done(output) => postcard::from_bytes::<TaskSeenHead>(&output).map_err(|_| refuse(words::INNER_REFUSED, "tasks.get answered a form this pack does not read"))?,
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            InnerCall::DoneNotAtHand(_) => return Err(refuse(words::INNER_REFUSED, "tasks.get ran before and its answer is not at hand")),
            InnerCall::Refused(_) => return Err(no_such_try()),
        };
        if seen.task != args.task || seen.attempt != Some(args.try_id) || seen.holder != Some(reporter) {
            return Err(no_such_try());
        }
        let row = IssueRow { category: args.category, subject: args.subject, fix: None, refs: args.refs, reporter, state: IssueState::Open, follows: None, task: Some(args.task), try_id: Some(args.try_id), filed_at: self.cx.at, origin: Vec::new() };
        let category = row.category;
        let (issue, state, already_stood, mut batch) = self.file(row, args.detail)?;
        if already_stood {
            return done(&Reported { issue, state, already_stood, diagnostic: None }, batch);
        }
        // The replay hash names the issue (the detail is its document): a fingerprint of no word of the detail.
        let replay = Id::of(crate::issue::FINDING_ISSUE_PURPOSE, &[&issue.to_stored()]);
        let mut hash = [0u8; 32];
        hash.copy_from_slice(&replay.to_stored()[1..33]);
        let draft = canonical_draft(blocked_finding(category, reporter, Some(args.try_id), self.cx.act, self.cx.at.0, hash)).map_err(|why| refuse(words::DRAFT_REFUSED, why.0))?;
        let diagnostic = diagnostic_id(&draft).map_err(|why| refuse(words::DRAFT_REFUSED, why.0))?;
        // A model's finding lands as proposed, as `heal.observe` writes it: the state follows the PROVED writer's class.
        let writer = self.writer();
        let stored = DiagnosticRow { draft: postcard::to_allocvec(&draft).expect("a draft encodes: plain data"), tier: 3, state: super::diagnostics::finding_state(writer.class), case: None, valid_to: None, writer: writer.id };
        // Written from no row: the issue is put in this same batch, which a record cannot name as its source yet.
        let origin = super::diagnostics::diagnostic_origin(diagnostic, None, draft.actor, &self.cx.place);
        batch = batch.and(self.put_finding(origin, self.cx.place, &stored, super::diagnostics::finding_sources(None))?);
        done(&Reported { issue, state, already_stood, diagnostic: Some(diagnostic) }, batch)
    }

    /// `heal.issue.close`: the reporter withdraws it; `heal.issue.dismiss`: a diagnoser (its own power) closes it as
    /// no fault.
    pub fn close_issue(&self, args: IssueRef, as_no_fault: bool) -> Result<Answer, Refusal> {
        let (place, mut row) = self.issue(args.issue).ok_or_else(|| refuse(words::NO_SUCH_ISSUE, "no issue with that id at this place"))?;
        if row.state != IssueState::Open {
            return Err(refuse(words::WRONG_STATE, "the issue is closed: a new report follows it"));
        }
        row.state = match as_no_fault {
            true => IssueState::NoFault,
            false if row.reporter != self.cx.actor.id => return Err(refuse(words::NOT_THE_REPORTER, "only the reporter withdraws an issue (a diagnoser dismisses it with heal.issue.dismiss)")),
            false => IssueState::Withdrawn,
        };
        // The issue is written again in place: from the origin it was made from.
        let origin = row.origin.clone();
        let (_, batch) = self.put_entity(&kinds::ISSUE, origin, place, LABEL, vec![(FIELD, field_of(&row))], None, Vec::new())?;
        done(&IssueMoved { issue: args.issue, state: row.state }, batch)
    }

    /// `heal.issues.list`: the issues the caller is shown at the call's place.
    pub fn list_issues(&self, args: IssuesArgs) -> Result<Answer, Refusal> {
        let mut issues: Vec<IssueSeen> = self
            .issues()
            .into_iter()
            .filter(|(_, row, _)| args.subject.as_ref().is_none_or(|subject| &row.subject == subject))
            .filter(|(_, row, _)| args.state.is_none_or(|state| row.state == state))
            .map(|(issue, row, note)| IssueSeen { issue, category: row.category, subject: row.subject, note, fix: row.fix, refs: row.refs, reporter: row.reporter, state: row.state, follows: row.follows, task: row.task, try_id: row.try_id, filed_at: row.filed_at })
            .collect();
        issues.sort_by_key(|seen| (seen.filed_at, seen.issue));
        done(&Issues { issues }, Batch::new())
    }
}
