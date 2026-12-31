//! Measure, expose, confirm, void, the read of a verdict, and the pick.
//!
//! REWRITE of "expose, then confirm" (old `autoreason_campaign/research/promotion.rs`): two acts. The exposure is
//! a commit of its own before any sealed case is read, so a crash after it still counts as a serving; the confirm
//! is refused with no exposure. The verdict is ruled in the order of old `skill_optimize/gate/decision/commit.rs`
//! (`goal_vector::rule_on_vector`): a floor that got worse, a tie and a dominated vector are not better; then an
//! unknown axis or too few families is unknown. A paired gain that lacks support also stays unknown;
//! a supported gain against a loss is a trade-off; else it is better.

use super::campaign::Charge;
use super::rows::{self, CampaignRow, ExposureRow, PickRow, VerdictRow};
use super::{Call, Step, campaign, cases, done, draft, stored, unreadable};
use crate::campaign_verdict::{self, ArmHeldOut, ExperimentVerdict};
use crate::forms::{
    AxisFrom, AxisMeasured, AxisRequest, AxisSubject, AxisValue, CandidateStateWord, CasePurpose,
    Confirmed, Exposed, GoalAxis, MILLION, MarkReason, Measured, PartsPerMillion, PickArgs, Picked,
    PickedBy, Ran, RunRequest, ScoreArgs, Scorer, TradeoffSettled, VerdictAsk, VerdictRef,
    VerdictShown, VerdictWord, Verdicts, VersionHash,
};
use crate::goal_vector::{
    AxisKind, AxisScore, Disposition, GOAL_AXES_MAX, GoalVector, VectorContext, gains_and_losses,
    rule_on_vector,
};
use crate::judge_statistics;
use crate::paired_estimate::{self, EstimateGap, PairedEstimate, PairedScores};
use crate::parent_selection::TREE_NODES_MAX;
use crate::tradeoff_steps::{
    TradeoffChoice, TradeoffInputs, TradeoffPlan, TradeoffRule, plan_tradeoff,
};
use crate::{axis, keys, kinds, target, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Row};
use std::collections::{BTreeMap, BTreeSet};

/// What one scoring of a candidate against the incumbent on one cohort found.
pub(crate) struct Scored {
    pub cases: u32,
    pub families: u32,
    pub axes: Vec<AxisMeasured>,
    /// The axes of the goal that have no value: no labelled case, no measure reported, or the axis filler
    /// measured nothing.
    pub unknown: Vec<(String, AxisKind)>,
}

/// A filler's score past a million parts is refused, never cut (old `research/recording.rs`: "search evidence is
/// out of range").
fn in_range(
    value: PartsPerMillion,
    filler: &core_pack_api::base::register::Name,
) -> Result<(), Refusal> {
    if value > MILLION {
        return Err(Refusal::new(
            words::FILLER_ANSWER_UNREADABLE,
            format!("{filler} answered a score of more than {MILLION} parts per million"),
        ));
    }
    Ok(())
}

/// `experiment.output.digest`: the fingerprint of the text of the row at `output` (a record's text, an entity's
/// document), read through this act's view. It answers the pack's own body and nobody else; a row that is not given is refused, so no score is taken
/// from a filler's word for an output nobody can read.
pub(crate) fn output_digest(
    call: &Call,
    output: core_pack_api::rows::store::RowKey,
) -> Result<Answer, Refusal> {
    if call.core.calling_pack().as_ref() != Some(&crate::PACK) {
        return Err(Refusal::new(
            words::NO_SUCH_ENTRY,
            "experiment.output.digest answers the pack's own scoring act and no other caller",
        ));
    }
    let text = cases::text_of(call, &output).ok_or_else(|| Refusal::new(words::OUTPUT_NOT_SHOWN, "the row a filler names as the output of a run is no row of Memory's that the scoring act is given: a score is taken from the output's row, never from the filler's word"))?;
    done(&crate::forms::output_digest(&text), Batch::new())
}

/// The digest of a run's output, by a nested call of [`output_digest`]: this body's view is the snapshot of its
/// act's start and does not hold the row the fill just committed; the nested act reads the vault as it stands.
fn digest_of_the_output(
    call: &Call,
    place: Place,
    output: &core_pack_api::rows::store::RowKey,
) -> Result<Step<VersionHash>, Refusal> {
    let input = core_pack_api::ActInput {
        place: call.is_own().then_some(place),
        args: super::encode(output),
        ..core_pack_api::ActInput::default()
    }
    .encode();
    let unreadable = || {
        Refusal::new(
            words::OUTPUT_NOT_SHOWN,
            "the fingerprint of a run's output is not at hand",
        )
    };
    match call.core.call_verb(&crate::verbs::OUTPUT_DIGEST, &input) {
        core_pack_api::InnerCall::Done(bytes) => postcard::from_bytes(&bytes)
            .map(Step::Got)
            .map_err(|_| unreadable()),
        core_pack_api::InnerCall::Held(held) => Ok(Step::Wait(Answer::waiting_on(held))),
        core_pack_api::InnerCall::DoneNotAtHand(_) => Err(unreadable()),
        core_pack_api::InnerCall::Refused(refusal) => Err(refusal),
    }
}

/// The digest of an output at its grading: the nested act's, else this act's own reading of the row. An output kept at
/// the sealed band is given to no act with a pack on its way, so no nested one reads it; the person who may open it is
/// given it in the act she calls herself, and nobody else is. The nested call is made first every time: an act that
/// runs again makes the same calls in the same order.
fn graded_output(
    call: &Call,
    place: Place,
    output: &core_pack_api::rows::store::RowKey,
) -> Result<Step<VersionHash>, Refusal> {
    match digest_of_the_output(call, place, output) {
        Err(refusal) if refusal.word == words::OUTPUT_NOT_SHOWN => cases::text_of(call, output)
            .map(|text| Step::Got(crate::forms::output_digest(&text)))
            .ok_or(refusal),
        told => told,
    }
}

/// The run of one version on one case, by a nested call of [`run_keep`]: it answers the kept run when one stands
/// (the filler is asked for nothing), else it asks the filler and keeps the answer in a commit of its own. The
/// nested call is made every time, also when this act is shown the kept row: an act that runs again makes the same
/// calls in the same order. The call names every row its request is made from: the case's, the campaign's and
/// the candidate's. When the nested act is done and its answer is not at hand, the kept row is read if this act
/// is shown it; if not, the act is refused and, said again, reads the kept run.
fn kept_run(
    call: &Call,
    place: Place,
    cohort: Id,
    run: RunRequest,
    candidate: &VersionHash,
) -> Result<Step<rows::RunRow>, Refusal> {
    let key = rows::run_key(cohort, run.campaign, &run.version, &run.case);
    let binds = vec![
        rows::case_key(cohort, &run.case),
        rows::campaign_key(run.campaign),
        rows::candidate_key(run.campaign, candidate),
    ];
    let input = core_pack_api::ActInput {
        place: call.is_own().then_some(place),
        args: super::encode(&rows::RunKeepArgs { cohort, run }),
        binds,
        ..core_pack_api::ActInput::default()
    }
    .encode();
    let not_at_hand = || {
        Refusal::new(
            words::FILLER_ANSWER_UNREADABLE,
            "a run of the filler is kept and its answer is not at hand in this act: said again, the act reads the kept run and asks the filler for no run it already made",
        )
    };
    match call.core.call_verb(&crate::verbs::RUN_KEEP, &input) {
        core_pack_api::InnerCall::Done(bytes) => postcard::from_bytes(&bytes)
            .map(Step::Got)
            .map_err(|_| not_at_hand()),
        core_pack_api::InnerCall::Held(held) => Ok(Step::Wait(Answer::waiting_on(held))),
        core_pack_api::InnerCall::DoneNotAtHand(_) => call
            .own_row(&key)
            .map(|kept| stored(&kept, "a kept run's row").map(Step::Got))
            .unwrap_or_else(|| Err(not_at_hand())),
        core_pack_api::InnerCall::Refused(refusal) => Err(refusal),
    }
}

/// `experiment.run.keep`: one run of the target's filler, kept in this act's own commit under (campaign, cohort,
/// version, case) and written from the case's source: it goes with the campaign's erase and with that source's. A run that is kept is
/// answered as it stands and the filler is asked for nothing: a measure or a confirm that was cut pays for no run
/// twice. The output's fingerprint is kept with it (`RunRow::digest`), so an output erased since blocks no grading. It answers the pack's own body and nobody else. The run is bound to the case's row: a case that went
/// with its source while the run was held is not run.
pub(crate) fn run_keep(call: &Call, args: rows::RunKeepArgs) -> Result<Answer, Refusal> {
    if call.core.calling_pack().as_ref() != Some(&crate::PACK) {
        return Err(Refusal::new(
            words::NO_SUCH_ENTRY,
            "experiment.run.keep answers the pack's own scoring act and no other caller",
        ));
    }
    let key = rows::run_key(
        args.cohort,
        args.run.campaign,
        &args.run.version,
        &args.run.case,
    );
    if let Some(kept) = call.own_row(&key) {
        return done(
            &stored::<rows::RunRow>(&kept, "a kept run's row")?,
            Batch::new(),
        );
    }
    let (campaign_row, campaign) = campaign::load(call, args.run.campaign)?;
    cases::load(call, args.cohort)?;
    let filler = &campaign.target.filler;
    let ran: Ran = match call.fill(
        target::PORT,
        target::RUN,
        filler,
        campaign_row.place,
        &args.run,
        Some(&rows::case_key(args.cohort, &args.run.case)),
    )? {
        Step::Got(ran) => ran,
        Step::Wait(waiting) => return Ok(waiting),
    };
    // A run reports at most one measure for each axis a goal may have, and each axis once.
    if ran.measures.len() > GOAL_AXES_MAX {
        return Err(Refusal::new(
            words::CEILING_REACHED,
            format!(
                "{filler} reported more than {GOAL_AXES_MAX} measures of one run (GOAL_AXES_MAX)"
            ),
        ));
    }
    let mut measures: Vec<(Id, PartsPerMillion)> = Vec::new();
    for measure in &ran.measures {
        in_range(measure.value, filler)?;
        let axis = rows::axis_id(&measure.axis);
        if measures.iter().any(|(kept, _)| *kept == axis) {
            return Err(Refusal::new(
                words::FILLER_ANSWER_UNREADABLE,
                format!(
                    "{filler} reported one axis twice for one run: each axis of a run is one measure"
                ),
            ));
        }
        measures.push((axis, measure.value));
    }
    // The output's fingerprint is kept with the run: read here, from the output's own row, by a nested act of the
    // pack's own (never the filler's word). An output this act is not given keeps none, and is read at the grading.
    let digest = match digest_of_the_output(call, campaign_row.place, &ran.output) {
        Ok(Step::Got(digest)) => Some(digest),
        Ok(Step::Wait(waiting)) => return Ok(waiting),
        Err(_) => None,
    };
    let kept = rows::RunRow {
        output: ran.output,
        measures,
        at: call.cx.at,
        digest,
    };
    let batch = call.core.memory().put_table_row(
        call.view,
        call.kind(&kinds::RUN),
        &call.writer(),
        draft(key, kinds::RUN, campaign_row.place, &kept)?,
        &[args.run.case.clone()],
    )?;
    done(&kept, batch)
}

/// The public point scores still average matched cases. Confirmation also keeps the individual
/// pairs in memory: rounding two means first would destroy their covariance and family membership.
#[derive(Default)]
pub(super) struct Samples {
    pub sums: [u64; 2],
    pub count: u64,
    pairs: Vec<PairedScores<'static>>,
    matched: Vec<usize>,
}

impl Samples {
    fn add(&mut self, values: [PartsPerMillion; 2], task: Option<usize>, family: [u8; 16]) {
        self.sums[0] += u64::from(values[0]);
        self.sums[1] += u64::from(values[1]);
        self.count += 1;
        if let Some(task) = task {
            let [incumbent, candidate] = values.map(|v| f64::from(v) / f64::from(MILLION));
            self.matched.push(task);
            self.pairs.push(PairedScores {
                family,
                stratum: None,
                incumbent,
                candidate,
                // Replaying the kept incumbent grades exactly the same output. No extra run.
                retest: incumbent,
            });
        }
    }

    fn means(&self) -> Option<[PartsPerMillion; 2]> {
        (self.count > 0).then(|| self.sums.map(|sum| (sum / self.count) as PartsPerMillion))
    }
}

struct Evaluation {
    scored: Scored,
    samples: Vec<Samples>,
    tasks: Vec<campaign::BlindTask>,
    stopped: bool,
}

/// Read both arms of one case before counting any part of it. A held nested act can replay the
/// same prefix of kept runs in the same order, including the decision to stop.
fn score_case(
    call: &Call,
    place: Place,
    campaign: &CampaignRow,
    args: ScoreArgs,
    case: &rows::CaseRow,
    samples: &mut [Samples],
    family: [u8; 16],
    task: Option<usize>,
) -> Result<Step<()>, Refusal> {
    let arms = [campaign.incumbent, args.candidate.hash];
    let mut passed = [0; 2];
    let mut of_the_case: [BTreeMap<Id, PartsPerMillion>; 2] = [BTreeMap::new(), BTreeMap::new()];
    for (arm, version) in arms.iter().enumerate() {
        let request = RunRequest {
            campaign: args.candidate.campaign,
            thing: campaign.target.thing.clone(),
            version: *version,
            case: case.source.clone(),
        };
        // A run is made once: kept by the act that made it, and read here before the filler is asked.
        let ran = match kept_run(call, place, args.cohort, request, &args.candidate.hash)? {
            Step::Got(ran) => ran,
            Step::Wait(waiting) => return Ok(Step::Wait(waiting)),
        };
        // Only a labelled case is graded: its output's row is read, by a nested act of the pack's own.
        // The fingerprint the run was kept with is the output's as the run made it; without one the row is read.
        if let Some(label) = case.label {
            let digest = match ran.digest {
                Some(digest) => digest,
                None => match graded_output(call, place, &ran.output)? {
                    Step::Got(digest) => digest,
                    Step::Wait(waiting) => return Ok(Step::Wait(waiting)),
                },
            };
            passed[arm] = if digest == label { MILLION } else { 0 };
        }
        of_the_case[arm] = ran.measures.into_iter().collect();
    }
    let [before, after] = of_the_case;
    for (axis, sample) in campaign.axes.iter().zip(samples) {
        let pair = match axis.from {
            AxisFrom::Cases => case.label.map(|_| passed),
            AxisFrom::Run => before
                .get(&axis.axis)
                .zip(after.get(&axis.axis))
                .map(|(&a, &b)| [a, b]),
            AxisFrom::Filler => None,
        };
        if let Some(pair) = pair {
            sample.add(pair, task, family);
        }
    }
    Ok(Step::Got(()))
}

fn filler_scores(
    call: &Call,
    place: Place,
    campaign: &CampaignRow,
    args: ScoreArgs,
    goal_axis: &GoalAxis,
) -> Result<Step<Option<[PartsPerMillion; 2]>>, Refusal> {
    let id = args.candidate.campaign;
    let thing = &campaign.target.thing;
    let arms = [campaign.incumbent, args.candidate.hash];
    let Some(axis_filler) = &campaign.axis_filler else {
        return Err(Refusal::new(
            words::GOAL_AXES_INVALID,
            "an axis comes from a filler and the campaign names none",
        ));
    };
    let mut values = [None, None];
    for (arm, version) in arms.iter().enumerate() {
        let request = AxisRequest {
            axis: goal_axis.name.clone(),
            subject: AxisSubject::Version {
                thing: thing.clone(),
                version: *version,
            },
            from: campaign.opened_at,
            until: call.cx.at,
        };
        // The request is made from the campaign's row (its thing, its opening, its axis filler): bound to it.
        match call.fill::<_, AxisValue>(
            axis::PORT,
            axis::VALUE,
            axis_filler,
            place,
            &request,
            Some(&rows::campaign_key(id)),
        )? {
            Step::Got(answer) => {
                answer
                    .value
                    .map_or(Ok(()), |value| in_range(value, axis_filler))?;
                values[arm] = answer.value;
            }
            Step::Wait(waiting) => return Ok(Step::Wait(waiting)),
        }
    }
    Ok(Step::Got(
        values[0]
            .zip(values[1])
            .map(|(before, after)| [before, after]),
    ))
}

fn score(
    call: &Call,
    place: Place,
    campaign: &CampaignRow,
    args: ScoreArgs,
    purpose: CasePurpose,
) -> Result<Step<Evaluation>, Refusal> {
    let Scorer::Digest = campaign.scorer;
    let goal = campaign::goal_axes(call, args.candidate.campaign, campaign)?;
    let found = cases::cases_of(call, args.cohort)?;
    let mut samples: Vec<_> = goal.iter().map(|_| Samples::default()).collect();
    let mut families = BTreeMap::new();
    let mut tasks = Vec::new();
    let mut trailing = 0;
    let mut cases = 0;
    let mut stopped = false;
    for (index, case) in found.iter().enumerate() {
        // Intern full family ids without truncating them to the estimator's 16 bytes.
        let next = (families.len() as u128).to_be_bytes();
        let family = *families.entry(case.family).or_insert(next);
        let task = (purpose != CasePurpose::Development).then(|| {
            tasks.push(campaign::blind_task(args, campaign.incumbent, &case.source));
            index
        });
        if let Step::Wait(waiting) = score_case(
            call,
            place,
            campaign,
            args,
            case,
            &mut samples,
            family,
            task,
        )? {
            return Ok(Step::Wait(waiting));
        }
        cases += 1;
        // A confirmation always finishes the sealed sample; no optional stopping on a verdict.
        if purpose == CasePurpose::Development
            && campaign::dominated_run(&goal, &samples, found.len() - index - 1, &mut trailing)
        {
            stopped = true;
            break;
        }
    }
    let mut axes = Vec::new();
    let mut unknown = Vec::new();
    for (axis, sample) in goal.iter().zip(&samples) {
        let pair = match axis.from {
            AxisFrom::Cases | AxisFrom::Run => sample.means(),
            AxisFrom::Filler => match filler_scores(call, place, campaign, args, axis)? {
                Step::Got(pair) => pair,
                Step::Wait(waiting) => return Ok(Step::Wait(waiting)),
            },
        };
        match pair {
            Some([before, after]) => axes.push(AxisMeasured {
                name: axis.name.clone(),
                kind: axis.kind,
                before,
                after,
            }),
            None => unknown.push((axis.name.clone(), axis.kind)),
        }
    }
    Ok(Step::Got(Evaluation {
        scored: Scored {
            cases,
            families: families.len() as u32,
            axes,
            unknown,
        },
        samples,
        tasks,
        stopped,
    }))
}

/// For a fixed digest the same held-out case is graded once per arm. The seed binds the
/// bootstrap to the request (campaign, candidate and cohort), never the scores or the clock.
fn resample_seed(verdict: Id) -> u64 {
    const PURPOSE: Purpose = Purpose::new(paired_estimate::SEED_DOMAIN);
    let digest = Id::of(PURPOSE, &[&verdict.to_stored()]);
    u64::from_be_bytes(digest.as_bytes()[..8].try_into().expect("eight bytes"))
}

/// With no spread, or a pinned bar below the bootstrap minimum, use the signs of independent
/// family deltas. Preserve unanimous wins even on an explicitly small cohort. Otherwise the
/// Wilson upper bound on the non-winning share must be below half. Never waive the pinned bar.
fn supported(estimate: &PairedEstimate, min_families: u64) -> bool {
    let families = estimate.families.len() as u32;
    if u64::from(families) < min_families || families == 0 {
        return false;
    }
    match (estimate.interval, estimate.gap) {
        (Some(interval), None) => campaign::sufficient_gain(interval),
        (None, Some(EstimateGap::ZeroDeltaVariance | EstimateGap::TooFewFamilies)) => {
            let non_wins = estimate
                .families
                .iter()
                .filter(|family| family.mean_delta <= 0.0)
                .count() as u32;
            non_wins == 0 || judge_statistics::wilson_upper(non_wins, families) < 0.5
        }
        _ => false,
    }
}

/// The ladder compares the equal-family gain against the incumbent (the zero of this scale).
/// Costs are already axes of the goal; there is no additional dollar penalty or smoke test.
fn held_out_win(delta: f64) -> Result<bool, Refusal> {
    let arm = |effective_score| ArmHeldOut {
        effective_score,
        cost_usd: 0.0,
        smoke_killed: false,
    };
    let (before, after) = (arm(0.0), arm(delta));
    let verdict = campaign_verdict::held_out_decision(&before, &after, 0.0)
        .and_then(|decision| campaign_verdict::campaign_verdict(&before, &after, &decision, 0.0))
        .map_err(|_| unreadable("the held-out decision"))?;
    Ok(verdict.verdict == ExperimentVerdict::Keep)
}

/// Keep the vector's floor veto, tie, dominance and missing-axis rules. Every gain proposed for
/// adoption or trade-off also needs paired support. A filler reports one window, not case pairs.
fn paired_word(
    evaluation: &Evaluation,
    min_families: u64,
    verdict: Id,
) -> Result<VerdictWord, Refusal> {
    let word = word_of(&evaluation.scored, min_families);
    if !matches!(word, VerdictWord::Better | VerdictWord::Tradeoff) {
        return Ok(word);
    }
    let seed = resample_seed(verdict);
    // At this point all axes are known, in the pinned order of the samples.
    for (axis, sample) in evaluation.scored.axes.iter().zip(&evaluation.samples) {
        if axis.after <= axis.before || sample.pairs.is_empty() {
            continue;
        }
        campaign::audit_pairs(&evaluation.tasks, &sample.matched, &sample.pairs)?;
        let estimate =
            paired_estimate::estimate(&sample.pairs, &BTreeSet::new(), min_families as u32, seed);
        let Some(delta) = estimate.mean_delta else {
            return Ok(VerdictWord::Unknown);
        };
        if !held_out_win(delta)? || !supported(&estimate, min_families) {
            return Ok(VerdictWord::Unknown);
        }
    }
    Ok(word)
}

/// The word of a scored vector, in the old order of the ruling. An axis with no value is carried as a tie (old
/// `gate/decision/commit.rs`: "an unknown primary axis is carried as a tie, so a vector with no gain on its known
/// axes still rejects"). Then, with an unknown axis or below `min_families` families, nothing better is said: the
/// verdict is unknown.
// CHOICE[exp-unknown-axis]: stricter than the old code on purpose. The old ruling deferred on an unknown PRIMARY
// axis ("the full vector's non-regression is not established"); here ANY axis with no value defers, a floor and a
// cost too: a floor nobody measured cannot be said not to have fallen. Proved by the property below `tests.rs` and
// by the unmeasured floor of the gate's sentence 9.
pub(crate) fn word_of(scored: &Scored, min_families: u64) -> VerdictWord {
    let tied = scored.unknown.iter().map(|(name, kind)| {
        (
            name.clone(),
            AxisScore {
                kind: *kind,
                before: 0.0,
                after: 0.0,
            },
        )
    });
    let vector: GoalVector = vector_of(&scored.axes).into_iter().chain(tied).collect();
    let context = VectorContext {
        primary_unknown: !scored.unknown.is_empty() || u64::from(scored.families) < min_families,
        ..VectorContext::default()
    };
    match rule_on_vector(&vector, context) {
        Disposition::Accepted => VerdictWord::Better,
        Disposition::Rejected => VerdictWord::NotBetter,
        Disposition::NeedsTradeoffDecision => VerdictWord::Tradeoff,
        _ => VerdictWord::Unknown,
    }
}

fn receipt_word(word: VerdictWord) -> core_pack_api::base::register::Name {
    match word {
        VerdictWord::Better => words::BETTER,
        VerdictWord::NotBetter => words::NOT_BETTER,
        VerdictWord::Tradeoff => words::TRADEOFF,
        VerdictWord::Unknown => words::UNKNOWN,
    }
}

/// The cohort, when it is for the campaign's thing.
fn cohort_for(
    call: &Call,
    cohort: Id,
    campaign: &CampaignRow,
) -> Result<(Row, rows::CohortRow), Refusal> {
    let (row, stored) = cases::load(call, cohort)?;
    if stored.thing != campaign.target.thing {
        return Err(Refusal::new(
            words::COHORT_OF_ANOTHER_THING,
            "the cohort was cut for another thing than the campaign's target",
        ));
    }
    Ok((row, stored))
}

/// A measure on development cases: the candidate's axes beside the incumbent's, kept on the candidate's row.
pub(crate) fn measure(call: &Call, args: ScoreArgs) -> Result<Answer, Refusal> {
    let (row, stored_campaign) = campaign::running(call, args.candidate.campaign)?;
    let charge =
        Charge::Exploration.batch(call, args.candidate.campaign, row.place, &stored_campaign)?;
    let mut candidate = campaign::candidate(call, &args.candidate)?;
    if matches!(
        candidate.state,
        CandidateStateWord::Pruned | CandidateStateWord::Invalid
    ) {
        return Err(Refusal::new(
            words::CANDIDATE_NOT_IN_STATE,
            "a pruned or an invalid candidate is not measured; experiment.ready takes it back",
        ));
    }
    campaign::pin_stands(call, &stored_campaign)?;
    let (_, cohort) = cohort_for(call, args.cohort, &stored_campaign)?;
    if !cases::is_shown(&cohort) {
        return Err(Refusal::new(
            words::COHORT_NOT_IN_STATE,
            "a measure runs on development cases; a held-out cohort is served by experiment.expose and experiment.confirm",
        ));
    }
    let evaluation = match score(
        call,
        row.place,
        &stored_campaign,
        args,
        CasePurpose::Development,
    )? {
        Step::Got(evaluation) => evaluation,
        Step::Wait(waiting) => return Ok(waiting),
    };
    let scored = evaluation.scored;
    if evaluation.stopped {
        // Report the actual prefix. Undo restores the previous state and complete measurement;
        // a partial run must never qualify an unmeasured candidate for confirmation.
        campaign::set_mark(&mut candidate, CandidateStateWord::Pruned, MarkReason::Lost);
    } else {
        candidate.axes = rows::scored(&scored.axes);
        if candidate.state == CandidateStateWord::Made {
            candidate.state = CandidateStateWord::Measured;
        }
    }
    done(
        &Measured {
            candidate: args.candidate,
            state: candidate.state,
            cases: scored.cases,
            axes: scored.axes,
        },
        campaign::put_candidate(args.candidate.campaign, row.place, &candidate)?.and(charge),
    )
}

/// The candidate's writer neither exposes nor confirms it, nor does any bound run descending from
/// the writer. The Gate proved the actor and its run ancestry (`CoreCalls::actor_in_lineage_of`);
/// the body compares both with the stored writer its own row holds.
fn not_by_the_writer(call: &Call, candidate: &rows::CandidateRow) -> Result<(), Refusal> {
    if call.cx.actor.id == candidate.writer {
        return Err(Refusal::new(
            words::WRITER_MAY_NOT_SCORE,
            "the caller wrote this candidate: its writer neither exposes nor confirms it",
        ));
    }
    if call.core.actor_in_lineage_of(candidate.writer) {
        return Err(Refusal::new(
            words::WRITER_MAY_NOT_SCORE,
            "this run descends from the candidate's writer: neither the writer nor its descendants expose or confirm it",
        ));
    }
    Ok(())
}

/// Nor is a candidate served on cases its own writer cut: she chose them, their purpose and their labels.
pub(crate) fn cut_by_the_writer(cohort: &rows::CohortRow, candidate: &rows::CandidateRow) -> bool {
    cohort.cut_by == candidate.writer
}

/// The serving of a sealed cohort to one candidate, recorded before any case is opened. Said again, it is the same
/// serving. After the serving that reaches `experiment.cohort.retire_after` a held-out cohort takes no new one.
pub(crate) fn expose(call: &Call, args: ScoreArgs) -> Result<Answer, Refusal> {
    let (_, stored_campaign) = campaign::running(call, args.candidate.campaign)?;
    let candidate = campaign::candidate(call, &args.candidate)?;
    not_by_the_writer(call, &candidate)?;
    let (cohort_row, mut cohort) = cohort_for(call, args.cohort, &stored_campaign)?;
    let exposure = rows::exposure_id(args.candidate.campaign, &args.candidate.hash, args.cohort);
    let key = rows::exposure_key(args.cohort, args.candidate.campaign, &args.candidate.hash);
    if call.own_row(&key).is_some() {
        return done(
            &Exposed {
                exposure,
                servings: cohort.servings,
            },
            Batch::new(),
        );
    }
    if candidate.state != CandidateStateWord::Ready {
        return Err(Refusal::new(
            words::CANDIDATE_NOT_IN_STATE,
            "only a ready candidate is exposed: experiment.measure, then experiment.ready",
        ));
    }
    // No cohort is spent on a goal that moved.
    campaign::pin_stands(call, &stored_campaign)?;
    if cut_by_the_writer(&cohort, &candidate) {
        return Err(Refusal::new(
            words::WRITER_MAY_NOT_SCORE,
            "the candidate's writer cut this cohort: a candidate is not served on cases its writer chose",
        ));
    }
    // CHOICE[exp-4]: no count of held-out tries for a candidate; a served cohort retires. A cohort that reached its
    // servings takes no NEW one; it retires to development, and its cases are shown, only when the scoring it was
    // served for is settled (`confirm`): until then it stays sealed.
    if cohort.purpose == CasePurpose::Development
        || !cohort.sealed
        || cohort.retired
        || cases::served_out(call, &cohort)
    {
        return Err(Refusal::new(
            words::COHORT_NOT_IN_STATE,
            format!(
                "only a sealed held-out or reference cohort that has not had its servings is served ({} servings retire a held-out cohort)",
                keys::COHORT_RETIRE_AFTER
            ),
        ));
    }
    cohort.servings += 1;
    let row = ExposureRow {
        exposure,
        campaign: args.candidate.campaign,
        candidate: args.candidate.hash,
        cohort: args.cohort,
        by: call.cx.actor.id,
        at: call.cx.at,
        scorer: stored_campaign.scorer.clone(),
    };
    let batch = Batch::new()
        .put(draft(key, kinds::EXPOSURE, cohort_row.place, &row)?)
        .and(cases::put_cohort(
            call,
            args.cohort,
            cohort_row.place,
            &cohort,
        )?);
    done(
        &Exposed {
            exposure,
            servings: cohort.servings,
        },
        batch,
    )
}

/// The scoring on a served cohort and the verdict: one row for the candidate's hash, the incumbent's hash and the
/// goal's revision. Said again for the same candidate and cohort, it answers the verdict that stands.
pub(crate) fn confirm(call: &Call, args: ScoreArgs) -> Result<Answer, Refusal> {
    let (row, stored_campaign) = campaign::running(call, args.candidate.campaign)?;
    let candidate = campaign::candidate(call, &args.candidate)?;
    not_by_the_writer(call, &candidate)?;
    let key = rows::verdict_key(args.candidate.campaign, &args.candidate.hash, args.cohort);
    if let Some(standing) = call.own_row(&key) {
        let standing: VerdictRow = stored(&standing, "the verdict's row")?;
        return done(
            &Confirmed {
                verdict: standing.verdict,
                word: standing.word,
            },
            Batch::new(),
        );
    }
    let charge =
        Charge::Confirmation.batch(call, args.candidate.campaign, row.place, &stored_campaign)?;
    // A NEW verdict is said for the goal the campaign pinned: rechecked here, before any sealed case is read.
    campaign::pin_stands(call, &stored_campaign)?;
    // A NEW verdict is for a candidate that is still ready: one pruned or marked invalid since its exposure gets
    // none (a verdict that stands was answered above, as it is).
    if candidate.state != CandidateStateWord::Ready {
        return Err(Refusal::new(
            words::CANDIDATE_NOT_IN_STATE,
            "only a ready candidate is confirmed: this one was pruned, marked invalid or measured again since its exposure; experiment.ready takes it back",
        ));
    }
    let (cohort_row, mut cohort) = cohort_for(call, args.cohort, &stored_campaign)?;
    // A verdict is said on sealed cases. A cohort that retired while this exposure could get no verdict (its
    // candidate was pruned or marked invalid then) shows its cases now: the candidate is served on a fresh cohort.
    if cohort.retired {
        return Err(Refusal::new(
            words::COHORT_NOT_IN_STATE,
            "the cohort retired since this exposure and its cases are shown: no verdict is said on it; the candidate is served on a fresh cohort",
        ));
    }
    // No sealed case is read before the exposure's row is there: it was committed by an act before this one.
    let exposure = call
        .own_row(&rows::exposure_key(
            args.cohort,
            args.candidate.campaign,
            &args.candidate.hash,
        ))
        .ok_or_else(|| {
            Refusal::new(
                words::NO_EXPOSURE,
                "no exposure of this cohort to this candidate: experiment.expose first",
            )
        })?;
    let exposure: ExposureRow = stored(&exposure, "the exposure's row")?;
    let evaluation = match score(call, row.place, &stored_campaign, args, cohort.purpose)? {
        Step::Got(evaluation) => evaluation,
        Step::Wait(waiting) => return Ok(waiting),
    };
    let verdict = rows::verdict_id(args.candidate.campaign, &args.candidate.hash, args.cohort);
    let word = paired_word(
        &evaluation,
        confirm_min_families(call, &stored_campaign),
        verdict,
    )?;
    let scored = evaluation.scored;
    let stored_verdict = VerdictRow {
        verdict,
        candidate: args.candidate.hash,
        incumbent: stored_campaign.incumbent,
        goal_revision: stored_campaign.goal_revision,
        word,
        axes: rows::scored(&scored.axes),
        scored: scored.cases,
        families: scored.families,
        cohort: args.cohort,
        exposure: exposure.exposure,
        scorer: exposure.scorer,
        at: call.cx.at,
        voided: false,
        asked: None,
    };
    let mut batch = charge.put(draft(key, kinds::VERDICT, row.place, &stored_verdict)?);
    // This verdict settles one outstanding scoring. A held-out cohort that had its servings and has no other one
    // outstanding retires to development now: from here on its cases are shown.
    if cases::served_out(call, &cohort) && cases::outstanding(call, args.cohort)? <= 1 {
        cases::retire_now(call, &mut cohort);
        batch = batch.and(cases::put_cohort(
            call,
            args.cohort,
            cohort_row.place,
            &cohort,
        )?);
    }
    Ok(done(&Confirmed { verdict, word }, batch)?.ending_in(receipt_word(word)))
}

/// The verdict rows of a campaign under a key prefix, within reach. Bounded in code.
fn verdict_rows(call: &Call, campaign: Id, more: &[&[u8]]) -> Result<Vec<(Vec<u8>, Row)>, Refusal> {
    let mut parts = vec![rows::VERDICTS];
    parts.extend_from_slice(more);
    let found = call.own_rows(&kinds::VERDICT, &rows::prefix_under(campaign, &parts));
    if found.len() > TREE_NODES_MAX {
        return Err(Refusal::new(
            words::CEILING_REACHED,
            format!("more than {TREE_NODES_MAX} verdicts under one campaign (TREE_NODES_MAX)"),
        ));
    }
    Ok(found)
}

/// True when the campaign holds a standing verdict "better": a held-out win.
pub(crate) fn has_a_held_out_win(call: &Call, campaign: Id) -> Result<bool, Refusal> {
    for (_, row) in verdict_rows(call, campaign, &[])? {
        let verdict: VerdictRow = stored(&row, "the verdict's row")?;
        if verdict.word == VerdictWord::Better && !verdict.voided {
            return Ok(true);
        }
    }
    Ok(false)
}

/// A later act voids one verdict: the row stays, marked. A confirm on a fresh cohort writes a new one.
pub(crate) fn void(call: &Call, of: VerdictRef) -> Result<Answer, Refusal> {
    campaign::load(call, of.campaign)?;
    for (key, row) in verdict_rows(call, of.campaign, &[])? {
        let mut verdict: VerdictRow = stored(&row, "the verdict's row")?;
        if verdict.verdict != of.verdict {
            continue;
        }
        if verdict.voided {
            return Err(Refusal::new(
                words::VERDICT_ALREADY_VOID,
                "the verdict is void already",
            ));
        }
        verdict.voided = true;
        let batch = Batch::new().put(draft(
            core_pack_api::rows::store::RowKey::new(kinds::VERDICT, key),
            kinds::VERDICT,
            row.place,
            &verdict,
        )?);
        return done(
            &Confirmed {
                verdict: verdict.verdict,
                word: verdict.word,
            },
            batch,
        );
    }
    Err(Refusal::new(
        words::NO_SUCH_VERDICT,
        "the campaign holds no verdict of that id",
    ))
}

fn shown(
    call: &Call,
    id: Id,
    campaign: &CampaignRow,
    verdict: VerdictRow,
) -> Result<VerdictShown, Refusal> {
    // The cases the verdict names are those still there: a case whose source was erased is one fewer.
    let cases = cases::cases_of(call, verdict.cohort)?.len() as u32;
    let axes = rows::named(&campaign::goal_axes(call, id, campaign)?, &verdict.axes);
    Ok(VerdictShown {
        verdict: verdict.verdict,
        campaign: id,
        target: campaign.target.clone(),
        candidate: verdict.candidate,
        incumbent: verdict.incumbent,
        goal: campaign.goal.clone(),
        goal_revision: verdict.goal_revision,
        word: verdict.word,
        axes,
        cases,
        families: verdict.families,
        cohort: verdict.cohort,
        exposure: verdict.exposure,
        scorer: verdict.scorer,
        at: verdict.at,
        voided: verdict.voided,
        scored: verdict.scored,
        asked: verdict.asked,
    })
}

/// What a target's admit reads: the verdicts of one candidate hash, or the one at a key a hearer was told. Only a
/// reader of the campaign (of its goal and its thing) is shown them.
pub(crate) fn verdicts(call: &Call, ask: VerdictAsk) -> Result<Verdicts, Refusal> {
    match ask {
        VerdictAsk::OfCandidate(of) => {
            let (_, campaign) = campaign::load(call, of.campaign)?;
            let mut verdicts = Vec::new();
            for (_, row) in verdict_rows(call, of.campaign, &[&of.hash])? {
                verdicts.push(shown(
                    call,
                    of.campaign,
                    &campaign,
                    stored(&row, "the verdict's row")?,
                )?);
            }
            verdicts.sort_by_key(|verdict: &VerdictShown| (verdict.at, verdict.cohort));
            Ok(Verdicts { verdicts })
        }
        VerdictAsk::AtRow(key) => {
            let none = || {
                Refusal::new(
                    words::NO_SUCH_VERDICT,
                    "no verdict at that key is shown at this place",
                )
            };
            let id = (key.table == kinds::VERDICT)
                .then(|| rows::campaign_of(&key))
                .flatten()
                .ok_or_else(none)?;
            let (_, campaign) = campaign::load(call, id).map_err(|_| none())?;
            let row = call.own_row(&key).ok_or_else(none)?;
            Ok(Verdicts {
                verdicts: vec![shown(
                    call,
                    id,
                    &campaign,
                    stored(&row, "the verdict's row")?,
                )?],
            })
        }
    }
}

fn fraction(ppm: PartsPerMillion) -> f32 {
    ppm as f32 / MILLION as f32
}

fn vector_of(axes: &[AxisMeasured]) -> GoalVector {
    axes.iter()
        .map(|axis| {
            (
                axis.name.clone(),
                AxisScore {
                    kind: axis.kind,
                    before: fraction(axis.before),
                    after: fraction(axis.after),
                },
            )
        })
        .collect()
}

/// The word an axis goes by in the ported rules when only its row is at hand: the fingerprint of its name.
fn axis_word(axis: Id) -> String {
    core_pack_api::base::hex::encode(axis.as_bytes())
}

/// A stored vector for the ported rules, each axis by [`axis_word`]: the question of a trade-off is asked and
/// answered without a name.
fn vector_of_rows(axes: &[rows::AxisScored]) -> GoalVector {
    axes.iter()
        .map(|axis| {
            (
                axis_word(axis.axis),
                AxisScore {
                    kind: axis.kind,
                    before: fraction(axis.before),
                    after: fraction(axis.after),
                },
            )
        })
        .collect()
}

/// The standing verdict "trade-off" of that id.
fn standing_tradeoff(call: &Call, of: &VerdictRef) -> Result<VerdictRow, Refusal> {
    let found = verdict_rows(call, of.campaign, &[])?
        .into_iter()
        .map(|(_, row)| stored::<VerdictRow>(&row, "the verdict's row"))
        .find(|verdict| {
            verdict
                .as_ref()
                .map_or(true, |verdict| verdict.verdict == of.verdict)
        });
    let verdict = found.ok_or_else(|| {
        Refusal::new(
            words::NO_SUCH_VERDICT,
            "the campaign holds no verdict of that id",
        )
    })??;
    if verdict.word != VerdictWord::Tradeoff || verdict.voided {
        return Err(Refusal::new(
            words::PICK_NOT_OF_A_TRADEOFF,
            "a pick is of a standing verdict `trade-off`",
        ));
    }
    Ok(verdict)
}

/// The picks of a goal within reach, the oldest first. Bounded in code.
fn picks_of(
    call: &Call,
    campaign: &CampaignRow,
    verdict: Option<Id>,
) -> Result<Vec<PickRow>, Refusal> {
    let of_the_verdict = verdict.map(|verdict| verdict.to_stored());
    let mut parts = vec![rows::PICKS];
    parts.extend(of_the_verdict.as_ref().map(|stored| stored.as_slice()));
    let found = call.own_rows(
        &kinds::PICK,
        &rows::prefix_under(rows::row_named(&campaign.goal), &parts),
    );
    if found.len() > TREE_NODES_MAX {
        return Err(Refusal::new(
            words::CEILING_REACHED,
            format!("more than {TREE_NODES_MAX} picks under one goal (TREE_NODES_MAX)"),
        ));
    }
    let mut picks = found
        .iter()
        .map(|(_, row)| stored(row, "a pick's row"))
        .collect::<Result<Vec<PickRow>, _>>()?;
    picks.sort_by_key(|pick| (pick.at, pick.pick));
    Ok(picks)
}

/// The standing verdicts "trade-off" of a campaign that have no pick, each with its row's key and whether an ask
/// of it is already recorded: one not asked goes to the ladder, one asked has its settlement read (a read of the
/// pack `tasks`, no new ask), so a settled trade-off becomes a pick without a caller's hand.
pub(crate) fn unsettled_tradeoffs(
    call: &Call,
    id: Id,
    campaign: &CampaignRow,
) -> Result<Vec<(VerdictRef, core_pack_api::rows::store::RowKey, bool)>, Refusal> {
    let mut unsettled = Vec::new();
    for (key, row) in verdict_rows(call, id, &[])? {
        let verdict: VerdictRow = stored(&row, "the verdict's row")?;
        if verdict.word == VerdictWord::Tradeoff
            && !verdict.voided
            && picks_of(call, campaign, Some(verdict.verdict))?.is_empty()
        {
            unsettled.push((
                VerdictRef {
                    campaign: id,
                    verdict: verdict.verdict,
                },
                core_pack_api::rows::store::RowKey::new(kinds::VERDICT, key),
                verdict.asked.is_some(),
            ));
        }
    }
    Ok(unsettled)
}

/// The pick's row, written from the goal: read by the goal's readers, gone with the goal. `who` is the one who
/// settled it: the person whose word settled the ask, or the act of the pack that applied a rule.
fn put_pick(
    call: &Call,
    place: Place,
    campaign: &CampaignRow,
    verdict: &VerdictRow,
    choice: VersionHash,
    by: PickedBy,
    who: Id,
) -> Result<(Id, Batch), Refusal> {
    // The question, by the axes' fingerprints: the axes the ported rule says gained and lost.
    let (gains, losses) = gains_and_losses(&vector_of_rows(&verdict.axes));
    let among = |words: &BTreeSet<String>| {
        verdict
            .axes
            .iter()
            .map(|axis| axis.axis)
            .filter(|axis| words.contains(&axis_word(*axis)))
            .collect::<Vec<Id>>()
    };
    let pick = rows::pick_id(verdict.verdict, call.cx.act);
    let row = PickRow {
        pick,
        verdict: verdict.verdict,
        choice,
        by,
        who,
        at: call.cx.at,
        gains: among(&gains),
        losses: among(&losses),
        approved: choice == verdict.candidate,
    };
    let drafted = draft(
        rows::pick_key(&campaign.goal, verdict.verdict, pick),
        kinds::PICK,
        place,
        &row,
    )?;
    let batch = call.core.memory().put_table_row(
        call.view,
        call.kind(&kinds::PICK),
        &call.writer(),
        drafted,
        &[campaign.goal.clone()],
    )?;
    Ok((pick, batch))
}

/// One read verb of the pack `tasks`, as a nested act. The pack's own act names the campaign's place.
fn read_of_tasks<Q: serde::Serialize, T: serde::de::DeserializeOwned>(
    call: &Call,
    verb: &core_pack_api::base::register::Name,
    place: Place,
    request: &Q,
) -> Result<T, Refusal> {
    let input = core_pack_api::ActInput {
        place: call.is_own().then_some(place),
        args: super::encode(request),
        ..core_pack_api::ActInput::default()
    }
    .encode();
    let unreadable = || {
        Refusal::new(
            words::FILLER_ANSWER_UNREADABLE,
            format!("the answer of {verb} is not at hand or does not read as its published form"),
        )
    };
    match call.core.call_verb(verb, &input) {
        core_pack_api::InnerCall::Done(output) => {
            postcard::from_bytes(&output).map_err(|_| unreadable())
        }
        core_pack_api::InnerCall::Refused(refusal) => Err(refusal),
        _ => Err(unreadable()),
    }
}

/// How the ask of a verdict stands, as the pack that holds it says.
enum AskStands {
    /// Nobody settled it yet.
    Open,
    /// One of those asked settled it: the hash picked, and who spoke the word that settled it.
    Picked { choice: VersionHash, by: Id },
    /// It ended with no pick (its cutoff, a withdrawal, words that picked nobody).
    Ended,
}

/// The settlement of the verdict's ask, read through `tasks.get`: the branch and who settled it are taken from
/// the ask's own row of its settlement and its counted word, never from a caller of this pack (old
/// `gate/tradeoff/ladder.rs`, `settle_ask_in_txn`: a reply binds the pending ask, and the one who replies is one
/// the ask reached; here the pack `tasks` counts only the words of those asked).
fn settlement_of(
    call: &Call,
    place: Place,
    ask: Id,
    verdict: &VerdictRow,
) -> Result<AskStands, Refusal> {
    use crate::tasks_forms::{
        GET, OPTION_CANDIDATE, OPTION_INCUMBENT, Settled, TaskRef, TaskSeen, TaskState,
    };
    let seen: TaskSeen = read_of_tasks(call, &GET, place, &TaskRef { task: ask })?;
    let Some(asked) = seen.ask else {
        return Ok(AskStands::Ended);
    };
    Ok(match asked.settlement {
        None if seen.state == TaskState::Asked => AskStands::Open,
        Some(Settled::Decided { option }) => {
            let choice = if option == OPTION_CANDIDATE {
                Some(verdict.candidate)
            } else if option == OPTION_INCUMBENT {
                Some(verdict.incumbent)
            } else {
                None
            };
            let by = asked
                .words
                .iter()
                .find(|word| word.counted && word.option == option)
                .map(|word| word.by);
            match choice.zip(by) {
                Some((choice, by)) => AskStands::Picked { choice, by },
                None => AskStands::Ended,
            }
        }
        _ => AskStands::Ended,
    })
}

/// `experiment.pick.record`: the pick of a verdict "trade-off" is the settlement of its ask. The call names the
/// choice it expects and is refused when no settled ask stands behind it, or when the settlement says otherwise:
/// no caller names a choice or a kind of settler of their own. It changes no goal and admits nothing; the pick of
/// a person asked becomes a preference of the goal (old `settle_ask_in_txn`: learned for the exact question).
pub(crate) fn pick(call: &Call, args: PickArgs) -> Result<Answer, Refusal> {
    let (campaign_row, campaign) = campaign::load(call, args.verdict.campaign)?;
    let verdict = standing_tradeoff(call, &args.verdict)?;
    // The candidate's writer does not settle its trade-off, as she does not score it.
    not_by_the_writer(
        call,
        &campaign::candidate(
            call,
            &crate::forms::CandidateRef {
                campaign: args.verdict.campaign,
                hash: verdict.candidate,
            },
        )?,
    )?;
    let not_settled = |why: &str| Refusal::new(words::PICK_NOT_SETTLED, why.to_string());
    campaign::pin_stands(call, &campaign)?;
    let ask = verdict.asked.ok_or_else(|| not_settled("no ask of this verdict stands: experiment.tradeoff asks, and the answer of one asked is the pick"))?;
    let AskStands::Picked { choice, by } = settlement_of(call, campaign_row.place, ask, &verdict)?
    else {
        return Err(not_settled("the verdict's ask is not settled with a pick"));
    };
    if args.choice != choice || args.by != PickedBy::Person {
        return Err(not_settled(
            "the verdict's ask was settled otherwise: a pick is taken from the settlement, by the person who settled it",
        ));
    }
    if let Some(standing) = picks_of(call, &campaign, Some(verdict.verdict))?.first() {
        return done(
            &Picked {
                pick: standing.pick,
            },
            Batch::new(),
        );
    }
    let (pick, batch) = put_pick(
        call,
        campaign_row.place,
        &campaign,
        &verdict,
        choice,
        PickedBy::Person,
        by,
    )?;
    done(&Picked { pick }, batch)
}

/// A trade-off, step by step (old `gate/tradeoff/ladder.rs`, through `tradeoff_steps::plan_tradeoff`): a pick that
/// stands on the verdict is answered; the ask the verdict's row names, once one asked has settled it, IS the pick,
/// and is recorded from its settlement; else a preference of the goal that matches the exact axes gained and lost decides, and its
/// pick is recorded; else the Owners are asked, once. The typed judgment, the ladder's middle step, waits for the
/// core's typed decision (the brief's need G9): no band and no judgment are handed to the plan.
pub(crate) fn tradeoff(call: &Call, of: VerdictRef) -> Result<Answer, Refusal> {
    let (campaign_row, campaign) = campaign::load(call, of.campaign)?;
    let verdict = standing_tradeoff(call, &of)?;
    if let Some(standing) = picks_of(call, &campaign, Some(verdict.verdict))?.first() {
        return done(
            &TradeoffSettled::Picked {
                pick: standing.pick,
                choice: standing.choice,
                by: standing.by,
            },
            Batch::new(),
        );
    }
    // A pick is recorded, and an ask made, only for the goal the campaign pinned.
    campaign::pin_stands(call, &campaign)?;
    if let Some(ask) = verdict.asked {
        return answer_of_the_ask(
            call,
            campaign_row.place,
            of.campaign,
            &campaign,
            verdict,
            ask,
        );
    }
    // Only the pick of a person asked is learned: a rule's own pick and a judgment's are not carried as preferences.
    let choice_of = |pick: &PickRow| {
        if pick.approved {
            TradeoffChoice::Approve
        } else {
            TradeoffChoice::Reject
        }
    };
    let learned: Vec<TradeoffRule> = picks_of(call, &campaign, None)?
        .iter()
        .filter(|pick| pick.by == PickedBy::Person)
        .map(|pick| TradeoffRule {
            gains: pick.gains.iter().map(|axis| axis_word(*axis)).collect(),
            losses: pick.losses.iter().map(|axis| axis_word(*axis)).collect(),
            choice: choice_of(pick),
        })
        .collect();
    let inputs = TradeoffInputs {
        authored: &[],
        project: &[],
        learned: &learned,
        band: None,
        judgment: None,
    };
    match plan_tradeoff(&vector_of_rows(&verdict.axes), inputs) {
        Ok(TradeoffPlan::Decided { choice, .. }) => {
            let picked = if choice == TradeoffChoice::Approve {
                verdict.candidate
            } else {
                verdict.incumbent
            };
            let (pick, batch) = put_pick(
                call,
                campaign_row.place,
                &campaign,
                &verdict,
                picked,
                PickedBy::Rule,
                call.cx.actor.id,
            )?;
            done(
                &TradeoffSettled::Picked {
                    pick,
                    choice: picked,
                    by: PickedBy::Rule,
                },
                batch,
            )
        }
        Ok(TradeoffPlan::Ask) => ask_the_owners(call, campaign_row.place, &of, &campaign, verdict),
        Ok(TradeoffPlan::NotATradeoff) | Err(_) => Err(Refusal::new(
            words::PICK_NOT_OF_A_TRADEOFF,
            "the verdict's axes put no trade-off: a gain on one axis against a loss on another, no floor lost",
        )),
    }
}

/// How the verdict's ask stands, answered as the trade-off's state: open, it is the ask; settled by one asked,
/// its settlement IS the pick, recorded here; ended otherwise, a pick is still needed. An ask the verdict's row does
/// not name yet (`tasks.ask` answered the one that stood under the pack's key) is recorded on the row in the same
/// batch.
fn answer_of_the_ask(
    call: &Call,
    place: Place,
    id: Id,
    campaign: &CampaignRow,
    mut verdict: VerdictRow,
    ask: Id,
) -> Result<Answer, Refusal> {
    let mut batch = Batch::new();
    if verdict.asked != Some(ask) {
        verdict.asked = Some(ask);
        batch = batch.put(draft(
            rows::verdict_key(id, &verdict.candidate, verdict.cohort),
            kinds::VERDICT,
            place,
            &verdict,
        )?);
    }
    match settlement_of(call, place, ask, &verdict)? {
        AskStands::Open => done(&TradeoffSettled::Asked { ask }, batch),
        AskStands::Ended => done(&TradeoffSettled::NeedsAPick, batch),
        AskStands::Picked { choice, by } => {
            let (pick, picked) = put_pick(
                call,
                place,
                campaign,
                &verdict,
                choice,
                PickedBy::Person,
                by,
            )?;
            done(
                &TradeoffSettled::Picked {
                    pick,
                    choice,
                    by: PickedBy::Person,
                },
                batch.and(picked),
            )
        }
    }
}

/// The ask of a trade-off (the ladder's last step): ONE `tasks.ask` for a verdict, to the vault's Owners less the
/// candidate's writer, at the campaign's place, under a key made from the campaign's id and the verdict's id
/// (`tasks_forms::tradeoff_ask_key`). The pack `tasks` makes one ask for that key: said again (the ask's commit
/// landed and this act's was lost; the pass ran twice), it answers the ask that stands, with its settlement,
/// whoever the Owners are today, and that ask's id is recorded on the verdict's row. No ask is looked up by its
/// question and none is adopted: an ask another caller opened with the same words is another ask. (The key holds
/// for one asker: `tasks` makes the id from the key, the place, the asker and the calling pack.) The question
/// names the verdict by its id, no candidate and no word of a case: its reader opens the verdict under their own
/// Grant, and the answer of one asked is the pick.
fn ask_the_owners(
    call: &Call,
    place: Place,
    of: &VerdictRef,
    campaign: &CampaignRow,
    mut verdict: VerdictRow,
) -> Result<Answer, Refusal> {
    use crate::tasks_forms::{ASK, AskArgs, KeyedAskArgs, KeyedAsked};
    let candidate_key = rows::candidate_key(of.campaign, &verdict.candidate);
    let writer = campaign::candidate(
        call,
        &crate::forms::CandidateRef {
            campaign: of.campaign,
            hash: verdict.candidate,
        },
    )?
    .writer;
    let who: Vec<Id> = call
        .core
        .owners()?
        .into_iter()
        .filter(|owner| *owner != writer)
        .collect();
    if who.is_empty() {
        return done(&TradeoffSettled::NeedsAPick, Batch::new());
    }
    let keyed = KeyedAskArgs {
        ask: AskArgs {
            task: None,
            spec: crate::tasks_forms::tradeoff_ask(verdict.verdict, who),
        },
        caller_key: Some(crate::tasks_forms::tradeoff_ask_key(
            of.campaign,
            verdict.verdict,
        )),
    };
    let key = rows::verdict_key(of.campaign, &verdict.candidate, verdict.cohort);
    // The call may be held: it names the rows its request is made from (the verdict, and the candidate whose
    // writer is left out of those asked), so a yes covers this ask of this verdict and no other.
    let input = core_pack_api::ActInput {
        place: call.is_own().then_some(place),
        args: super::encode(&keyed),
        binds: vec![key.clone(), candidate_key],
        ..core_pack_api::ActInput::default()
    }
    .encode();
    match call.core.call_verb(&ASK, &input) {
        core_pack_api::InnerCall::Done(output) => {
            let made: KeyedAsked = postcard::from_bytes(&output).map_err(|_| {
                Refusal::new(
                    words::FILLER_ANSWER_UNREADABLE,
                    "the answer of tasks.ask does not read as its published form",
                )
            })?;
            // An ask that stood already may be settled: its settlement is read by its id, and is the pick.
            if made.already_stood {
                return answer_of_the_ask(
                    call,
                    place,
                    of.campaign,
                    campaign,
                    verdict,
                    made.asked.ask,
                );
            }
            verdict.asked = Some(made.asked.ask);
            done(
                &TradeoffSettled::Asked {
                    ask: made.asked.ask,
                },
                Batch::new().put(draft(key, kinds::VERDICT, place, &verdict)?),
            )
        }
        core_pack_api::InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
        // The ask was made by an earlier run of this act and its handle is not at hand here. Nothing is recorded:
        // the next act asks under the same key, is answered the ask that stands, and records it.
        core_pack_api::InnerCall::DoneNotAtHand(_) => {
            done(&TradeoffSettled::NeedsAPick, Batch::new())
        }
        core_pack_api::InnerCall::Refused(refusal) => Err(refusal),
    }
}

/// The confirmation bar in force for a campaign: the pinned number recorded when it opened,
/// falling back to the live Setting for a pre-existing row written before this field existed.
pub(crate) fn resolve_confirm_min_families(pinned: Option<i64>, live: impl FnOnce() -> u64) -> u64 {
    pinned.map_or_else(live, |n| u64::try_from(n).unwrap_or(0))
}

fn confirm_min_families(call: &Call, campaign: &CampaignRow) -> u64 {
    resolve_confirm_min_families(campaign.confirm_min_families, || {
        call.int(&keys::CONFIRM_MIN_FAMILIES)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_confirm_min_families_uses_pinned_value_and_falls_back_to_live_when_none() {
        assert_eq!(resolve_confirm_min_families(Some(10), || 2), 10);
        assert_eq!(resolve_confirm_min_families(Some(0), || 10), 0);
        assert_eq!(resolve_confirm_min_families(Some(-5), || 10), 0);
        assert_eq!(resolve_confirm_min_families(None, || 4), 4);

        let scored = Scored {
            cases: 2,
            families: 2,
            axes: vec![AxisMeasured {
                name: "quality".into(),
                kind: AxisKind::Primary,
                before: 0,
                after: MILLION,
            }],
            unknown: Vec::new(),
        };
        assert_eq!(
            word_of(&scored, resolve_confirm_min_families(Some(10), || 2)),
            VerdictWord::Unknown
        );
        assert_eq!(
            word_of(&scored, resolve_confirm_min_families(None, || 2)),
            VerdictWord::Better
        );
    }
}
