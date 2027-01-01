//! Compare the shipped medium plan to the frozen guest, then verify the default,
//! saved and vector plans through a serving vault.
use crate::recall::{BUILD, TALK, alone, guest_runs, ms, percentiles, phases};
use pack_recall_ranking::blocks;
use pack_recall_ranking::effort_plan::Effort;
use pack_recall_ranking::plan::{
    self, Decision, Found, Operation, Plan, Process, ProgramAsked, RowAsked, Span,
};
use proofs_host::kit::{list, sha256};
use proofs_host::program::{Home, output, read, text, wait_for, with};
use proptest::prelude::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{LazyLock, MutexGuard};
use std::time::Instant;

const TESTED: &str = include_str!("fixtures/unicode_v3_b4000.js");
const FIRST_LINE: &str = "const BUDGET_TOKENS = 4000;";

const FILES: [(u32, &str, &str); 2] = [
    (
        4_000,
        "aacda8e16428afb1e03850e766e46a87e05d6e4cde1dda78baca1b636e2b335c",
        "UNICODE_V3_B4000_JS",
    ),
    (
        8_192,
        "58f0133fffc4634be77f285041c91d18dab020907f832e6fbb2aa9b345dda1ec",
        "UNICODE_V3_B8192_JS",
    ),
];

const BUDGETS: [(Option<u32>, u32); 4] = [
    (None, 4_000),
    (Some(0), 4_000),
    (Some(4_000), 4_000),
    (Some(8_192), 8_192),
];

const V3: &str = "unicode_v3";
const BAR_MS: f64 = 10.0;

const PIECES: [&str; 3] = [
    "heron Heron weir the What is no and Mr Kyoto USB-C X-ray Elena's O'Brien a_b Foo-bar-- Ab- -dash \
     'quoted' _ 50% 12.5% 3.14abc v2.0 2024 7 3. .5 % . , ? - ' \n \t",
    "café École Ñandú STRAẞE straße Čapek für para Привет мир была ΔΗΜΟΣ δήμος İstanbul ǅ \u{212a}elvin \
     한국어 나라 हिन्दी مرحبا שלום e\u{301} \u{a0} \u{85} \u{feff} \u{2028} 🦆 👩\u{200d}👧",
    "水 車 水車 京都の旅館 東京都庁舎前駅 \u{f9dc} カ サーバー サー いつ について ひらがな ですか お茶 \
     。 、 \u{3000} ・ Ａ ｶﾞ",
];

static TURNS: LazyLock<Vec<String>> = LazyLock::new(|| {
    let turn = |n: usize| {
        let (month, day, of) = (n / 28 + 1, n % 28 + 1, n / 2);
        let (subjects, end, long, speakers, opening) = if n % 2 == 1 {
            let opening = format!("{month}月{day}日の話です。");
            (
                &TALK.japanese,
                "。",
                1_200,
                ["ユーザー", "アシスタント"],
                opening,
            )
        } else {
            let opening = format!("This was on {day}/{month}. ");
            let long = 600 + of * 353 % 1_200;
            (&TALK.english, ". ", long, ["User", "Assistant"], opening)
        };
        let sentences = (0..subjects.len()).flat_map(|next| {
            let subject = &subjects[(of + next * 3) % subjects.len()];
            let sentences: Vec<&str> = subject.split_inclusive(end).collect();
            let (before, from) = sentences.split_at(of / subjects.len() % sentences.len());
            [from, before].concat()
        });
        let mut text = opening;
        for (said, sentence) in sentences.enumerate() {
            if text.chars().count() >= long {
                break;
            }
            if n % 3 == 2 && said % 3 == 0 {
                text = format!("{}\n{}: ", text.trim_end(), speakers[said / 3 % 2]);
            }
            text += sentence;
            if !sentence.ends_with(end) {
                text.push(' ');
            }
        }
        assert!(text.chars().count() >= long, "{text}");
        text
    };
    (0..240).map(turn).collect()
});

struct Filled {
    home: Home,
    _alone: MutexGuard<'static, ()>,
}

impl Filled {
    fn with(env: &[(&str, &str)]) -> Filled {
        let alone = alone();
        let home = Home::with_env(&["codemode", "recall"], env);
        home.never_ask();
        let put = |(n, text): (usize, &String)| {
            let args = json!({
                "kind": "memory.record", "text": text, "fields": {}, "source": "Observed",
                "level": 0, "written_from": [], "origin": format!("turn {n}").into_bytes()
            });
            json!({"verb": "memory.put_record", "place": home.place, "args": args})
        };
        let calls: Vec<Value> = TURNS.iter().enumerate().map(put).collect();
        for some in calls.chunks(60) {
            let mut said = home.ask("calls", json!({ "calls": some }));
            let answers = said["result"]["answers"].as_array_mut().unwrap();
            assert_eq!(answers.len(), some.len());
            for answer in answers {
                output(answer.take());
            }
        }
        Filled {
            home,
            _alone: alone,
        }
    }

    /// One `recall.ask`: its reply, and the bytes of it in hex.
    fn ask(&self, ask: &Value) -> (Value, Value) {
        let place = &self.home.place;
        let mut done = self.home.owner_act(place, "recall.ask", ask.clone());
        (done["output"].take(), done["output_raw"].take())
    }

    /// The replies to these asks of one moment. One by the plan of an effort is of the second it was made in, for a row's
    /// age counts in it: so they are asked until the first, asked once more after the others, is answered as before.
    fn at_one_time<const N: usize>(&self, asks: [Value; N]) -> [(Value, Value); N] {
        wait_for("a second in which all are answered", || {
            let replies = asks.each_ref().map(|ask| self.ask(ask));
            (self.ask(&asks[0]) == replies[0]).then_some(replies)
        })
    }

    /// What the tested program of each of these budgets decides of what it is told, run as a step of a plan is run.
    fn decided(
        &self,
        asked: &[(u32, &ProgramAsked)],
        code: impl Fn(u32) -> String,
    ) -> Vec<Decision> {
        let source = |(budget, told): &(u32, &ProgramAsked)| {
            let input = serde_json::to_vec(told).expect("plain data");
            json!({"Code": {
                "handle": "process", "code": code(*budget), "input": input, "imports": [],
                "source": "Vault", "language": "javascript"
            }})
        };
        let ran = asked.chunks(4).flat_map(|some| {
            let sources: Vec<Value> = some.iter().map(source).collect();
            let mut viewed = self
                .home
                .owner("codemode.view", json!({ "sources": sources }));
            let Value::Array(answers) = viewed["sources"].take() else {
                panic!("{viewed}")
            };
            assert_eq!(answers.len(), some.len());
            answers
        });
        let decision = |answer: Value| {
            let ran = &answer["state"]["Ran"];
            assert_eq!(ran["state"], "Finished", "{answer}");
            serde_json::from_str(text(&ran["output"])).expect("a decision")
        };
        ran.map(decision).collect()
    }
}

fn asked(question: &str, plan: Value) -> Value {
    json!({"question": question, "kinds": [], "seeds": [], "effort": "medium", "plan": plan})
}

fn shipped(name: &str) -> Value {
    json!({"Shipped": {"name": name}})
}

fn tested(budget: u32) -> String {
    let first = format!("const BUDGET_TOKENS = {budget};");
    TESTED.replacen(FIRST_LINE, &first, 1)
}

fn tested_plan(code: &str) -> Plan {
    let plan = json!({"name": V3, "rounds": [{
        "gather": [
            {"named": "w", "read": "recall.arm.words", "rows": 80},
            {"named": "t", "read": "recall.arm.time", "rows": 20}
        ],
        "process": {"ProgramShown": {"characters": 1200, "program": {"code": code}}}
    }]});
    serde_json::from_value(plan).expect("the plan reads")
}

fn row(n: usize, place: &Value, text: String, w: f32, v: Option<f32>) -> RowAsked {
    let n = u32::try_from(n).expect("a few rows");
    let found = |score| Found {
        rank: n,
        score,
        span: None,
    };
    let legs = [("w", Some(w)), ("v", v)].into_iter();
    let legs = legs.filter_map(|(leg, score)| Some((leg.to_owned(), found(score?))));
    RowAsked {
        n,
        kind: read(&json!("memory.record")),
        place: read(place),
        text,
        fields: BTreeMap::new(),
        occurred: None,
        learned: 1_790_000_000_000,
        legs: legs.collect(),
    }
}

fn is_cjk(letter: char) -> bool {
    matches!(
        letter,
        '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}'
    )
}

// BUG-059: the frozen guest counts first hits in lowercased UTF-16. To test
// original-text spans independently of the Rust ranker, ask the same guest a
// second time with the longest original prefix that fits each hit offset.
fn original_offsets(budget: u32) -> String {
    tested(budget).replacen(
        "fpos[k] = pos;",
        r#"
      let index = pos;
      if (low.length !== txt.length) {
        while (index > 0 && txt.slice(0, index).toLowerCase().length > pos) index--;
      }
      fpos[k] = index;"#,
        1,
    )
}

fn compare(
    told: &ProgramAsked,
    actual: Decision,
    frozen: &Decision,
    corrected: &Decision,
) -> usize {
    assert_eq!(&actual, corrected, "{}", told.question);
    let mut expected = frozen.clone();
    let mut changes = 0;
    for (op, original) in actual.operations.iter().zip(&mut expected.operations) {
        let (Operation::Order { rows }, Operation::Order { rows: before }) = (op, original) else {
            continue;
        };
        for (row, old) in rows.iter().zip(before) {
            let input = &told.rows[row.row as usize];
            assert_eq!(input.n, row.row);
            assert_eq!(row.score.to_bits(), old.score.to_bits());
            if let Some(span) = row.span {
                assert!(span.of(&input.text).is_some(), "{span:?} in {input:?}");
            }
            if row.span != old.span {
                assert!(row.span.is_some() && old.span.is_some());
                assert!(!told.question.contains(is_cjk));
                assert_ne!(
                    input.text.to_lowercase().encode_utf16().count(),
                    input.text.encode_utf16().count()
                );
                old.span = row.span;
                changes += 1;
            }
        }
    }
    assert_eq!(actual, expected, "{}", told.question);
    changes
}

proptest! {
    // A unique term far from either edge retains exactly 128 UTF-16 units before
    // it and 512 in total, even with expanding and surrogate-pair prefixes.
    #[test]
    fn original_byte_window_survives_case_expansion(dots in 0..256usize, ducks in 0..80usize) {
        let plan = plan::shipped(V3).unwrap();
        let Process::Block(block) = &plan.rounds[0].process else { unreachable!() };
        let prefix = "İ".repeat(dots) + &"🦆".repeat(ducks) + &"x".repeat(256) + " ";
        let from = prefix.len() as u32 - 128;
        let text = prefix + "heron " + &"y".repeat(512);
        let place = proofs_host::program::world();
        let input = told("heron".into(), vec![row(0, &place, text, 1.0, None)]);
        let decision = blocks::decide(block, &input).unwrap();
        let Operation::Order {rows} = &decision.operations[0] else { panic!("{decision:?}") };
        prop_assert_eq!(rows[0].span, Some(Span {from, to: from + 512}));
    }
}

fn told(question: String, rows: Vec<RowAsked>) -> ProgramAsked {
    ProgramAsked {
        question,
        round: 1,
        now_ms: 1_790_000_000_000,
        values: BTreeMap::new(),
        rows,
        reader_tokens: None,
    }
}

#[test]
fn unicode_v3_decides_and_answers_as_the_program_that_was_tested() {
    for (budget, sum, file) in FILES {
        assert_eq!(sha256(tested(budget).as_bytes()), sum, "{budget}");
        // A variable may name a file that is not on this machine: the sum above stands without it.
        let at_hand = std::env::var_os(file).and_then(|path| std::fs::read_to_string(path).ok());
        if let Some(text) = at_hand {
            assert_eq!(text, tested(budget), "{file}");
        }
    }
    let plan = plan::shipped(V3).expect("it is shipped");
    let program = tested_plan(TESTED);
    assert_eq!(plan.rounds.len(), 1);
    assert_eq!(plan.rounds[0].gather, program.rounds[0].gather);
    let Process::Block(block) = &plan.rounds[0].process else {
        panic!("a block that is shown a part of each row: {plan:?}")
    };

    let filled = Filled::with(&[]);
    let place = &filled.home.place;
    let shown = |text: String| -> String { text.chars().take(1_200).collect() };
    let of_the_talk = |question: &String| {
        let rows = TURNS.iter().take(60).cloned().enumerate();
        let rows = rows.map(|(n, text)| row(n, place, shown(text), 30.0 - n as f32 / 8.0, None));
        told(question.clone(), rows.collect())
    };
    let mut asked_of: Vec<ProgramAsked> = TALK.questions.iter().map(of_the_talk).collect();
    let mut seed = 7_u64;
    let mut any = |sorts: usize, pieces: usize| -> String {
        let among = PIECES[..=sorts].join(" ");
        let among: Vec<&str> = among.split(' ').collect();
        let piece = |_| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            let drawn = (seed >> 33) as usize;
            let space = [" ", ""][drawn % 2];
            [among[drawn / 2 % among.len()], space].concat()
        };
        (0..pieces).map(piece).collect()
    };
    for case in 0..150 {
        let question = any(case % 3, 1 + case % 8);
        let rows = (0..12).map(|n| {
            let text = any(2, [0, 1, 6, 60, 120, 200][(n + case) % 6]);
            let w = [2.5, 0.5, 0.5, 0.0, 7.1, -1.0, 0.3][(n * 3 + case) % 7];
            let v = [None, Some(0.71), Some(0.2), Some(0.71), Some(0.0)][(n + case) % 5];
            row(n, place, shown(text), w, v)
        });
        asked_of.push(told(question, rows.collect()));
    }
    let both = asked_of
        .iter()
        .flat_map(|told| FILES.map(|(budget, ..)| (budget, told)));
    let cases = both.collect::<Vec<_>>();
    let frozen = filled.decided(&cases, tested);
    let corrected = filled.decided(&cases, original_offsets);
    let mut expanding_divergences = 0;
    for (idx, input) in asked_of.iter().enumerate() {
        for (said, budget) in BUDGETS {
            let told = ProgramAsked {
                reader_tokens: said,
                ..input.clone()
            };
            let ours = blocks::decide(block, &told).unwrap();
            let at = idx * FILES.len() + usize::from(budget != 4_000);
            let changed = compare(&told, ours, &frozen[at], &corrected[at]);
            if idx < TALK.questions.len() {
                assert_eq!(changed, 0, "{}", told.question);
            }
            expanding_divergences += changed;
        }
    }
    assert!(
        expanding_divergences > 0,
        "expected at least one UTF-16-expanding row span divergence across the 150 synthetic cases"
    );

    for question in &TALK.questions[..4] {
        for (said, budget) in BUDGETS {
            let written = json!({"Written": tested_plan(&tested(budget))});
            let asks = [shipped(V3), written]
                .map(|plan| with(&asked(question, plan), json!({ "reader_tokens": said })));
            let [ours, theirs] = filled.at_one_time(asks);
            assert_eq!(ours, theirs, "{said:?}: {question}");
            assert_eq!(
                (&ours.0["mark"], &ours.0["plan"]["name"]),
                (&json!("Full"), &json!(V3))
            );
        }
    }
}

#[test]
fn the_owner_reads_unicode_v3_changes_it_and_keeps_it() {
    let filled = Filled::with(&[]);
    let mut seen = filled
        .home
        .owner("recall.plan.get", json!({ "Effort": V3 }));
    let mut plan = seen["plans"][0]["plan"].take();
    assert_eq!(Some(&read::<Plan>(&plan)), plan::shipped(V3));
    plan["rounds"][0]["process"]["Block"]["values"]["rows_cjk"] = json!("2");
    let kept = json!({ "id": null, "plan": plan });
    let kept = filled.home.owner("recall.plan.save", kept);
    let kept = json!({"Saved": {"plan": kept["saved"]["plan"], "version": null}});
    assert_eq!(
        filled.home.setting("machine.code_guest.budget"),
        2_000_000_000
    );
    for (index, question) in TALK.questions.iter().skip(1).step_by(2).enumerate() {
        let (reply, _) = filled.ask(&asked(question, shipped(V3)));
        assert_eq!(reply["mark"], "Full");
        assert_eq!(reply["plan"]["not_run"], json!([]), "{question}");
        let words = json!({"round": 1, "leg": "w", "hits": 80});
        assert_eq!(reply["plan"]["legs"][0], words, "{question}");
        let rows = list(&reply["rows"]);
        assert!(
            !rows.is_empty() && rows.iter().all(|r| text(&r["text"]).contains('。')),
            "{question}: {reply}"
        );
        if index == 0 {
            let (changed, _) = filled.ask(&asked(question, kept.clone()));
            assert_eq!(changed["plan"]["not_run"], json!([]), "{changed}");
            assert!(rows.len() > 2, "{reply}");
            assert_eq!(list(&changed["rows"]), &rows[..2]);
        }
    }
}

#[test]
fn an_ask_at_medium_by_no_plan_runs_by_unicode_v3_and_with_a_vector_by_the_efforts_own() {
    let filled = Filled::with(&[]);
    for question in &TALK.questions[..6] {
        let written = json!({"Written": plan::of_effort(Effort::Medium)});
        let plans = [Value::Null, shipped("medium"), shipped(V3), written];
        let [none, medium, v3, written] = plans.map(|plan| asked(question, plan));
        let by_vector = [&none, &medium].map(|ask| with(ask, json!({ "vector": [1.0, 0.0] })));
        let [own, by_name] = by_vector;
        let asks = [own, by_name, none, v3, medium, written];
        let [own, by_name, none, v3, medium, written] = filled.at_one_time(asks);
        assert_eq!(none, v3, "{question}");
        assert_eq!(medium, written, "{question}");
        for (reply, name) in [(&none.0, V3), (&medium.0, "medium")] {
            assert_eq!(
                (&reply["mark"], &reply["plan"]["name"]),
                (&json!("Full"), &json!(name))
            );
        }
        let ((mut own, own_bytes), (named, bytes)) = (own, by_name);
        assert_eq!(
            (&own["effort"], &own["plan"]),
            (&json!("medium"), &Value::Null)
        );
        own["plan"] = named["plan"].clone();
        assert_eq!(own, named, "{question}");
        let [own_bytes, bytes] = [&own_bytes, &bytes].map(|hex| hex.as_str().expect("hex"));
        assert!(bytes.starts_with(own_bytes), "{question}");
    }
}

fn steps_of<'a>(records: impl Iterator<Item = &'a str>) -> String {
    let mut steps = BTreeMap::<_, Vec<f64>>::new();
    for (name, ms) in records.flat_map(phases) {
        steps.entry(name).or_default().push(ms);
    }
    assert!(!steps.is_empty(), "the log tells of the steps");
    let told = steps.into_iter().map(|(name, times)| {
        let (p50, p95, _) = percentiles(times);
        format!("{name} {p50:.2} / {p95:.2}")
    });
    told.collect::<Vec<_>>().join(", ")
}

#[test]
fn an_ask_by_unicode_v3_is_within_the_speed_bar() {
    const WARMUP: usize = 8;
    let questions = &TALK.questions;
    let asks = 2 * questions.len();
    let mut filled = Filled::with(&[("ONEIRON_STEP_PROFILE", "1")]);
    let written = json!({"Written": tested_plan(TESTED)});
    let plans = [shipped("medium"), shipped(V3), written];
    let of_two = (0..WARMUP + asks).flat_map(|n| [(n, n / 2 % 2), (n, 1 - n / 2 % 2)]);
    let order: Vec<(usize, usize)> = of_two.chain((0..WARMUP + asks).map(|n| (n, 2))).collect();
    let mut took = [Vec::new(), Vec::new(), Vec::new()];
    for (n, which) in &order {
        let question = &questions[n % questions.len()];
        let ask = asked(question, plans[*which].clone());
        let began = Instant::now();
        let (reply, _) = filled.ask(&ask);
        let ms = ms(began.elapsed());
        assert_eq!(reply["mark"], "Full", "{question}: {reply}");
        if *n >= WARMUP {
            took[*which].push(ms);
        }
    }
    let (default, _) = filled.ask(&asked(&questions[0], Value::Null));
    let fixed = json!({"Fixed":{"operations":[],"next":"Return"}});
    assert_eq!(crate::code::recall(&filled.home, fixed)["mark"], "Full");
    filled.home.stop();

    let [(today, today_95, _), (v3, v3_95, _), (guest, guest_95, _)] = took.map(percentiles);
    println!("recall.ask at medium, no vector, {BUILD}, 240 turns, {asks} asks of each plan:");
    println!("  medium     p50 {today:.2} ms, p95 {today_95:.2} ms");
    println!("  unicode_v3 p50 {v3:.2} ms, p95 {v3_95:.2} ms");
    let log = std::fs::read_to_string(filled.home.file("host.log")).expect("host.log");
    let steps: Vec<_> = log
        .lines()
        .filter_map(|line| line.strip_prefix("host.steps: recall.ask "))
        .collect();
    assert_eq!(steps.len(), order.len() + 2, "one of each ask");
    for step in &steps {
        // The total, twelve phase times and the read count.
        assert_eq!(step.split_whitespace().count(), 14, "{step}");
    }
    for (which, name) in ["medium", V3].into_iter().enumerate() {
        let its = order.iter().zip(&steps);
        let its = its.filter(|((n, of), _)| *n >= WARMUP && *of == which);
        let its = its.map(|(_, &record)| record);
        println!(
            "  {name:<10} p50 / p95 of its host.steps in ms: {}",
            steps_of(its)
        );
    }
    let guests: Vec<_> = guest_runs(&log).collect();
    assert_eq!(
        guests.len(),
        WARMUP + asks,
        "a guest runs the tested program alone"
    );
    assert_eq!(log.matches("host.guest: recall.ask ").count(), guests.len());
    for guest in &guests {
        let observed: Vec<_> = phases(guest).map(|(name, _)| name).collect();
        assert_eq!(
            observed,
            [
                "view_call",
                "pack_input",
                "prepare",
                "list_verbs",
                "surface",
                "runner",
                "wasm_start",
                "wasm_run",
                "wasm_drop"
            ]
        );
    }
    let its = steps_of(guests.into_iter().skip(WARMUP));
    println!("  the tested program {guest:.2} / {guest_95:.2} ms, its host.guest: {its}");

    assert_eq!(default["plan"]["name"], V3, "{default}");
    // Another profile's times say nothing of the bar.
    assert!(
        cfg!(debug_assertions) || v3 <= today + BAR_MS,
        "OVER_SPEED_BAR: unicode_v3 {v3:.2} ms, medium {today:.2} ms, and the bar is {BAR_MS} ms more"
    );
}
