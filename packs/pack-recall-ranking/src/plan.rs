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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arms;
    use crate::effort_plan::{EffortProfile, NowAnchor, plan_reads};

    fn read(plan: &str) -> Plan {
        serde_json::from_str(plan).expect("the plan reads")
    }

    /// The five plans keep the old table's walks and time anchors, but request no model stage.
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
            assert_eq!((now, rerank), (table.now_anchor, None));
            let price = price(plan);
            assert_eq!((price.programs, price.model_calls), (0, 0));
        }
    }

    #[test]
    fn shipped_plans_no_stub_rerank_for_high_xhigh_max_and_custom_plan_still_prices() {
        for effort in Effort::ALL {
            let plan = of_effort(effort);
            for round in &plan.rounds {
                if let Process::Fixed(decision) = &round.process {
                    for operation in &decision.operations {
                        assert!(!matches!(operation, Operation::Rerank { .. }), "{effort:?}");
                    }
                }
            }
            assert_eq!(price(plan).model_calls, 0, "{effort:?}");
        }

        let custom = read(
            r#"{"name": "custom", "rounds": [{"process": {"Fixed": {
                "operations": [{"Rerank": {"rows": 30}}], "next": "Return"
            }}}]}"#,
        );
        let decision = custom.end().expect("a fixed decision");
        assert_eq!(decision.operations, [Operation::Rerank { rows: 30 }]);
        assert_eq!(price(&custom).model_calls, 1);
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

    /// `unicode_v3` is one round: these two legs, and a block that is shown 1,200 characters of each row and is said every
    /// value it goes by.
    #[test]
    fn unicode_v3_is_shipped_with_the_legs_it_was_tested_with() {
        let plan = shipped("unicode_v3").expect("it is shipped");
        assert_eq!(plan.check(), Ok(()));
        let [round] = plan.rounds.as_slice() else {
            panic!("one round: {plan:?}")
        };
        let leg = |leg: &Leg| (leg.name().to_owned(), leg.read.clone(), leg.rows);
        let legs: Vec<_> = round.gather.iter().map(leg).collect();
        let (words, time) = (arms::WORDS, arms::TIME);
        assert_eq!(
            legs,
            [("w".into(), words, Some(80)), ("t".into(), time, Some(20))]
        );
        let Process::Block(block) = &round.process else {
            panic!("a block that is shown a part of each row: {round:?}")
        };
        assert_eq!(
            (block.characters, crate::blocks::check(block)),
            (1_200, Ok(()))
        );
    }

    /// Where no vector can be read by, medium alone is answered by another plan than its own.
    #[test]
    fn without_vectors_medium_alone_is_answered_by_unicode_v3() {
        for effort in Effort::ALL {
            let plan = without_vectors(effort).map(|plan| plan.name.as_str());
            let named = (effort == Effort::Medium).then_some("unicode_v3");
            assert_eq!(plan, named, "{effort:?}");
        }
    }

    /// The plan of `medium` is asked by name, and it is the effort's own; no other effort's is.
    #[test]
    fn of_the_efforts_medium_alone_is_shipped_by_name() {
        for effort in Effort::ALL {
            let own = (effort == Effort::Medium).then(|| of_effort(effort));
            assert_eq!(shipped(effort.name()), own);
        }
    }

    /// Where the caller said no budget a program is told, to the letter, what it was before there was a field for one.
    #[test]
    fn a_program_is_told_nothing_of_a_budget_nobody_said() {
        let before = r#"{"question":"heron","round":1,"now_ms":7,"values":{},"rows":[]}"#;
        let asked: ProgramAsked = serde_json::from_str(before).expect("it reads");
        assert_eq!(asked.reader_tokens, None);
        assert_eq!(serde_json::to_string(&asked).expect("plain data"), before);
    }

    /// Named twice, a thing would be of two numbers of rows.
    #[test]
    fn a_program_names_what_more_it_is_shown_once() {
        let naming = |more: &str| {
            let program = format!(r#"{{"more": [{more}], "program": {{"code": ""}}}}"#);
            let round = format!(r#"{{"process": {{"ProgramShownMore": {program}}}}}"#);
            read(&format!(r#"{{"name": "p", "rounds": [{round}]}}"#)).check()
        };
        let links = r#"{"name": "links"}"#;
        assert_eq!(
            naming(&format!(r#"{links}, {{"name": "vectors"}}"#)),
            Ok(())
        );
        let twice = naming(&format!(r#"{links}, {{"name": "links", "rows": 3}}"#));
        assert_eq!(twice, Err("round 1: the program names links twice".into()));
    }

    /// That no row holds what was asked for is a program's to say.
    #[test]
    fn a_fixed_process_does_not_say_that_nothing_holds_what_was_asked_for() {
        let fixed = r#"{"process": {"Fixed": {"operations": [], "next": "NoExactHit"}}}"#;
        let plan = read(&format!(r#"{{"name": "p", "rounds": [{fixed}]}}"#));
        let why = plan.check().expect_err("it does not hold together");
        assert!(why.starts_with("round 1: a fixed process"), "{why}");
    }

    #[test]
    fn program_synth_v4_is_opt_in_with_two_checked_blocks() {
        let name = "program_synth_v4";
        assert!(SHIPPED_NAMES.contains(&name));
        let plan = shipped(name).unwrap();
        assert_eq!(plan.name, name);
        assert_eq!(plan.check(), Ok(()));
        assert_eq!(plan.rounds.len(), 2);
        for (round, expand) in plan.rounds.iter().zip(["true", "false"]) {
            let Process::Block(step) = &round.process else {
                panic!("expected a built-in block")
            };
            assert_eq!(step.name, crate::blocks::PROGRAM_SYNTH_V4);
            assert_eq!(step.characters, 4096);
            assert_eq!(crate::blocks::check(step), Ok(()));
            assert_eq!(step.values["r2_enabled"], expand);
            assert_eq!(step.values["submodular_enabled"], "true");
        }
    }

    /// `scoped_lexical_v2` is shipped beside `scoped_lexical_v1` with the same round-1 legs and a valid block.
    #[test]
    fn scoped_lexical_v2_is_shipped_with_its_round1_legs_and_block() {
        let plan = shipped("scoped_lexical_v2").expect("it is shipped");
        assert_eq!(plan.check(), Ok(()));
        assert!(SHIPPED_NAMES.contains(&"scoped_lexical_v2"));
        let [round] = plan.rounds.as_slice() else {
            panic!("one round: {plan:?}")
        };
        let leg = |leg: &Leg| (leg.name().to_owned(), leg.read.clone(), leg.rows);
        let legs: Vec<_> = round.gather.iter().map(leg).collect();
        assert_eq!(
            legs,
            [
                ("w".into(), arms::WORDS, Some(200)),
                ("t".into(), arms::TIME, Some(20)),
            ]
        );
        let Process::Block(block) = &round.process else {
            panic!("a block: {round:?}")
        };
        assert_eq!(
            (block.characters, crate::blocks::check(block)),
            (65_536, Ok(()))
        );
        assert_eq!(
            block.values.get("allow_text_mentions").map(String::as_str),
            Some("false")
        );
        assert_eq!(
            block.values.get("hop_seeds").map(String::as_str),
            Some("15")
        );
        assert_eq!(block.values.get("hop_rows").map(String::as_str), Some("60"));
    }
}
