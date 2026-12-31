//! An ask that hands in its plan as data (`pack_recall_ranking::plan`), in a real vault through the base host and the
//! Gate: the calls are those of the shared harness (`set_up.rs`).

use crate::set_up::*;
use core_gate::types::CallAnswer;
use core_pack_api::base::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value as Set;
use core_pack_api::rows::memory::{
    Filter, Found, Hit, MemoryCalls, NewRecord, Query, RecordId, Seen, WriteContext,
};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, KindDecl, Row, RowKey, View};
use core_pack_api::{ActInput, BoundEnvelope, CoreCalls, InnerCall, PortAnswer, PortCall};
use pack_recall_ranking::forms::{
    AskArgs, Cut, CutWhy, Mark, ModelStage, PlanSaveArgs, PlanSaved, Reply, ServedText, Signal,
    Step, StepArgs, Why,
};
use pack_recall_ranking::plan::{LegMade, NotRun, PlanAsked, PlanRan};
use pack_recall_ranking::{
    FLOOR_STRONG, FLOOR_WEAK, body, declaration, floor_pair, keys, verbs, words,
};
use proofs_host::linking_pack::{link, node};
use proofs_host::models::id;
use proofs_host::{Build, Steered, Steps, Vault, decode, done, refused};
use serde_json::{Value, json};
use std::cell::Cell;

const TODAY: u64 = 1_797_984_000_000;
const DAY: u64 = 86_400_000;

/// `question` asked at medium by the plan of these rounds, written out in the call as an agent writes it.
fn by(question: &str, rounds: Value) -> AskArgs {
    let plan = json!({ "Written": { "name": "mine", "rounds": rounds } });
    AskArgs {
        question: question.into(),
        effort: Some("medium".into()),
        plan: Some(serde_json::from_value(plan).expect("a plan reads")),
        ..AskArgs::default()
    }
}

/// One round that makes these legs, does these operations and answers.
fn once(gather: Value, operations: Value) -> Value {
    json!([{ "gather": gather, "process": { "Fixed": { "operations": operations, "next": "Return" } } }])
}

/// A round that makes these legs, does these operations and goes where `next` says.
fn round(gather: Value, operations: Value, next: Value) -> Value {
    let fixed = json!({ "operations": operations, "next": next });
    json!({ "gather": gather, "process": { "Fixed": fixed } })
}

fn words_alone(operations: Value) -> Value {
    once(json!([{ "read": "recall.arm.words" }]), operations)
}

fn served(reply: &Reply) -> Vec<&RowKey> {
    reply.rows.iter().map(|row| &row.key).collect()
}

fn made(round: u32, leg: &str, hits: u32) -> LegMade {
    LegMade {
        round,
        leg: leg.into(),
        hits,
    }
}

fn ran(reply: &Reply) -> &PlanRan {
    reply
        .plan
        .as_ref()
        .expect("the reply names the plan it was asked by")
}

/// Four rows, each linked to the next, written a month before the ask, so that none is among the rows nearest now.
fn chain() -> (Vault, [RowKey; 4]) {
    let mut vault = opened_with_links();
    vault.machine.at(TODAY - 30 * DAY);
    let nodes = [
        ("n1", "a heron by the weir"),
        ("n2", "the old mill"),
        ("n3", "the orchard gate"),
        ("n4", "a barn"),
    ];
    let rows = nodes.map(|(origin, label)| node(&mut vault, origin, label, home()));
    for ends in rows.windows(2) {
        link(&mut vault, &ends[0], &ends[1], home());
    }
    vault.machine.at(TODAY);
    (vault, rows)
}

/// One step of the Owner's loop.
fn step(vault: &mut Vault, handle: Option<Vec<u8>>, step: Step) -> Reply {
    let args = postcard::to_allocvec(&StepArgs { handle, step }).expect("plain data");
    let frame = ActInput {
        place: Some(home()),
        args,
        ..ActInput::default()
    };
    match vault.call(None, verbs::STEP, frame, home()) {
        CallAnswer::Done { output, .. } => decode(&output),
        other => panic!("the step was not answered: {other:?}"),
    }
}

/// [`opened`] with the pack's body behind `steps`.
fn opened_behind(steps: &Steps) -> Vault {
    let body = Steered::new(body(), steps.clone());
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body));
    vault.install(&declaration());
    vault
}

/// The next call of `verb` runs over a core that finds `near` by any vector, and whose embedder says `embedded`.
fn script(steps: &Steps, verb: Name, near: &[(RowKey, f32)], embedded: Option<(Vec<f32>, Id)>) {
    let near = near.to_vec();
    steps.next(verb, move |call| {
        let core = Scripted {
            core: call.core,
            near,
            embedded,
            late: Cell::new(false),
        };
        let mut call = call;
        call.core = &core;
        call.answer()
    });
}

/// The vault's own core, but for what no vault of the laboratory has: what a read by a vector finds, best first, and an
/// embedder, which is asked until every deadline is past.
struct Scripted<'a> {
    core: &'a dyn CoreCalls,
    near: Vec<(RowKey, f32)>,
    embedded: Option<(Vec<f32>, Id)>,
    late: Cell<bool>,
}

impl CoreCalls for Scripted<'_> {
    fn question_vector(&self, _question: &str, _within_ms: u64) -> Option<(Vec<f32>, Id)> {
        self.late.set(true);
        self.embedded.clone()
    }
    fn act_spent_micros(&self) -> Result<u64, Refusal> {
        Ok(if self.late.get() { u64::MAX } else { 0 })
    }
    fn memory(&self) -> &dyn MemoryCalls {
        self
    }
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        self.core.call_verb(verb, input)
    }
    fn call_port(&self, call: &PortCall, ask: &[u8], bound: Option<&BoundEnvelope>) -> PortAnswer {
        self.core.call_port(call, ask, bound)
    }
    fn fill_outcome(&self, call: &PortCall) -> Option<PortAnswer> {
        self.core.fill_outcome(call)
    }
    fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
        self.core.stage_blob(bytes)
    }
    fn read_blob(
        &self,
        view: &dyn View,
        row: &RowKey,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        self.core.read_blob(view, row, hash, range)
    }
}

impl MemoryCalls for Scripted<'_> {
    fn plain_search(&self, view: &dyn View, query: &Query) -> Vec<Found> {
        if query.vector.is_none() {
            return self.core.memory().plain_search(view, query);
        }
        let found = |(key, score): &(RowKey, f32)| {
            let row = self.read_row(view, key)?;
            let hit = Hit {
                row: key.clone(),
                score: *score,
            };
            Some(Found { hit, row })
        };
        self.near.iter().filter_map(found).collect()
    }
    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
        self.core.memory().read_row(view, key)
    }
    fn read_rows(&self, view: &dyn View, table: &Name, of: &Filter, limit: usize) -> Vec<Seen> {
        self.core.memory().read_rows(view, table, of, limit)
    }
    fn put_record(
        &self,
        view: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        new: NewRecord,
    ) -> Result<(RecordId, Batch), Refusal> {
        self.core.memory().put_record(view, kind, cx, new)
    }
    fn archive(&self, view: &dyn View, cx: &WriteContext, key: &RowKey) -> Result<Batch, Refusal> {
        self.core.memory().archive(view, cx, key)
    }
}

#[test]
fn the_same_question_reaches_as_far_as_the_plan_handed_in_says() {
    let (mut vault, [a, b, c, d]) = chain();
    let own = AskArgs {
        effort: Some("medium".into()),
        ..light("heron")
    };
    let plain = ask(&mut vault, &own);
    assert_eq!(
        (served(&plain), &plain.plan),
        (vec![&a, &b], &None),
        "{plain:?}"
    );

    let mut medium: Value =
        serde_json::from_str(include_str!("../../src/plans/medium.json")).expect("json");
    let written = |plan: &Value| {
        let plan = serde_json::from_value(json!({ "Written": plan })).expect("a plan reads");
        AskArgs {
            plan: Some(plan),
            ..own.clone()
        }
    };
    let as_it_is = ask(&mut vault, &written(&medium));
    assert_eq!(
        Reply {
            plan: None,
            ..as_it_is
        },
        plain,
        "medium's own plan, handed in"
    );

    medium["rounds"][0]["gather"][3]["with"]["links"] = json!("3");
    let further = ask(&mut vault, &written(&medium));
    let mut found = served(&further);
    assert_eq!(found.remove(0), &a, "the match stands first");
    found.sort();
    let mut linked = [&b, &c, &d];
    linked.sort();
    assert_eq!(found, linked, "{further:?}");
    let legs = vec![
        made(1, "recall.arm.words", 1),
        made(1, "recall.arm.walk", 3),
    ];
    let said = PlanRan {
        name: "medium".into(),
        version: None,
        legs,
        not_run: Vec::new(),
    };
    assert_eq!((ran(&further), further.mark), (&said, Mark::Full));

    let gather = medium["rounds"][0]["gather"].as_array_mut().expect("legs");
    gather.truncate(1);
    let of_words = ask(&mut vault, &written(&medium));
    assert_eq!(served(&of_words), [&a]);
    assert_eq!(ran(&of_words).legs, [made(1, "recall.arm.words", 1)]);
}

#[test]
fn shipped_plans_no_stub_rerank_high_effort_replies_full_not_degraded_and_custom_rerank_reports_not_started() {
    let mut vault = opened();
    record(&mut vault, "r1", "a heron by the weir");
    let rerank_not_started = |why: &Why| {
        matches!(
            why,
            Why::StageNotStarted {
                stage: ModelStage::Rerank,
                ..
            }
        )
    };
    for effort in ["high", "xhigh", "max"] {
        let args = AskArgs {
            effort: Some(effort.into()),
            ..light("heron")
        };
        let reply = ask(&mut vault, &args);
        assert_eq!(reply.mark, Mark::Full, "{effort}: {reply:?}");
        assert!(!reply.why.iter().any(rerank_not_started));
        assert!(reply.plan.as_ref().is_none_or(|ran| ran.not_run.is_empty()));
    }

    let rounds = words_alone(json!([{ "Rerank": { "rows": 10 } }]));
    let custom = json!({ "name": "custom", "rounds": rounds });
    let plan = serde_json::from_value(custom).expect("a plan reads");
    let save = PlanSaveArgs { id: None, plan };
    let saved: PlanSaved = vault.owner_at(verbs::PLAN_SAVE, &save, home());
    let args = AskArgs {
        plan: Some(PlanAsked::Saved {
            plan: saved.saved.plan,
            version: None,
        }),
        ..light("heron")
    };
    let reply = ask(&mut vault, &args);
    assert!(reply.why.iter().any(rerank_not_started), "{reply:?}");
}

/// The refusal at the door; that nothing was read is held beside the body (`run_plan_tests`).
#[test]
fn a_plan_that_does_not_hold_together_is_refused_at_the_door_with_its_round() {
    let mut vault = opened();
    let words = json!({ "read": "recall.arm.words" });
    let args = by("heron", once(json!([words, words]), json!([])));
    let refusal = refused(ask_answer(&mut vault, None, &args, home()));
    assert_eq!(refusal.word, words::PLAN_UNFIT);
    assert!(
        refusal.why.contains("round 1: two legs are named"),
        "{refusal:?}"
    );
}

/// A leg says its own question, kinds, places and rows, and may only narrow what the ask looks in.
#[test]
fn a_leg_reads_by_what_it_says_and_never_wider_than_its_ask() {
    let mut vault = opened();
    let heron = record(&mut vault, "r1", "a heron by the weir");
    let mill = record(&mut vault, "r2", "the old mill, seen from the weir");
    let away = record_at(&mut vault, "r3", "a heron far from here", elsewhere());
    let leg = |name: &str, more: Value| {
        let mut leg = json!({ "read": "recall.arm.words", "named": name });
        leg.as_object_mut()
            .expect("a leg")
            .append(&mut more.as_object().expect("fields").clone());
        leg
    };
    let legs = json!([
        leg("here", json!({ "inside": [home()] })),
        leg("mills", json!({ "question": "mill" })),
        leg("one", json!({ "question": "weir", "rows": 1 })),
        leg("claims", json!({ "kinds": ["memory.claim"] })),
    ]);
    let reply = ask(&mut vault, &by("heron", once(legs.clone(), json!([]))));
    assert_eq!(
        served(&reply),
        [&heron, &mill],
        "each once, as the legs found them: {reply:?}"
    );
    let hits = [("here", 1), ("mills", 1), ("one", 1), ("claims", 0)];
    assert_eq!(ran(&reply).legs, hits.map(|(leg, hits)| made(1, leg, hits)));

    // The ask looks for claims alone: a leg that names records finds none.
    let records = json!([leg("records", json!({ "kinds": ["memory.record"] }))]);
    let kinds = vec![Name::new("memory.claim")];
    let narrow = AskArgs {
        kinds,
        ..by("heron", once(records, json!([])))
    };
    assert_eq!(ran(&ask(&mut vault, &narrow)).legs, [made(1, "records", 0)]);
    let everywhere = ask(&mut vault, &by("heron", words_alone(json!([]))));
    assert!(served(&everywhere).contains(&&away), "{everywhere:?}");
}

/// The first round keeps its best row, and the second walks from that one alone.
#[test]
fn a_round_goes_on_from_the_set_the_round_before_it_left() {
    let mut vault = opened_with_links();
    let near = node(&mut vault, "n1", "heron", home());
    let far = node(
        &mut vault,
        "n2",
        "a heron seen once from the long road by the weir",
        home(),
    );
    let mill = node(&mut vault, "n3", "the old mill", home());
    let barn = node(&mut vault, "n4", "a barn", home());
    link(&mut vault, &near, &mill, home());
    link(&mut vault, &far, &barn, home());
    let blend = json!({ "Blend": {} });
    let rounds = json!([
        {
            "gather": [{ "read": "recall.arm.words" }],
            "process": { "Fixed": {
                "operations": ["Floors", blend, { "Cut": { "rows": 1 } }],
                "next": { "Again": { "gather": [{ "read": "recall.arm.walk" }] } }
            } }
        },
        { "process": { "Fixed": { "operations": [blend, { "Cut": { "rows": 9 } }], "next": "Return" } } }
    ]);
    let reply = ask(&mut vault, &by("heron", rounds));
    assert_eq!(served(&reply), [&near, &mill], "{reply:?}");
    let legs = [
        made(1, "recall.arm.words", 2),
        made(2, "recall.arm.walk", 1),
    ];
    assert_eq!(ran(&reply).legs, legs);
    let cut: Vec<(&RowKey, CutWhy)> = reply.cut.iter().map(|cut| (&cut.key, cut.why)).collect();
    assert_eq!(
        cut,
        [(&far, CutWhy::Rows)],
        "what the first round cut is named"
    );
}

/// Nobody's question goes unanswered because of a plan: a leg this body does not make is left out and named; for a
/// process it does not run, the effort's own plan answers.
#[test]
fn a_step_that_is_not_run_is_named_and_the_question_is_answered() {
    let (mut vault, [a, b, _, _]) = chain();
    let not_run = |round, step: &str| NotRun {
        round,
        step: step.into(),
        word: words::STEP_NOT_RUN,
    };

    let legs = json!([{ "read": "notes.near", "named": "notes" }, { "read": "recall.arm.words" }]);
    let left_out = ask(
        &mut vault,
        &by("heron", once(legs, json!([{ "Blend": {} }]))),
    );
    assert_eq!(
        (served(&left_out), left_out.mark),
        (vec![&a], Mark::Degraded)
    );
    assert_eq!(ran(&left_out).legs, [made(1, "recall.arm.words", 1)]);
    assert_eq!(ran(&left_out).not_run, [not_run(1, "notes")]);

    let program = json!([{ "process": { "Program": { "code": "finish(null)" } } }]);
    let answered = ask(&mut vault, &by("heron", program));
    assert_eq!(
        (served(&answered), answered.mark),
        (vec![&a, &b], Mark::Degraded)
    );
    let said = PlanRan {
        name: "mine".into(),
        version: None,
        legs: vec![],
        not_run: vec![not_run(1, "process")],
    };
    assert_eq!(ran(&answered), &said);
}

/// Of each number the caller's word stands before the plan's, and the plan's before the Setting's; no plan passes the
/// reader's budget in force.
#[test]
fn a_number_is_the_callers_then_the_plans_then_the_settings() {
    let mut vault = opened();
    for n in 1..=3 {
        record(
            &mut vault,
            &format!("r{n}"),
            &format!("a heron, number {n}"),
        );
    }
    let plan = |rows: Value, tokens: Value| {
        by(
            "heron",
            words_alone(
                json!([{ "Blend": {} }, { "Cut": { "rows": rows } }, { "Pack": { "tokens": tokens } }]),
            ),
        )
    };
    let mut count = |args: &AskArgs| ask(&mut vault, args).rows.len();
    assert_eq!(
        count(&plan(json!(null), json!(null))),
        3,
        "the Setting's twenty"
    );
    assert_eq!(count(&plan(json!(1), json!(null))), 1, "the plan's one");
    assert_eq!(
        count(&AskArgs {
            rows: Some(2),
            ..plan(json!(1), json!(null))
        }),
        2
    );
    assert_eq!(
        count(&plan(json!(null), json!(10))),
        1,
        "ten tokens hold one row"
    );
    assert_eq!(
        count(&AskArgs {
            reader_tokens: Some(0),
            ..plan(json!(null), json!(10))
        }),
        3
    );
    let ten_tokens = Set::Map([("default".to_owned(), Set::Int(10))].into());
    done(
        vault.set(None, keys::READER_BUDGET, ten_tokens),
        &core_gate::core_body::part_a::setting::SET,
    );
    assert_eq!(
        ask(&mut vault, &plan(json!(null), json!(9_000))).rows.len(),
        1
    );
    let no_pack = by("heron", words_alone(json!([])));
    assert_eq!(
        ask(&mut vault, &no_pack).rows.len(),
        1,
        "nor does one that says nothing of it"
    );
}

/// A pack with nothing left to serve says why as the one before it did, in its round or the round before.
#[test]
fn what_an_earlier_pack_cut_is_still_why_nothing_is_served() {
    let mut vault = opened();
    record(&mut vault, "r1", "a heron by the weir");
    done(
        vault.set(None, keys::PASSAGE_TOKENS, Set::Int(0)),
        &core_gate::core_body::part_a::setting::SET,
    );
    let words = json!([{ "read": "recall.arm.words" }]);
    let one = json!({ "Pack": { "tokens": 1 } });
    let all = json!({ "Pack": { "tokens": null } });
    let in_its_round = once(words.clone(), json!([one, all]));
    let first = json!({ "operations": [one], "next": { "Again": {} } });
    let second = json!({ "operations": [all], "next": "Return" });
    let in_the_round_before = json!([
        { "gather": words, "process": { "Fixed": first } },
        { "process": { "Fixed": second } }
    ]);
    for rounds in [in_its_round, in_the_round_before] {
        let reply = ask(&mut vault, &by("heron", rounds));
        let cut: Vec<CutWhy> = reply.cut.iter().map(|cut| cut.why).collect();
        assert_eq!(
            (reply.mark, cut),
            (Mark::Degraded, vec![CutWhy::ReaderBudget])
        );
        let empty = reply.empty.expect("why nothing is served");
        assert!(empty.hint.contains("token_budget"), "{empty:?}");
    }
}

/// What the caller asks of time, and what the vault says of long rows, hold whatever plan is run: the rows are spread
/// before the last cut, and a long one is served as the piece that bears on what was asked, here by a leg alone.
#[test]
fn a_plans_rows_are_spread_over_time_and_a_long_one_is_served_as_its_passage() {
    let mut vault = opened();
    vault.machine.at(TODAY - 30 * DAY);
    let field = " Water stood in the lower field and nothing was sown there.".repeat(40);
    let words = format!("Minutes of the day.{field} A heron by the weir.{field}");
    let long = record(&mut vault, "long", &words);
    vault.machine.at(TODAY - DAY);
    for n in 1..=3 {
        record(&mut vault, &format!("r{n}"), "a heron, a heron");
    }
    vault.machine.at(TODAY);
    let legs = json!([{ "read": "recall.arm.words", "question": "heron" }]);
    let best_first = by(
        "",
        once(legs, json!([{ "Blend": {} }, { "Cut": { "rows": 2 } }])),
    );
    let plain = ask(&mut vault, &best_first);
    assert!(
        plain.rows.len() == 2 && !served(&plain).contains(&&long),
        "the rows of one day fill it: {plain:?}"
    );

    let spread = AskArgs {
        spread_stretches: Some(2),
        ..best_first
    };
    let reply = ask(&mut vault, &spread);
    let at = served(&reply).iter().position(|key| **key == long);
    let at = at.expect("the row of a month before has its turn");
    let said = reply.served_as.as_ref().expect("a passage and a spread");
    assert_eq!((reply.rows.len(), said.spread_stretches), (2, Some(2)));
    assert!(matches!(said.texts[at], ServedText::Passage { .. }));
    let text = &reply.rows[at].text;
    assert!(text.contains("A heron by the weir"), "{text}");
    assert!(!text.contains("Minutes"), "not its head: {text}");
}

/// An order names rows by their number as the set stands: each once, the rest not served; `ByTime` then puts what is
/// served in the order of its time, and `Nothing` serves none of it.
#[test]
fn an_order_places_rows_by_number_and_time_and_nothing_abstains() {
    let mut vault = opened();
    for n in 1..=3 {
        vault.machine.at(TODAY + n * DAY);
        record(&mut vault, &format!("r{n}"), "a heron");
    }
    let found = ask(&mut vault, &by("heron", words_alone(json!([]))));
    let [newest, between, oldest] = served(&found)[..] else {
        panic!("three rows: {found:?}")
    };
    let at = |row: u32, score: f32| json!({ "row": row, "score": score });
    let order = json!({ "Order": { "rows": [at(2, 0.5), at(0, 0.25), at(2, 0.125), at(7, 0.1)] } });
    let ordered = ask(&mut vault, &by("heron", words_alone(json!([order]))));
    assert_eq!(served(&ordered), [oldest, newest]);
    let scores: Vec<f32> = ordered.rows.iter().map(|row| row.score).collect();
    assert_eq!(scores, [0.5, 0.25]);

    let by_time = ask(
        &mut vault,
        &by(
            "heron",
            words_alone(json!([{ "Cut": { "rows": 2 } }, "ByTime"])),
        ),
    );
    assert_eq!(
        served(&by_time),
        [between, newest],
        "cut by rank, then put by time"
    );
    let mut nothing = words_alone(json!([]));
    nothing[0]["process"]["Fixed"]["next"] = json!("Nothing");
    let abstained = ask(&mut vault, &by("heron", nothing));
    assert_eq!((abstained.mark, abstained.rows.len()), (Mark::Abstained, 0));
}

/// The handle of a step holds the plan: each step goes by it, from the rows it says to serve.
#[test]
fn a_step_goes_on_by_the_plan_of_its_ask() {
    let mut vault = opened();
    for n in 1..=3 {
        record(
            &mut vault,
            &format!("r{n}"),
            &format!("a heron, number {n}"),
        );
    }
    let one = by(
        "heron",
        words_alone(json!([{ "Blend": {} }, { "Cut": { "rows": 1 } }])),
    );
    let first = step(&mut vault, None, Step::Search(one));
    let second = step(&mut vault, first.handle.clone(), Step::Continue);
    let third = step(&mut vault, second.handle.clone(), Step::Continue);
    let mut rows: Vec<&RowKey> = [&first, &second, &third]
        .into_iter()
        .flat_map(served)
        .collect();
    rows.sort();
    rows.dedup();
    assert_eq!(rows.len(), 3, "one row a step, none twice");
    assert_eq!(ran(&third).legs, [made(1, "recall.arm.words", 3)]);
    assert_eq!(
        step(&mut vault, first.handle, Step::Widen).rows.len(),
        2,
        "twice the plan's one"
    );
}

/// A plan that cuts its rows on the way and says no number at its end is widened as well: a number the caller says wins
/// over every cut of a plan.
#[test]
fn a_widen_goes_past_the_cut_a_plan_makes_on_the_way() {
    let mut vault = opened();
    for n in 1..=3 {
        let text = format!("a heron, number {n}");
        record(&mut vault, &format!("r{n}"), &text);
    }
    let cut = |rows: Value| json!({ "Cut": { "rows": rows } });
    let cuts = json!([{ "Blend": {} }, cut(json!(1)), cut(json!(null))]);
    let asked = by("heron", words_alone(cuts));
    let first = step(&mut vault, None, Step::Search(asked));
    assert_eq!(first.rows.len(), 1);
    let wider = step(&mut vault, first.handle, Step::Widen);
    assert_eq!(wider.rows.len(), 3, "{wider:?}");
}

/// A row under its floor is counted once, however many rounds find it so. Where a later round finds it by its words it
/// is withheld no more: it is served, or named in `cut`. A step after the one that served it does not count it either.
#[test]
fn a_row_a_floor_withholds_is_counted_once_and_not_where_it_is_served() {
    let steps = Steps::default();
    let mut vault = opened_behind(&steps);
    // The pack ships with no floors: this is the pair that stood for every space when it did.
    let old_pair = ("default".to_owned(), floor_pair(FLOOR_WEAK, FLOOR_STRONG));
    vault.put_setting(keys::FLOOR, Set::Map([old_pair].into()));
    let heron = record(&mut vault, "r1", "a heron by the weir");
    let mill = record(&mut vault, "r2", "the old mill");
    let near = [(heron.clone(), 0.9), (mill.clone(), 0.1)];
    let mut scripted = |handle: Option<Vec<u8>>, say: Step| {
        script(&steps, verbs::STEP, &near, None);
        step(&mut vault, handle, say)
    };
    let by_vector = json!({ "read": "recall.arm.vector" });
    let mills = json!({ "read": "recall.arm.words", "named": "mills", "question": "mill" });
    let search = |second: &Value, operations: Value| {
        let first = json!([{ "read": "recall.arm.words" }, by_vector]);
        let rounds = json!([
            round(first, json!(["Floors"]), json!({ "Again": {} })),
            round(json!([second]), operations, json!("Return"))
        ]);
        Step::Search(AskArgs {
            vector: Some(vec![1.0]),
            ..by("heron", rounds)
        })
    };

    let twice = scripted(None, search(&by_vector, json!(["Floors"])));
    assert_eq!(
        (served(&twice), twice.withheld_by_floor),
        (vec![&heron], 1),
        "withheld in both rounds"
    );

    let one_row = json!(["Floors", { "Cut": { "rows": 1 } }]);
    let past_the_rows = scripted(None, search(&mills, one_row));
    let named = Cut {
        key: mill.clone(),
        why: CutWhy::Rows,
    };
    assert_eq!(
        (served(&past_the_rows), &past_the_rows.cut),
        (vec![&heron], &vec![named])
    );
    assert_eq!(past_the_rows.withheld_by_floor, 0, "named, not counted");

    let found = scripted(None, search(&mills, json!(["Floors"])));
    assert_eq!(
        (served(&found), found.withheld_by_floor),
        (vec![&heron, &mill], 0),
        "served, not counted"
    );
    let next = scripted(found.handle, Step::Continue);
    assert_eq!(
        (next.rows.len(), next.withheld_by_floor),
        (0, 0),
        "served by the step before: {next:?}"
    );
}

/// The rows nearest now stand below the matches where they are found after the cut and the pack too: served, or named
/// in `cut` past the reader's budget. A row cut before it is found so is named once, and not where it is served.
#[test]
fn rows_nearest_now_found_after_the_cut_and_the_pack_are_served_or_named_in_cut() {
    let mut vault = opened();
    vault.machine.at(TODAY);
    let heron = record(&mut vault, "r1", "a heron");
    let far = record(
        &mut vault,
        "r2",
        "a heron seen once from the long road by the weir",
    );
    let mill = record(
        &mut vault,
        "r3",
        "the old mill stands empty beside the long road",
    );
    let [blend, one, cut, pack, now] = [
        json!({ "Blend": {} }),
        json!({ "Cut": { "rows": 1 } }),
        json!({ "Cut": { "rows": null } }),
        json!({ "Pack": { "tokens": null } }),
        json!({ "NearestNow": { "both_clocks": false } }),
    ];

    let after_both = by("heron", words_alone(json!([blend, cut, pack, now])));
    let reply = ask(&mut vault, &after_both);
    assert_eq!(
        (served(&reply), reply.cut.len()),
        (vec![&heron, &far, &mill], 0),
        "{reply:?}"
    );

    let few_tokens = AskArgs {
        reader_tokens: Some(5),
        ..after_both
    };
    let reply = ask(&mut vault, &few_tokens);
    let mut named: Vec<(&RowKey, CutWhy)> =
        reply.cut.iter().map(|cut| (&cut.key, cut.why)).collect();
    named.sort_by_key(|(key, _)| *key);
    let mut past_it = [&far, &mill].map(|key| (key, CutWhy::ReaderBudget));
    past_it.sort_by_key(|(key, _)| *key);
    assert_eq!((served(&reply), named), (vec![&heron], past_it.to_vec()));

    let after_a_cut = by("heron", words_alone(json!([blend, one, now, cut])));
    let reply = ask(&mut vault, &after_a_cut);
    assert_eq!(
        (reply.rows.len(), reply.cut.len()),
        (3, 0),
        "the row the first cut left out is served: {reply:?}"
    );
}

/// A deadline that passes while the question is embedded leaves that leg not made, the last of its round or not: what
/// was gathered goes through the operations of the effort's own plan, whose blend these plans do not say, and is served
/// whatever their own end is. The act's first read is made all the same, by a later leg or in a later round.
#[test]
fn past_the_deadline_in_the_embedder_the_efforts_own_operations_answer() {
    let steps = Steps::default();
    let mut vault = opened_behind(&steps);
    let heron = record(&mut vault, "r1", "a heron by the weir");
    let words = json!({ "read": "recall.arm.words" });
    let vector = json!({ "read": "recall.arm.vector" });
    let ends = |legs: Value, next: &str| json!([round(legs, json!([]), json!(next))]);
    let goes_again = json!([
        round(json!([vector]), json!([]), json!({ "Again": {} })),
        round(json!([words]), json!([{ "Blend": {} }]), json!("Return"))
    ]);
    let too_late = Some((vec![1.0], id("a space")));
    for (rounds, embedded) in [
        (ends(json!([words, vector]), "Return"), too_late.clone()),
        (ends(json!([words, vector]), "Nothing"), too_late),
        (ends(json!([words, vector]), "Nothing"), None),
        (ends(json!([vector, words]), "Nothing"), None),
        (goes_again, None),
    ] {
        script(&steps, verbs::ASK, &[], embedded);
        let said = rounds.to_string();
        let asked = AskArgs {
            deadline_ms: Some(1_000),
            ..by("heron", rounds)
        };
        let reply = ask(&mut vault, &asked);
        assert_eq!(
            (served(&reply), reply.mark),
            (vec![&heron], Mark::Partial),
            "{said}"
        );
        assert_eq!(reply.why, [Why::Deadline { deadline_ms: 1_000 }], "{said}");
        let mut parts = reply.rows[0].parts.iter();
        assert!(
            parts.any(|part| part.signal == Signal::Fused),
            "blended: {said}"
        );
    }
}

/// A row that one round cuts and the next finds again is served by the first step. The step after it goes the same way
/// and does not name it in `cut`.
#[test]
fn a_row_served_by_an_earlier_step_is_not_named_in_cut() {
    let mut vault = opened();
    for (origin, text) in [
        ("r1", "a heron"),
        ("r2", "a heron by the weir"),
        ("r3", "a heron seen once from the long road by the weir"),
    ] {
        record(&mut vault, origin, text);
    }
    let leg = |named: &str| json!([{ "read": "recall.arm.words", "named": named }]);
    let cut = |rows: u32| json!([{ "Cut": { "rows": rows } }]);
    let rounds = json!([
        round(leg("first"), cut(1), json!({ "Again": {} })),
        round(leg("again"), cut(2), json!("Return"))
    ]);
    let first = step(&mut vault, None, Step::Search(by("heron", rounds)));
    let next = step(&mut vault, first.handle.clone(), Step::Continue);
    let left = Cut {
        key: next.rows[0].key.clone(),
        why: CutWhy::Rows,
    };
    assert_eq!(
        (first.rows.len(), &first.cut),
        (2, &vec![left]),
        "the third row alone is left out"
    );
    assert_eq!((next.rows.len(), &next.cut), (1, &vec![]), "{next:?}");
}

/// A block is logic that any plan may call, in a vault without Code Mode too, and it goes by the values of that plan. One
/// that counts a row's place in a leg of its own puts the newer row first, one that counts the terms alone the row that
/// says the word more often; and one that says a part serves so much of a row, around the word. A value the block does not
/// know is refused with its round, and nothing is read.
#[test]
fn a_block_goes_by_the_values_of_the_plan_that_calls_it() {
    let mut vault = opened();
    vault.machine.at(TODAY - 30 * DAY);
    let often = record(&mut vault, "r1", "a heron, a heron and a heron");
    vault.machine.at(TODAY - 10 * DAY);
    let newer = record(&mut vault, "r2", "by the weir stands a heron");
    vault.machine.at(TODAY);
    let window = json!({ "from_ms": TODAY - 40 * DAY, "until_ms": null, "clock": "Learned" });
    let newest = json!({ "read": "recall.arm.time", "named": "newest", "window": window });
    let shipped: Value =
        serde_json::from_str(include_str!("../../src/plans/unicode_v3.json")).expect("the plan reads");
    let with = |changed: &[(&str, &str)]| {
        let mut block = shipped["rounds"][0]["process"]["Block"].clone();
        for signal in ["coverage", "names", "pairs", "ranks", "terms", "trigrams"] {
            block["values"][format!("weight_{signal}")] = json!("0");
        }
        for (name, value) in changed {
            block["values"][name] = json!(value);
        }
        let gather = json!([{ "read": "recall.arm.words" }, newest]);
        by(
            "heron",
            json!([{ "gather": gather, "process": { "Block": block } }]),
        )
    };
    let by_place = with(&[("weight_ranks", "1"), ("ranks", "newest=1")]);
    let by_place = ask(&mut vault, &by_place);
    assert_eq!(served(&by_place), [&newer, &often], "{by_place:?}");
    assert_eq!((&*ran(&by_place).name, by_place.mark), ("mine", Mark::Full));
    let by_terms = with(&[("weight_terms", "1"), ("part", "10"), ("part_before", "5")]);
    let by_terms = ask(&mut vault, &by_terms);
    assert_eq!(served(&by_terms), [&often, &newer], "{by_terms:?}");
    let texts: Vec<&str> = by_terms.rows.iter().map(|row| &*row.text).collect();
    assert_eq!(texts, ["a heron, a", "ds a heron"]);

    let unknown = with(&[("luck", "1")]);
    let refusal = refused(ask_answer(&mut vault, None, &unknown, home()));
    assert_eq!(refusal.word, words::PLAN_UNFIT);
    let why = "round 1: the block recall.block.terms knows no value \"luck\"";
    assert!(refusal.why.contains(why), "{refusal:?}");
}

/// Without Code Mode an ask at medium that names no plan is answered by the effort's own, and no word is said of a plan.
#[test]
fn without_code_mode_an_ask_at_medium_is_answered_by_the_efforts_own_plan() {
    let mut vault = opened();
    record(&mut vault, "r1", "a heron by the weir");
    let of_medium = PlanAsked::Shipped {
        name: "medium".into(),
    };
    let named = AskArgs {
        plan: Some(of_medium),
        ..by("heron", json!([]))
    };
    let own = Reply {
        plan: None,
        ..ask(&mut vault, &named)
    };
    assert_eq!((own.rows.len(), own.mark), (1, Mark::Full));
    let no_plan = AskArgs {
        plan: None,
        ..named
    };
    assert_eq!(ask(&mut vault, &no_plan), own);
}
