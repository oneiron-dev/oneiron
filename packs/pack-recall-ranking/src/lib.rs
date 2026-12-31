//! Ranked search (`recall`): it answers a question with the rows of the vault that bear on it, in order, and says
//! what was left out and why. The one decision it hides: which index reads a question gets at an effort, in which
//! order, and how what they found is blended, checked and cut into one reply.
//!
//! A host adds the pack with [`declaration`] and [`body`]. Every name the pack declares is a constant below. The
//! pure modules are ported rules of the old engine (values in, values out; `PORTED.md`); the body runs them over
//! the rows the view of its act gives.

pub(crate) mod body;
mod declaration;
pub mod forms;

pub mod affect_scores;
pub mod blend_signals;
pub mod blocks;
pub mod budget_cut;
pub mod capability_budget;
pub mod claim_decay;
pub mod document_ladder;
pub mod effort_plan;
pub mod empty_reply;
pub mod evidence_floors;
pub mod floor_probe;
pub mod linear_blend;
pub mod match_rank;
pub mod next_read_policy;
pub mod passage;
pub mod plan;
pub mod prewarm;
mod program_synth_v4;
pub mod ranking_numbers;
pub mod reply_presentation;
pub mod rerank_order;
pub mod scope_filters;
mod scoped_lexical;
pub mod shown_more;
pub mod time_score;
pub mod time_spread;
pub mod turn_fold;

#[cfg(test)]
mod tests;

pub use body::RecallBody;
pub use declaration::{FLOOR_STRONG, FLOOR_WEAK, VERSION, declaration, floor_pair};

/// Every form this pack's declaration names, once each, with its Rust type (the FormWalker seam): [`forms::walk`].
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("recall");

/// The body the core runs after the Gate judged a call.
pub fn body() -> RecallBody {
    RecallBody
}

/// Its verbs, beside its [`arms`]. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// A ranked search: `forms::AskArgs` in, `forms::Reply` out.
    pub const ASK: Name = Name::new("recall.ask");
    /// Speculative, local word search: `forms::PrewarmArgs` in, `forms::PrewarmReply` out.
    pub const PREWARM: Name = Name::new("recall.prewarm");
    /// Visible corpus and table counts: `forms::StatsArgs` in, `forms::StatsReply` out.
    pub const STATS: Name = Name::new("recall.stats");
    /// One step of an agent's own loop: `forms::StepArgs` in, `forms::Reply` out.
    pub const STEP: Name = Name::new("recall.step");
    // Read-only operations on caller-supplied rows.
    pub const OP_RERANK: Name = Name::new("recall.op.rerank");
    pub const OP_DIFFUSE: Name = Name::new("recall.op.diffuse");
    pub const OP_DIVERSIFY: Name = Name::new("recall.op.diversify");
    pub const OP_EXPAND: Name = Name::new("recall.op.expand");
    /// The entry of the pack's one kind of work, of the same name: it writes the run row of an ask
    /// (`forms::RunWork` in, `forms::RunRow` out). Only the core calls it, with the bytes the hook gave.
    pub const RUN_RECORD: Name = Name::new("recall.run.record");
    pub const OUTCOME_PUT: Name = Name::new("recall.outcome.put");
    pub const EXPLAIN: Name = Name::new("recall.explain");
    pub const RUN_DROP: Name = Name::new("recall.run.drop");
    pub const PRUNE: Name = Name::new("recall.prune");
    /// A plan kept for whoever asks by it, or another version of one: `forms::PlanSaveArgs` in, `forms::PlanSaved` out.
    pub const PLAN_SAVE: Name = Name::new("recall.plan.save");
    /// The plans kept here, one of them, or the one an effort ships with: `forms::PlanGetArgs` in, `forms::Plans` out.
    pub const PLAN_GET: Name = Name::new("recall.plan.get");
    /// A question kept with the rows that bear on it: `forms::QuestionPutArgs` in, `forms::QuestionKept` out.
    pub const QUESTION_PUT: Name = Name::new("recall.question.put");
    /// Measure the evidence floors of one embedding space, or keep its model's explicit fallback.
    pub const FLOOR_CALIBRATE: Name = Name::new("recall.floor.calibrate");
    /// The three entries that fill the port `experiment.target` for a saved plan: only the experiment loop calls them.
    pub const PLAN_MAKE: Name = Name::new("recall.plan.make");
    pub const PLAN_RUN: Name = Name::new("recall.plan.run");
    pub const PLAN_COMPARE: Name = Name::new("recall.plan.compare");
}

/// The pack's own ARMS, by the names a leg of a plan calls them (`plan::Leg::read`): reads that take `forms::ArmAsked`
/// and answer `forms::ArmRows`. A plan runs these six as functions of the body, over the view of its ask; asked as a verb,
/// each is its own power. An arm of any other pack is any read verb of those two forms, or one that answers
/// `forms::ArmFinds`: it says in which part of a row it found.
pub mod arms {
    use core_pack_api::base::register::Name;
    pub const WORDS: Name = Name::new("recall.arm.words");
    pub const VECTOR: Name = Name::new("recall.arm.vector");
    /// The rows whose clocks meet a window, scored by how near they are; its own word is `take`: `first` takes the
    /// earliest rows of the window.
    pub const TIME: Name = Name::new("recall.arm.time");
    /// The graph, from the seeds; its own word is `links`, how many links it goes.
    pub const WALK: Name = Name::new("recall.arm.walk");
    /// The rows the seeds were written from.
    pub const SOURCES: Name = Name::new("recall.arm.sources");
    /// A whole ranked search at an effort's own plan, as one list. Its own words are `effort`, and `tokens`, the
    /// reader's budget it is cut to.
    pub const RANKED: Name = Name::new("recall.arm.ranked");
    pub const ALL: [Name; 6] = [WORDS, VECTOR, TIME, WALK, SOURCES, RANKED];
}

/// The port this pack fills for a saved plan, spelt as the pack `experiment` publishes it. NAMES[experiment-loop]
pub mod experiment {
    use core_pack_api::base::register::Name;
    pub const TARGET: Name = Name::new("experiment.target");
    pub const MAKE: Name = Name::new("experiment.target.make");
    pub const RUN: Name = Name::new("experiment.target.run");
    pub const COMPARE: Name = Name::new("experiment.target.compare");
    pub const MAKE_REQUEST: Name = Name::new("experiment.form.make_request");
    pub const MADE: Name = Name::new("experiment.form.made");
    pub const RUN_REQUEST: Name = Name::new("experiment.form.run_request");
    pub const RAN: Name = Name::new("experiment.form.ran");
    pub const COMPARE_REQUEST: Name = Name::new("experiment.form.compare_request");
    pub const COMPARE_BYTES: Name = Name::new("experiment.form.compare_bytes");
}

/// The published kinds and the pack's private outcome and calibration tables.
pub mod kinds {
    use core_pack_api::base::register::Name;
    pub use forms_recall_ranking::kinds::*;
    pub const OUTCOME: Name = Name::new("recall.outcome");
    pub const TABLE_OUTCOME: Name = OUTCOME;
    pub const FLOOR_PROBE: Name = Name::new("recall.floor_probe");
    pub const TABLE_FLOOR_PROBE: Name = FLOOR_PROBE;
}

/// The hook after `recall.ask` that enqueues one piece of the work `recall.run.record`: the ask's act id only.
pub const HOOK_KEEP_RUN: Name = Name::new("recall.keep_run");
/// Local telemetry only: `recall.run` and `recall.outcome`.
pub const EFFECT_RUN_ROWS: Name = Name::new("recall.run_rows");
/// The effect of `recall.plan.save`: a record of the kind `recall.plan`, and rows of the pack's own table
/// `recall.plan_index`.
pub const EFFECT_PLAN_ROWS: Name = Name::new("recall.plan_rows");
/// The effect of `recall.question.put` and of a run of a plan: one record, of the kind `recall.question` or
/// `recall.question.answer`.
pub const EFFECT_QUESTION_ROWS: Name = Name::new("recall.question_rows");
/// The effect of `recall.floor.calibrate`: one row per embedding space.
pub const EFFECT_FLOOR_PROBE_ROWS: Name = Name::new("recall.floor_probe_rows");
/// The purpose of a saved plan's id, made from the act that saved its first version.
pub const PLAN_PURPOSE: core_pack_api::base::fingerprint::Purpose =
    core_pack_api::base::fingerprint::Purpose::new("recall.plan");
/// The purpose of what a version's record is made from: its plan's id and its text.
pub const PLAN_VERSION_PURPOSE: core_pack_api::base::fingerprint::Purpose =
    core_pack_api::base::fingerprint::Purpose::new("recall.plan.version");
/// The purpose of a run's id, made from the ask's act id.
pub const RUN_PURPOSE: core_pack_api::base::fingerprint::Purpose = core_pack_api::base::fingerprint::Purpose::new("recall.run");
/// An outcome's id binds the act reporting it to one run.
pub const OUTCOME_PURPOSE: core_pack_api::base::fingerprint::Purpose =
    core_pack_api::base::fingerprint::Purpose::new("recall.outcome");

/// The id of the run of the ask whose act is `act`: the reply names it, the run row is keyed by it.
pub fn run_of(act: core_pack_api::base::Id) -> core_pack_api::base::Id {
    core_pack_api::base::Id::of(RUN_PURPOSE, &[act.to_stored().as_slice()])
}

/// Its Setting keys. All are NORMAL (the brief's ruling (a)): none stands before one of the four losses. A key is
/// declared only where code honours it: `recall.deadline_ms.call` and `.default` are not declared yet (`NOTES.md`).
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The effort when the caller names none: `light`, `medium`, `high`, `xhigh`, `max`.
    pub const EFFORT_DEFAULT: Name = Name::new("recall.effort.default");
    /// The saved plan each effort is answered by, by the effort's name: `<plan id>` for the plan's newest version, or
    /// `<plan id>/<version id>` for exactly that one. An effort it does not name runs the plan it ships with
    /// (`plan::of_effort`), so taking an entry out puts the old way back.
    pub const EFFORT_PLANS: Name = Name::new("recall.effort.plans");
    /// How many rows a reply serves when neither its caller nor its plan names a number. 0: no cut of rows, as many as the
    /// reader's budget holds.
    pub const ROWS_DEFAULT: Name = Name::new("recall.rows.default");
    /// Where an ask that names no place of its own (`AskArgs::inside`) looks: `everything`, wherever its asker reads, or
    /// `frame_place`, inside the place its call names. It narrows and never widens what the asker reads.
    pub const INSIDE_DEFAULT: Name = Name::new("recall.inside_default");
    /// The reader's budget in tokens by reader (`default` for any other); `none` skips ranked search, 0 cuts nothing.
    pub const READER_BUDGET: Name = Name::new("recall.reader_budget");
    /// The longest a row's words are served whole, in tokens: a longer row is served as the passage of them that bears on
    /// the question. 0: whole rows.
    pub const PASSAGE_TOKENS: Name = Name::new("recall.passage_tokens");
    /// The depth of each list in the merge of the word and vector reads.
    pub const FUSION_LIST_DEPTH: Name = Name::new("recall.fusion.list_depth");
    /// The floors a vector score is judged by, in hundredths (30 is a cosine of 0.30). Each entry holds one pair,
    /// `{"weak": <0..=100>, "strong": <0..=100>}` with `weak <= strong`, under a key of one of three shapes, and the
    /// first of these that is there is taken: `<space_hex>/<kind>`, for one kind of row in one embedding space;
    /// `<space_hex>`, for every kind in that space; `default`, for spaces with no entry or calibration of their own.
    /// A space with none of these has no floor, and by default there is no entry. An entry of any other
    /// shape is never passed over: `recall.ask` is refused ([`crate::words::INPUT_REFUSED`]) and names it.
    pub const FLOOR: Name = Name::new("recall.floor");
    /// The half-life of recency in days by kind (`default` for a kind not listed).
    pub const DECAY_HALF_LIFE: Name = Name::new("recall.decay.half_life");
    /// The read-side decay of a claim by its aging class: half-lives in days and the floor in thousandths.
    pub const DECAY_ACCESS: Name = Name::new("recall.decay.access");
    /// The five weights of the blend in thousandths: relevance, recency, salience, confidence, gravity.
    pub const BLEND_WEIGHTS: Name = Name::new("recall.blend.w");
    /// Whether an ask that is not skipped keeps a run row and names its run id.
    pub const CAPTURE_RUNS: Name = Name::new("recall.capture.runs");
    /// How many whole days of local runs to keep.
    pub const RUNS_KEEP_FOR: Name = Name::new("recall.runs.keep_for");
    /// Cadence for callers of `recall.prune`, in whole hours (at least one).
    pub const PRUNE_EVERY: Name = Name::new("recall.prune.every");
}

/// The words a receipt or a refusal of this pack ends in.
pub mod words {
    use core_pack_api::base::register::Name;
    pub const ABSTAINED: Name = Name::new("recall.abstained");
    pub const DEGRADED: Name = Name::new("recall.degraded");
    pub const SKIPPED: Name = Name::new("recall.skipped");
    /// A reply cut by the time its act spent against its deadline.
    pub const PARTIAL: Name = Name::new("recall.partial");
    pub const RECEIPT: [Name; 4] = [ABSTAINED, DEGRADED, SKIPPED, PARTIAL];

    /// An effort no level and not `call`.
    pub const UNKNOWN_EFFORT: Name = Name::new("recall.unknown_effort");
    /// A reply form not among the eight.
    pub const UNKNOWN_FORM: Name = Name::new("recall.unknown_form");
    /// A step's handle that does not read, or a step that needs one with none.
    pub const NO_SUCH_HANDLE: Name = Name::new("recall.no_such_handle");
    /// No run open to outcomes here, whether missing, elsewhere or sealed.
    pub const NO_SUCH_RUN: Name = Name::new("recall.no_such_run");
    /// A deadline of zero milliseconds, an input past a ceiling of the code, an entry of `recall.floor` that does not
    /// read, or a question to keep that asks nothing or names no row that is given here.
    pub const INPUT_REFUSED: Name = Name::new("recall.input_refused");
    /// A plan that does not hold together (refused before reading), or a `program_synth_v4` run whose
    /// scope exceeds an arm's corpus cap. In a reply (`plan::NotRun`): a program decision that does not hold together.
    pub const PLAN_UNFIT: Name = Name::new("recall.plan_unfit");
    /// A step of a plan that was not run: no verb of its name stands in this vault, or what it answered is not what such
    /// a step answers. A reply names it (`plan::NotRun`) and stands without it. A step that was refused, or a program
    /// that failed, is named with that word. It refuses only the run of a plan on a kept question, whatever word the
    /// step has, and says both: half a plan is not measured.
    pub const STEP_NOT_RUN: Name = Name::new("recall.step_not_run");
    /// A saved plan the asker is not given: never saved, erased or not shown, and the answer does not say which. In a
    /// campaign also a row that is no version of the plan it is over.
    pub const NO_SUCH_PLAN: Name = Name::new("recall.no_such_plan");
    /// No row the plan's program was shown holds what was asked for to the letter (`plan::Next::NoExactHit`): the
    /// effort's own plan answers, and the reply says this under `plan::NotRun`. It refuses nothing.
    pub const NO_EXACT_HIT: Name = Name::new("recall.no_exact_hit");
    /// A leg or the process of a round said a part of a row (`plan::Span`) that is no part of its text: it is empty or
    /// reversed, passes the end or cuts a character. The row falls back to the passage rule, and the reply names who said
    /// it under `plan::NotRun`. It refuses nothing, and the rest of that step stands.
    pub const SPAN_UNFIT: Name = Name::new("recall.span_unfit");
    pub const PROBE_COLLAPSED: Name = Name::new("recall.probe_collapsed");
    pub const PROBE_INVERTED: Name = Name::new("recall.probe_inverted");
    pub const ERRORS: [Name; 10] = [
        UNKNOWN_EFFORT,
        UNKNOWN_FORM,
        NO_SUCH_HANDLE,
        NO_SUCH_RUN,
        INPUT_REFUSED,
        PLAN_UNFIT,
        STEP_NOT_RUN,
        NO_SUCH_PLAN,
        PROBE_COLLAPSED,
        PROBE_INVERTED,
    ];
}
