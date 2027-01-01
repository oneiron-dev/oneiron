use crate::set_up::*;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value as Set;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::RowKey;
use pack_recall_ranking::forms::{AskArgs, Cut, CutWhy, Mark, ModelStage, ServedText, Step, Why};
use pack_recall_ranking::plan::{NotRun, PlanAsked, PlanRan};
use pack_recall_ranking::{FLOOR_STRONG, FLOOR_WEAK, floor_pair, keys, words};
use proofs_host::{Steps, Vault, refused};
use serde_json::{Value, json};

fn words_alone(operations: Value) -> Value {
    once(json!([{ "read": "recall.arm.words" }]), operations)
}

fn chain() -> (Vault, [RowKey; 4]) {
    let mut vault = opened_with_links();
    vault.machine.at(TODAY - 30 * DAY);
    let nodes = [
        ("n1", "a heron by the weir"),
        ("n2", "the old mill"),
        ("n3", "the orchard gate"),
        ("n4", "a barn"),
    ];
    let rows = node_path(&mut vault, nodes);
    vault.machine.at(TODAY);
    (vault, rows)
}

#[test]
fn the_same_question_reaches_as_far_as_the_plan_handed_in_says() {
    let (mut vault, [a, b, c, d]) = chain();
    let own = medium("heron");
    let plain = ask(&mut vault, &own);
    assert_eq!(
        (served(&plain), &plain.plan),
        (vec![&a, &b], &None),
        "{plain:?}"
    );

    let mut plan = pack_recall_ranking::plan::shipped("medium")
        .unwrap()
        .clone();
    let using = |plan| AskArgs {
        plan: Some(plan),
        ..own.clone()
    };
    for choice in [
        PlanAsked::Shipped {
            name: "medium".into(),
        },
        PlanAsked::Written(plan.clone()),
    ] {
        let mut reply = ask(&mut vault, &using(choice));
        reply.plan = None;
        assert_eq!(reply, plain);
    }
    assert_eq!(plain.mark, Mark::Full);

    let walk = plan.rounds[0]
        .gather
        .iter_mut()
        .find(|l| l.read == pack_recall_ranking::arms::WALK)
        .unwrap();
    walk.with.insert("links".into(), "3".into());
    let further = ask(&mut vault, &using(PlanAsked::Written(plan.clone())));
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

    plan.rounds[0].gather.truncate(1);
    let of_words = ask(&mut vault, &using(PlanAsked::Written(plan)));
    assert_eq!(served(&of_words), [&a]);
    assert_eq!(ran(&of_words).legs, [made(1, "recall.arm.words", 1)]);
}

#[test]
fn shipped_plans_no_stub_rerank_high_effort_replies_full_not_degraded_and_custom_rerank_reports_not_started()
 {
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
    let saved = save_plan(&mut vault, None, None, plan, home());
    let args = AskArgs {
        plan: Some(PlanAsked::Saved {
            plan: saved.plan,
            version: None,
        }),
        ..light("heron")
    };
    let reply = ask(&mut vault, &args);
    assert!(reply.why.iter().any(rerank_not_started), "{reply:?}");
}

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

#[test]
fn a_leg_reads_by_what_it_says_and_never_wider_than_its_ask() {
    let mut vault = opened();
    let heron = record(&mut vault, "r1", "a heron by the weir");
    let mill = record(&mut vault, "r2", "the old mill, seen from the weir");
    let away = record_at(&mut vault, "r3", "a heron far from here", elsewhere());
    let words = pack_recall_ranking::arms::WORDS;
    let legs = json!([
        { "read": words, "named": "here", "inside": [home()] },
        { "read": words, "named": "mills", "question": "mill" },
        { "read": words, "named": "one", "question": "weir", "rows": 1 },
        { "read": words, "named": "claims", "kinds": ["memory.claim"] }
    ]);
    let reply = ask(&mut vault, &by("heron", once(legs, json!([]))));
    assert_eq!(
        served(&reply),
        [&heron, &mill],
        "each once, as the legs found them: {reply:?}"
    );
    let hits = [("here", 1), ("mills", 1), ("one", 1), ("claims", 0)];
    assert_eq!(ran(&reply).legs, hits.map(|(leg, hits)| made(1, leg, hits)));

    // The ask looks for claims alone: a leg that names records finds none.
    let records = json!([{ "read": words, "named": "records", "kinds": ["memory.record"] }]);
    let kinds = vec![Name::new("memory.claim")];
    let narrow = AskArgs {
        kinds,
        ..by("heron", once(records, json!([])))
    };
    assert_eq!(ran(&ask(&mut vault, &narrow)).legs, [made(1, "records", 0)]);
    let everywhere = ask(&mut vault, &by("heron", words_alone(json!([]))));
    assert!(served(&everywhere).contains(&&away), "{everywhere:?}");
}

#[test]
fn a_round_goes_on_from_the_set_the_round_before_it_left() {
    let mut vault = opened_with_links();
    let [near, mill] = node_path(&mut vault, [("n1", "heron"), ("n3", "the old mill")]);
    let distant = "a heron seen once from the long road by the weir";
    let [far, _] = node_path(&mut vault, [("n2", distant), ("n4", "a barn")]);
    let blend = json!({ "Blend": {} });
    let words = json!([{ "read": "recall.arm.words" }]);
    let again = json!({ "Again": { "gather": [{ "read": "recall.arm.walk" }] } });
    let select = json!(["Floors", blend, { "Cut": { "rows": 1 } }]);
    let finish = json!([blend, { "Cut": { "rows": 9 } }]);
    let rounds = json!([
        round(words, select, again),
        round(json!([]), finish, json!("Return"))
    ]);
    let reply = ask(&mut vault, &by("heron", rounds));
    assert_eq!(served(&reply), [&near, &mill], "{reply:?}");
    let legs = [
        made(1, "recall.arm.words", 2),
        made(2, "recall.arm.walk", 1),
    ];
    assert_eq!(ran(&reply).legs, legs);
    assert_eq!(
        reply.cut,
        [Cut {
            key: far,
            why: CutWhy::Rows
        }]
    );
}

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

fn three_matches() -> Vault {
    let mut v = opened();
    for n in 1..=3 {
        record(&mut v, &format!("r{n}"), &format!("a heron, number {n}"));
    }
    v
}

#[test]
fn a_number_is_the_callers_then_the_plans_then_the_settings() {
    let mut v = three_matches();
    let plan = |rows: Option<u32>, tokens: Option<u64>| {
        let ops = json!([
            { "Blend": {} },
            { "Cut": { "rows": rows } },
            { "Pack": { "tokens": tokens } }
        ]);
        by("heron", words_alone(ops))
    };
    let mut count = |args: &AskArgs| ask(&mut v, args).rows.len();
    assert_eq!(count(&plan(None, None)), 3);
    let mut by_rows = plan(Some(1), None);
    assert_eq!(count(&by_rows), 1);
    by_rows.rows = Some(2);
    assert_eq!(count(&by_rows), 2);
    let mut by_tokens = plan(None, Some(10));
    assert_eq!(count(&by_tokens), 1);
    by_tokens.reader_tokens = Some(0);
    assert_eq!(count(&by_tokens), 3);

    let budget = Set::Map([("default".into(), Set::Int(10))].into());
    set(&mut v, keys::READER_BUDGET, budget);
    for asked in [plan(None, Some(9_000)), by("heron", words_alone(json!([])))] {
        assert_eq!(ask(&mut v, &asked).rows.len(), 1);
    }
}

#[test]
fn what_an_earlier_pack_cut_is_still_why_nothing_is_served() {
    let mut vault = opened();
    record(&mut vault, "r1", "a heron by the weir");
    set(&mut vault, keys::PASSAGE_TOKENS, Set::Int(0));
    let words = json!([{ "read": "recall.arm.words" }]);
    let one = json!({ "Pack": { "tokens": 1 } });
    let all = json!({ "Pack": { "tokens": null } });
    let in_its_round = once(words.clone(), json!([one, all]));
    let in_the_round_before = json!([
        round(words, json!([one]), json!({ "Again": {} })),
        round(json!([]), json!([all]), json!("Return"))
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

#[test]
fn a_step_goes_on_by_the_plan_of_its_ask() {
    let mut v = three_matches();
    let blend = json!({"Blend": {}});
    let cut = json!({"Cut": {"rows": 1}});
    let final_cut = json!({"Cut": {"rows": null}});
    let mut search = |ops| step(&mut v, None, Step::Search(by("heron", words_alone(ops))));
    let first = search(json!([blend, cut]));
    let intermediate = search(json!([blend, cut, final_cut]));
    for (page, rows) in [(&first, 2), (&intermediate, 3)] {
        assert_eq!(page.rows.len(), 1);
        let wider = step(&mut v, page.handle.clone(), Step::Widen);
        assert_eq!(wider.rows.len(), rows);
    }
    let second = step(&mut v, first.handle.clone(), Step::Continue);
    let third = step(&mut v, second.handle.clone(), Step::Continue);
    assert_eq!(ran(&third).legs, [made(1, "recall.arm.words", 3)]);
    let pages = [&first, &second, &third];
    assert!(pages.iter().all(|r| r.rows.len() == 1));
    let keys: std::collections::BTreeSet<_> = pages.into_iter().flat_map(served).collect();
    assert_eq!(keys.len(), 3);
}

#[test]
fn a_row_a_floor_withholds_is_counted_once_and_not_where_it_is_served() {
    let steps = Steps::default();
    let mut vault = opened_with_links_behind(&steps);
    let old_pair = ("default".to_owned(), floor_pair(FLOOR_WEAK, FLOOR_STRONG));
    vault.put_setting(keys::FLOOR, Set::Map([old_pair].into()));
    let query = embedded([1.0, 0.0]);
    let [heron, mill] = [
        (("r1", "a heron by the weir"), &query),
        (("r2", "the old mill"), &embedded([0.1, 1.0])),
    ]
    .map(|(named, vector)| {
        node_with_vector(
            &mut vault,
            &steps,
            None,
            named,
            (home(), level::PRIVATE),
            vector,
        )
    });
    let by_vector = json!({ "read": "recall.arm.vector" });
    let mills = json!({ "read": "recall.arm.words", "named": "mills", "question": "mill" });
    let search = |second: &Value, operations: Value| {
        let first = json!([{ "read": "recall.arm.words" }, by_vector]);
        let rounds = json!([
            round(first, json!(["Floors"]), json!({ "Again": {} })),
            round(json!([second]), operations, json!("Return"))
        ]);
        Step::Search(AskArgs {
            vector: Some(query.vector.clone()),
            vector_space: Some(query.space),
            ..by("heron", rounds)
        })
    };

    let twice = step(&mut vault, None, search(&by_vector, json!(["Floors"])));
    assert_eq!(
        (served(&twice), twice.withheld_by_floor),
        (vec![&heron], 1),
        "withheld in both rounds"
    );

    let one_row = json!(["Floors", { "Cut": { "rows": 1 } }]);
    let past_the_rows = step(&mut vault, None, search(&mills, one_row));
    let named = Cut {
        key: mill.clone(),
        why: CutWhy::Rows,
    };
    assert_eq!(
        (served(&past_the_rows), &past_the_rows.cut),
        (vec![&heron], &vec![named])
    );
    assert_eq!(past_the_rows.withheld_by_floor, 0, "named, not counted");

    let found = step(&mut vault, None, search(&mills, json!(["Floors"])));
    assert_eq!(
        (served(&found), found.withheld_by_floor),
        (vec![&heron, &mill], 0),
        "served, not counted"
    );
    let next = step(&mut vault, found.handle, Step::Continue);
    assert_eq!(
        (next.rows.len(), next.withheld_by_floor),
        (0, 0),
        "served by the step before: {next:?}"
    );
}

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
    let shipped: Value = serde_json::from_str(include_str!("../../src/plans/unicode_v3.json"))
        .expect("the plan reads");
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
