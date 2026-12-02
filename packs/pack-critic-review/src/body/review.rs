//! `critic.review.run` and `critic.finding.add` (REWRITE of the old `critic/review.rs` and
//! `critic/review/submit.rs`): each critic is a child run started through `dispatch.spawn` under
//! "propose only", with an id made from the review and the critic; a finding is the critic's own act.

use super::{CriticBody, FINDING_PURPOSE, REVIEW_PURPOSE, bounds, draft, made_by_act, output, part_key, review_at, review_key, review_of_key, writer};
use crate::forms::{FindingAdded, FindingArgs, FindingBody, FlawPlace, Narrowing, ReviewArgs, ReviewBody, ReviewStarted, SpawnArgs};
use crate::rules::{check_finding, check_review, flaw_fits, run_id};
use crate::{kinds, others, receipts, verbs, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{RecordBody, TABLE_RECORD};
use core_pack_api::rows::store::{Batch, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, InnerCall};

/// The most served rows one finding names: a ceiling in code that keeps the loop over a caller's list short; no policy.
const SERVED_ROWS_CEILING: usize = 4096;

/// What the child is asked to do, by reference: the pack's file that tells a critic how to write a finding.
const NEED: &str = "critic.finding";

impl CriticBody {
    pub(super) fn review_run(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let (_, args): (_, ReviewArgs) = self.input(&verbs::REVIEW_RUN, cx, input)?;
        check_review(&args, &bounds(cx))?;
        // The reviewed row must be shown to this act and sit at its place (the frame's place, judged by the Gate).
        view.get(&args.subject)
            .filter(|row| row.place.is_inside(&cx.place))
            .ok_or_else(|| Refusal::new(words::NO_SUCH_SUBJECT, "the reviewed row is not at hand at this place"))?;
        // The same act asked again (after a close and a reopen) makes the same review and names the same children.
        let review = made_by_act(REVIEW_PURPOSE, cx);
        let runs = args.critics.iter().map(|critic| run_id(&review, critic)).collect();
        let mut body = ReviewBody { subject: args.subject, critics: args.critics, prompt: args.prompt, runs, not_started: Vec::new() };
        let row_of = |body: &ReviewBody| -> Result<Batch, Refusal> {
            let sources = std::slice::from_ref(&body.subject);
            let row = draft(review_key(&review), kinds::REVIEW, cx.place, body)?;
            let batch = core.memory().put_table_row(view, self.kind(&kinds::REVIEW), &writer(cx, core), row, sources)?;
            // The review under its reviewed row (ids only): what the entry that hears and `critic.list` read.
            let under = draft(review_of_key(&body.subject, &review), kinds::REVIEW_OF, cx.place, &review)?;
            Ok(batch.and(core.memory().put_table_row(view, self.kind(&kinds::REVIEW_OF), &writer(cx, core), under, sources)?))
        };
        // Whatever refuses the review's row refuses here, BEFORE the first critic starts: an inner act commits by
        // itself, so from the first child on this act ends in a review that names every critic, never in an error
        // that forgets a run that was started.
        row_of(&body)?;
        let mut waiting = 0;
        for (at, critic) in body.critics.iter().enumerate() {
            // NAMES[agent-dispatch]: the form of `dispatch.spawn` from its brief; a repeat answers the child that exists.
            let spawn = SpawnArgs { definition: critic.definition, need: NEED.into(), prompt: body.prompt.clone(), narrowing: Narrowing::ProposeOnly, id: Some(body.runs[at]) };
            let frame = ActInput { args: output(&spawn), ..ActInput::default() };
            match core.call_verb(&others::DISPATCH_SPAWN, &frame.encode()) {
                InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => {}
                // A child held for a person is no refusal: the review stands, and says how many wait.
                InnerCall::Held(_) => waiting += 1,
                // Nothing has started yet: nothing is paid, and the act is refused whole with the word `dispatch.spawn` gave.
                InnerCall::Refused(refusal) if at == 0 => return Err(refusal),
                // An earlier critic runs: this one does not, and the review's row says so.
                InnerCall::Refused(_) => body.not_started.push(at as u32),
            }
        }
        let batch = row_of(&body)?;
        let started = |at: &usize| !body.not_started.contains(&(*at as u32));
        let runs = body.runs.iter().enumerate().filter(|(at, _)| started(at)).map(|(_, run)| *run).collect();
        Ok(Answer { output: output(&ReviewStarted { review, runs, waiting, refused: body.not_started.len() as u32 }), batch, ..Answer::default() }.ending_in(receipts::REVIEWING))
    }

    pub(super) fn finding_add(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let (_, args): (_, FindingArgs) = self.input(&verbs::FINDING_ADD, cx, input)?;
        let (review_row, review) = review_at(view, cx, &args.review)?;
        // The critic is the proved actor of this act, one of the review's runs; nothing of the input says who.
        // NAMES[agent-dispatch]: a child run acts with its own id as the actor.
        let at = review
            .runs
            .iter()
            .position(|run| run == &cx.actor.id)
            .filter(|at| !review.not_started.contains(&(*at as u32)))
            .ok_or_else(|| Refusal::new(words::NOT_A_CRITIC_HERE, "the caller is not a critic's run of this review"))?;
        let critic = &review.critics[at];
        let bounds = bounds(cx);
        check_finding(&args, critic, &bounds)?;
        if args.served.len() > SERVED_ROWS_CEILING {
            return Err(Refusal::new(words::INPUT_TOO_LARGE, format!("a finding names more than {SERVED_ROWS_CEILING} served rows (a ceiling in code)")));
        }
        if let Some(flaw) = &args.flaw
            && matches!(flaw.place, FlawPlace::BodyBytes { .. })
        {
            let text = (review.subject.table == TABLE_RECORD)
                .then(|| view.get(&review.subject))
                .flatten()
                .and_then(|row| row.read::<RecordBody>())
                .map(|record| record.text);
            if !flaw_fits(flaw, text.as_deref()) {
                return Err(Refusal::new(words::INPUT_UNREADABLE, "a finding's flaw names no place in the reviewed work"));
            }
        }
        let finding = made_by_act(FINDING_PURPOSE, cx);
        let body = FindingBody {
            review: args.review,
            run: cx.actor.id,
            lens: critic.lens.clone(),
            flaw: args.flaw,
            verdict: args.verdict,
            severity: args.severity,
            hard_check_passed: args.hard_check_passed,
            out_of_scope: args.out_of_scope,
            evidence: args.evidence,
            suggested_edit: args.suggested_edit,
        };
        let row = draft(part_key(kinds::FINDING, &args.review, &finding), kinds::FINDING, review_row.place, &body)?;
        // Its sources are the reviewed row and every row of Memory's the critic's run was served: the readers of all
        // of them read it, and the erase of any of them reaches it.
        let mut sources = vec![review.subject.clone()];
        for served in args.served {
            if !sources.contains(&served) {
                sources.push(served);
            }
        }
        let batch = core.memory().put_table_row(view, self.kind(&kinds::FINDING), &writer(cx, core), row, &sources)?;
        Ok(Answer { output: output(&FindingAdded { finding }), batch, ..Answer::default() }.ending_in(receipts::FOUND))
    }
}
