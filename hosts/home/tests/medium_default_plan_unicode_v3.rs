//! The plan `unicode_v3`, shipped by name, in a vault the program serves under this machine's default Settings: it is the
//! plan that was tested, but for where its program reads the reader's budget; it answers over long Japanese turns within
//! the fuel of a step; `medium` asked by name answers as that effort does; and which of the two an ask at medium that
//! names no plan runs by is what the speed measured here says.

use pack_recall_ranking::effort_plan::Effort;
use pack_recall_ranking::plan::{self, Found, Plan, Process, ProgramAsked, RowAsked};
use proofs_host::kit::sha256;
use proofs_host::program::{Home, output, read, text, wait_for};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

/// The program that was tested, to the letter, for a budget of 4,000 tokens; for another its first line says another.
const TESTED: &str = include_str!("fixtures/unicode_v3_b4000.js");
const FIRST_LINE: &str = "const BUDGET_TOKENS = 4000;";

/// The two files that were tested: the budget of each, the SHA-256 of its bytes, and the variable that may name it.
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

const V3: &str = "unicode_v3";
/// How much longer than one by today's plan the middle ask by `unicode_v3` may take for that to be the default.
const BAR_MS: f64 = 10.0;

/// What a person talked about over some months, eight subjects in English and eight others in Japanese, a paragraph each,
/// and what is asked of it later, in the two languages by turns.
#[derive(Deserialize)]
struct Talk {
    english: Vec<String>,
    japanese: Vec<String>,
    questions: Vec<String>,
}

static TALK: LazyLock<Talk> = LazyLock::new(|| {
    serde_json::from_str(include_str!("fixtures/unicode_v3_talk.json")).expect("the talk reads")
});

/// The rows of that talk, English and Japanese by turns: 120 of 600 to 1,800 characters and 120 of 1,200 and more. Each is
/// of another day, begins with another subject or another sentence of it, and goes on to the next subjects until it is long
/// enough. Every third holds several turns, of the person and of the assistant.
fn turns() -> Vec<String> {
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
}

/// A served vault that holds the turns. The tests of this file go one after another, so that none works beside the one that
/// measures.
struct Filled {
    home: Home,
    _alone: MutexGuard<'static, ()>,
}

impl Filled {
    fn with(env: &[(&str, &str)]) -> Filled {
        static ALONE: Mutex<()> = Mutex::new(());
        let alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        let home = Home::with_env(&["codemode", "recall"], env);
        home.never_ask();
        let put = |(n, text): (usize, &String)| {
            let args = json!({
                "kind": "memory.record", "text": text, "fields": {}, "source": "Observed",
                "level": 0, "written_from": [], "origin": format!("turn {n}").into_bytes()
            });
            json!({"verb": "memory.put_record", "place": home.place, "args": args})
        };
        let calls: Vec<Value> = turns().iter().enumerate().map(put).collect();
        for some in calls.chunks(60) {
            let mut said = home.ask("calls", json!({ "calls": some }));
            let answers = said["result"]["answers"].as_array_mut();
            let answers = answers.expect("an answer for each");
            assert_eq!(answers.len(), some.len());
            answers
                .iter_mut()
                .for_each(|answer| drop(output(answer.take())));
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

    /// What each of these programs decides when it is told this, run as a step of a plan is run.
    fn decided<const N: usize>(&self, programs: [&str; N], told: &ProgramAsked) -> [Value; N] {
        let input = serde_json::to_vec(told).expect("plain data");
        let sources = programs.map(|code| {
            json!({"Code": {
                "handle": "process", "code": code, "input": input, "imports": [],
                "source": "Vault", "language": "javascript"
            }})
        });
        let asked = json!({ "sources": sources.to_vec() });
        let viewed = self.home.owner("codemode.view", asked);
        std::array::from_fn(|n| {
            let ran = &viewed["sources"][n]["state"]["Ran"];
            assert_eq!(ran["state"], "Finished", "{ran}");
            serde_json::from_str(text(&ran["output"])).expect("a decision")
        })
    }
}

/// `question` at medium, by `plan` where one is named.
fn asked(question: &str, plan: Value) -> Value {
    json!({"question": question, "kinds": [], "seeds": [], "effort": "medium", "plan": plan})
}

fn shipped(name: &str) -> Value {
    json!({"Shipped": {"name": name}})
}

/// The tested program with this budget.
fn tested(budget: u32) -> String {
    let first = format!("const BUDGET_TOKENS = {budget};");
    TESTED.replacen(FIRST_LINE, &first, 1)
}

/// The plan that was tested, with this program in it.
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

/// The shipped plan is the tested one, and its program the tested one but for the first line, which reads the budget. So
/// told a budget both decide the same, row by row, and the whole reply is the same; told none, or 0, it is 4,000.
#[test]
fn the_shipped_program_is_the_tested_one_and_reads_the_budget_it_is_told() {
    for (budget, sum, file) in FILES {
        assert_eq!(sha256(tested(budget).as_bytes()), sum, "{budget}");
        // A variable may name a file that is not on this machine: the sum above stands without it.
        let at_hand = std::env::var_os(file).and_then(|path| std::fs::read_to_string(path).ok());
        if let Some(text) = at_hand {
            assert_eq!(text, tested(budget), "{file}");
        }
    }
    let plan = plan::shipped(V3).expect("it is shipped");
    let Process::ProgramShown { program, .. } = &plan.rounds[0].process else {
        panic!("a program that is shown a part of each row: {plan:?}")
    };
    assert_eq!(*plan, tested_plan(&program.code));
    let (first, rest) = program.code.split_once('\n').expect("many lines");
    assert_eq!(TESTED.split_once('\n'), Some((FIRST_LINE, rest)));
    assert!(first.contains("inp.reader_tokens"), "{first}");

    let filled = Filled::with(&[]);
    let row = |(n, text): (u32, String)| {
        let found = Found {
            rank: n,
            score: 30.0 - n as f32 / 8.0,
            span: None,
        };
        RowAsked {
            n,
            kind: read(&json!("memory.record")),
            place: read(&filled.home.place),
            text: text.chars().take(1_200).collect(),
            fields: BTreeMap::new(),
            occurred: None,
            learned: 1_790_000_000_000,
            legs: [("w".to_owned(), found)].into(),
        }
    };
    let mut told = ProgramAsked {
        question: String::new(),
        round: 1,
        now_ms: 1_790_000_000_000,
        values: BTreeMap::new(),
        rows: (0..).zip(turns()).take(60).map(row).collect(),
        reader_tokens: None,
    };
    for question in &TALK.questions[..4] {
        told.question = question.clone();
        for (said, budget) in [
            (None, 4_000),
            (Some(0), 4_000),
            (Some(4_000), 4_000),
            (Some(8_192), 8_192),
        ] {
            told.reader_tokens = said;
            let [ours, theirs] = filled.decided([&program.code, &tested(budget)], &told);
            assert_eq!(ours, theirs, "{said:?}: {question}");
            assert_eq!(ours["operations"][1], json!({"Pack": {"tokens": budget}}));
        }
        for (budget, ..) in FILES {
            let written = json!({"Written": tested_plan(&tested(budget))});
            let asks = [shipped(V3), written].map(|plan| {
                let mut ask = asked(question, plan);
                ask["reader_tokens"] = json!(budget);
                ask
            });
            let [ours, theirs] = filled.at_one_time(asks);
            assert_eq!(ours, theirs, "{budget}: {question}");
            assert_eq!(
                (&ours.0["mark"], &ours.0["plan"]["name"]),
                (&json!("Full"), &json!(V3))
            );
        }
    }
}

/// `medium` asked by its name answers to the byte what its plan written out does. Where nobody names a plan the reply is
/// the same but for the word on the plan, which stands at the end of its bytes: the effort's own is not named.
#[test]
fn medium_asked_by_name_answers_as_the_effort_does() {
    let filled = Filled::with(&[]);
    for question in &TALK.questions[..6] {
        let written = json!({"Written": plan::of_effort(Effort::Medium)});
        let plans = [Value::Null, shipped("medium"), written];
        let asks = plans.map(|plan| asked(question, plan));
        let [(mut own, own_bytes), named, written] = filled.at_one_time(asks);
        assert_eq!(named, written, "{question}");
        let (named, bytes) = named;
        assert_eq!(
            (&named["mark"], &named["plan"]["name"]),
            (&json!("Full"), &json!("medium"))
        );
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

/// Eighty Japanese rows of 1,200 characters and more, as many as the leg by the words hands on, are ranked within the fuel
/// a step has by default. No English row holds a word of these questions.
#[test]
fn a_long_japanese_history_is_answered_within_the_default_fuel() {
    let filled = Filled::with(&[]);
    let fuel = filled.home.setting("machine.code_guest.budget");
    assert_eq!(fuel, 2_000_000_000);
    for question in TALK.questions.iter().skip(1).step_by(2) {
        let (reply, _) = filled.ask(&asked(question, shipped(V3)));
        assert_eq!(
            (&reply["mark"], &reply["plan"]["not_run"]),
            (&json!("Full"), &json!([]))
        );
        let words = json!({"round": 1, "leg": "w", "hits": 80});
        assert_eq!(reply["plan"]["legs"][0], words, "{question}");
        let rows = reply["rows"].as_array().expect("rows");
        let japanese = |row: &Value| row["text"].as_str().is_some_and(|text| text.contains('。'));
        assert!(
            !rows.is_empty() && rows.iter().all(japanese),
            "{question}: {reply}"
        );
    }
}

/// The middle one of these times, and the one that 95 of 100 do not pass.
fn p50_p95(mut ms: Vec<f64>) -> (f64, f64) {
    ms.sort_by(f64::total_cmp);
    (ms[ms.len() / 2], ms[(ms.len() * 95).div_ceil(100) - 1])
}

/// The rule of the default at medium where no vector leg runs: `unicode_v3`, if its middle ask takes at most 10 ms longer
/// than one by today's plan, else today's. Each question is asked by both, each first as often as the other, and timed as
/// a caller at the door waits for it.
#[test]
fn an_ask_at_medium_that_names_no_plan_runs_by_the_one_the_speed_bar_says() {
    const WARMUP: usize = 8;
    let questions = &TALK.questions;
    let asks = 2 * questions.len();
    let mut filled = Filled::with(&[("ONEIRON_STEP_PROFILE", "1")]);
    let mut took = [Vec::new(), Vec::new()];
    for (n, question) in questions.iter().cycle().take(WARMUP + asks).enumerate() {
        let first = n / 2 % 2;
        for which in [first, 1 - first] {
            let ask = asked(question, shipped(["medium", V3][which]));
            let began = Instant::now();
            let (reply, _) = filled.ask(&ask);
            let ms = began.elapsed().as_secs_f64() * 1_000.0;
            assert_eq!(reply["mark"], "Full", "{question}: {reply}");
            if n >= WARMUP {
                took[which].push(ms);
            }
        }
    }
    let (default, _) = filled.ask(&asked(&questions[0], Value::Null));
    filled.home.stop();

    let [(today, today_95), (v3, v3_95)] = took.map(p50_p95);
    let build = if cfg!(debug_assertions) {
        "test profile"
    } else {
        "release"
    };
    println!("recall.ask at medium, no vector, {build}, 240 turns, {asks} asks of each plan:");
    println!("  medium     p50 {today:.2} ms, p95 {today_95:.2} ms");
    println!("  unicode_v3 p50 {v3:.2} ms, p95 {v3_95:.2} ms");
    println!("  host.guest of unicode_v3, p50 / p95 in ms:");
    let log = std::fs::read_to_string(filled.home.file("host.log")).expect("host.log");
    let lines = log
        .lines()
        .filter_map(|line| line.strip_prefix("host.guest: recall.ask runs=1 "));
    let mut steps: Vec<(&str, Vec<f64>)> = Vec::new();
    for step in lines
        .skip(WARMUP)
        .take(asks)
        .flat_map(str::split_whitespace)
    {
        let (name, us) = step.split_once('=').expect("a step and its time");
        let ms = us.parse::<f64>().expect("microseconds") / 1_000.0;
        match steps.iter_mut().find(|(step, _)| *step == name) {
            Some((_, times)) => times.push(ms),
            None => steps.push((name, vec![ms])),
        }
    }
    assert!(!steps.is_empty(), "{log}");
    for (name, times) in steps {
        assert_eq!(times.len(), asks, "one of each ask: {name}");
        let (p50, p95) = p50_p95(times);
        println!("    {name:<10} {p50:.2} / {p95:.2}");
    }

    let within = v3 <= today + BAR_MS;
    if !within {
        println!(
            "OVER_SPEED_BAR ({build}): unicode_v3 p50 {v3:.2} ms, p95 {v3_95:.2} ms, \
             medium p50 {today:.2} ms, p95 {today_95:.2} ms. The bar is medium's p50 and \
             {BAR_MS} ms more, so an ask at medium runs by medium"
        );
    }
    let ran_by = default["plan"]["name"]
        .as_str()
        .or(default["effort"].as_str());
    assert_eq!(
        ran_by,
        Some(if within { V3 } else { "medium" }),
        "{default}"
    );
}
