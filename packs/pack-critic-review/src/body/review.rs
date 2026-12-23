//! `critic.review.run` and `critic.finding.add` (REWRITE of the old `critic/review.rs` and
//! `critic/review/submit.rs`): each critic is a child run started through `dispatch.spawn` under
//! "propose only"; the review keeps the child each spawn answered. A finding is the critic's own act,
//! which no body can prove today (G76, G31): `critic.finding.add` refuses every caller.

use super::{
    CriticBody, FINDING_PURPOSE, REVIEW_PURPOSE, bounds, draft, made_by_act, memory_row_at_hand, output, part_key, review_at, review_key, review_of_key,
    writer,
};
use crate::forms::{FindingAdded, FindingArgs, FindingBody, FlawPlace, Narrowing, ReviewArgs, ReviewBody, ReviewStarted, SpawnArgs, Spawned};
use crate::rules::{check_finding, check_review, flaw_fits, spawn_key};
use crate::{kinds, others, receipts, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{RecordBody, TABLE_RECORD};
use core_pack_api::rows::store::{Batch, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, InnerCall};

/// The most served rows one finding names: a ceiling in code that keeps the loop over a caller's list short; no policy.
const SERVED_ROWS_CEILING: usize = 4096;

/// What the child is asked to do, by reference: the pack's file that tells a critic how to write a finding. The file has
/// the name of the kind of row a finding is.
const NEED: Name = kinds::FINDING;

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
        let runs = vec![None; args.critics.len()];
        let mut body = ReviewBody { subject: args.subject, critics: args.critics, prompt: args.prompt, runs, not_started: Vec::new(), findings: 0 };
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
        // "Propose only": the one verb left in, at the spawn's place (empty `places`).
        let narrowing = Narrowing { verbs: vec![verbs::FINDING_ADD], places: Vec::new() };
        for at in 0..body.critics.len() {
            // NAMES[agent-dispatch]: the published form of `dispatch.spawn`; the child is told the review's own row,
            // and the same key asked again answers the child that exists.
            let critic = &body.critics[at];
            let spawn = SpawnArgs {
                definition: critic.definition,
                version: None,
                need: NEED,
                prompt: review_key(&review),
                narrowing: Some(narrowing.clone()),
                id: Some(spawn_key(&review, critic)),
            };
            let frame = ActInput { args: output(&spawn), ..ActInput::default() };
            match core.call_verb(&others::DISPATCH_SPAWN, &frame.encode()) {
                // The child the spawn answered is the one the review keeps; an answer that does not read keeps none.
                InnerCall::Done(bytes) => body.runs[at] = postcard::from_bytes::<Spawned>(&bytes).ok().map(|spawned| spawned.child),
                InnerCall::DoneNotAtHand(_) => {}
                // A child held for a person is no refusal: the review stands, and says how many wait.
                InnerCall::Held(_) => waiting += 1,
                // Nothing has started yet: nothing is paid, and the act is refused whole with the word `dispatch.spawn` gave.
                InnerCall::Refused(refusal) if at == 0 => return Err(refusal),
                // An earlier critic runs: this one does not, and the review's row says so.
                InnerCall::Refused(_) => body.not_started.push(at as u32),
            }
        }
        let batch = row_of(&body)?;
        let runs = body.runs.iter().flatten().copied().collect();
        Ok(Answer { output: output(&ReviewStarted { review, runs, waiting, refused: body.not_started.len() as u32 }), batch, ..Answer::default() }.ending_in(receipts::REVIEWING))
    }

    pub(super) fn finding_add(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let (_, args): (_, FindingArgs) = self.input(&verbs::FINDING_ADD, cx, input)?;
        let (review_row, review) = review_at(view, cx, &args.review)?;
        let at = proved_critic(&review, cx)?;
        let critic = review.critics[at].clone();
        let bounds = bounds(cx);
        check_finding(&args, &critic, &bounds)?;
        let sources = sources_of_finding(view, cx, &review.subject, args.served)?;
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
        let run = review.runs[at].ok_or_else(|| Refusal::new(words::NOT_A_CRITIC_HERE, "this critic's spawn answered no child"))?;
        let body = FindingBody {
            review: args.review,
            run,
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
        let batch = core.memory().put_table_row(view, self.kind(&kinds::FINDING), &writer(cx, core), row, &sources)?;
        // One ids-only row for this finding, written once (no field of the review's row is raised): the count of these
        // rows is the count of the review's findings, and a triage whose caller is shown fewer is not whole.
        let counted = draft(part_key(kinds::FINDING_ID, &args.review, &finding), kinds::FINDING_ID, review_row.place, &finding)?;
        let batch = batch.and(core.memory().put_table_row(view, self.kind(&kinds::FINDING_ID), &writer(cx, core), counted, std::slice::from_ref(&review.subject))?);
        Ok(Answer { output: output(&FindingAdded { finding }), batch, ..Answer::default() }.ending_in(receipts::FOUND))
    }
}

/// The critic this act is, by its place in the review. Nothing of the input says who, and the actor proves no run:
/// a seat's act reaches this verb as the dispatch pack's own holder, the same for every run of every agent. So
/// every caller is refused until the core hands a body the run of its act (G76, G31); then this checks that the
/// act's run is one of the children the review keeps, and not a critic named in `not_started`.
fn proved_critic(review: &ReviewBody, cx: &ActContext) -> Result<usize, Refusal> {
    let _ = (review, cx);
    Err(Refusal::new(words::NOT_A_CRITIC_HERE, "no caller is proved to be a critic's run of this review: the core hands a body no run of its act (G76, G31)"))
}

/// The sources of a finding: the reviewed row, then each served row once. A served key is taken only as a record
/// or an entity of Memory's at hand in the caller's view at the call's place: Memory marks a source it does not
/// hold as one nobody reads, so a key out of reach would make a finding no reader reads.
fn sources_of_finding(view: &dyn View, cx: &ActContext, subject: &RowKey, served: Vec<RowKey>) -> Result<Vec<RowKey>, Refusal> {
    if served.len() > SERVED_ROWS_CEILING {
        return Err(Refusal::new(words::INPUT_TOO_LARGE, format!("a finding names more than {SERVED_ROWS_CEILING} served rows (a ceiling in code)")));
    }
    let mut sources = vec![subject.clone()];
    for key in served {
        if !memory_row_at_hand(view, cx, &key) {
            return Err(Refusal::new(words::NO_SUCH_SERVED_ROW, "a served row is no record or entity of Memory's at hand at this place"));
        }
        if !sources.contains(&key) {
            sources.push(key);
        }
    }
    Ok(sources)
}

