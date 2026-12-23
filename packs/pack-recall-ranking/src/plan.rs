//! The plan of one ask, as data: which reads are made, in what order and how far, and what is done with what they
//! found. A plan is a list of rounds. In each, GATHER makes its legs, whose finds join the set by union; then PROCESS
//! answers two things: the operations on the set, and what comes next.
//!
//! The five efforts are plans too (`plans/*.json`, [`of_effort`]), and one more is shipped beside them under its own name
//! ([`shipped`]). A number a plan does not say is the Setting's.
//! No plan holds or names what its asker may see: the act's view is the core's, and every row a leg names is read again
//! through it. A step known in advance is data; one that has to think is a small program ([`ProgramStep`]).

use crate::effort_plan::Effort;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// The plan as an ask hands it in and a reply tells it, written once in the crate `forms-recall-ranking`.
pub use forms_recall_ranking::{
    Decision, Leg, LegMade, Next, NotRun, Operation, Plan, PlanAsked, PlanRan, PlanVersion,
    Process, ProgramStep, Ranked, Round, Span,
};

/// The input of a program of a plan ([`ProgramStep`]), as JSON.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProgramAsked {
    pub question: String,
    /// The first round is 1.
    pub round: u32,
    pub now_ms: u64,
    pub values: BTreeMap<String, String>,
    pub rows: Vec<RowAsked>,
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

/// The plan shipped beside the efforts' own under `name`: there is one, `exact`.
pub fn shipped(name: &str) -> Option<&'static Plan> {
    (EXACT.name == name).then(|| &*EXACT)
}

/// The plan an effort is.
pub fn of_effort(effort: Effort) -> &'static Plan {
    &OF_EFFORT[effort as usize]
}

/// What a plan costs as it is written.
pub fn price(plan: &Plan) -> Price {
    let mut price = Price::default();
    for round in &plan.rounds {
        price.reads += round.gather.len() as u32;
        match &round.process {
            Process::Program(_) | Process::ProgramShown { .. } => price.programs += 1,
            Process::Fixed(decision) => {
                let asks = |operation: &&Operation| matches!(operation, Operation::Rerank { .. });
                price.model_calls += decision.operations.iter().filter(asks).count() as u32;
            }
        }
    }
    price
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arms;
    use crate::effort_plan::{EffortProfile, NowAnchor, plan_reads};

    fn read(plan: &str) -> Plan {
        serde_json::from_str(plan).expect("the plan reads")
    }

    /// The five plans are one round each, known in advance, and say the numbers of the old table of efforts.
    #[test]
    fn each_efforts_plan_holds_and_says_what_the_table_of_efforts_says() {
        for effort in Effort::ALL {
            let plan = of_effort(effort);
            assert_eq!((plan.name.as_str(), plan.check()), (effort.name(), Ok(())));
            let decision = plan.end().expect("no program in it");
            assert_eq!((plan.rounds.len(), &decision.next), (1, &Next::Return));
            let table = plan_reads(effort, EffortProfile::today(effort), false, 7, 0);
            let walk = plan.rounds[0]
                .gather
                .iter()
                .find(|leg| leg.read == arms::WALK);
            let links = walk.map(|leg| leg.with["links"].parse().expect("a number"));
            assert_eq!(links, table.seed_walk_depth, "{}", plan.name);
            let (mut now, mut rerank) = (None, None);
            for operation in &decision.operations {
                match operation {
                    Operation::NearestNow { both_clocks } => {
                        now = Some(NowAnchor::of(*both_clocks, 7, 0));
                    }
                    Operation::Rerank { rows } => rerank = Some(*rows as usize),
                    _ => {}
                }
            }
            assert_eq!((now, rerank), (table.now_anchor, table.rerank_block));
            let price = price(plan);
            let asks_a_model = u32::from(effort.reranks());
            assert_eq!((price.programs, price.model_calls), (0, asks_a_model));
        }
    }

    #[test]
    fn a_plan_says_the_rows_of_the_decision_it_ends_by() {
        let plan = |last: &str| {
            read(&format!(
                r#"{{"name": "p", "rounds": [
                    {{"process": {{"Fixed": {{"operations": [{{"Cut": {{"rows": 3}}}}], "next": {{"Again": {{}}}}}}}}}},
                    {{"process": {{"Fixed": {{"operations": [{last}], "next": "Return"}}}}}}]}}"#
            ))
        };
        assert_eq!(
            plan(r#"{"Cut": {"rows": 9}}, {"Cut": {"rows": 7}}"#).rows(),
            Some(7)
        );
        assert_eq!(plan(r#"{"Cut": {"rows": null}}"#).rows(), None);
        assert_eq!(
            plan("").rows(),
            None,
            "a cut between two rounds is not the reply's"
        );
        let mut after_a_program = plan(r#"{"Cut": {"rows": 7}}"#);
        let program = r#"{"process": {"Program": {"code": "finish(null)"}}}"#;
        after_a_program.rounds[0] = serde_json::from_str(program).expect("the round reads");
        assert_eq!(after_a_program.rows(), None, "the program may end it");
    }

    /// What an agent is shown (`PACK.md`) is a plan it can hand in.
    #[test]
    fn the_plan_an_agent_is_shown_reads_and_holds() {
        let shown = include_str!("../PACK.md")
            .split("```")
            .nth(1)
            .expect("PACK.md shows a plan");
        let shown = shown.trim_start_matches("json");
        match serde_json::from_str(shown).expect("the plan reads") {
            PlanAsked::Written(plan) => assert_eq!(plan.check(), Ok(())),
            saved => panic!("a plan written out: {saved:?}"),
        }
    }

    /// The plan shipped beside the efforts' own holds together, and is one round whose step is a program: what it does is
    /// shown where it runs (`tests/any_read_is_a_leg.rs`).
    #[test]
    fn the_plan_shipped_by_name_holds_and_its_step_is_a_program() {
        let plan = shipped("exact").expect("it is shipped");
        assert_eq!(plan.check(), Ok(()));
        let price = price(plan);
        assert_eq!(
            (plan.rounds.len(), price.programs, price.model_calls),
            (1, 1, 0)
        );
        assert_eq!(shipped("light"), None, "an effort is asked by its own word");
    }

    /// That no row holds what was asked for is a program's to say.
    #[test]
    fn a_fixed_process_does_not_say_that_nothing_holds_what_was_asked_for() {
        let fixed = r#"{"process": {"Fixed": {"operations": [], "next": "NoExactHit"}}}"#;
        let plan = read(&format!(r#"{{"name": "p", "rounds": [{fixed}]}}"#));
        let why = plan.check().expect_err("it does not hold together");
        assert!(why.starts_with("round 1: a fixed process"), "{why}");
    }
}
