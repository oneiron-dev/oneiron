//! The input and output forms of the pack's verbs (the `args` inside the core's frame, and the output bytes), in
//! postcard. The ask, the reply and the two of an ARM are published in the crate `forms-recall-ranking`, which every pack
//! that asks recall or answers an arm names: a field is never added in the middle, a value of an enum only at its end;
//! the core never reads them. `AskArgs` and `Reply` each end in a TAIL, the fields added since, in the order they came: it
//! is written up to the last of them that says something (`ends_in_a_tail`), so an ask or reply that says nothing there
//! is the bytes of the form before it, and one that ends before a field of its tail is read as saying nothing there
//! (`read_tail`). The step, the run's two forms and those of the saved plans and the kept questions are this pack's
//! own; those of the port `experiment.target` are published in the crate `forms-experiment-loop`.

use crate::evidence_floors::EvidenceFloors;
use crate::experiment;
use crate::floor_probe::{FloorSource, ProbeBindingKey, ProbeStats};
use crate::plan::{Plan, Price};
use core_pack_api::base::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use forms_experiment_loop::{
    CompareBytes, CompareRequest, Made, MakeRequest, Ran, RunRequest, VersionHash,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub(crate) use forms_recall_ranking::{ends_in_a_tail, read_tail};
pub use forms_recall_ranking::{
    ArmAsked, ArmFinds, ArmRow, ArmRows, AskArgs, Clock, Cut, CutWhy, Empty, Mark, ModelStage, Part,
    Read, ReadMade, Reply, Served, ServedAs, ServedText, Signal, StoredVector, TimeWindow, Why,
};

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub use forms_recall_ranking::names::{ARM_ASKED, ARM_ROWS};
    pub const ASK_ARGS: Name = Name::new("recall.form.ask_args");
    pub const PREWARM_ARGS: Name = Name::new("recall.form.prewarm_args");
    pub const PREWARM_REPLY: Name = Name::new("recall.form.prewarm_reply");
    pub const STATS_ARGS: Name = Name::new("recall.form.stats_args");
    pub const STATS_REPLY: Name = Name::new("recall.form.stats_reply");
    pub const STEP_ARGS: Name = Name::new("recall.form.step_args");
    pub const REPLY: Name = Name::new("recall.form.reply");
    pub const OP_RERANK_ARGS: Name = Name::new("recall.form.op_rerank_args");
    pub const OP_DIFFUSE_ARGS: Name = Name::new("recall.form.op_diffuse_args");
    pub const OP_DIVERSIFY_ARGS: Name = Name::new("recall.form.op_diversify_args");
    pub const OP_EXPAND_ARGS: Name = Name::new("recall.form.op_expand_args");
    pub const OP_ITEMS_REPLY: Name = Name::new("recall.form.op_items_reply");
    pub const OP_EXPAND_REPLY: Name = Name::new("recall.form.op_expand_reply");
    pub const RUN_WORK: Name = Name::new("recall.form.run_work");
    pub const RUN_ROW: Name = Name::new("recall.form.run_row");
    pub const OUTCOME_PUT_ARGS: Name = Name::new("recall.form.outcome_put_args");
    pub const OUTCOME_PUT_DONE: Name = Name::new("recall.form.outcome_put_done");
    pub const EXPLAIN_ARGS: Name = Name::new("recall.form.explain_args");
    pub const EXPLAIN_REPLY: Name = Name::new("recall.form.explain_reply");
    pub const RUN_DROP_ARGS: Name = Name::new("recall.form.run_drop_args");
    pub const RUN_DROP_DONE: Name = Name::new("recall.form.run_drop_done");
    pub const PRUNE_ARGS: Name = Name::new("recall.form.prune_args");
    pub const PRUNE_DONE: Name = Name::new("recall.form.prune_done");
    pub const PLAN_SAVE_ARGS: Name = Name::new("recall.form.plan_save_args");
    pub const PLAN_SAVED: Name = Name::new("recall.form.plan_saved");
    pub const PLAN_GET_ARGS: Name = Name::new("recall.form.plan_get_args");
    pub const PLANS: Name = Name::new("recall.form.plans");
    pub const QUESTION_PUT_ARGS: Name = Name::new("recall.form.question_put_args");
    pub const QUESTION_KEPT: Name = Name::new("recall.form.question_kept");
    pub const FLOOR_CALIBRATE_ARGS: Name = Name::new("recall.form.floor_calibrate_args");
    pub const FLOOR_PROBE_ROW: Name = Name::new("recall.form.floor_probe_row");
}

/// What a run of a plan on a kept question measures, by the names a goal's axes have, each in parts of a million.
pub mod axes {
    /// The share of the rows that bear on the question that were served.
    pub const FOUND: &str = "found";
    /// How fast the plan answered: a million at once, half of it after 100 ms. A goal that names it accepts that a
    /// clock is read.
    pub const SPEED: &str = "speed";
}

/// `recall.stats`: an empty list of places uses the place of the call. Tables select
/// only the word corpus, not the four row counts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatsArgs {
    #[serde(default)]
    pub places: Vec<Place>,
    #[serde(default)]
    pub tables: Vec<Name>,
    #[serde(default)]
    pub terms: Vec<String>,
    #[serde(default)]
    pub count_cap: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableCounts {
    pub entities: u32,
    pub claims: u32,
    pub records: u32,
    pub edges: u32,
    /// At least one count reached the ceiling, even if no more rows were left.
    pub capped: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatsReply {
    pub word_documents: u64,
    pub mean_length_milli: u64,
    pub term_df: BTreeMap<String, u64>,
    pub word_stats_complete: bool,
    pub visible_counts: TableCounts,
    pub deadline_hit: bool,
    pub complete: bool,
}

/// `recall.prewarm`: the draft and the options of the plain ask it anticipates.
/// `places` narrows the search exactly as `AskArgs::inside` does.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrewarmArgs {
    pub draft: String,
    #[serde(default)]
    pub room: Option<Id>,
    #[serde(default)]
    pub thread: Option<Id>,
    #[serde(default)]
    pub places: Vec<Place>,
    #[serde(default)]
    pub kinds: Vec<core_pack_api::base::register::Name>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub rows: Option<u32>,
    #[serde(default)]
    pub reader: Option<String>,
    #[serde(default)]
    pub reader_tokens: Option<u64>,
    #[serde(default)]
    pub form: Option<String>,
}

/// Only the outcome of the speculative read, never the draft or the rows themselves.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrewarmReply {
    pub warmed: bool,
    pub busy: bool,
    pub skipped_short: bool,
    pub cache_hit: bool,
    pub normalized_len: u32,
    pub candidate_rows: u32,
}

/// A prior in parts per million. An unscored set can supply just the keys in JSON.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpCandidate {
    pub key: RowKey,
    #[serde(default)]
    pub score_ppm: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpItem {
    pub key: RowKey,
    pub score_ppm: u32,
    pub why: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpItemsReply {
    pub items: Vec<OpItem>,
    /// Caller-supplied keys only. Missing and withheld rows count alike, never graph targets.
    pub dropped_unreadable: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpRerankArgs {
    pub query: String,
    pub candidates: Vec<OpCandidate>,
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpDiffuseArgs {
    pub seeds: Vec<OpCandidate>,
    pub steps: Option<u32>,
    pub damping_milli: Option<u32>,
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpDiversifyArgs {
    pub candidates: Vec<OpCandidate>,
    pub lambda_milli: Option<u32>,
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpExpandArgs {
    pub keys: Vec<RowKey>,
    pub max_tokens: Option<u32>,
    pub include_neighbors: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpandedItem {
    pub key: RowKey,
    pub text: String,
    /// One hop only: the visible entity's key and a short label, in key order.
    pub neighbors: Vec<(RowKey, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpExpandReply {
    pub items: Vec<ExpandedItem>,
    /// Counts the text and the neighbor summaries, not the keys.
    pub total_tokens: u32,
    pub truncated: bool,
}

/// The bytes of one piece of the work `recall.run.record`, made by the hook after `recall.ask`: the id of the ask's
/// act, never its question or a row it served (work keeps no sources an erase could follow).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunWork {
    pub act: Id,
}

/// The run row of one ask, keyed by its run id (`crate::run_of`): which act, and when it was recorded. It holds no
/// word of a question or of a row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRow {
    pub run: Id,
    pub act: Id,
    pub at: Moment,
    /// Omitted when false so an older stored row still has its exact canonical bytes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not", deserialize_with = "read_sealed")]
    pub sealed: bool,
}

/// The named stored form defaults a missing field. A postcard reply to the old work
/// ends just before this flag; a present but invalid byte must not unseal a run.
fn read_sealed<'de, D: serde::Deserializer<'de>>(from: D) -> Result<bool, D::Error> {
    match bool::deserialize(from) {
        Err(e) if e.to_string() == postcard::Error::DeserializeUnexpectedEnd.to_string() => Ok(false),
        result => result,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeKind {
    Used,
    Ignored,
    Retracted,
    Corrected,
}

/// A report names keys, never a question or the text of an answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutcomePutArgs {
    pub run: Id,
    pub kind: OutcomeKind,
    pub used: Vec<RowKey>,
    pub ignored: Vec<RowKey>,
    pub target_outcome: Option<Id>,
}

/// A retraction is itself an outcome; the earlier report remains in the run's history.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutcomeRow {
    pub outcome: Id,
    pub run: Id,
    pub kind: OutcomeKind,
    pub used: Vec<RowKey>,
    pub ignored: Vec<RowKey>,
    pub target_outcome: Option<Id>,
    pub at: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutcomePutDone {
    pub outcome: Id,
    pub run: Id,
    pub kind: OutcomeKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExplainArgs {
    pub run: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunExplained {
    pub run: Id,
    pub act: Id,
    pub at: Moment,
    /// In outcome id order.
    pub outcomes: Vec<OutcomeRow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExplainReply {
    pub shown: Option<RunExplained>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunDropArgs {
    pub run: Id,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunDropDone {
    pub dropped: bool,
    pub outcomes_dropped: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PruneArgs {
    /// Whole days, or the value of `recall.runs.keep_for`.
    pub keep_for: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PruneDone {
    pub runs_dropped: u32,
    pub outcomes_dropped: u32,
}

/// `recall.step`: one step of an agent's own loop on the handle the last step answered. The handle is the
/// caller's to keep; it is data and gives no power: every step reads again through the view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepArgs {
    /// The handle of the last step (`Reply::handle`); `None` only with `Step::Search` and with an `Expand` that opens
    /// the whole of a served row. One that does not read: `recall.no_such_handle`.
    pub handle: Option<Vec<u8>>,
    pub step: Step,
}

/// The steps of the loop.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Step {
    /// A new search; the handle, if any, is dropped.
    Search(AskArgs),
    /// The next rows after those already served.
    Continue,
    /// The same question with twice the rows; with twice the reader's budget where that is what cut them.
    Widen,
    /// The rows a served row was written from (its sources), as the reader is shown them.
    Drill { row: RowKey },
    /// What a reference opens: the whole words of a row served as a passage (`ServedText::Passage`), read again through
    /// the view and cut to no budget; or the next rung of a document read back summary first (a reference of the
    /// ladder). A section names the full text in `ServedText::Passage::whole`.
    Expand { reference: String },
    /// The loop ends; nothing is read.
    Stop,
}

/// `recall.plan.save`: a plan kept at the place of the call, from then on the newest version of its plan.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlanSaveArgs {
    /// The saved plan this is another version of, kept at the same place; `None`: a new one.
    pub id: Option<Id>,
    pub plan: Plan,
}

/// One version of a saved plan. `version` names one record and no other, on every machine; `number` is what people call
/// it by, and two machines apart may give one number to two versions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionNamed {
    pub plan: Id,
    pub version: Id,
    pub number: u32,
    /// The record that holds it.
    pub row: RowKey,
    /// What a campaign of the experiment loop names it by: the hash of its text.
    pub hash: VersionHash,
}

/// What `recall.plan.save` answers: the version that is now the newest, and what an ask by it costs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanSaved {
    pub saved: VersionNamed,
    pub price: Price,
}

/// `recall.plan.get`: which plans to read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlanGetArgs {
    /// The plans kept at the place of the call, the newest version of each.
    Here,
    /// A saved plan; `version` `None`: its newest.
    Saved { plan: Id, version: Option<Id> },
    /// The plan an effort ships with, by the effort's name, or one shipped beside them, by its own (`exact`,
    /// `unicode_v3`): one to start from.
    Effort(String),
}

/// What `recall.plan.get` answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plans {
    pub plans: Vec<PlanSeen>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlanSeen {
    pub plan: Plan,
    pub price: Price,
    /// `None`: it ships with the pack, and nobody saved it.
    pub kept: Option<Kept>,
}

/// Which version a saved plan is, who saved it and when.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub version: VersionNamed,
    pub by: Id,
    pub at: Moment,
}

/// `recall.question.put`: a question kept at the place of the call, to judge plans by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionPutArgs {
    pub question: String,
    /// The rows that bear on it, by the keys a reply serves them under (a message is served as its turn). The question
    /// goes when one of them goes, and is given to nobody who is not given them all.
    pub rows: Vec<RowKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionKept {
    /// The record that holds it: what a cohort of the experiment loop names as the source of a case.
    pub question: RowKey,
}

/// `recall.floor.calibrate`: either both embedding lists in admission order, or
/// the model's fallback alone. The MRL width is part of the binding in either mode.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FloorCalibrateArgs {
    pub space: String,
    pub binding: ProbeBindingKey,
    pub query_vectors: Option<Vec<Vec<f32>>>,
    pub doc_vectors: Option<Vec<Vec<f32>>>,
    pub model_default: Option<ModelDefault>,
}

/// Cosine hundredths, as for `recall.floor`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelDefault {
    pub weak: i64,
    pub strong: i64,
}

/// Both the answer and the stored row. Only a measured pair has statistics.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FloorProbeRow {
    pub space: String,
    pub binding: ProbeBindingKey,
    pub floors: EvidenceFloors,
    pub source: FloorSource,
    pub stats: Option<ProbeStats>,
}

/// Walks every form the declaration names, once each, with the Rust type its bytes are (the FormWalker seam,
/// `core_pack_api::forms`): the ask's and the step's arguments inside the core's frame and their reply; what an arm is
/// asked and answers, as the longer form, of which the answer of an arm that says no span is a whole one; the run
/// record's work, inside the core's frame of a try, and the run row it answers; what saves and reads a plan; what keeps
/// a question; the port the experiment loop calls.
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<AskArgs>(names::ASK_ARGS);
    w.form::<PrewarmArgs>(names::PREWARM_ARGS);
    w.form::<PrewarmReply>(names::PREWARM_REPLY);
    w.form::<StatsArgs>(names::STATS_ARGS);
    w.form::<StatsReply>(names::STATS_REPLY);
    w.form::<StepArgs>(names::STEP_ARGS);
    w.form::<Reply>(names::REPLY);
    w.form::<ArmAsked>(names::ARM_ASKED);
    w.form::<ArmFinds>(names::ARM_ROWS);
    w.form::<OpRerankArgs>(names::OP_RERANK_ARGS);
    w.form::<OpDiffuseArgs>(names::OP_DIFFUSE_ARGS);
    w.form::<OpDiversifyArgs>(names::OP_DIVERSIFY_ARGS);
    w.form::<OpExpandArgs>(names::OP_EXPAND_ARGS);
    w.form::<OpItemsReply>(names::OP_ITEMS_REPLY);
    w.form::<OpExpandReply>(names::OP_EXPAND_REPLY);
    w.form::<RunWork>(names::RUN_WORK);
    w.form::<RunRow>(names::RUN_ROW);
    w.form::<OutcomePutArgs>(names::OUTCOME_PUT_ARGS);
    w.form::<OutcomePutDone>(names::OUTCOME_PUT_DONE);
    w.form::<ExplainArgs>(names::EXPLAIN_ARGS);
    w.form::<ExplainReply>(names::EXPLAIN_REPLY);
    w.form::<RunDropArgs>(names::RUN_DROP_ARGS);
    w.form::<RunDropDone>(names::RUN_DROP_DONE);
    w.form::<PruneArgs>(names::PRUNE_ARGS);
    w.form::<PruneDone>(names::PRUNE_DONE);
    w.form::<PlanSaveArgs>(names::PLAN_SAVE_ARGS);
    w.form::<PlanSaved>(names::PLAN_SAVED);
    w.form::<PlanGetArgs>(names::PLAN_GET_ARGS);
    w.form::<Plans>(names::PLANS);
    w.form::<QuestionPutArgs>(names::QUESTION_PUT_ARGS);
    w.form::<QuestionKept>(names::QUESTION_KEPT);
    w.form::<FloorCalibrateArgs>(names::FLOOR_CALIBRATE_ARGS);
    w.form::<FloorProbeRow>(names::FLOOR_PROBE_ROW);
    w.form::<MakeRequest>(experiment::MAKE_REQUEST);
    w.form::<Made>(experiment::MADE);
    w.form::<RunRequest>(experiment::RUN_REQUEST);
    w.form::<Ran>(experiment::RAN);
    w.form::<CompareRequest>(experiment::COMPARE_REQUEST);
    w.form::<CompareBytes>(experiment::COMPARE_BYTES);
}

#[cfg(test)]
mod walked {
    /// The door reads a verb's arguments as text through the form its declaration names: every form the declaration
    /// names is walked, none twice, and nothing is walked that it does not name.
    #[test]
    fn every_form_the_declaration_names_is_walked_once() {
        let mut walked = core_pack_api::FormNames::default();
        crate::forms(&mut walked);
        let count = walked.against(&crate::declaration()).unwrap_or_else(|why| panic!("{why}"));
        println!("forms walked: {count}");
    }
}

#[cfg(test)]
mod tail {
    use super::*;
    use crate::plan::{PlanAsked, PlanRan};
    use core_pack_api::base::register::Name;

    /// A caller that spells the twelve fields an ask had before its tail is read as before, inside a step too; an ask
    /// that says nothing in its tail is those bytes; and a tail that is begun and not ended is refused.
    #[test]
    fn an_ask_that_ends_before_its_tail_is_read_and_one_with_nothing_there_is_the_same_bytes() {
        let bytes = |ask: &AskArgs| postcard::to_allocvec(ask).expect("plain data");
        let read = |bytes: &[u8]| postcard::from_bytes::<AskArgs>(bytes);
        let ask = AskArgs {
            question: "heron".into(),
            kinds: vec![Name::new("memory.record")],
            rows: Some(3),
            form: Some("txt".into()),
            ..AskArgs::default()
        };
        let a = &ask;
        let read_by = (&a.vector, &a.vector_space, &a.kinds, &a.seeds, &a.window, &a.effort);
        let served_to = (&a.rows, &a.reader, &a.reader_tokens, &a.deadline_ms, &a.form);
        let twelve = postcard::to_allocvec(&(&a.question, read_by, served_to)).expect("plain data");
        assert_eq!(bytes(&ask), twelve);
        assert_eq!(read(&twelve).as_ref(), Ok(&ask));
        let step = StepArgs { handle: None, step: Step::Search(ask.clone()) };
        let of_a_step = postcard::to_allocvec(&step).expect("plain data");
        assert_eq!(of_a_step, [vec![0, 0], twelve.clone()].concat());
        assert_eq!(postcard::from_bytes::<StepArgs>(&of_a_step).as_ref(), Ok(&step));

        let spread = AskArgs { spread_stretches: Some(5), ..ask };
        let longer = bytes(&spread);
        assert_eq!(longer, [twelve, vec![1, 5]].concat(), "the tail comes after every field");
        assert_eq!(read(&longer).as_ref(), Ok(&spread));
        assert!(read(&longer[..longer.len() - 1]).is_err());
    }

    /// A field said after one that is not: the one before is written as nothing, so each is read where it stands. Neither
    /// said, no byte of either. A field broken off is refused.
    #[test]
    fn a_tail_is_written_up_to_the_last_field_that_says_something() {
        use crate::plan::Plan;
        let bytes = |ask: &AskArgs| postcard::to_allocvec(ask).expect("plain data");
        let read = |bytes: &[u8]| postcard::from_bytes::<AskArgs>(bytes);
        let plan = Plan { name: "own".into(), rounds: Vec::new() };
        let plain = AskArgs { question: "heron".into(), ..AskArgs::default() };
        let head = bytes(&plain);
        let planned = AskArgs { plan: Some(PlanAsked::Written(plan)), ..plain };
        let written = [1, 1, 3, b'o', b'w', b'n', 0];
        for (spread_stretches, before) in [(None, vec![0]), (Some(5), vec![1, 5])] {
            let ask = AskArgs { spread_stretches, ..planned.clone() };
            let whole = bytes(&ask);
            assert_eq!(whole, [&head[..], &before, &written].concat());
            assert_eq!(read(&whole).as_ref(), Ok(&ask));
            for end in head.len() + before.len() + 1..whole.len() {
                assert!(read(&whole[..end]).is_err(), "a plan broken off at byte {end}");
            }
        }

        let bytes = |reply: &Reply| postcard::to_allocvec(reply).expect("plain data");
        let (name, version) = ("own".into(), None);
        let ran = PlanRan { name, version, legs: Vec::new(), not_run: Vec::new() };
        let reply = Reply { plan: Some(ran), ..Reply::default() };
        let said_after_nothing = vec![0, 1, 3, b'o', b'w', b'n', 0, 0, 0];
        assert_eq!(bytes(&reply), [bytes(&Reply::default()), said_after_nothing].concat());
        assert_eq!(postcard::from_bytes(&bytes(&reply)).as_ref(), Ok(&reply));
    }
}
