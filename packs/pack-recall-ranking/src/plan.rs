//! The plan of one ask, as data: which reads are made, in what order and how far, and what is done with what they
//! found. A plan is a list of rounds. In each, GATHER makes its legs, whose finds join the set by union; then PROCESS
//! answers two things: the operations on the set, and what comes next.
//!
//! The five efforts are plans too (`plans/*.json`, [`of_effort`]). The plans shipped beside
//! them and `medium` are asked by name ([`shipped`]). A number not said is the Setting's.
//! No plan holds or names what its asker may see: the act's view is the core's, and every row a leg names is read again
//! through it. A step known in advance is data; one that has to think is a small program ([`ProgramStep`]) or a block the
//! pack ships ([`crate::blocks`]), which the plan sets by its values.

use crate::effort_plan::Effort;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// The plan as an ask hands it in and a reply tells it, written once in the crate `forms-recall-ranking`.
pub use forms_recall_ranking::{
    BlockStep, Decision, Leg, LegMade, More, Next, NotRun, Operation, Plan, PlanAsked, PlanRan,
    PlanVersion, Process, ProgramStep, Ranked, Round, ShownMore, Span,
};

/// The input of a program of a plan ([`ProgramStep`]), as JSON, and what a block is told ([`BlockStep`]). What a program's
/// step names beside it comes after these fields ([`crate::shown_more`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProgramAsked {
    pub question: String,
    /// The first round is 1.
    pub round: u32,
    pub now_ms: u64,
    pub values: BTreeMap<String, String>,
    pub rows: Vec<RowAsked>,
    /// The reader's budget in tokens the caller of the ask said (0: no cut). Where none was said the field is left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reader_tokens: Option<u32>,
}

/// One row of the set, as the asker is given it, in the order the set stands in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RowAsked {
    /// Its number in this input: what an order names.
    pub n: u32,
    pub kind: Name,
    pub place: Place,
    /// Its words, whole or as many of the first characters as the plan says ([`Process::ProgramShown`]).
    pub text: String,
    /// The fields of a record or an entity; empty for a row that has none.
    pub fields: BTreeMap<String, String>,
    pub occurred: Option<u64>,
    pub learned: u64,
    /// Its place (from 0) and raw score in each leg that found it, in any round, by the leg's name.
    pub legs: BTreeMap<String, Found>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Found {
    pub rank: u32,
    pub score: f32,
    /// The part of the row's whole text the leg found it by, where its arm says one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<Span>,
}

/// What a plan costs as it is written. A program may ask for more reads than are written, and where the reader's budget
/// alone cuts the rows a leg may be made again to fill it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Price {
    pub reads: u32,
    pub programs: u32,
    pub model_calls: u32,
}

static OF_EFFORT: LazyLock<[Plan; 5]> = LazyLock::new(|| {
    [
        include_str!("plans/light.json"),
        include_str!("plans/medium.json"),
        include_str!("plans/high.json"),
        include_str!("plans/xhigh.json"),
        include_str!("plans/max.json"),
    ]
    .map(|text| serde_json::from_str(text).expect("a shipped plan reads: a test holds it"))
});

/// The plan that finds a string to the letter: of the rows its legs find, those whose text holds what the question quotes
/// (or the question whole, where it quotes nothing) exactly and in order, the newest first; below them the rest as they
/// were found. Its order is its program's own.
static EXACT: LazyLock<Plan> = LazyLock::new(|| {
    serde_json::from_str(include_str!("plans/exact.json"))
        .expect("a shipped plan reads: a test holds it")
});

/// The plan that ranks the rows the words find by the first 1,200 characters of each, in scripts without spaces too, and
/// serves of a long one the part the question's words stand in. It was tested as a program; it calls the block
/// [`crate::blocks::TERMS`] with the numbers and the words of that one, and decides row by row as it does
/// (`hosts/home/tests/medium_default_plan_unicode_v3.rs`).
static UNICODE_V3: LazyLock<Plan> = LazyLock::new(|| {
    serde_json::from_str(include_str!("plans/unicode_v3.json"))
        .expect("a shipped plan reads: a test holds it")
});

/// An opt-in lexical plan over just the rows gathered for this reader.
static SCOPED_LEXICAL_V1: LazyLock<Plan> = LazyLock::new(|| {
    serde_json::from_str(include_str!("plans/scoped_lexical_v1.json"))
        .expect("a shipped plan reads: a test holds it")
});

/// An opt-in 2-round visibility-checked multi-hop lexical plan over the rows gathered for this reader.
static SCOPED_LEXICAL_V2: LazyLock<Plan> = LazyLock::new(|| {
    serde_json::from_str(include_str!("plans/scoped_lexical_v2.json"))
        .expect("a shipped plan reads: a test holds it")
});

/// Opt-in fusion of the core reads and any installed physics and graph arms.
static PROGRAM_SYNTH_V4: LazyLock<Plan> = LazyLock::new(|| {
    serde_json::from_str(include_str!("plans/program_synth_v4.json"))
        .expect("a shipped plan reads: a test holds it")
});

/// The names accepted by [`shipped`].
pub const SHIPPED_NAMES: &[&str] = &[
    "exact",
    "unicode_v3",
    "scoped_lexical_v1",
    "scoped_lexical_v2",
    "program_synth_v4",
    "medium",
];

/// The plans shipped by name, including `medium`, the one effort asked by name too.
pub fn shipped(name: &str) -> Option<&'static Plan> {
    if name == "program_synth_v4" {
        return Some(&PROGRAM_SYNTH_V4);
    }
    let plans = [
        &*EXACT,
        &*UNICODE_V3,
        &*SCOPED_LEXICAL_V1,
        &*SCOPED_LEXICAL_V2,
        of_effort(Effort::Medium),
    ];
    plans.into_iter().find(|plan| plan.name == name)
}

/// The plan an effort is.
pub fn of_effort(effort: Effort) -> &'static Plan {
    &OF_EFFORT[effort as usize]
}

/// The shipped plan that answers an ask at this effort where nobody names one and no leg can read by a vector. `None`: the
/// effort's own does. The Setting `recall.effort.plans` stands before it.
pub fn without_vectors(effort: Effort) -> Option<&'static Plan> {
    (effort == Effort::Medium).then(|| &*UNICODE_V3)
}

/// What a plan costs as it is written.
pub fn price(plan: &Plan) -> Price {
    let mut price = Price::default();
    for round in &plan.rounds {
        price.reads += round.gather.len() as u32;
        match &round.process {
            Process::Program(_)
            | Process::ProgramShown { .. }
            | Process::ProgramShownMore { .. } => price.programs += 1,
            Process::Block(_) => {}
            Process::Fixed(decision) => {
                let asks = |operation: &&Operation| matches!(operation, Operation::Rerank { .. });
                price.model_calls += decision.operations.iter().filter(asks).count() as u32;
            }
        }
    }
    price
}
