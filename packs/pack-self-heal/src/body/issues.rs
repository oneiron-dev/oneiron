//! `heal.report`, `heal.report_blocked`, `heal.issue.close`, `heal.issues.list`: a filed problem. A report is a row
//! of the vault whether or not anything is sent (sending stays with `maker-feedback`); filing one fails no task.

use super::{Act, done, field_of, read_field, refuse};
use crate::forms::{BlockedArgs, DiagnosticRow, DiagnosticState, IssueMoved, IssueRef, IssueRow, IssueSeen, IssueState, Issues, IssuesArgs, ReportArgs, Reported};
use crate::issue::{blocked_finding, check_report, report_issue_id};
use crate::{kinds, words};
use crate::diagnostic::{canonical_draft, diagnostic_id};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::Batch;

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

    /// Files one issue: the same report by the same reporter AT THE SAME PLACE that stands open is the same issue
    /// (nothing written); one that stands closed is followed by a new issue linked to it. The place is in the
    /// origin, so a report at another place never lands on an issue this act is not shown.
    fn file(&self, row: IssueRow, note: String) -> Result<(Id, IssueState, bool, Batch), Refusal> {
        let place = postcard::to_allocvec(&self.cx.place).expect("a place encodes: plain data");
        let first = Id::of(crate::issue::REPORT_ISSUE_PURPOSE, &[&report_issue_id(row.reporter, &row.subject, row.category).to_stored(), &place]);
        let first_origin = first.to_stored().to_vec();
        let standing = Act::entity_id(&kinds::ISSUE, &first_origin);
        let (origin, row) = match self.issue(standing) {
            Some((_, stood)) if stood.state == IssueState::Open => return Ok((standing, IssueState::Open, true, Batch::new())),
            Some(_) => (Id::of(crate::issue::REPORT_ISSUE_PURPOSE, &[&first.to_stored(), &self.cx.act.to_stored()]).to_stored().to_vec(), IssueRow { follows: row.follows.or(Some(standing)), ..row }),
            None => (first_origin, row),
        };
        let row = IssueRow { origin: origin.clone(), ..row };
        let (id, batch) = self.put_entity(&kinds::ISSUE, origin, self.cx.place, LABEL, vec![(FIELD, field_of(&row))], Some(note), Vec::new())?;
        Ok((id, IssueState::Open, false, batch))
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
        let stored = DiagnosticRow { draft: postcard::to_allocvec(&draft).expect("a draft encodes: plain data"), tier: 3, state: DiagnosticState::Open, case: None, valid_to: None, writer: reporter };
        // Written from the reporter it names (the issue is put in this same batch, which a record cannot name yet).
        let origin = super::diagnostics::diagnostic_origin(diagnostic, None, draft.actor, &self.cx.place);
        batch = batch.and(self.put_finding(origin, self.cx.place, &stored, super::diagnostics::finding_sources(None, None, draft.actor))?);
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
