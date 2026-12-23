//! A plan run against the stand-in of the core (`stand_in_tests`), for what a real vault does not show: that nothing
//! was read, where an act stood in its deadline, and what the vault's own embedder was asked.

use super::ask::ask;
use super::stand_in_tests::{NoRows, Records, cx, id, place};
use crate::forms::{AskArgs, Mark, Reply, Signal, Why};
use crate::plan::{LegMade, PlanAsked};
use crate::words;
use core_pack_api::base::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{MemoryCalls, TABLE_RECORD};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{BlobHash, ByteRange, Row, RowKey, Stamp, View};
use core_pack_api::{BoundEnvelope, CoreCalls, InnerCall, PortAnswer, PortCall};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

/// The stand-in's rows under a core that counts how often its Memory is asked, each a millisecond of the act, and keeps
/// the words its embedder is asked for.
struct Core {
    rows: Records,
    reads: Cell<u64>,
    embedded: RefCell<Vec<String>>,
}

impl CoreCalls for Core {
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        self.rows.call_verb(verb, input)
    }
    fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
        self.rows.stage_blob(bytes)
    }
    fn read_blob(
        &self,
        view: &dyn View,
        row: &RowKey,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        self.rows.read_blob(view, row, hash, range)
    }
    fn fill_outcome(&self, call: &PortCall) -> Option<PortAnswer> {
        self.rows.fill_outcome(call)
    }
    fn call_port(&self, call: &PortCall, ask: &[u8], bound: Option<&BoundEnvelope>) -> PortAnswer {
        self.rows.call_port(call, ask, bound)
    }
    fn memory(&self) -> &dyn MemoryCalls {
        self.reads.set(self.reads.get() + 1);
        &self.rows
    }
    fn question_vector(&self, question: &str, _within_ms: u64) -> Option<(Vec<f32>, Id)> {
        self.embedded.borrow_mut().push(question.into());
        Some((vec![1.0], id(b"the embedder's space")))
    }
    fn act_spent_micros(&self) -> Result<u64, Refusal> {
        Ok(self.reads.get() * 1_000)
    }
}

/// "heron" asked by the plan of these rounds, of a core with three records.
fn asked(rounds: Value, args: AskArgs) -> (Result<Reply, Refusal>, Core) {
    let of = id(b"a writer");
    let record = |n: u8| {
        let (who, when, basis, machine) = (of, Moment(1_000), of, of);
        let stamp = Stamp {
            who,
            when,
            basis,
            machine,
        };
        let row = Row::new(Name::new("memory.record"), place(), stamp, Vec::new());
        (RowKey::new(TABLE_RECORD, vec![n]), row)
    };
    let rows = Records::handing(BTreeMap::new(), (0..3).map(record).collect());
    let core = Core {
        rows,
        reads: Cell::new(0),
        embedded: RefCell::default(),
    };
    let plan = json!({ "Written": { "name": "mine", "rounds": rounds } });
    let plan: PlanAsked = serde_json::from_value(plan).expect("a plan reads");
    let args = AskArgs {
        question: "heron".into(),
        plan: Some(plan),
        ..args
    };
    (ask(&cx(), &NoRows, &core, &args, None), core)
}

fn fixed(gather: Value, next: Value) -> Value {
    json!({ "gather": gather, "process": { "Fixed": { "operations": [], "next": next } } })
}

#[test]
fn a_plan_that_does_not_hold_together_is_refused_with_its_round_and_its_reason_and_nothing_is_read()
{
    let words = || json!({ "read": "recall.arm.words" });
    let walk = |links: &str| json!({ "read": "recall.arm.walk", "with": { "links": links } });
    let (again, ends) = (|| json!({ "Again": {} }), || json!("Return"));
    let twice = [
        fixed(json!([words()]), again()),
        fixed(json!([words(), words()]), ends()),
    ];
    for (rounds, said) in [
        (json!(twice), "round 2: two legs are named recall.arm.words"),
        (
            json!([fixed(json!([words()]), again())]),
            "round 1: the last round goes again",
        ),
        (json!([]), "at least one round"),
        (
            json!([fixed(json!([walk("three")]), ends())]),
            "round 1: the leg recall.arm.walk: links",
        ),
    ] {
        let (answer, core) = asked(rounds, AskArgs::default());
        let refusal = answer.expect_err("the plan is refused");
        assert_eq!(refusal.word, words::PLAN_UNFIT, "{refusal:?}");
        assert!(refusal.why.contains(said), "{said}: {refusal:?}");
        assert_eq!(core.reads.get(), 0, "{said}: nothing was read");
    }
}

/// Past the deadline no leg starts and no program: what was gathered goes through the operations of the effort's own
/// plan, whose blend this plan does not name, and the reply is partial.
#[test]
fn past_the_deadline_no_leg_and_no_program_starts_and_the_efforts_own_operations_answer() {
    let first = fixed(
        json!([{ "read": "recall.arm.words" }]),
        json!({ "Again": {} }),
    );
    let leg = fixed(
        json!([{ "read": "recall.arm.words", "named": "again" }]),
        json!("Return"),
    );
    let program = json!({ "process": { "Program": { "code": "finish(null)" } } });
    for second in [leg, program] {
        let past = AskArgs {
            deadline_ms: Some(1),
            ..AskArgs::default()
        };
        let reply = asked(json!([first, second]), past).0.expect("a reply");
        assert_eq!(
            (reply.mark, reply.rows.len()),
            (Mark::Partial, 3),
            "{reply:?}"
        );
        assert_eq!(reply.why, [Why::Deadline { deadline_ms: 1 }]);
        assert!(
            reply.rows[0]
                .parts
                .iter()
                .any(|part| part.signal == Signal::Fused),
            "{reply:?}"
        );
        let ran = reply.plan.expect("the plan the caller handed in");
        let made = LegMade {
            round: 1,
            leg: "recall.arm.words".into(),
            hits: 3,
        };
        assert_eq!((ran.legs, ran.not_run), (vec![made], vec![]));
    }
}

/// Where the ask hands in no vector the vault's own embedder makes one of the words each leg asks by, the same words once;
/// a vector handed in is of the ask's own words, and no leg reads by another beside it.
#[test]
fn a_leg_reads_by_the_vector_the_vaults_embedder_makes_of_its_words() {
    let leg = |named: &str, question: Value| {
        let read = "recall.arm.vector";
        json!({ "read": read, "named": named, "question": question })
    };
    let legs = json!([
        leg("the ask's", json!(null)),
        leg("own", json!("otter")),
        leg("again", json!("otter"))
    ]);
    let given = AskArgs {
        vector: Some(vec![0.5]),
        ..AskArgs::default()
    };
    for (args, embedded, made) in [
        (
            AskArgs::default(),
            vec!["heron", "otter"],
            vec!["the ask's", "own", "again"],
        ),
        (given, vec![], vec!["the ask's"]),
    ] {
        let (reply, core) = asked(json!([fixed(legs.clone(), json!("Return"))]), args);
        let ran = reply.expect("a reply").plan.expect("the plan handed in");
        let legs: Vec<&str> = ran.legs.iter().map(|made| made.leg.as_str()).collect();
        assert_eq!(
            (core.embedded.into_inner(), legs),
            (embedded.into_iter().map(String::from).collect(), made)
        );
    }
}
