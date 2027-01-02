//! A result that waits for its reviewer (row a-task-names-who-accepts-its-result-and-it-waits-for-them). On a task that
//! names a reviewer the holder's `tasks.finish` keeps its result as a REPORT of the try (`ReportKind::InReview`), never
//! as a row of `tasks.result`: whoever reads or hears that table takes each row of it for an outcome. The task then
//! reads `Blocked` on its reviewer, who accepts the result (`tasks.accept` writes its row), sends it back with words
//! (`tasks.redo`, by the rule that sets an owner's redone result aside) or hands the review on (`tasks.reassign`). With
//! no word of theirs it waits, or the pack's own job accepts it after the time the task names.

use super::rows::{Loaded, ceilings, id_key, task_key, task_of_part_key};
use super::{Act, Reading, done, refuse};
use crate::facts::{Fact, Holder};
use crate::forms::{FinishArgs, ReportRow, ReviewSeen, TaskReview, TaskWait, WaitSeen};
use crate::state::{ReportKind, ReportSeen, TaskState};
use crate::{DISPATCH_WAKE, kinds, purposes, receipts, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, Expected};
use core_pack_api::{ActInput, Answer, HeardChange, HeardHow};
use forms_dispatch::{Cause, WakeArgs};
use std::cmp::Reverse;

impl Loaded {
    /// The result that waits for its reviewer: what the holder of the open try handed in.
    pub fn in_review(&self) -> Option<&(ReportSeen, ReportRow)> {
        let blocked = self.state == TaskState::Blocked;
        let open = self.standing.holder.filter(|_| blocked)?.attempt;
        self.reports
            .iter()
            .find(|(seen, _)| seen.kind == ReportKind::InReview && seen.attempt == Some(open))
    }

    /// Who accepts the task's result; `None`: the task names no reviewer. It is the one the review was last handed to,
    /// else the one the task was made with. THE HOLDER IS NEVER ITS OWN REVIEWER, unless the one who gave it the task
    /// named it so: any other naming of the holder counts for nothing, the one before it stands, and where none is
    /// left the task's owner accepts (of a task the owner holds, the one who gave it to them).
    pub fn reviewer(&self) -> Option<Id> {
        let (made_with, owner) = (self.meta.reviewer?, self.standing.owner?);
        let holder = self.standing.holder.map(|holder| holder.by);
        let holder = holder.or(self.standing.assignee);
        let giver = self.giver();
        let mut handed_on: Vec<&ReportSeen> = self
            .reports
            .iter()
            .map(|(seen, _)| seen)
            .filter(|seen| seen.kind == ReportKind::ReviewHandedOn)
            .collect();
        handed_on.sort_by_key(|seen| Reverse((seen.at, seen.id)));
        handed_on
            .into_iter()
            .filter_map(|seen| Some((*seen.on.first()?, seen.by)))
            .chain([(made_with, owner)])
            .find(|(named, by)| holder != Some(*named) || giver == Some(*by))
            .map(|(named, _)| named)
            .or_else(|| {
                let others = [Some(owner), giver].into_iter().flatten();
                others.into_iter().find(|other| holder != Some(*other))
            })
    }

    /// Who gave the task to the one it is assigned to: the writer of the fact in force (of a take, the taker). A redo
    /// gives it to nobody anew: it stands in place of the gift before it.
    fn giver(&self) -> Option<Id> {
        let mut given = self.standing.assignment?;
        loop {
            let seen = self.facts.iter().find(|seen| seen.id == given)?;
            match seen.fact {
                Fact::Assigned {
                    replaces: Some(before),
                    sets_aside: Some(_),
                    ..
                }
                | Fact::LeadAssigned {
                    replaces: Some(before),
                    sets_aside: Some(_),
                    ..
                } => given = before,
                _ => return Some(seen.written_by),
            }
        }
    }

    /// The report that put the waiting result to the one who accepts it now: its newest hand-over, else its own.
    fn put_to_reviewer(&self) -> Option<&ReportSeen> {
        let (waiting, _) = self.in_review()?;
        self.reports
            .iter()
            .map(|(seen, _)| seen)
            .filter(|seen| {
                seen.kind == ReportKind::ReviewHandedOn && seen.attempt == waiting.attempt
            })
            .max_by_key(|seen| (seen.at, seen.id))
            .or(Some(waiting))
    }

    /// When the rule the task names accepts the result that waits; `None`: it waits for a word.
    fn accepted_at(&self) -> Option<Moment> {
        let after = self.meta.accept_after_ms?;
        let put = self.put_to_reviewer()?;
        Some(Moment(put.at.0.saturating_add(after)))
    }

    fn wait(&self) -> Option<WaitSeen> {
        let (seen, row) = self.in_review()?;
        Some(WaitSeen::Review(ReviewSeen {
            reviewer: self.reviewer()?,
            result: seen.id,
            attempt: seen.attempt?,
            by: seen.by,
            at: seen.at,
            text: row.text.clone(),
            behind: row.behind,
            judged: row.judged,
        }))
    }

    /// What `tasks.get` says of a task's review and its short name; `None`: the task names no reviewer and has no
    /// short name.
    pub fn review(&self) -> Option<TaskReview> {
        let (reviewer, short_name) = (self.reviewer(), self.meta.short_name.clone());
        if reviewer.is_none() && short_name.is_none() {
            return None;
        }
        Some(TaskReview {
            reviewer,
            accept_after_ms: reviewer.and(self.meta.accept_after_ms),
            wait: self.wait(),
            short_name,
        })
    }

    /// What a page of tasks says of one whose result waits for its reviewer.
    pub fn task_wait(&self) -> Option<TaskWait> {
        Some(TaskWait {
            task: self.id,
            wait: self.wait()?,
        })
    }
}

impl Act<'_> {
    /// A reviewer is a person of the vault, member or agent, who may accept at this place: nothing is made to wait for
    /// one who cannot answer.
    pub(super) fn may_review(&self, person: Id) -> Result<(), Refusal> {
        if self.core.person_has_own_power(person, &verbs::ACCEPT) {
            return Ok(());
        }
        Err(refuse(
            words::NOT_ON_ROSTER,
            format!(
                "{} is no person of the vault who holds {} at this place: a reviewer is one",
                person.to_hex(),
                verbs::ACCEPT
            ),
        ))
    }

    /// The caller is the one who accepts the result that waits. The task's owner is no other here.
    pub(super) fn reviewer_only(&self, task: &Loaded) -> Result<(), Refusal> {
        let reviewer = task.reviewer();
        if reviewer == Some(self.me()) {
            return Ok(());
        }
        let named = reviewer.map_or_else(|| "nobody".to_string(), |reviewer| reviewer.to_hex());
        Err(refuse(
            words::NOT_ASKED,
            format!(
                "the result waits for its reviewer, {named}: nobody else accepts it or sends it back"
            ),
        ))
    }

    /// Nothing is added to a try whose result waits: it is accepted, sent back, or the task is given back first.
    pub(super) fn not_in_review(&self, task: &Loaded) -> Result<(), Refusal> {
        if task.in_review().is_none() {
            return Ok(());
        }
        Err(refuse(
            words::NOT_IN_THAT_STATE,
            "the result of this try is handed in and waits for its reviewer",
        ))
    }

    /// `tasks.finish` on a task that names a reviewer: the result waits for them, one for each try.
    pub(super) fn put_to_review(
        &self,
        task: &Loaded,
        reviewer: Id,
        holder: Holder,
        args: FinishArgs,
    ) -> Result<Answer, Refusal> {
        self.fits("the result", args.result.len(), ceilings::TEXT_BYTES)?;
        let own = Id::of(purposes::ROW, &[&holder.attempt.to_stored(), b"review"]);
        let key = id_key(&kinds::REPORT, task.id, own);
        let row = ReportRow {
            task: task.id,
            attempt: Some(holder.attempt),
            kind: ReportKind::InReview,
            text: args.result,
            on: vec![reviewer],
            by: self.me(),
            behind: args.behind,
            judged: args.judged,
        };
        let draft = self.draft(&kinds::REPORT, key.clone(), task.place, &row)?;
        let batch = Batch::new().expect(key, Expected::Absent).put(draft);
        let waits = self.moved(task.id, TaskState::Blocked, Some(holder.attempt), batch)?;
        Ok(waits.ending_in(receipts::BLOCKED))
    }

    /// The row the finish would have written, under the hand of whoever accepts it.
    fn accepted(&self, task: &Loaded, waiting: &ReportRow) -> Result<Batch, Refusal> {
        let (own, draft) = self.result_row(task.place, &waiting.as_result())?;
        let key = id_key(&kinds::RESULT, task.id, own);
        Ok(Batch::new().expect(key, Expected::Absent).put(draft))
    }

    /// `tasks.accept` of a result that waits: its reviewer's word ends the task.
    pub(super) fn accept_result(
        &self,
        task: &Loaded,
        waiting: &ReportRow,
    ) -> Result<Answer, Refusal> {
        self.reviewer_only(task)?;
        let batch = self.accepted(task, waiting)?;
        let ended = self.moved(task.id, TaskState::Done, waiting.attempt, batch)?;
        Ok(task.with_due_disarmed(ended).ending_in(receipts::DONE))
    }

    /// The job `tasks.watch` on a result that waits: the rule the task names accepts it once its time has passed.
    pub(super) fn accept_by_rule(&self, task: &Loaded) -> Result<Answer, Refusal> {
        let passed = task.accepted_at().is_some_and(|at| at <= self.cx.at);
        match task.in_review().filter(|_| passed) {
            Some((_, waiting)) => {
                let ended = done(&true, self.accepted(task, waiting)?)?;
                Ok(task.with_due_disarmed(ended))
            }
            None => done(&false, Batch::new()),
        }
    }

    /// `tasks.reassign` by the reviewer of a result that waits: the REVIEW goes to another person, who is asked next.
    pub(super) fn hand_review_on(
        &self,
        task: &Loaded,
        waiting: &ReportSeen,
        to: Id,
    ) -> Result<Answer, Refusal> {
        if to == self.me() {
            return Err(refuse(
                words::INPUT_UNREADABLE,
                "the review is the caller's already: it is handed to another person",
            ));
        }
        if to == waiting.by && task.giver() != Some(self.me()) {
            return Err(refuse(
                words::INPUT_UNREADABLE,
                "the holder is not its own reviewer: only the one who gave it the task names it so",
            ));
        }
        self.may_review(to)?;
        let handed = self.report(
            task,
            waiting.attempt,
            ReportKind::ReviewHandedOn,
            String::new(),
            vec![to],
        )?;
        self.moved(
            task.id,
            TaskState::Blocked,
            waiting.attempt,
            Batch::new().put(handed),
        )
    }

    /// What the entry that hears does for the reviewers: a report that put a result to someone wakes them ONCE, with
    /// the task named (`dispatch.wake` keeps one wake for a person and a cause; the cause is that report). It is the
    /// pack's own act: held, it is asked of the holders of the power first, then of the Owners. Gives, for each task
    /// that names a time, the line that is written beside that report, at the task's place, and when the rule accepts
    /// the result: `tasks.watch` is armed about that line. (This entry acts at the vault's level, where a job is armed
    /// about a row the act itself puts. The finish does not arm it: a holder's run may arm nothing.)
    pub(super) fn ask_reviewers(&self, heard: &[HeardChange]) -> Reading<Vec<(Draft, Moment)>> {
        let mut timed = Vec::new();
        let written = |change: &&HeardChange| {
            change.kind == kinds::REPORT
                && matches!(change.how, HeardHow::Written | HeardHow::Changed)
        };
        for change in heard.iter().filter(written) {
            // Most reports ask nobody, and say so before their task is read.
            let row = self.view.get(&change.key);
            let row = row.and_then(|row| row.read_in_form::<ReportRow>().ok());
            if !row.is_some_and(|row| {
                matches!(row.kind, ReportKind::InReview | ReportKind::ReviewHandedOn)
            }) {
                continue;
            }
            let Some(id) = task_of_part_key(&change.key.key) else {
                continue;
            };
            let Some(task) = self.try_load(id)? else {
                continue;
            };
            // A result that waits no more, or that was handed on since, asks nobody by this report.
            let (Some(put), Some(reviewer)) = (task.put_to_reviewer(), task.reviewer()) else {
                continue;
            };
            if id_key(&kinds::REPORT, task.id, put.id) != change.key {
                continue;
            }
            let wake = WakeArgs {
                agent: reviewer,
                cause: Cause {
                    kind: kinds::REPORT,
                    row: change.key.clone(),
                },
                line: None,
                class: None,
                job: None,
                from: Some(task_key(task.id)),
                facet_id: None,
            };
            let input = ActInput {
                place: Some(task.place),
                args: postcard::to_allocvec(&wake).expect("a wake encodes: plain data"),
                ..ActInput::default()
            };
            // However it ends it stops nothing here. Held, the wake stands, asked of the holders of the power first and
            // of the Owners then, and one yes runs it; refused (no installed pack keeps wakes), the result still waits
            // and is read with its task.
            let _ = self.core.call_verb(&DISPATCH_WAKE, &input.encode());
            if let Some(at) = task.accepted_at() {
                let (kind, on) = (ReportKind::ReviewTimed, vec![reviewer]);
                let line = self.report(&task, put.attempt, kind, String::new(), on)?;
                timed.push((line, at));
            }
        }
        Ok(timed)
    }
}
