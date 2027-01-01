//! Compare a trained result and its base on the same twelve held-out examples.
//! The trainer supplies files. Home's supervisor runs a real worker against both.
#![cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]

#[path = "training_lab/decision.rs"]
pub(crate) mod decision;
#[path = "../../../packs/pack-model-training/tests/model_training/trainer_scope.rs"]
pub(crate) mod trainer_scope;

use core_gate::core_body::part_a::memory::{READ_ROW, SeenRow};
use core_gate::host::LocalPort;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordBody, RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{BlobHash, RowKey};
use decision::{BASE, EXPORT, EXPORTED, HELD_OUT, RESULT, TRAINED, pin};
use host_home::training_serve::DeviceEvaluator;
use pack_gpu_jobs::forms::{OrderRef, OrderSeen};
use pack_model_training::forms::{
    AnswerPin, BaseManifest, CheckpointPin, EvaluatorHeard, FilePin, Holdout, LoadedHandle, Margin,
    Metric, Order, Paired, PositionDelta, PrepareArgs, PrepareChoices, PrepareChosen, Prepared,
    ProbeDelta, RunOutcome, RunRef, RunSeen, RunState, Seat, Served, Standing, TestArgs,
    TestCriterion, TestFailure, TestOutcome, TestPinned, TestPlan, TestScored, TestSeen, Winner,
};
use pack_model_training::{
    assessment, gpu as jobs, keys, kinds, ports, pure, verbs as train, words,
};
use proofs_host::models::decision_worker::{DecisionWorker, END, NO, Refuses, YES};
use proofs_host::{Build, Vault, decode, done, log_place, refused};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::{Arc, Mutex};
use trainer_scope::{FILLER, FINISH};

#[test]
fn train_paired_result() {
    let mut scene = Scene::open();
    let args = decision::comparison(scene.run, Some(campaign()), Metric::Answers, None);
    let interrupted = scene.stop_during(&args);
    scene.check_pins(&interrupted);
    scene.load_failures(&args);
    scene.score_once(&args);
    scene.measure_again();
    // Each test leaves 24 answers, four final frames and two logs. Each failure left one log.
    scene.discard([kinds::TEST, kinds::TEST_OUTPUT], [2, 2 * (24 + 4 + 2) + 2]);
}

#[test]
fn testing_run_with_erased_part_can_exit_and_discard() {
    let mut scene = Scene::open();
    let comparison = |metric| decision::comparison(scene.run, Some(campaign()), metric, None);
    let (answers, error) = (comparison(Metric::Answers), comparison(Metric::Error));
    assert_eq!(
        scene.test(Refuses::Nothing, &answers).0,
        RunState::Scored { better: true }
    );
    let stopped = scene.stop_during(&error);
    let order = stopped.tests[1].key;
    scene
        .vault
        .erase(&scene.rows[HELD_OUT.start as usize], home());
    let again = scene.vault.owner_answer(train::TEST, &error, home());
    assert_eq!(refused(again).word, words::PART_GONE);
    assert_eq!(scene.reads().row.state, RunState::Testing { order });
    scene.discard(
        [
            kinds::RUN,
            kinds::SET,
            kinds::RESULT,
            kinds::SCORE,
            kinds::TEST,
            kinds::TEST_OUTPUT,
        ],
        [1, 1, 2, 1, 2, 2 * 11],
    );
}

struct Stopped;

#[derive(Default)]
struct Evaluator {
    refuses: Mutex<Option<Refuses>>,
    heard: Mutex<Vec<Vec<String>>>,
}

impl LocalPort for Evaluator {
    fn call(&self, operation: &Name, request: &[u8]) -> Result<Vec<u8>, Refusal> {
        let mode = *self.refuses.lock().unwrap();
        let Some(refuses) = mode else {
            resume_unwind(Box::new(Stopped))
        };
        let worker = DecisionWorker::new(refuses);
        let home = DeviceEvaluator::new(worker.launcher(), worker.runtime(), worker.settings());
        let answer = home.call(operation, request)?;
        let EvaluatorHeard { frames } = decode(&answer);
        self.heard.lock().unwrap().push(frames);
        Ok(answer)
    }
}

struct Scene {
    vault: Vault,
    evaluator: Arc<Evaluator>,
    rows: Vec<RowKey>,
    base: CheckpointPin,
    run: Id,
}

fn home() -> Place {
    Place::whole_world(Id::of(
        Purpose::new("test.train_paired_result"),
        &[b"home world"],
    ))
}

fn campaign() -> Id {
    Id::of(Purpose::new("test.train_paired_result"), &[b"campaign"])
}

fn vault(evaluator: Arc<Evaluator>) -> Vault {
    let (scope, trainer) = trainer_scope::filler();
    let packs = [
        pack_gpu_jobs::declaration(),
        pack_skills::declaration(),
        pack_model_training::declaration(),
        scope,
    ];
    let [orders, skills, trains, scope] = packs.clone();
    let build = Build::default()
        .with_pack(orders, pack_gpu_jobs::body())
        .with_pack(skills, pack_skills::body())
        .with_pack(trains, pack_model_training::body())
        .with_pack(scope, trainer)
        .opening_with(move |opening| {
            opening
                .ports
                .local
                .insert(ports::EVALUATOR, evaluator.clone());
        });
    let mut vault = Vault::open(build);
    for pack in &packs {
        vault.install(pack);
    }
    vault.put_setting(
        pack_gpu_jobs::keys::SCOPE_FILLED_BY,
        Value::Text(FILLER.into()),
    );
    vault.put_setting(
        pack_gpu_jobs::keys::MACHINE_EXECUTION,
        Value::Name(Name::new("on")),
    );
    vault.put_setting(keys::PROBE_TOLERANCE, Value::Name(Name::new("50")));
    vault.never_ask_for_reversible_work();
    vault
}

fn train(vault: &mut Vault, rows: &[RowKey], base: &CheckpointPin) -> Id {
    let prepare = PrepareChosen {
        args: PrepareArgs {
            seat: Seat::Role {
                role: "chat".into(),
            },
            rows: rows.to_vec(),
            held_out_permille: 0,
        },
        choices: PrepareChoices {
            order: Order::Input,
            holdout: Holdout::Indices(HELD_OUT.collect()),
            ..PrepareChoices::default()
        },
    };
    let Prepared { run, .. } = vault.owner(train::PREPARE, &prepare, home());
    let saved = vault.owner(pack_skills::verbs::SAVE, &decision::skill(), home());
    let start = decision::start(run, saved, base.clone());
    let started: RunOutcome = vault.owner(train::START, &start, home());
    let RunState::Ordered { order } = started.state else {
        panic!("expected one order: {started:?}")
    };
    let serve = |vault: &mut Vault| {
        for _ in 0..3 {
            vault.tick_after(31_000);
        }
    };
    serve(vault);
    let seen: OrderSeen = vault.owner(jobs::ORDER_READ, &OrderRef { order }, home());
    let [(1, placement)] = seen.placements.as_slice() else {
        panic!("expected one placement: {seen:?}")
    };
    let finish = decision::finish(placement.key);
    done(vault.owner_answer(FINISH, &finish, log_place()), &FINISH);
    serve(vault);
    let taken: RunOutcome = vault.owner(train::TAKE, &RunRef { run }, home());
    assert_eq!(taken.state, RunState::KeptUnproved);
    run
}

fn scored(seen: &TestSeen) -> &TestScored {
    match &seen.test.outcome {
        TestOutcome::Scored(found) => found,
        outcome => panic!("expected a score: {outcome:?}"),
    }
}

impl Scene {
    fn open() -> Self {
        let evaluator = Arc::new(Evaluator::default());
        let mut vault = vault(evaluator.clone());
        let keep = decision::base();
        let saved: FilePin = vault.owner(train::BASE_KEEP_FILE, &keep, home());
        assert_eq!(saved, keep.file);
        let manifest = BaseManifest {
            model: keep.model,
            files: vec![(keep.kind, saved)],
        };
        let base = vault.owner(train::BASE_KEEP, &manifest, home());
        let rows: Vec<_> = decision::records()
            .map(|text| vault.keep_record(&text, home()))
            .collect();
        let run = train(&mut vault, &rows, &base);
        Self {
            vault,
            evaluator,
            rows,
            base,
            run,
        }
    }

    fn reads(&mut self) -> RunSeen {
        self.vault.reopen();
        self.vault
            .owner(train::READ, &RunRef { run: self.run }, home())
    }

    fn stop_during(&mut self, args: &TestArgs) -> RunSeen {
        *self.evaluator.refuses.lock().unwrap() = None;
        let ask = || self.vault.owner_answer(train::TEST, args, home());
        match catch_unwind(AssertUnwindSafe(ask)) {
            Err(stop) if stop.is::<Stopped>() => self.reads(),
            Err(other) => resume_unwind(other),
            Ok(_) => panic!("the evaluator never ran"),
        }
    }

    fn test(&mut self, refuses: Refuses, args: &TestArgs) -> (RunState, Vec<Vec<String>>) {
        *self.evaluator.refuses.lock().unwrap() = Some(refuses);
        let ended: RunOutcome = self.vault.owner(train::TEST, args, home());
        (
            ended.state,
            std::mem::take(&mut *self.evaluator.heard.lock().unwrap()),
        )
    }

    fn record(&mut self, id: Id) -> RecordBody {
        let seen: Option<SeenRow> = self
            .vault
            .owner(READ_ROW, &record_key(RecordId(id)), home());
        let row = seen.expect("a saved record").row;
        assert_eq!(row.kind, kinds::TEST_OUTPUT);
        row.read().expect("the output is a record")
    }

    fn check_pins(&mut self, run: &RunSeen) {
        let [TestSeen { key, test }] = &run.tests[..] else {
            panic!("expected one test: {:?}", run.tests)
        };
        assert_eq!(run.row.state, RunState::Testing { order: *key });
        assert_eq!((&test.outcome, &run.score), (&TestOutcome::Pending, &None));
        let cases = &test.pinned.plan.cases;
        let held_out = HELD_OUT.map(|at| {
            let source = &self.rows[at as usize];
            let seen: Option<SeenRow> = self.vault.owner(READ_ROW, source, home());
            (
                at,
                assessment::occurrence(source, seen.unwrap().row.version()),
            )
        });
        assert!(cases.iter().map(|c| (c.at, c.occurrence)).eq(held_out));
        let [no, yes] = [NO, YES].map(|(text, token)| AnswerPin {
            token,
            text: BlobHash::of(text.as_bytes()),
        });
        let pinned = TestPinned {
            campaign: campaign(),
            candidate: run.row.checkpoint.unwrap(),
            export: pin(EXPORT, EXPORTED),
            reference: pin(RESULT, TRAINED),
            incumbent: pure::checkpoint_digest(&self.base),
            incumbent_file: pin(RESULT, BASE),
            plan: TestPlan {
                evaluation: decision::evaluation(),
                criterion: TestCriterion {
                    metric: Metric::Answers,
                    margin: Margin::Noise,
                    tolerance: 50,
                },
                no,
                yes,
                reading: assessment::READING,
                training: run.row.training.hash,
                held_out: run.row.held_out.hash,
                cases: cases.clone(),
            },
        };
        assert_eq!(test.pinned, pinned);
        assert_eq!(*key, assessment::comparison(self.run, &pinned));
    }

    fn load_failures(&mut self, args: &TestArgs) {
        const GIB: u64 = 1 << 30;
        let reference = LoadedHandle {
            handle: "reference".into(),
            gpu_bytes: 3 * GIB,
            cache_pages: 0,
        };
        let full = TestFailure::InsufficientMemory {
            version: Served::Export,
            asked: 3 * GIB,
            free: GIB,
            budget: 4 * GIB,
            used: 3 * GIB,
            loaded: vec![reference],
        };
        let pins = TestFailure::PinMismatch {
            version: Served::Reference,
        };
        let failures = [
            (Refuses::Pins, pins, words::PIN_MISMATCH),
            (Refuses::Room, full, words::INSUFFICIENT_MEMORY),
        ];
        for (i, (refuses, failure, word)) in failures.into_iter().enumerate() {
            let (state, heard) = self.test(refuses, args);
            assert_eq!(state, RunState::TestFailed { word });
            let run = self.reads();
            assert_eq!((run.tests.len(), &run.score), (1, &None));
            let test = &run.tests[0].test;
            assert_eq!(test.outcome, TestOutcome::Failed(failure));
            assert_eq!(test.log.len(), i + 1);
            let frames = heard.concat();
            assert!(frames.iter().any(|frame| op(frame) == "refused"));
            assert_eq!(self.record(test.log[i]).text, frames.join("\n"));
        }
    }

    fn score_once(&mut self, args: &TestArgs) {
        let (state, heard) = self.test(Refuses::Nothing, args);
        assert_eq!(state, RunState::Scored { better: true });
        assert_eq!(self.test(Refuses::Nothing, args), (state, vec![]));
        let run = self.reads();
        let [seen] = &run.tests[..] else {
            panic!("expected one test: {:?}", run.tests)
        };
        let found = scored(seen);
        assert_eq!(found.standing, Standing::FreshConfirmation);
        self.evidence(seen, found, &heard);
        check_scores(&run, found);
        self.answers(seen, found);
    }

    fn evidence(&mut self, seen: &TestSeen, found: &TestScored, heard: &[Vec<String>]) {
        let mut finals = Vec::new();
        let logs = &seen.test.log[2..];
        assert_eq!((heard.len(), logs.len()), (2, 2));
        let turn = ["accepted", "admitted", "final"];
        let expected = [
            &["hello", "model.load", "model.load"][..],
            &turn,
            &turn,
            &["model.unload", "model.unload", "drained", "shutdown"],
        ]
        .concat();
        for (pair, log) in heard.iter().zip(logs) {
            assert_eq!(pair.len(), expected.len());
            let mut rest = vec![];
            for (frame, &event) in pair.iter().zip(&expected) {
                assert_eq!(op(frame), event);
                if event == "final" {
                    finals.push(frame.as_str());
                } else {
                    rest.push(frame.as_str());
                }
            }
            assert_eq!(self.record(*log).text, rest.join("\n"));
        }
        let versions = [
            Served::Reference,
            Served::Export,
            Served::Candidate,
            Served::Incumbent,
        ];
        assert_eq!((found.evidence.len(), finals.len()), (4, 4));
        for ((link, version), frame) in found.evidence.iter().zip(versions).zip(&finals) {
            let hash = BlobHash::of(frame.as_bytes());
            assert_eq!(
                (link.version, link.bytes, link.hash),
                (version, frame.len() as u64, hash)
            );
            assert_eq!(self.record(link.record).text, *frame);
        }
        check_export(found, &finals);
    }

    fn answers(&mut self, seen: &TestSeen, found: &TestScored) {
        let pinned = &seen.test.pinned;
        let versions = [(pinned.candidate, EXPORTED), (pinned.incumbent, BASE)];
        let cases = versions
            .into_iter()
            .flat_map(|version| pinned.plan.cases.iter().map(move |case| (version, case)));
        let rows: Vec<_> = decision::examples().collect();
        assert_eq!(found.outputs.len(), 24);
        assert_eq!(pinned.plan.cases.len(), 12);
        for (link, ((version, weight), case)) in found.outputs.iter().zip(cases) {
            let (x, is_yes) = rows[case.at as usize];
            let over = weight * x - 0.5;
            let margin = f64::from(if is_yes { over } else { -over });
            assert_eq!(
                (link.version, link.at, link.occurrence),
                (version, case.at, case.occurrence)
            );
            assert_eq!((link.right, link.margin), (margin > 0.0, margin));
            let answer = self.record(link.output);
            assert_eq!(answer.text, if over > 0.0 { YES.0 } else { NO.0 });
            for (field, id) in [
                ("campaign", campaign()),
                ("comparison", seen.key),
                ("plan", assessment::plan_id(&pinned.plan)),
                ("version", version),
                ("case", case.occurrence),
            ] {
                assert_eq!(answer.fields[field], id.to_hex(), "{field}");
            }
            assert_eq!(answer.fields["purpose"], "fresh confirmation");
        }
    }

    fn measure_again(&mut self) {
        // "recipe" demands exact replay. Clearing this setting restores 50 thousandths.
        self.vault
            .put_setting(keys::PROBE_TOLERANCE, Value::Name(Name::new("recipe")));
        let margin = Margin::Thousandths(100);
        let args = decision::comparison(self.run, Some(campaign()), Metric::Error, Some(margin));
        assert_eq!(
            self.test(Refuses::Nothing, &args).0,
            RunState::Scored { better: false }
        );
        let run = self.reads();
        let [_, seen] = &run.tests[..] else {
            panic!("expected two tests: {:?}", run.tests)
        };
        let criterion = TestCriterion {
            metric: Metric::Error,
            margin,
            tolerance: 0,
        };
        assert_eq!(seen.test.pinned.plan.criterion, criterion);
        let found = scored(seen);
        assert_eq!(found.standing, Standing::Measurement { seen_before: 12 });
        assert_eq!(
            self.record(found.outputs[0].output).fields["purpose"],
            "measurement"
        );
        let gain = found.incumbent.brier - found.candidate.brier;
        assert!((found.paired.gain - gain).abs() < 1e-9);
        assert_eq!(found.winner, Winner::Candidate);
        assert!(!found.probes[0].matched && !run.score.unwrap().passed);
    }

    fn discard<const N: usize>(mut self, kinds: [Name; N], expected: [usize; N]) {
        let count = |vault: &mut Vault| {
            let rows = vault.rows_and_reopen();
            kinds
                .each_ref()
                .map(|k| rows.iter().filter(|(_, r)| r.kind == *k).count())
        };
        assert_eq!(count(&mut self.vault), expected);
        let answer = self
            .vault
            .owner_answer(train::DISCARD, &RunRef { run: self.run }, home());
        self.vault.done_or_confirmed(answer, &train::DISCARD);
        assert_eq!(count(&mut self.vault), [0; N]);
    }
}

fn op(frame: &str) -> String {
    let value: serde_json::Value = serde_json::from_str(frame).expect("a frame is JSON");
    value["op"].as_str().expect("an operation").into()
}

/// The first sum over all logits in a frame, by its own text.
fn lse(frame: &str) -> f64 {
    let (_, rest) = frame.split_once("\"lse\":").expect("a sum");
    let (sum, _) = rest.split_once('}').expect("the end of a position");
    sum.parse().expect("a number")
}

/// Each delta must equal the difference in the worker’s own recorded values.
fn check_export(found: &TestScored, finals: &[&str]) {
    let ids = vec![YES.1, END];
    let position = |argmax, logits, lse| PositionDelta {
        reference_argmax: argmax,
        export_argmax: argmax,
        logits,
        lse,
    };
    let logits = f64::from(TRAINED * 0.8) - f64::from(EXPORTED * 0.8);
    let sums = lse(finals[0]) - lse(finals[1]);
    assert!(logits > 0.0 && sums > 0.0);
    let delta = ProbeDelta {
        probe: "probe-1".into(),
        same_prompt: true,
        reference: ids.clone(),
        export: ids,
        positions: vec![position(YES.1, logits, sums), position(END, 0.0, 0.0)],
        same_answer: true,
        matched: true,
    };
    assert_eq!(found.probes, [delta]);
}

/// Both models get three of the four calibration cases right at a fixed margin.
fn check_scores(run: &RunSeen, found: &TestScored) {
    let share = |of: f64| of / 12.0;
    let odds = 3f64.ln();
    // How sure the base then is of the right answer where it is wrong: its margin there is 5/7 of that one.
    let low = 1.0 / (1.0 + 3f64.powf(5.0 / 7.0));
    let result = [
        share(11.0),
        share(11.0),
        share(11.0 * 0.25 - 0.25),
        0.25 / odds,
        share(11.0 / 16.0 + 9.0 / 16.0),
        1.0 / 6.0,
    ];
    let base = [
        share(4.0),
        share(4.0),
        share(8.0 * -0.3125 + 0.3125 + 3.0 * 0.4375),
        0.4375 / odds,
        share(8.0 * (1.0 - low).powi(2) + low.powi(2) + 3.0 / 16.0),
        share(8.0 - 9.0 * low + 0.75),
    ];
    let score = run.score.as_ref().expect("a score");
    for (version, measures, known) in [
        (&found.candidate, &score.result, result),
        (&found.incumbent, &score.replaced, base),
    ] {
        let told = [
            ("answers_right", share(version.right.into())),
            ("accuracy", version.accuracy),
            ("mean_margin", version.mean_margin),
            ("temperature", version.temperature),
            ("brier_score", version.brier),
            ("calibration_error", version.calibration_error),
        ];
        let measures = measures.iter().map(|one| (one.name.as_str(), one.value));
        assert_eq!(measures.collect::<Vec<_>>(), told);
        for ((name, told), known) in told.into_iter().zip(known) {
            assert!((told - known).abs() < 1e-9, "{name}: {told}, not {known}");
        }
    }
    let paired = Paired {
        cases: 12,
        sources: 12,
        gained: 8,
        lost: 1,
        gain: 7.0,
        noise: 3.0,
    };
    assert_eq!((found.paired, found.winner), (paired, Winner::Candidate));
    let of = (Some(score.checkpoint), score.held_out, score.cases);
    assert_eq!(of, (run.row.checkpoint, run.row.held_out.hash, 12));
    assert_eq!((score.probes, score.probes_matched), (1, 1));
    assert!(score.passed);
}
