//! The forms of the four packs an agent's skills are kept, trained, tried and judged by: `skills`, `train`,
//! `experiment` and `judge`. Each walk binds every form the pack's declaration names, once, to the pack's own public
//! type: the door reads a call's arguments from JSON into that type's postcard bytes, and shows its answer as JSON.
//! `coach` walks nothing: it is linked by its declaration alone, which holds its recipe as data.

use core_pack_api::rows::store::RowKey;
use core_pack_api::{FormWalker, HeardChanges};

/// The forms of `skills`: its verbs', those of the two ports it fills (the board's section and `experiment.target`),
/// and those of the port `skills.rank` it offers.
pub(super) fn skills<W: FormWalker>(w: &mut W) {
    use pack_skills::board_section::{SectionAnswer, SectionRequest};
    use pack_skills::forms::*;

    w.form::<GetArgs>(names::GET_ARGS);
    w.form::<Got>(names::GOT);
    w.form::<ListArgs>(names::LIST_ARGS);
    w.form::<Vec<SkillSeen>>(names::SEEN_LIST);
    w.form::<FindArgs>(names::FIND_ARGS);
    w.form::<Vec<SkillFound>>(names::FOUND_LIST);
    w.form::<LoadsArgs>(names::LOADS_ARGS);
    w.form::<Vec<LoadSeen>>(names::LOAD_LIST);
    w.form::<CallArgs>(names::CALL_ARGS);
    w.form::<Resolved>(names::RESOLVED);
    w.form::<LoadArgs>(names::LOAD_ARGS);
    w.form::<Loaded>(names::LOADED);
    w.form::<SaveArgs>(names::SAVE_ARGS);
    w.form::<FromTalkArgs>(names::FROM_TALK_ARGS);
    w.form::<FromTalkSaved>(names::FROM_TALK_SAVED);
    w.form::<RecordOutputArgs>(names::RECORD_OUTPUT_ARGS);
    w.form::<OutputRecorded>(names::OUTPUT_RECORDED);
    w.form::<ForkArgs>(names::FORK_ARGS);
    w.form::<Saved>(names::SAVED);
    w.form::<VersionArgs>(names::VERSION_ARGS);
    w.form::<Moved>(names::MOVED);
    w.form::<SectionRequest>(names::SECTION_REQUEST);
    w.form::<SectionAnswer>(names::SECTION_ANSWER);
    w.form::<RankRequest>(names::RANK_REQUEST);
    w.form::<RankAnswer>(names::RANK_ANSWER);
    target_port(w);
}

/// The forms of `train`: its verbs' and those of the three ports it offers, `train.compute`, `train.evaluator` and
/// `train.cards`.
pub(super) fn train<W: FormWalker>(w: &mut W) {
    use pack_model_training::forms::*;

    w.form::<()>(names::NOTHING);
    w.form::<RunRef>(names::RUN_REF);
    w.form::<RunOutcome>(names::RUN_OUTCOME);
    // `train.read` answers the run, then the build steps its start pinned when it pinned some.
    w.form::<RunRead>(names::RUN_SEEN);
    w.form::<Runs>(names::RUNS);
    w.form::<InputsAsk>(names::INPUTS_ASK);
    w.form::<InputsSeen>(names::INPUTS_SEEN);
    w.form::<ResultAsk>(names::RESULT_ASK);
    w.form::<ResultSeen>(names::RESULT_SEEN);
    w.form::<PrepareChosen>(names::PREPARE_ARGS);
    w.form::<Prepared>(names::PREPARED);
    // A start is by a skill's version or by a recipe's name: the door reads either under the one form.
    w.form::<StartInput<StartArgs>>(names::START_ARGS);
    w.form::<StartInput<StartOutsideArgs>>(names::START_OUTSIDE_ARGS);
    w.form::<BindArgs>(names::BIND_ARGS);
    w.form::<SeatOutcome>(names::SEAT_OUTCOME);
    w.form::<PinSeatArgs>(names::PIN_SEAT_ARGS);
    w.form::<HeardChanges>(names::HEARD);
    w.form::<TestArgs>(names::TEST_ARGS);
    w.form::<PinTestArgs>(names::PIN_TEST_ARGS);
    w.form::<Pinning>(names::PIN_DISPATCH_ARGS);
    w.form::<BaseFileIn>(names::BASE_FILE_IN);
    w.form::<FilePin>(names::FILE_PIN);
    w.form::<BaseManifest>(names::BASE_MANIFEST);
    w.form::<CheckpointPin>(names::CHECKPOINT_PIN);
    w.form::<ComputeAsk>(names::COMPUTE_ASK);
    w.form::<ComputeKey>(names::COMPUTE_KEY);
    w.form::<ComputeState>(names::COMPUTE_STATE);
    w.form::<ComputeFetch>(names::COMPUTE_FETCH);
    // A stretch of a returned file, as it is.
    w.bytes(names::COMPUTE_BYTES);
    w.form::<EvaluatorAsk>(names::EVALUATOR_ASK);
    w.form::<EvaluatorHeard>(names::EVALUATOR_HEARD);
    // How a run is judged: its evaluation, its records and the verdict over two versions' runs, and the port
    // `train.cards` a run's take asks of the machine.
    w.form::<EvaluateArgs>(names::EVALUATE_ARGS);
    w.form::<EvaluationOutcome>(names::EVALUATION_OUTCOME);
    w.form::<RunJudged>(names::RUN_JUDGED);
    w.form::<JudgeArgs>(names::JUDGE_ARGS);
    w.form::<JudgeSeen>(names::JUDGE_SEEN);
    w.form::<CardsAsk>(names::CARDS_ASK);
    w.form::<CardsSeen>(names::CARDS_SEEN);
}

/// The forms of `experiment`: its verbs' and those of the two ports it offers.
pub(super) fn experiment<W: FormWalker>(w: &mut W) {
    campaigns(w);
    verdicts(w);
    experiment_ports(w);
}

/// A campaign, its candidates, and the job that carries it on.
fn campaigns<W: FormWalker>(w: &mut W) {
    use pack_experiment_loop::forms::*;

    w.form::<OpenArgs>(names::OPEN_ARGS);
    w.form::<CampaignRef>(names::CAMPAIGN_REF);
    w.form::<CampaignState>(names::CAMPAIGN_STATE);
    w.form::<BudgetSetArgs>(names::BUDGET_SET_ARGS);
    w.form::<BudgetState>(names::BUDGET_STATE);
    w.form::<BudgetShown>(names::BUDGET_SHOWN);
    w.form::<ArchiveConfigureArgs>(names::ARCHIVE_CONFIGURE_ARGS);
    w.form::<ArchiveConfigured>(names::ARCHIVE_CONFIGURE_DONE);
    w.form::<ArchiveRecordArgs>(names::ARCHIVE_RECORD_ARGS);
    w.form::<ArchiveRecorded>(names::ARCHIVE_RECORDED);
    w.form::<ArchiveView>(names::ARCHIVE_VIEW);
    w.form::<ForkArgs>(names::FORK_ARGS);
    w.form::<WeaveArgs>(names::WEAVE_ARGS);
    w.form::<CandidateRef>(names::CANDIDATE_REF);
    w.form::<CandidateState>(names::CANDIDATE_STATE);
    w.form::<CandidateMark>(names::CANDIDATE_MARK);
    w.form::<Selection>(names::SELECTION);
    w.form::<AdvanceArgs>(names::ADVANCE_ARGS);
    w.form::<Advanced>(names::ADVANCED);
    w.form::<HeardChanges>(names::HEARD);
}

/// The cases a candidate is scored on, the verdict on it, and the pick on a trade-off.
fn verdicts<W: FormWalker>(w: &mut W) {
    use pack_experiment_loop::forms::*;

    w.form::<AuthorArgs>(names::AUTHOR_ARGS);
    w.form::<CohortRef>(names::COHORT_REF);
    w.form::<CohortState>(names::COHORT_STATE);
    w.form::<CohortShown>(names::COHORT_SHOWN);
    w.form::<CutAuditShown>(names::CUT_AUDIT_SHOWN);
    w.form::<ScoreArgs>(names::SCORE_ARGS);
    w.form::<Measured>(names::MEASURED);
    w.form::<Exposed>(names::EXPOSED);
    w.form::<Confirmed>(names::CONFIRMED);
    w.form::<VerdictRef>(names::VERDICT_REF);
    w.form::<VerdictAsk>(names::VERDICT_ASK);
    w.form::<Verdicts>(names::VERDICTS);
    w.form::<PickArgs>(names::PICK_ARGS);
    w.form::<Picked>(names::PICKED);
    w.form::<TradeoffSettled>(names::TRADEOFF_SETTLED);
    w.form::<RowKey>(names::OUTPUT_REF);
    w.form::<VersionHash>(names::OUTPUT_DIGEST);
    // `experiment.run.keep` answers no caller but the pack's own body, and the pack publishes no type for its two
    // forms: they are bytes here.
    w.bytes(names::RUN_KEEP_ARGS);
    w.bytes(names::RUN_KEPT);
}

/// The ports `experiment.target` and `experiment.axis`, which other packs fill.
fn experiment_ports<W: FormWalker>(w: &mut W) {
    use pack_experiment_loop::forms::*;

    target_port(w);
    w.form::<AxisRequest>(names::AXIS_REQUEST);
    w.form::<AxisValue>(names::AXIS_VALUE);
}

/// The port `experiment.target`: `experiment` offers it and `skills` fills it, under the same names.
fn target_port<W: FormWalker>(w: &mut W) {
    use pack_experiment_loop::forms::*;

    w.form::<MakeRequest>(names::MAKE_REQUEST);
    w.form::<Made>(names::MADE);
    w.form::<RunRequest>(names::RUN_REQUEST);
    w.form::<Ran>(names::RAN);
    w.form::<CompareRequest>(names::COMPARE_REQUEST);
    w.form::<CompareBytes>(names::COMPARE_BYTES);
}

/// The forms of `judge`'s three verbs.
pub(super) fn judge<W: FormWalker>(w: &mut W) {
    use pack_typed_judgments::forms::*;

    w.form::<()>(names::NOTHING);
    w.form::<RungsSeated>(names::RUNGS_SEATED);
    w.form::<FitAsked>(names::FIT_ASKED);
    w.form::<FitsShown>(names::FITS_SHOWN);
    w.form::<FitsRun>(names::FITS_RUN);
}
