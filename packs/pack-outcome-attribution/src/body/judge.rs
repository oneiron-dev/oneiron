//! The judgment of an outcome: the entry that hears the end of a try, the same judgment by hand, its withdrawal and
//! a person's label. One split path for both: the rule tier first (`rule_tier`), then the model tier through the
//! one typed path (`checkin.decide`, need G9: not built, so an outcome the rule tier cannot settle is held unclear
//! and waits for a person's label, the ladder's last rung).

use super::{AttributionBody, done, judgment_at, judgment_key, outcome_at, per_mille_shares, read_of_neighbour, row_in_form, setting_int, writer};
use crate::forms::{Heard, JudgeArgs, Judged, JudgmentRow, LabelArgs, LabelArgsFirst, OutcomeState, PlacedRef, TaskOutcome, TaskRef, TaskResultRow, TaskSeenHead, UseRow, WithdrawArgs};
use crate::labels::{JudgedLane, OutcomeLabel, RoutingFacts, TryEnded};
use crate::rule_tier::{RULE_TIER_PIN, rule_answers};
use crate::split::{floor_from_per_mille, split_from_answers};
use crate::{declaration, keys, kinds, others, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, HeardChanges, HeardHow};
use std::collections::BTreeSet;

/// The judge's pin of a person's label.
const LABEL_PIN: &str = "label";

impl AttributionBody {
    /// The entry that hears (core only): the end of a try is judged once, in the commit that acknowledges it; an
    /// erase of an outcome takes its judgment. A change that does not read, or whose judgment Memory refuses, is
    /// passed by and counted, so one bad row never stops the stretch.
    pub(super) fn heard(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let heard = HeardChanges::read(input)?;
        let mut batch = Batch::new();
        let mut seen = BTreeSet::new();
        let mut told = Heard::default();
        for change in heard.changes.iter().filter(|change| change.kind == others::TASKS_RESULT) {
            let judgment = judgment_key(&change.key);
            match change.how {
                HeardHow::Written | HeardHow::Changed => {
                    let fresh = seen.insert(change.key.clone()) && view.get(&judgment).is_none();
                    match view.get(&change.key).filter(|_| fresh) {
                        Some(row) => match self.judgment_of(cx, view, core, &change.key, &row) {
                            Ok(more) => {
                                batch = batch.and(more);
                                told.owed += 1;
                            }
                            Err(_) => told.skipped += 1,
                        },
                        None => told.skipped += 1,
                    }
                }
                // An archive is no erase: the row stands and can be restored, so its judgment (and a person's label
                // on it) stands too; the reads pass over what the view does not give.
                HeardHow::Archived => {}
                // Memory takes a judgment with its outcome's erase; a delete of the outcome is told here and the
                // judgment goes with it, so no estimate counts an outcome that is not there.
                HeardHow::Erased => {
                    if view.get(&judgment).is_some() && seen.insert(change.key.clone()) {
                        batch = batch.delete(judgment);
                    }
                }
            }
        }
        done(&told, batch)
    }

    /// `attribution.judge`: the same judgment, by hand, for an outcome at the call's place. Not by the doer of the
    /// try the outcome is about (a doer does not report on itself); its lineage is G76.
    pub(super) fn judge(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let args: JudgeArgs = self.args(&verbs::JUDGE, cx, input)?;
        let (row, result) = outcome_at(view, cx, &args.outcome)?;
        refuse_the_doer_of(cx, &doers_read(core, &result)?)?;
        let key = judgment_key(&args.outcome);
        if let Ok((_, standing)) = judgment_at(view, cx, &key) {
            return done(&Judged { judgment: key, state: standing.state }, Batch::new());
        }
        let batch = self.judgment_of(cx, view, core, &args.outcome, &row)?;
        let state = if result.outcome == TaskOutcome::Done || rule_settles(view, &result) { OutcomeState::Judged } else { OutcomeState::Unclear };
        done(&Judged { judgment: key, state }, batch).map(|answer| answer.ending_in(receipt_of(state)))
    }

    /// `attribution.judge.withdraw`: the judgment goes; every estimate is read again without it.
    pub(super) fn withdraw(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let args: WithdrawArgs = self.args(&verbs::JUDGE_WITHDRAW, cx, input)?;
        let (_, judgment) = judgment_at(view, cx, &args.judgment)?;
        refuse_the_doer_of_judged(cx, view, core, &judgment)?;
        done(&Judged { judgment: args.judgment.clone(), state: judgment.state }, Batch::new().delete(args.judgment))
    }

    /// `attribution.label`: a person settles a judgment the rule tier held unclear (or labels again what a person
    /// labelled); the label is the whole outcome, and the person is its source.
    pub(super) fn label(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        // The first form, which ends at `label`, still calls.
        let args: LabelArgs = self.args(&verbs::LABEL, cx, input).or_else(|_| {
            self.args::<LabelArgsFirst>(&verbs::LABEL, cx, input).map(|first| LabelArgs { judgment: first.judgment, label: first.label, shares: Vec::new() })
        })?;
        let (row, judgment) = judgment_at(view, cx, &args.judgment)?;
        refuse_the_doer_of_judged(cx, view, core, &judgment)?;
        if judgment.succeeded || (judgment.state != OutcomeState::Unclear && judgment.labelled_by.is_none()) {
            return Err(Refusal::new(words::NOT_UNCLEAR, "only a judgment held unclear, or one a person labelled, takes a label"));
        }
        let shares = shares_labelled(&args)?;
        let state = if shares.iter().all(|(label, _)| *label == OutcomeLabel::Unclear) { OutcomeState::Unclear } else { OutcomeState::Judged };
        let labelled = JudgmentRow { state, shares, judge: LABEL_PIN.into(), labelled_by: Some(cx.actor.id), ..judgment.clone() };
        let draft = Draft::in_form(args.judgment.clone(), kinds::JUDGMENT, row.place, &labelled).map_err(|_| unencodable())?;
        let batch = core.memory().put_table_row(view, self.kind(&kinds::JUDGMENT), &writer(cx, core), draft, &[source_of(&judgment.task)])?;
        done(&Judged { judgment: args.judgment, state }, batch).map(|answer| answer.ending_in(receipt_of(state)))
    }

    /// One outcome's judgment as a batch, at the outcome row's place, written from the task's entity (Memory's row
    /// the result goes with): another pack's plain row is no source (`memory.source_not_memory`).
    fn judgment_of(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, outcome: &RowKey, row: &Row) -> Result<Batch, Refusal> {
        let result: TaskResultRow = row_in_form(row)?;
        let run = result.attempt.unwrap_or(result.task);
        let skills = skills_used(view, &result);
        let floor = floor_from_per_mille(setting_int(cx, &keys::UNCLEAR_UNDER, declaration::UNCLEAR_UNDER));
        let (state, shares) = match result.outcome {
            // A try that succeeded attributes nothing: it is a win of what it rode (the estimate's work).
            TaskOutcome::Done => (OutcomeState::Judged, Vec::new()),
            TaskOutcome::Failed => match rule_answers(&facts_of(&skills), 1) {
                Some(answers) => {
                    let split = split_from_answers(JudgedLane::Attempt, &[], answers, floor)
                        .map_err(|why| Refusal::new(words::ROW_UNREADABLE, format!("the rule tier's split does not hold: {why:?}")))?;
                    let state = if split.held() { OutcomeState::Unclear } else { OutcomeState::Judged };
                    (state, per_mille_shares(&split))
                }
                // The model tier is G9: until it is there the outcome is held unclear and changes no number.
                None => (OutcomeState::Unclear, vec![(OutcomeLabel::Unclear, 1000)]),
            },
        };
        // The entry that hears is the core's alone, under the pack's own Grant: there the result's writer stands for
        // the doer when `tasks` does not answer.
        let [doer, ended_by] = doers_read(core, &result).unwrap_or([result.by, result.by]);
        let body = JudgmentRow {
            outcome: outcome.clone(),
            run,
            task: result.task,
            doer,
            ended_by,
            type_id: type_of(core, result.task),
            succeeded: result.outcome == TaskOutcome::Done,
            state,
            shares,
            judge: RULE_TIER_PIN.into(),
            labelled_by: None,
        };
        let draft = Draft::in_form(judgment_key(outcome), kinds::JUDGMENT, row.place, &body).map_err(|_| unencodable())?;
        core.memory().put_table_row(view, self.kind(&kinds::JUDGMENT), &writer(cx, core), draft, &[source_of(&body.task)])
    }
}

/// The shares a person's label gives, in label order: the whole outcome to `label`, or the split by hand, each label
/// of the try's lane once with a share above zero, summing to 1,000 (the brief's section 3, "the six labels").
fn shares_labelled(args: &LabelArgs) -> Result<Vec<(OutcomeLabel, u16)>, Refusal> {
    let mut shares = if args.shares.is_empty() { vec![(args.label, 1000)] } else { args.shares.clone() };
    shares.sort_by_key(|(label, _)| *label);
    if let Some((label, _)) = shares.iter().find(|(label, _)| !label.admitted_in(JudgedLane::Attempt)) {
        return Err(Refusal::new(words::LABEL_OUTSIDE_LANE, format!("the label {} does not judge the end of a try", label.word())));
    }
    let sum: u32 = shares.iter().map(|(_, share)| u32::from(*share)).sum();
    if sum != 1000 || shares.iter().any(|(_, share)| *share == 0) || shares.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return Err(Refusal::new(words::SHARES_NOT_ONE, "the shares of a split name each label once, above zero, and sum to 1,000"));
    }
    Ok(shares)
}

/// The row a judgment is read by and goes with: the task's entity (its result's readers are the task's).
fn source_of(task: &Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, *task)
}

/// The facts of a failed try the rule tier routes on. Whether the agent followed the skill, and whether the skill
/// covered the step, are on the run's record (G15, G61): unsettled here, so the tier abstains rather than guess.
fn facts_of(skills: &BTreeSet<Id>) -> RoutingFacts {
    RoutingFacts { ended: Some(TryEnded::Failed), has_skill: !skills.is_empty(), ..RoutingFacts::default() }
}

fn rule_settles(view: &dyn View, result: &TaskResultRow) -> bool {
    rule_answers(&facts_of(&skills_used(view, result)), 1).is_some()
}

/// The versions a try used, as this pack's witnessed uses the act is shown name them: a load names the run by the
/// try's id, or by its task's when the result names no try (a failure the task's owner wrote).
pub(super) fn skills_used(view: &dyn View, result: &TaskResultRow) -> BTreeSet<Id> {
    let runs: BTreeSet<Id> = result.attempt.into_iter().chain([result.task]).collect();
    view.scan(&kinds::USE, &[]).into_iter().filter_map(|(_, row)| row.read_in_form::<UseRow>().ok()).filter(|used| runs.contains(&used.run)).map(|used| used.skill).collect()
}

/// The type of the task, when `task-types` is installed and placed it: `tasktype.of` at the call's place.
fn type_of(core: &dyn CoreCalls, task: Id) -> Option<Id> {
    let frame = ActInput { args: super::output(&PlacedRef { placed: RowKey::by_id(TABLE_ENTITY, task) }), ..ActInput::default() };
    // `TypeOf { placed: Option<Placed> }`, and `Placed` begins with `type_id`: read that far.
    read_of_neighbour::<Option<Id>>(core, &others::TASKTYPE_OF, frame).flatten()
}

/// Who did the try and who ended it. A result names who wrote it: the holder who finished, or the task's owner who
/// failed it; the holder of a failed try (or its assignee) is read with `tasks.get` at the call's place, as the
/// caller. When that read gives no answer the doer is not known: `attribution.doer_unknown`.
pub(super) fn doers_read(core: &dyn CoreCalls, result: &TaskResultRow) -> Result<[Id; 2], Refusal> {
    if result.outcome == TaskOutcome::Done {
        return Ok([result.by, result.by]);
    }
    // A nested verb acts at the call's place: its frame names none (`pack.input_frame`).
    let frame = ActInput { args: super::output(&TaskRef { task: result.task }), ..ActInput::default() };
    let seen: TaskSeenHead = read_of_neighbour(core, &others::TASKS_GET, frame)
        .ok_or_else(|| Refusal::new(words::DOER_UNKNOWN, "the holder of the failed try cannot be read with tasks.get by this caller"))?;
    Ok([seen.holder.or(seen.assignee).unwrap_or(result.by), result.by])
}

/// The doers a judgment names, and for a failed try the holder read again as the caller ([`doers_read`]) from the
/// outcome row the judgment was written from.
fn refuse_the_doer_of_judged(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, judgment: &JudgmentRow) -> Result<(), Refusal> {
    refuse_the_doer_of(cx, &[judgment.doer, judgment.ended_by])?;
    if judgment.succeeded {
        return Ok(());
    }
    let unknown = || Refusal::new(words::DOER_UNKNOWN, "the outcome of the failed try is not shown at this place");
    let (_, result) = outcome_at(view, cx, &judgment.outcome).map_err(|_| unknown())?;
    refuse_the_doer_of(cx, &doers_read(core, &result)?)
}

/// The doer of a try does not report on itself, nor does the one who ended it: not as the actor, and not as the one
/// an act is for (its lineage, a child run it started, is G76).
pub(super) fn refuse_the_doer_of(cx: &ActContext, doers: &[Id]) -> Result<(), Refusal> {
    if doers.contains(&cx.actor.id) || doers.contains(&cx.for_whom.id) {
        return Err(Refusal::new(words::DOER_JUDGES, "the doer of a try, or the one who ended it, does not judge, label or withdraw the judgment of its outcome, nor witness or retract a use of its run"));
    }
    Ok(())
}

/// The receipt word of a judgment by its state.
fn receipt_of(state: OutcomeState) -> core_pack_api::base::register::Name {
    if state == OutcomeState::Unclear { crate::receipts::UNCLEAR } else { crate::receipts::JUDGED }
}

fn unencodable() -> Refusal {
    Refusal::new(words::ROW_UNREADABLE, "a row of the pack does not encode")
}
