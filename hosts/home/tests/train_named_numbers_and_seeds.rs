//! Training and evaluation run in separate units. The real CLI stages both sets of inputs.
#[path = "training_lab/mod.rs"]
mod training_lab;
use training_lab::{Lab, ROWS, Run, SETTINGS, destination};
#[path = "training_lab/counting.rs"]
mod counting_lab;
use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::BlobHash;
use counting_lab::{CHECKPOINT, CHECKPOINT_BYTES, COUNTER, counted};
use host_home::linked::linked;
use host_job_unit::Plan;
use host_node::outside::local_scope::training::kept_at;

use pack_model_training::forms::{
    Better, Destination, EvaluateArgs, EvaluationOutcome, EvaluationPlan, EvaluationState, Found,
    GoOnFrom, Goal, GoalNumber, HostRecord, JudgeArgs, JudgeSeen, JudgedStart, Judging, Margin,
    Metric, Named, OnDisk, RecordOf, RunJudged, RunState, SEED_WORD, StartPlan, Statistic, Verdict,
};
use proofs_host::program::{read, said, with};
use proofs_host::seats::{Company, apart, key_of};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
/// The two programs of the skill, by their files' names, and the skill's text.
const TRAINER: &str = "train.py";
const EVALUATOR: &str = "evaluate.py";
const TRAIN_PY: &str = r#"settings, result, checkpoint, record, seed = sys.argv[1:6]
with open(settings) as f:
    told = json.load(f)
said = ["folder " + " ".join(sorted(os.listdir(".")))]
if told.get("wait_card"):
    open("card.wanted", "w").close()
    waited = 0
    while not os.path.exists("card.looked") and waited < 3000:
        time.sleep(0.01)
        waited += 1
    said.append("card looked" if os.path.exists("card.looked") else "card not looked")
count, state, _ = count_from(seed, told, checkpoint, said)
with open(result + ".tmp", "w") as f:
    f.write("count %d %d seed %s\n%s\n" % (count, state, seed, json.dumps(told.get("numbers", []))))
os.replace(result + ".tmp", result)
own = [
    ["tokens_seen", count * 16, "tokens"],
    ["steps", count, "steps"],
    ["seconds", count / 10000, "s"],
    ["tokens_a_second", 160000, "tokens/s"],
    ["card_peak_mib", 512, "MiB"],
    ["parameters", 1000, "parameters"],
    ["occupied_ms", 424242, "ms"],
]
losses = told.get("losses", {})
if seed in losses:
    own.append(["train_loss", losses[seed], "nats"])
with open(record + ".tmp", "w") as f:
    json.dump([{"name": n, "number": v, "unit": u} for n, v, u in own], f)
os.replace(record + ".tmp", record)
print("\n".join(said))
"#;
const EVALUATE_PY: &str = r#"import json, os, sys

result, held_out, record = sys.argv[1:4]
said = ["folder " + " ".join(sorted(os.listdir(".")))]
unread = 0
for name in sys.argv[4:]:
    try:
        with open(name, "rb") as f:
            f.read(1)
        said.append("read " + name)
    except OSError:
        said.append("cannot read " + name)
        unread += 1
if unread:
    print("\n".join(said))
    sys.exit(1)
with open(result) as f:
    numbers = json.loads(f.read().split("\n")[1])
with open(held_out) as f:
    cases = len([line for line in f if line.strip()])
said.append("cases %d" % cases)
named = [{"name": n, "number": v, "unit": u} for n, v, u in numbers]
named.append({"name": "held_out_cases", "number": cases, "unit": "cases"})
with open(record + ".tmp", "w") as f:
    json.dump(named, f)
os.replace(record + ".tmp", record)
print("\n".join(said))
"#;
const SKILL: &str = "---
name: count-and-judge
description: Counts from its seed, writes a record of what it counted, and evaluates its result on held-out cases.
---
# Count and judge

`train.py <settings> <result> <checkpoint> <record> <seed>` counts up to `to` from its seed, writes the checkpoint every
`every` counts and goes on from one it is shown, and writes what it counted as its record. `evaluate.py <result>
<held-out> <record>` writes the numbers the result names, and how many cases the held-out part holds, as its record.
";

/// The run's own files, as the commands name them.
const RESULT: &str = "model.safetensors";
const RECORD: &str = "record.json";
const HELD_OUT: &str = "held_out.jsonl";
const EVALUATION: &str = "evaluation.json";
const HARNESS: &str = "judged/exact@1";

/// The lead's rows, one a line: the last two are held out.
const LINES: &str = "{\"x\":1,\"y\":1}\n{\"x\":1,\"y\":0}\n{\"x\":2,\"y\":1}\n{\"x\":2,\"y\":0}\n\
    {\"x\":3,\"y\":1}\n{\"x\":3,\"y\":0}\n";

#[test]
fn the_evaluation_runs_in_a_second_unit_shown_the_result_and_the_held_out_part_alone() {
    apart(
        "the_evaluation_runs_in_a_second_unit_shown_the_result_and_the_held_out_part_alone",
        || {
            let lab = Lab::open();
            let judged = judging(1, Some(evaluation(&[])), None);
            let run = lab.started("trained", counting(&[]), judged, &[]);
            let (order, attempts) = lab.ran(&run);
            let folder = format!("folder SKILL.md {EVALUATOR} {ROWS} {SETTINGS} {TRAINER}");
            assert_eq!(lab.said(attempts[0]).lines().next(), Some(folder.as_str()));
            let trained = lab.launch(attempts[0]).request.inputs;
            let held_out = |(path, hash): &(PathBuf, ContentHash)| {
                path.ends_with(HELD_OUT) || hash.0 == run.cut.held_out.hash.0
            };
            assert!(!trained.iter().any(held_out), "{trained:?}");
            let result = lab.result(&run, &order);
            let (evaluation, state) = lab.evaluated(&run, "trained, evaluated");
            assert_ne!(evaluation, order, "an order of its own");
            let cases = named("held_out_cases", 2.0, "cases");
            assert_eq!(
                state,
                EvaluationState::Evaluated {
                    record: vec![cases]
                }
            );
            let unit = lab.attempts(&evaluation)[0];
            assert!(!attempts.contains(&unit), "a unit of its own");
            let launched = lab.launch(unit);
            assert!(launched.file_wall && !launched.network);
            let shown: BTreeMap<String, [u8; 32]> = launched
                .request
                .inputs
                .iter()
                .map(|(path, hash)| (path.file_name().unwrap().to_str().unwrap().into(), hash.0))
                .collect();
            let names: Vec<&str> = shown.keys().map(String::as_str).collect();
            assert_eq!(names, ["SKILL.md", EVALUATOR, HELD_OUT, RESULT, TRAINER]);
            assert_eq!(shown[HELD_OUT], run.cut.held_out.hash.0);
            assert_eq!(shown[RESULT], BlobHash::of(&result).0);
            assert!(!shown.values().any(|hash| *hash == run.cut.training.hash.0));
            let said = lab.said(unit);
            let folder = format!("folder SKILL.md {EVALUATOR} {HELD_OUT} {RESULT} {TRAINER}");
            assert_eq!(said.lines().next(), Some(folder.as_str()), "{said}");
        },
    );
}

#[test]
fn a_planted_evaluation_that_reads_the_training_part_fails() {
    apart(
        "a_planted_evaluation_that_reads_the_training_part_fails",
        || {
            let lab = Lab::open();
            let mut settings = counting(&[]);
            settings["every"] = json!(10_000);
            settings["size"] = json!(CHECKPOINT_BYTES);
            let planted = judging(1, Some(evaluation(&[ROWS, CHECKPOINT])), None);
            let run = lab.started("planted", settings, planted, &[CHECKPOINT]);
            lab.ran(&run);
            let (order, state) = lab.evaluated(&run, "planted, evaluated");
            let failed = EvaluationState::Failed {
                why: Name::new("gpu.exited"),
            };
            assert_eq!(state, failed);
            let said = lab.said(lab.attempts(&order)[0]);
            for name in [ROWS, CHECKPOINT] {
                assert!(said.contains(&format!("cannot read {name}\n")), "{said}");
            }
            let kept = lab
                .records(&run)
                .evaluation
                .expect("the evaluation stands beside the run");
            assert_eq!(kept.state, failed, "no record came home");
        },
    );
}

#[test]
fn five_named_numbers_come_back_in_one_read_and_the_goal_judges_by_the_third() {
    apart(
        "five_named_numbers_come_back_in_one_read_and_the_goal_judges_by_the_third",
        || {
            let lab = Lab::open();
            let losses = |en: f64, ja: f64, code: f64, math: f64| {
                json!([
                    ["loss_en", en, "nats"],
                    ["loss_ja", ja, "nats"],
                    ["loss_code", code, "nats"],
                    ["loss_math", math, "nats"]
                ])
            };
            let judged = |label: &str, numbers: Value| {
                let mut settings = counting(&[]);
                settings["numbers"] = numbers;
                let run = lab.started(
                    label,
                    settings,
                    judging(1, Some(evaluation(&[])), None),
                    &[],
                );
                lab.ran(&run);
                run
            };
            let incumbent = judged("incumbent", losses(2.0, 3.0, 1.5, 2.5));
            let challenger = judged("challenger", losses(2.2, 3.1, 1.2, 2.5));
            for (run, label) in [
                (&incumbent, "incumbent, evaluated"),
                (&challenger, "challenger, evaluated"),
            ] {
                let (_, state) = lab.evaluated(run, label);
                assert!(
                    matches!(state, EvaluationState::Evaluated { .. }),
                    "{state:?}"
                );
            }
            let seen = lab.records(&challenger);
            let five = [
                ("loss_en", 2.2, "nats"),
                ("loss_ja", 3.1, "nats"),
                ("loss_code", 1.2, "nats"),
                ("loss_math", 2.5, "nats"),
                ("held_out_cases", 2.0, "cases"),
            ]
            .map(|(name, number, unit)| named(name, number, unit));
            let state = seen.evaluation.map(|evaluation| evaluation.state);
            assert_eq!(
                state,
                Some(EvaluationState::Evaluated {
                    record: five.to_vec()
                })
            );
            let records = seen
                .records
                .expect("the run's own records, in the same read");
            assert!(records.program.iter().any(|named| named.name == "steps"));
            let loss = |name: &str, thousandths| {
                let margin = Margin::Thousandths(thousandths);
                number(RecordOf::Evaluation, name, Better::Lower, false, margin)
            };
            let goal_by = |axis| goal(&[1], axis, vec![loss("loss_ja", 200)], Statistic::Mean);
            let third = lab.judged(
                &[&incumbent],
                &[&challenger],
                goal_by(loss("loss_code", 100)),
            );
            let found = (third.axis.found, third.floors[0].found.clone());
            assert_eq!(
                (third.verdict, found),
                (Verdict::Better, (Found::Better, Found::Even))
            );
            let first = lab.judged(&[&incumbent], &[&challenger], goal_by(loss("loss_en", 100)));
            assert_eq!(
                (first.verdict, first.axis.found),
                (Verdict::NotBetter, Found::Worse)
            );
            let more = judged("five names, four allowed", losses(2.0, 3.0, 1.5, 2.5));
            lab.c.set("train.record.names_max", json!({"Int": 4}));
            let (_, state) = lab.evaluated(&more, "five names, four allowed, evaluated");
            let unfit = Name::new("train.record_unfit");
            assert_eq!(state, EvaluationState::Failed { why: unfit });
        },
    );
}

#[test]
fn the_training_units_record_and_the_hosts_occupied_ms_are_kept_apart() {
    apart(
        "the_training_units_record_and_the_hosts_occupied_ms_are_kept_apart",
        || {
            let lab = Lab::open();
            let run = lab.started(
                "recorded",
                counting(&["wait_card"]),
                judging(1, None, None),
                &[],
            );
            let (order, attempts) = lab.ran(&run);
            let said = lab.said(attempts[0]);
            assert!(said.contains("card looked\n"), "{said}");
            let records = lab
                .records(&run)
                .records
                .expect("the take kept the run's records");
            let own = [
                ("tokens_seen", 480_000.0, "tokens"),
                ("steps", 30_000.0, "steps"),
                ("seconds", 3.0, "s"),
                ("tokens_a_second", 160_000.0, "tokens/s"),
                ("card_peak_mib", 512.0, "MiB"),
                ("parameters", 1_000.0, "parameters"),
                ("occupied_ms", 424_242.0, "ms"),
            ]
            .map(|(name, number, unit)| named(name, number, unit));
            assert_eq!(records.program, own);
            let ended = lab.c.read(&order)["attempts"].clone();
            let ended = ended.as_array().expect("the order's attempts").iter();
            let occupied = ended.map(|attempt| attempt[1]["end"]["occupied_ms"].as_u64().unwrap());
            let occupied: u64 = occupied.sum();
            let host = HostRecord {
                occupied_ms: occupied,
                card_alone: Some(true),
                went_on_from: None,
            };
            assert_eq!(records.host, host);
            assert_ne!(occupied, 424_242);
            let read_by = |of, name: &str| {
                let axis = number(of, name, Better::Lower, true, Margin::Noise);
                let goal = goal(&[1], axis, Vec::new(), Statistic::Mean);
                lab.judged(&[&run], &[&run], goal).axis
            };
            assert_eq!(
                read_by(RecordOf::Program, "occupied_ms").incumbent,
                [424_242.0]
            );
            assert_eq!(
                read_by(RecordOf::Host, "occupied_ms").incumbent,
                [occupied as f64]
            );
            let Found::Unknown { why } = read_by(RecordOf::Host, "tokens_seen").found else {
                panic!("the host measured no number of the program's")
            };
            assert!(why.contains("occupied_ms"), "{why}");
        },
    );
}

#[test]
fn a_version_better_in_the_mean_and_worse_in_its_worst_seed_is_judged_by_the_goals_statistic_both_ways()
 {
    apart(
        "a_version_better_in_the_mean_and_worse_in_its_worst_seed_is_judged_by_the_goals_statistic_both_ways",
        || {
            let lab = Lab::open();
            let version = |label: &str, losses: Value| -> Vec<Run> {
                let run = |seed: u64| {
                    let mut settings = counting(&[]);
                    settings["losses"] = losses.clone();
                    let label = format!("{label}, seed {seed}");
                    let run = lab.started(&label, settings, judging(seed, None, None), &[]);
                    lab.ran(&run);
                    run
                };
                [1, 2, 3].map(run).into()
            };
            let incumbent = version("incumbent", json!({"1": 5.0, "2": 5.0, "3": 5.0}));
            let challenger = version("challenger", json!({"1": 2.0, "2": 2.0, "3": 8.0}));
            let by = |statistic| {
                let margin = Margin::Thousandths(100);
                let loss = number(
                    RecordOf::Program,
                    "train_loss",
                    Better::Lower,
                    false,
                    margin,
                );
                let incumbent: Vec<&Run> = incumbent.iter().collect();
                let challenger = [&challenger[2], &challenger[0], &challenger[1]];
                let goal = goal(&[1, 2, 3], loss, Vec::new(), statistic);
                lab.judged(&incumbent, &challenger, goal)
            };
            let mean = by(Statistic::Mean);
            let paired = (mean.axis.incumbent.clone(), mean.axis.challenger.clone());
            assert_eq!(paired, (vec![5.0; 3], vec![2.0, 2.0, 8.0]));
            assert_eq!(
                (mean.verdict, mean.axis.found),
                (Verdict::Better, Found::Better)
            );
            let worst = by(Statistic::Worst);
            assert_eq!(
                (worst.verdict, worst.axis.found),
                (Verdict::NotBetter, Found::Worse)
            );
            let bar = by(Statistic::MeanUnderBar {
                significance_thousandths: 50,
            });
            assert_eq!(
                (bar.verdict, bar.axis.found),
                (Verdict::NotBetter, Found::Even)
            );
        },
    );
}

#[test]
fn a_second_process_on_the_card_makes_the_record_shared_and_the_time_comparison_unknown() {
    apart(
        "a_second_process_on_the_card_makes_the_record_shared_and_the_time_comparison_unknown",
        || {
            let lab = Lab::open();
            let alone = lab.started(
                "alone",
                counting(&["wait_card"]),
                judging(1, None, None),
                &[],
            );
            lab.ran(&alone);
            lab.c.unit.plants_a_process_on_the_card(std::process::id());
            let shared = lab.started(
                "shared",
                counting(&["wait_card"]),
                judging(1, None, None),
                &[],
            );
            let (_, attempts) = lab.ran(&shared);
            let said = lab.said(attempts[0]);
            assert!(said.contains("card looked\n"), "{said}");
            let card = |run: &Run| lab.records(run).records.expect("kept").host.card_alone;
            assert_eq!((card(&alone), card(&shared)), (Some(true), Some(false)));
            let span = number(
                RecordOf::Program,
                "seconds",
                Better::Lower,
                true,
                Margin::Noise,
            );
            let occupied = number(
                RecordOf::Host,
                "occupied_ms",
                Better::Lower,
                true,
                Margin::Noise,
            );
            let steps = number(
                RecordOf::Program,
                "steps",
                Better::Higher,
                false,
                Margin::Noise,
            );
            for (incumbent, challenger) in [(&alone, &shared), (&shared, &alone)] {
                for time in [&span, &occupied] {
                    let goal = goal(&[1], time.clone(), vec![steps.clone()], Statistic::Mean);
                    let seen = lab.judged(&[incumbent], &[challenger], goal);
                    assert_eq!(seen.verdict, Verdict::Unknown, "{seen:?}");
                    assert!(matches!(seen.axis.found, Found::Unknown { .. }), "{seen:?}");
                    assert_eq!(seen.floors[0].found, Found::Even, "{seen:?}");
                }
            }
        },
    );
}

#[test]
fn a_new_start_from_a_kept_checkpoint_ends_as_the_unstopped_run_and_names_it() {
    apart(
        "a_new_start_from_a_kept_checkpoint_ends_as_the_unstopped_run_and_names_it",
        || {
            let lab = Lab::open();
            let c = &lab.c;
            let settings = |flags: &[&str]| {
                let mut settings = counting(flags);
                settings["every"] = json!(10_000);
                settings["size"] = json!(CHECKPOINT_BYTES);
                settings
            };
            let checkpoints = &[CHECKPOINT];
            let unstopped = lab.started(
                "unstopped",
                settings(&["wait_card"]),
                judging(7, None, None),
                checkpoints,
            );
            let (order, _) = lab.ran(&unstopped);
            let whole = lab.result(&unstopped, &order);
            // The stopped run's program waits for its whole checkpoint to stand where the scope keeps it, then halts.
            let kept = kept_at(&c.scope().state, &BlobHash::of(&checkpoint(7, 10_000)));
            let mut halting = settings(&["wait_card"]);
            halting["halt_after"] = json!(1);
            halting["wait_kept"] = json!({"10000":kept.to_str().unwrap()});
            let stopped = lab.started("stopped", halting, judging(7, None, None), checkpoints);
            let (stopped_order, attempts, end) = lab.over(&stopped);
            assert_eq!((attempts.len(), end), (1, Err("gpu.exited".to_string())));
            assert!(lab.said(attempts[0]).contains("halted at 20000\n"));
            let seen = lab.read_run(stopped.cut.run);
            let told = seen.row.receipt.unwrap().take.evidence.unwrap();
            let hash = told.attempts[0].end.as_ref().and_then(|end| end.checkpoint);
            let hash = hash.expect("the stopped run kept a whole checkpoint");
            assert_eq!(hash, BlobHash::of(&checkpoint(7, 10_000)));
            let from = GoOnFrom {
                name: CHECKPOINT.into(),
                hash,
            };
            let goes_on = judging(7, None, Some(from.clone()));
            let goes_on = lab.started("goes on", settings(&["wait_card"]), goes_on, checkpoints);
            let (order, attempts) = lab.ran(&goes_on);
            assert_ne!(order, stopped_order, "an order of its own");
            let said = lab.said(attempts[0]);
            let folder =
                format!("folder SKILL.md {EVALUATOR} {ROWS} {SETTINGS} {CHECKPOINT} {TRAINER}");
            assert_eq!(said.lines().next(), Some(folder.as_str()), "{said}");
            assert!(said.contains("shown 10000\n"), "{said}");
            assert_eq!(lab.result(&goes_on, &order), whole);
            let host = |run: &Run| lab.records(run).records.expect("kept").host;
            assert_eq!(host(&goes_on).went_on_from, Some(from));
            let seen = lab.read_run(stopped.cut.run);
            let given_up = RunState::GivenUp {
                why: Name::new("gpu.exited"),
            };
            assert_eq!(
                seen.row.state, given_up,
                "the stopped run stays as it ended"
            );
            let margin = Margin::Thousandths(0);
            let occupied = number(RecordOf::Host, "occupied_ms", Better::Lower, true, margin);
            let mut by_time = goal(&[7], occupied, Vec::new(), Statistic::Mean);
            let alone = lab.judged(&[&unstopped], &[&goes_on], by_time.clone());
            assert!(
                matches!(alone.axis.found, Found::Unknown { .. }),
                "{alone:?}"
            );
            by_time.add_spans = true;
            let added = lab.judged(&[&unstopped], &[&goes_on], by_time);
            let [first, second, before] =
                [&unstopped, &goes_on, &stopped].map(|run| host(run).occupied_ms as f64);
            let spans = (added.axis.incumbent, added.axis.challenger);
            assert_eq!(spans, (vec![first], vec![second + before]));
        },
    );
}

#[test]
fn a_plan_naming_a_checkpoint_no_run_kept_is_refused_before_a_card_is_taken() {
    apart(
        "a_plan_naming_a_checkpoint_no_run_kept_is_refused_before_a_card_is_taken",
        || {
            let lab = Lab::open();
            let (c, lead) = (&lab.c, &lab.c.team.lead);
            let cut = lab.cut(json!({"Indices":[4,5]}));
            let from = GoOnFrom {
                name: CHECKPOINT.into(),
                hash: BlobHash::of(&checkpoint(7, 10_000)),
            };
            let start = JudgedStart {
                run: cut.run,
                skill: lab.skill.skill,
                program: None,
                plan: lab.judged_plan(&counting(&[]), Destination::Here),
                on_disk: OnDisk {
                    data: None,
                    checkpoints: vec![CHECKPOINT.into()],
                },
                build_steps: Vec::new(),
                judging: judging(7, None, Some(from)),
            };
            let word = c.refused(lead, "train.start", json!(start));
            assert_eq!(word, "train.checkpoint_not_kept");
            let seen = lab.read_run(cut.run);
            assert_eq!(seen.row.state, RunState::Prepared);
            let key = key_of(&json!(cut.run));
            assert!(c.by(lead, "gpu.order.by_key", key).is_null(), "no order");
            c.passes(3);
            assert!(c.unit.launches().is_empty(), "no unit, so no card");
        },
    );
}

#[test]
fn train_test_answers_and_error_keep_their_form() {
    apart("train_test_answers_and_error_keep_their_form", || {
        for (metric, byte, word) in [
            (Metric::Answers, 0_u8, "Answers"),
            (Metric::Error, 1, "Error"),
        ] {
            assert_eq!(postcard::to_allocvec(&metric).unwrap(), [byte], "{word}");
            assert_eq!(json!(metric), json!(word));
            assert_eq!(read::<Metric>(&json!(word)), metric);
        }
        let c = Company::open(linked);
        let asked = c.ask("form_schema", json!({"form": "train.form.test_args"}));
        let metric = &asked["result"]["schema"]["properties"]["metric"];
        assert_eq!(
            *metric,
            json!({"type": "string", "enum": ["Answers", "Error"]})
        );
    });
}

impl Lab {
    fn open() -> Self {
        let program = [COUNTER, TRAIN_PY].concat();
        let files = [(TRAINER, program.as_str()), (EVALUATOR, EVALUATE_PY)];
        let lab = Self::load(
            SKILL,
            &files,
            LINES,
            "train.evaluate train.records train.judge",
        );
        lab.c.unit.runs_entries_alongside();
        lab
    }

    fn judged_plan(&self, settings: &Value, target: Destination) -> StartPlan {
        let argv = [TRAINER, SETTINGS, RESULT, CHECKPOINT, RECORD, SEED_WORD];
        self.plan(
            &argv,
            settings.to_string().into_bytes(),
            target,
            HARNESS,
            RESULT,
        )
    }

    fn started(&self, label: &str, settings: Value, judging: Judging, checkpoints: &[&str]) -> Run {
        let cut = self.cut(json!({"Indices":[4,5]}));
        let made = self.c.ticket(&self.c.team, label, 60_000, |_, _| ());
        let plan = self.judged_plan(&settings, destination(&made));
        let extra = json!({
            "on_disk":{"data":null, "checkpoints":checkpoints}, "build_steps":[], "judging":judging,
        });
        self.start(cut, made, plan, extra)
    }

    fn evaluated(&self, run: &Run, label: &str) -> (Value, EvaluationState) {
        let (c, lead) = (&self.c, &self.c.team.lead);
        let made = c.ticket(&c.team, label, 60_000, |_, _| ());
        let destination = destination(&made);
        let asked = json!(EvaluateArgs {
            run: run.cut.run,
            destination
        });
        let first: EvaluationOutcome = read(&c.by(lead, "train.evaluate", asked.clone()));
        let EvaluationState::Ticketed { workload, .. } = first.state else {
            panic!("the evaluation waits for its ticket: {first:?}")
        };
        let named = json!({
            "entry": EVALUATOR,
            "inputs": [[HELD_OUT, run.cut.held_out.hash.0]],
            "model": "scratch",
            "revision": self.skill.hash,
            "rule": HARNESS,
            "verdict_file": EVALUATION,
            "deliverable": EVALUATION,
        });
        let mut ticket = with(&made, named);
        ticket["order"]["workload"] = json!(workload);
        said(self.stage(run, &["--evaluation"]));
        let order = c.order_of(&c.team, &ticket);
        let state = c.until("the end of the evaluation", || {
            let seen: EvaluationOutcome = read(&c.by(lead, "train.evaluate", asked.clone()));
            let over = matches!(
                seen.state,
                EvaluationState::Evaluated { .. } | EvaluationState::Failed { .. }
            );
            over.then_some(seen.state)
        });
        (order, state)
    }

    fn records(&self, run: &Run) -> RunJudged {
        self.call("train.records", json!({"run":run.cut.run}))
    }

    fn judged(&self, incumbent: &[&Run], challenger: &[&Run], goal: Goal) -> JudgeSeen {
        let ids = |runs: &[&Run]| runs.iter().map(|run| run.cut.run).collect();
        let args = JudgeArgs {
            incumbent: ids(incumbent),
            challenger: ids(challenger),
            goal,
        };

        self.call("train.judge", json!(args))
    }

    fn launch(&self, attempt: Id) -> Plan {
        self.c
            .unit
            .launches()
            .into_iter()
            .find(|plan| plan.request.key == attempt)
            .unwrap()
    }
}
/// The counting program's settings: 30,000 counts, and each of `flags` on.
fn counting(flags: &[&str]) -> Value {
    let mut settings = json!({"to": 30_000});
    for flag in flags {
        settings[*flag] = json!(true);
    }
    settings
}

/// A run judged by its seed and its program's own record, with this evaluation, going on from this checkpoint.
fn judging(seed: u64, evaluation: Option<EvaluationPlan>, from: Option<GoOnFrom>) -> Judging {
    Judging {
        seed: Some(seed),
        record: Some(RECORD.into()),
        evaluation,
        from,
    }
}

/// The evaluation program on the run's result and the held-out part, told to read these files as well.
fn evaluation(more: &[&str]) -> EvaluationPlan {
    let command = [
        "python3", "-I", "-B", EVALUATOR, RESULT, HELD_OUT, EVALUATION,
    ];
    EvaluationPlan {
        argv: command
            .iter()
            .chain(more)
            .map(|word| word.to_string())
            .collect(),
        held_out: HELD_OUT.into(),
        record: EVALUATION.into(),
    }
}

fn named(name: &str, number: f64, unit: &str) -> Named {
    Named {
        name: name.into(),
        number,
        unit: unit.into(),
    }
}

fn number(of: RecordOf, name: &str, better: Better, timed: bool, margin: Margin) -> GoalNumber {
    GoalNumber {
        of,
        name: name.into(),
        better,
        timed,
        margin,
    }
}

fn goal(seeds: &[u64], axis: GoalNumber, floors: Vec<GoalNumber>, statistic: Statistic) -> Goal {
    Goal {
        seeds: seeds.to_vec(),
        axis,
        floors,
        statistic,
        add_spans: false,
    }
}

/// The checkpoint the counting program writes after `count` counts from `seed`.
fn checkpoint(seed: u64, count: u64) -> Vec<u8> {
    let state = counted(seed, count);
    let mut body = format!("count {count} {state}\n").into_bytes();
    body.resize(CHECKPOINT_BYTES, 0);
    body
}
