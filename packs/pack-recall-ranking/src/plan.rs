//! The plan of one ask, as data: which reads are made, in what order and how far, and what is done with what they
//! found. A plan is a list of rounds. In each, GATHER makes its legs, whose finds join the set by union; then PROCESS
//! answers two things: the operations on the set, and what comes next.
//!
//! The five efforts are plans too (`plans/*.json`, [`Plan::of_effort`]). A number a plan does not say is the Setting's.
//! No plan holds or names what its asker may see: the act's view is the core's, and every row a leg names is read again
//! through it.

use crate::effort_plan::Effort;
use crate::forms::TimeWindow;
use core_pack_api::base::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    /// What people and agents call it.
    pub name: String,
    pub rounds: Vec<Round>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Round {
    /// None: the process is asked over the set as it stands (at the start: over nothing, to say what to read).
    #[serde(default)]
    pub gather: Vec<Leg>,
    pub process: Process,
}

/// One read of a round. What it leaves out is the ask's own. A read that needs what the ask does not hold (a vector, a
/// window, a seed) is not made, as before.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Leg {
    /// A read verb that answers `recall.form.arm_rows`: this pack's own, or any other pack's.
    pub read: Name,
    /// What a program knows its finds by. Empty: the name of the read. No two legs of a round share one.
    #[serde(default)]
    pub named: String,
    #[serde(default)]
    pub question: Option<String>,
    #[serde(default)]
    pub kinds: Vec<Name>,
    /// Only rows inside one of these places; empty: wherever the ask looks. It narrows and never widens.
    #[serde(default)]
    pub inside: Vec<Place>,
    #[serde(default)]
    pub seeds: Vec<RowKey>,
    #[serde(default)]
    pub window: Option<TimeWindow>,
    /// The leg's budget: how many rows it hands on at most; `None` or 0: as many as today's reads do.
    #[serde(default)]
    pub rows: Option<u32>,
    /// What this list counts for in the blend, in thousandths. `None`: 1000.
    #[serde(default)]
    pub weight: Option<u32>,
    /// What only this read understands, in its own words (`links` of the walk).
    #[serde(default)]
    pub with: BTreeMap<String, String>,
}

impl Leg {
    pub fn name(&self) -> &str {
        if self.named.is_empty() {
            self.read.as_str()
        } else {
            &self.named
        }
    }
}

/// A process is known in advance or is logic. A step that asks a model comes as a value at the end.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Process {
    Fixed(Decision),
    Program(ProgramStep),
}

/// The two outputs of a process.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub operations: Vec<Operation>,
    pub next: Next,
}

/// A program of Code Mode, in JavaScript, that only reads. Its input is [`ProgramAsked`] as JSON; it ends by
/// `finish(<a Decision as JSON>)`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgramStep {
    pub code: String,
    /// The read verbs it calls itself.
    #[serde(default)]
    pub calls: Vec<Name>,
    /// Numbers, words and places beside the code, so that a change of one is no change of the logic.
    #[serde(default)]
    pub values: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProgramAsked {
    pub question: String,
    /// The first round is 1.
    pub round: u32,
    pub now_ms: u64,
    pub values: BTreeMap<String, String>,
    pub rows: Vec<RowAsked>,
}

/// One row of the set, as the asker is given it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RowAsked {
    /// Its number in this input: what an order names.
    pub n: u32,
    pub kind: Name,
    pub place: Place,
    pub text: String,
    /// A record's fields; empty for a row that has none.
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
}

/// What is done with the set, one after another.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Operation {
    /// The floors of evidence (`recall.floor`): a row with too little is withheld and counted; where nothing is left
    /// that bears on the question, the reply abstains.
    Floors,
    /// Where the finds leave room, the rows nearest now, below them. `both_clocks`: both of a row's clocks meet now.
    NearestNow { both_clocks: bool },
    /// The blend of the lists, recency and decay into one score. A weight said here (thousandths) stands before
    /// `recall.blend.w`.
    Blend {
        #[serde(default)]
        weights: BTreeMap<String, u32>,
    },
    /// The best `rows` reordered by the reranking model. No such stage is started yet, and the reply says so (G41).
    Rerank { rows: u32 },
    /// An order given row by row, as a program gives one. A row it leaves out is not served.
    Order { rows: Vec<Ranked> },
    /// At most `rows`; `None`: as many as asked. A number the caller said wins. Where the ask has its rows spread over
    /// time (`AskArgs::spread_stretches`), the last cut is made of the rows so spread.
    Cut { rows: Option<u32> },
    /// The reader's budget, best first; `tokens` never passes the budget in force. A row too long to serve whole is
    /// served as its passage (`recall.passage_tokens`).
    Pack { tokens: Option<u64> },
    /// What is served stands in the order of its time.
    ByTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ranked {
    /// The row's number (`RowAsked::n`), from 0.
    pub row: u32,
    pub score: f32,
    /// The moment `ByTime` puts it at; `None`: when it occurred, else when the vault learned it.
    #[serde(default)]
    pub at: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Next {
    /// The set as it stands is the answer.
    Return,
    /// There is no answer: the reply abstains.
    Nothing,
    /// The next round of the plan (after the last one, the last again). `gather`: these legs in place of its own.
    Again {
        #[serde(default)]
        gather: Option<Vec<Leg>>,
    },
}

/// What a plan costs as it is written. A program may ask for more reads than are written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Price {
    pub reads: u32,
    pub programs: u32,
    pub model_calls: u32,
}

/// The caller's word in `recall.ask`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PlanAsked {
    /// A saved plan; `version` `None`: its newest.
    Saved { plan: Id, version: Option<u32> },
    /// A plan written out in the call and kept nowhere: how one is tried before it is saved.
    Written(Plan),
}

/// The plan a reply was made by. A reply made by an effort's own plan carries none.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlanRan {
    pub name: String,
    pub version: Option<PlanVersion>,
    pub legs: Vec<LegMade>,
    /// The leg that was refused, or the step for which the effort's own plan answered instead.
    pub not_run: Vec<NotRun>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanVersion {
    pub plan: Id,
    pub version: u32,
    /// The record that holds exactly this version.
    pub row: RowKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegMade {
    pub round: u32,
    pub leg: String,
    pub hits: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotRun {
    pub round: u32,
    /// The leg's name, or `process`.
    pub step: String,
    pub word: Name,
}

const WEIGHTS: [&str; 5] = ["confidence", "gravity", "recency", "relevance", "salience"];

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

impl Plan {
    /// The plan an effort is.
    pub fn of_effort(effort: Effort) -> &'static Plan {
        &OF_EFFORT[effort as usize]
    }

    /// What does not hold together, and where; it is said before anything is read.
    pub fn check(&self) -> Result<(), String> {
        let Some(last) = self.rounds.last() else {
            return Err("a plan has at least one round".into());
        };
        if matches!(
            &last.process,
            Process::Fixed(Decision {
                next: Next::Again { .. },
                ..
            })
        ) {
            return Err(format!(
                "round {}: the last round goes again and nothing in it can end it: a fixed process there ends in Return or Nothing",
                self.rounds.len()
            ));
        }
        for (n, round) in (1..).zip(&self.rounds) {
            legs_hold(&round.gather).map_err(|why| format!("round {n}: {why}"))?;
            if let Process::Fixed(decision) = &round.process {
                decision
                    .check()
                    .map_err(|why| format!("round {n}: {why}"))?;
            }
        }
        Ok(())
    }

    /// The decision a plan ends by, where it is known in advance: the first that does not go again. After a program,
    /// which may end the plan itself, none is known.
    pub fn end(&self) -> Option<&Decision> {
        for round in &self.rounds {
            match &round.process {
                Process::Program(_) => return None,
                Process::Fixed(decision) if !matches!(decision.next, Next::Again { .. }) => {
                    return Some(decision);
                }
                Process::Fixed(_) => {}
            }
        }
        None
    }

    /// How many rows the plan itself says to serve: the last [`Operation::Cut`] of the decision it ends by.
    pub fn rows(&self) -> Option<u32> {
        let cuts = self.end()?.operations.iter().filter_map(|operation| {
            if let Operation::Cut { rows } = operation {
                Some(*rows)
            } else {
                None
            }
        });
        cuts.last().flatten()
    }

    pub fn price(&self) -> Price {
        let mut price = Price::default();
        for round in &self.rounds {
            price.reads += round.gather.len() as u32;
            match &round.process {
                Process::Program(_) => price.programs += 1,
                Process::Fixed(decision) => {
                    let asks =
                        |operation: &&Operation| matches!(operation, Operation::Rerank { .. });
                    price.model_calls += decision.operations.iter().filter(asks).count() as u32;
                }
            }
        }
        price
    }
}

impl Decision {
    /// Asked of a fixed process with its plan, and of what a program answered before any of it is done.
    pub fn check(&self) -> Result<(), String> {
        for operation in &self.operations {
            if let Operation::Blend { weights } = operation
                && let Some(name) = weights
                    .keys()
                    .find(|name| !WEIGHTS.contains(&name.as_str()))
            {
                return Err(format!(
                    "the blend has no weight named {name}: {}",
                    WEIGHTS.join(", ")
                ));
            }
        }
        match &self.next {
            Next::Again { gather: Some(legs) } => legs_hold(legs),
            _ => Ok(()),
        }
    }
}

fn legs_hold(legs: &[Leg]) -> Result<(), String> {
    let mut names = BTreeSet::new();
    match legs.iter().find(|leg| !names.insert(leg.name())) {
        Some(twice) => Err(format!(
            "two legs are named {}: give one of them a name of its own (`named`)",
            twice.name()
        )),
        None => Ok(()),
    }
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
            let plan = Plan::of_effort(effort);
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
            let price = plan.price();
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
}
