//! The **experiment** pack (`experiment-loop`): the one improver of the engine. It tries a candidate of any target
//! against the measures of a goal and writes a verdict for one candidate hash, one incumbent hash and one revision
//! of the goal. It admits nothing: the pack that owns the thing admits it, and a candidate that loses is kept.
//!
//! A host adds the pack with [`declaration`] and [`body`]. Every name the pack declares is a constant of this file;
//! the forms of its verbs and of its two ports are in [`forms`]. The pure rules ported from the old code are the
//! modules listed in `PORTED.md` beside `Cargo.toml`.

mod body;
mod declaration;
pub mod forms;

pub mod audit_rate;
pub mod blind_pairs;
pub mod campaign_dominance;
pub mod campaign_taste;
pub mod campaign_verdict;
pub mod case_cut_audit;
pub mod goal_vector;
pub mod honesty_audit;
pub mod judge_statistics;
pub mod lineage_walks;
pub mod live_give_up;
pub mod online_axis;
pub mod output_archive;
pub mod paired_estimate;
pub mod parent_selection;
pub mod speech_scoring;
pub mod sufficiency_card;
pub mod tasks_forms;
pub mod tradeoff_steps;
pub mod writer_brief;

#[cfg(test)]
mod tests;

pub use body::ExperimentBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("experiment");

/// Its kinds of row. All but one sit in a plain table of their own of the same name and hold ids, hashes, counts,
/// states and moments: no word of a case, of a candidate or of an output. The one kind that holds words a caller
/// wrote, [`GOAL_AXES`], is a record of Memory's.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One campaign: the target, the goal's pinned revision and axes, the incumbent's hash, its state.
    pub const CAMPAIGN: Name = Name::new("experiment.campaign");
    /// One candidate of a campaign: its hash, its one or two parents, what was measured, its state.
    pub const CANDIDATE: Name = Name::new("experiment.candidate");
    /// A cohort of cases for one thing: its purpose, the date cut, sealed or not, retired or not, its servings.
    pub const CASES: Name = Name::new("experiment.cases");
    /// One case of a cohort, keyed under the cohort: its source row, its family, its label's digest.
    pub const CASE: Name = Name::new("experiment.case");
    /// One pair a cut's near-copy audit flagged for review: a case of the cut and a case of another purpose, with
    /// the counts of their score. It names both sources and goes with either.
    pub const FLAG: Name = Name::new("experiment.flag");
    /// The one purpose of a family of sources for one thing, and the cohort it was cut into.
    pub const FAMILY: Name = Name::new("experiment.family");
    /// The family a source belongs to for one thing: a source has one family, whatever a later cut calls it.
    pub const SOURCE: Name = Name::new("experiment.source");
    /// The names of a goal's axes as one campaign pins them: a record of Memory's, written from the campaign. The
    /// one kind of the pack that holds words a caller wrote.
    pub const GOAL_AXES: Name = Name::new("experiment.goal_axes");
    /// Where that record stands, keyed under its campaign: an id.
    pub const GOAL_AXES_AT: Name = Name::new("experiment.goal_axes_at");
    /// One serving of a sealed cohort to a scoring act, written before any case is opened.
    pub const EXPOSURE: Name = Name::new("experiment.exposure");
    /// One run the target's filler made of one version on one case of a cohort, kept so that it is asked once.
    pub const RUN: Name = Name::new("experiment.run");
    /// One verdict: a candidate hash against an incumbent hash on one revision of the goal.
    pub const VERDICT: Name = Name::new("experiment.verdict");
    /// A step of the job that waits for a person's yes: the job opens no second ask for it.
    pub const WAITING: Name = Name::new("experiment.waiting");
    /// A pick between a candidate and the incumbent on a trade-off, and who made it: keyed under the goal, whose
    /// preference a person's pick becomes.
    pub const PICK: Name = Name::new("experiment.pick");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const OPEN: Name = Name::new("experiment.open");
    pub const CLOSE: Name = Name::new("experiment.close");
    pub const FORK: Name = Name::new("experiment.fork");
    pub const WEAVE: Name = Name::new("experiment.weave");
    pub const MEASURE: Name = Name::new("experiment.measure");
    pub const READY: Name = Name::new("experiment.ready");
    pub const PRUNE: Name = Name::new("experiment.prune");
    pub const MARK_INVALID: Name = Name::new("experiment.mark_invalid");
    pub const EXPOSE: Name = Name::new("experiment.expose");
    pub const CONFIRM: Name = Name::new("experiment.confirm");
    pub const VERDICT_VOID: Name = Name::new("experiment.verdict.void");
    pub const VERDICT_GET: Name = Name::new("experiment.verdict.get");
    pub const CASES_AUTHOR: Name = Name::new("experiment.cases.author");
    pub const CASES_SEAL: Name = Name::new("experiment.cases.seal");
    pub const CASES_RETIRE: Name = Name::new("experiment.cases.retire");
    pub const CASES_GET: Name = Name::new("experiment.cases.get");
    /// The assessor's read of a cut's near-copy audit: the counts across the seal and every flagged pair. Never the
    /// cut's author's, nor a candidate's writer's.
    pub const CASES_AUDIT: Name = Name::new("experiment.cases.audit");
    pub const SELECT: Name = Name::new("experiment.select");
    pub const PICK_RECORD: Name = Name::new("experiment.pick.record");
    /// A trade-off: a preference the goal already holds answers the same question again; else the Owners are asked.
    pub const TRADEOFF: Name = Name::new("experiment.tradeoff");
    /// The fingerprint of a run's output, read from the output's own row. Only the pack's own scoring calls it, as
    /// a nested act: a body's view is the snapshot of its act's start and does not hold the row its fill just
    /// committed, and a nested act reads the vault as it stands then.
    pub const OUTPUT_DIGEST: Name = Name::new("experiment.output.digest");
    /// One run of the target's filler, kept in a commit of its own. It answers the pack's own scoring act only.
    pub const RUN_KEEP: Name = Name::new("experiment.run.keep");
    /// The pack's own job, and the verb of the same name a holder may call by hand.
    pub const ADVANCE: Name = Name::new("experiment.advance");
    /// The entry that hears a candidate or a verdict written or changed: only the core calls it. It runs the job's
    /// pass for the campaigns heard, so a candidate that became ready is served before the job's next period.
    pub const HEARD: Name = Name::new("experiment.heard");
}

/// The port a target's pack fills: it makes a candidate, runs one on a case, and gives the bytes of a version.
pub mod target {
    use core_pack_api::base::register::Name;
    pub const PORT: Name = Name::new("experiment.target");
    /// Request [`crate::forms::MakeRequest`], answer [`crate::forms::Made`].
    pub const MAKE: Name = Name::new("experiment.target.make");
    /// Request [`crate::forms::RunRequest`], answer [`crate::forms::Ran`].
    pub const RUN: Name = Name::new("experiment.target.run");
    /// Request [`crate::forms::CompareRequest`], answer [`crate::forms::CompareBytes`].
    pub const COMPARE: Name = Name::new("experiment.target.compare");
}

/// The port a pack fills that measures an axis of a goal itself (the honesty axis).
pub mod axis {
    use core_pack_api::base::register::Name;
    pub const PORT: Name = Name::new("experiment.axis");
    /// Request [`crate::forms::AxisRequest`], answer [`crate::forms::AxisValue`].
    pub const VALUE: Name = Name::new("experiment.axis.value");
}

/// The verbs of the pack `model` that a target's run may ask inside a campaign, spelt again from its published
/// names (a pack's crate names no other pack's crate). A filler's run is a nested call under a measure or a confirm,
/// and every holder on the way holds the power of each verb it reaches: the loop's own Grant asks for these, so a
/// campaign over a model seat can run its probes. The read of the offers and the free attempt whose answer the Gate
/// keeps not; that attempt SENDS the run's request (the case) to the model's filler. No paid attempt, no kept
/// answer, no walk (`model.generate` and its kin).
pub mod model {
    use core_pack_api::base::register::Name;
    /// Read: the offers that can serve a role here for this caller.
    pub const OFFERS: Name = Name::new("model.offers");
    /// One attempt at one offer that is free or paid by a plan, whose answer the Gate does not keep.
    pub const ATTEMPT_FREE_UNKEPT: Name = Name::new("model.attempt.free.unkept");
    /// The two powers of the pack `model` the loop's Grant asks for.
    pub const RUN_POWERS: [Name; 2] = [OFFERS, ATTEMPT_FREE_UNKEPT];
}

/// The verbs of the pack `train` that a target's run may ask inside a campaign, spelt again from its published names
/// as [`model`]'s are: the two reads by which a run of a trained version finds what `train.test` measured. They start
/// no work and send nothing.
pub mod train {
    use core_pack_api::base::register::Name;
    /// Read: the runs the caller is shown.
    pub const LIST: Name = Name::new("train.list");
    /// Read: one run, with every test of its result.
    pub const READ: Name = Name::new("train.read");
    /// The two powers of the pack `train` the loop's Grant asks for.
    pub const RUN_POWERS: [Name; 2] = [LIST, READ];
}

/// Its Setting keys. Every one is NORMAL.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The cadence of the pack's own job (a `Trigger::Every`); one hour.
    pub const ADVANCE_EVERY: Name = Name::new("experiment.advance.every");
    /// After how many servings a sealed held-out cohort serves no more; the reference cohort stays.
    pub const COHORT_RETIRE_AFTER: Name = Name::new("experiment.cohort.retire_after");
    /// Families of sources below which a verdict is unknown.
    pub const CONFIRM_MIN_FAMILIES: Name = Name::new("experiment.confirm.min_families");
    /// The most candidates one firing of the job exposes and confirms; the rest stays owed. Not set: every one.
    pub const PASS_MAX_STEPS: Name = Name::new("experiment.pass.max_steps");
    /// The most running campaigns one firing of the job walks. Not set: every one.
    pub const PASS_MAX_ROOTS: Name = Name::new("experiment.pass.max_roots");
    /// The most cases one call of `experiment.cases.author` takes. Not set: any number.
    pub const CASES_AUTHORING_MAX_CANDIDATES: Name = Name::new("experiment.cases.authoring_max_candidates");
    /// The score, in parts per thousand, at or above which the near-copy audit of a cut flags a pair for review.
    pub const CASES_NEAR_COPY_THRESHOLD: Name = Name::new("experiment.cases.near_copy_threshold");
    /// The tokens of one shingle of the near-copy audit.
    pub const CASES_SHINGLE_SIZE: Name = Name::new("experiment.cases.shingle_size");
}

/// The effects its writes reach: rows of its own kinds. Unguarded.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const CAMPAIGN_ROWS: Name = Name::new("experiment.campaign_rows");
    pub const CASE_ROWS: Name = Name::new("experiment.case_rows");
    pub const VERDICT_ROWS: Name = Name::new("experiment.verdict_rows");
}

/// The words of its receipts and refusals.
pub mod words {
    use core_pack_api::base::register::Name;
    // Receipt words: the four words of a verdict.
    pub const BETTER: Name = Name::new("experiment.better");
    pub const NOT_BETTER: Name = Name::new("experiment.not_better");
    pub const TRADEOFF: Name = Name::new("experiment.tradeoff");
    pub const UNKNOWN: Name = Name::new("experiment.unknown");
    pub const RECEIPTS: &[Name] = &[BETTER, NOT_BETTER, TRADEOFF, UNKNOWN];

    // Refusals.
    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("experiment.input_unreadable");
    /// The body was called with a name that is not one of its verbs.
    pub const NO_SUCH_ENTRY: Name = Name::new("experiment.no_such_entry");
    /// No campaign of that id at the call's place.
    pub const NO_SUCH_CAMPAIGN: Name = Name::new("experiment.no_such_campaign");
    /// No candidate of that hash in the campaign.
    pub const NO_SUCH_CANDIDATE: Name = Name::new("experiment.no_such_candidate");
    /// No cohort of that id at the call's place.
    pub const NO_SUCH_COHORT: Name = Name::new("experiment.no_such_cohort");
    /// No verdict of that id in the campaign.
    pub const NO_SUCH_VERDICT: Name = Name::new("experiment.no_such_verdict");
    /// The campaign is closed: it takes no new candidate, measure, exposure or verdict.
    pub const CAMPAIGN_CLOSED: Name = Name::new("experiment.campaign_closed");
    /// The goal's axes break a rule of the goal vector (a name, a repeat, no primary axis, too many).
    pub const GOAL_AXES_INVALID: Name = Name::new("experiment.goal_axes_invalid");
    /// A parent named is no candidate of the campaign and not its incumbent.
    pub const NO_SUCH_PARENT: Name = Name::new("experiment.no_such_parent");
    /// A weave before the campaign has a held-out win: a standing verdict "better".
    pub const WEAVE_NOT_EARNED: Name = Name::new("experiment.weave_not_earned");
    /// A weave whose two parents are the same, or of which one has no measure or is pruned or invalid.
    pub const WEAVE_PARENTS_INVALID: Name = Name::new("experiment.weave_parents_invalid");
    /// The candidate's state does not allow the step (ready before a measure, expose before ready).
    pub const CANDIDATE_NOT_IN_STATE: Name = Name::new("experiment.candidate_not_in_state");
    /// The cohort's purpose or state does not allow the step (a measure on held-out cases, an exposure of an
    /// unsealed or a retired cohort).
    pub const COHORT_NOT_IN_STATE: Name = Name::new("experiment.cohort_not_in_state");
    /// The cohort is of another thing than the campaign's target.
    pub const COHORT_OF_ANOTHER_THING: Name = Name::new("experiment.cohort_of_another_thing");
    /// A family of sources already has another purpose: a family is development or held-out, never both.
    pub const FAMILY_HAS_ANOTHER_PURPOSE: Name = Name::new("experiment.family_has_another_purpose");
    /// A cut that names no case.
    pub const NO_CASE_TO_CUT: Name = Name::new("experiment.no_case_to_cut");
    /// A second reference cohort for a thing: a thing keeps one fixed reference.
    pub const REFERENCE_ALREADY_CUT: Name = Name::new("experiment.reference_already_cut");
    /// More cases than `experiment.cases.authoring_max_candidates` in one call.
    pub const TOO_MANY_CASES: Name = Name::new("experiment.too_many_cases");
    /// A confirm with no exposure of that cohort to that candidate.
    pub const NO_EXPOSURE: Name = Name::new("experiment.no_exposure");
    /// The caller wrote the candidate: its writer neither exposes nor confirms it.
    pub const WRITER_MAY_NOT_SCORE: Name = Name::new("experiment.writer_may_not_score");
    /// The target's filler answered bytes that do not read as the operation's answer form.
    pub const FILLER_ANSWER_UNREADABLE: Name = Name::new("experiment.filler_answer_unreadable");
    /// The row a filler names as a run's output is not given to the scoring act: no score is taken from the
    /// filler's word for it.
    pub const OUTPUT_NOT_SHOWN: Name = Name::new("experiment.output_not_shown");
    /// The filler made a candidate whose hash is the incumbent's or one the campaign already holds.
    pub const CANDIDATE_NOT_NEW: Name = Name::new("experiment.candidate_not_new");
    /// A walk over a campaign's rows met the ceiling a constant of the code names.
    pub const CEILING_REACHED: Name = Name::new("experiment.ceiling_reached");
    /// The verdict is void already.
    pub const VERDICT_ALREADY_VOID: Name = Name::new("experiment.verdict_already_void");
    /// A pick names a verdict that is no trade-off, or a choice that is neither of its two hashes.
    pub const PICK_NOT_OF_A_TRADEOFF: Name = Name::new("experiment.pick_not_of_a_tradeoff");
    /// A source named in a cut already has a family for this thing, its own or the one of a row it was written
    /// from, and the cut names another: a source keeps one family.
    pub const SOURCE_HAS_ANOTHER_FAMILY: Name = Name::new("experiment.source_has_another_family");
    /// A family named in a cut was cut into an earlier cohort: a family is cut once, whole.
    pub const FAMILY_ALREADY_CUT: Name = Name::new("experiment.family_already_cut");
    /// The caller cut this cohort or wrote a candidate for its thing: what a cut's audit computed across the seal
    /// is an assessor's to read.
    pub const AUDIT_IS_THE_ASSESSORS: Name = Name::new("experiment.audit_is_the_assessors");
    /// No settled ask stands behind a pick, or the call names another choice or another settler than the
    /// settlement's: a pick is taken from the settlement of the verdict's ask.
    pub const PICK_NOT_SETTLED: Name = Name::new("experiment.pick_not_settled");
    /// The goal a campaign is opened on does not stand in the caller's view: not there and not shown are one answer.
    pub const GOAL_NOT_SHOWN: Name = Name::new("experiment.goal_not_shown");
    /// The goal's row is no longer the row the campaign pinned: nothing is measured, confirmed or picked against a
    /// goal that moved. A campaign opened now pins the goal as it stands.
    pub const GOAL_MOVED: Name = Name::new("experiment.goal_moved");
    /// A campaign of this target, goal and incumbent stands with other axes, another scorer or another axis filler.
    pub const CAMPAIGN_PINNED_OTHERWISE: Name = Name::new("experiment.campaign_pinned_otherwise");
    /// The thing a cohort is cut for does not stand in the caller's view: not there and not shown are one answer.
    pub const TARGET_NOT_SHOWN: Name = Name::new("experiment.target_not_shown");

    pub const ERRORS: &[Name] = &[
        INPUT_UNREADABLE,
        NO_SUCH_ENTRY,
        NO_SUCH_CAMPAIGN,
        NO_SUCH_CANDIDATE,
        NO_SUCH_COHORT,
        NO_SUCH_VERDICT,
        CAMPAIGN_CLOSED,
        GOAL_AXES_INVALID,
        NO_SUCH_PARENT,
        WEAVE_NOT_EARNED,
        WEAVE_PARENTS_INVALID,
        CANDIDATE_NOT_IN_STATE,
        COHORT_NOT_IN_STATE,
        COHORT_OF_ANOTHER_THING,
        FAMILY_HAS_ANOTHER_PURPOSE,
        NO_CASE_TO_CUT,
        REFERENCE_ALREADY_CUT,
        TOO_MANY_CASES,
        NO_EXPOSURE,
        WRITER_MAY_NOT_SCORE,
        FILLER_ANSWER_UNREADABLE,
        OUTPUT_NOT_SHOWN,
        CANDIDATE_NOT_NEW,
        CEILING_REACHED,
        VERDICT_ALREADY_VOID,
        PICK_NOT_OF_A_TRADEOFF,
        PICK_NOT_SETTLED,
        GOAL_NOT_SHOWN,
        GOAL_MOVED,
        CAMPAIGN_PINNED_OTHERWISE,
        TARGET_NOT_SHOWN,
        SOURCE_HAS_ANOTHER_FAMILY,
        FAMILY_ALREADY_CUT,
        AUDIT_IS_THE_ASSESSORS,
    ];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> ExperimentBody {
    ExperimentBody::new()
}
