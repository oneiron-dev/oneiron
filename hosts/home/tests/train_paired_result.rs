//! A trained decision, tried against the version it started from. The run goes through the laboratory's job stand-in,
//! and `train.test` reaches Home's evaluator, which starts a worker under the host's real supervisor: a program that
//! computes, and refuses whatever is not the recorded request. What was pinned, what both versions answered and which
//! of them is the better is read from the vault opened again.
#![cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]

#[path = "../../../packs/pack-model-training/tests/model_training/trainer_scope.rs"]
mod trainer_scope;

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput, READ_ROW, SeenRow};
use core_gate::host::LocalPort;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordBody, RecordId, Source, record_key};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{BlobHash, RowKey};
use host_home::training_serve::DeviceEvaluator;
use pack_gpu_jobs::forms::{OrderRef, OrderSeen};
use pack_model_training::forms::{
    AnswerPin, AnswerText, Answers, Base, BaseFileIn, BaseManifest, CheckpointPin, Destination,
    EvaluatorHeard, FileKind, FilePin, Holdout, Layout, LoadedHandle, Margin, Metric, Order,
    Paired, PositionDelta, PrepareArgs, PrepareChoices, PrepareChosen, Prepared, ProbeCase,
    ProbeDelta, ProbePlan, RunOutcome, RunRef, RunSeen, RunState, Seat, Served, SkillStart,
    Standing, StartPlan, TestArgs, TestCriterion, TestFailure, TestOutcome, TestPinned, TestPlan,
    TestScored, TestSeen, Winner, gpu,
};
use pack_model_training::{
    DECISION_PROGRAM, DECISION_SKILL, assessment, gpu as jobs, keys, kinds, ports, pure,
    verbs as train, words,
};
use pack_skills::forms::{FilePart, SaveArgs, Saved};
use proofs_host::models::decision_worker::{DecisionWorker, END, NO, Refuses, YES};
use proofs_host::{Build, Vault, decode, done, log_place, refused};
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::{Arc, Mutex};
use trainer_scope::{FILLER, FINISH, Finish};

const SCRIPT: &str = "scripts/train.py";
const RESULT: &str = "model.safetensors";
const EXPORT: &str = "model.gguf";
const PROBE: &str = "{\"x\":0.8}";
const HELD_OUT: Range<u32> = 4..16;

/// The weight of the result, of the export it is served from, and of the base it started from. A version says yes to
/// `{"x":x}` where its weight times x, the logit of yes, is more than one half, the logit of no.
const TRAINED: f32 = 1.00390625;
const EXPORTED: f32 = 1.0;
const BASE: f32 = 0.25;

/// The `x` of each row and whether its `y` is 1, in their order: four to train on, of which either version is right on
/// three, and twelve held out. Of those the result alone is right on the first eight, the base alone on the next one,
/// and both on the last three.
fn rows() -> Vec<(f32, bool)> {
    let some = [
        (3, 0.25, false),
        (1, 0.25, true),
        (8, 0.75, true),
        (1, 0.75, false),
        (3, 0.25, false),
    ];
    let rows = some.into_iter();
    rows.flat_map(|(n, x, yes)| vec![(x, yes); n]).collect()
}

/// MUST PROVE: a deterministic worker runs a taken result and the incumbent on the same held-out occurrences, and the
/// reopened run tells the deltas of its export, the cases gained and lost, the calibration, the winner and the very
/// answers the score was made from.
#[test]
fn train_paired_result() {
    let mut scene = Scene::open();
    scene.what_a_test_is_made_of_is_pinned_before_a_version_is_asked();
    scene.a_refused_load_is_a_failure_of_its_own_kind_and_no_score();
    scene.the_score_is_read_back_with_all_it_was_made_from();
    scene.cases_that_were_scored_before_are_only_measured_again();
    scene.a_discard_of_the_run_takes_its_tests_and_their_records();
}

/// MUST PROVE: a run that a stop left `Testing` is the Owner's to discard when its test can never go on, since an erase
/// took a case of its set. All that the run holds goes with it, and what an earlier test of it wrote.
#[test]
fn testing_run_with_erased_part_can_exit_and_discard() {
    let mut scene = Scene::open();
    let scored = scene.args(Metric::Answers, None);
    scene.tests(Refuses::Nothing, &scored);
    scene.a_stopped_test_never_goes_on_after_an_erase_of_a_case();
    scene.the_owners_discard_leaves_nothing_of_the_run();
}

/// Home's evaluator, over a worker that refuses this. `None`: the machine stops when it is asked.
#[derive(Default)]
struct Evaluator {
    refuses: Mutex<Option<Refuses>>,
    /// Every frame that came back, one list for each pair of versions.
    heard: Mutex<Vec<Vec<String>>>,
}

impl LocalPort for Evaluator {
    fn call(&self, operation: &Name, request: &[u8]) -> Result<Vec<u8>, Refusal> {
        let refuses = *self.refuses.lock().unwrap();
        let Some(refuses) = refuses else {
            resume_unwind(Box::new("the machine stopped"))
        };
        let worker = DecisionWorker::new(refuses);
        let home = DeviceEvaluator::new(worker.launcher(), worker.runtime(), worker.settings());
        let answer = home.call(operation, request)?;
        let EvaluatorHeard { frames } = decode(&answer);
        self.heard.lock().unwrap().push(frames);
        Ok(answer)
    }
}

/// A vault that holds a taken run of the decision program, and the evaluator behind its port.
struct Scene {
    vault: Vault,
    evaluator: Arc<Evaluator>,
    /// The Owner's rows, in the order the run was prepared from.
    rows: Vec<RowKey>,
    base: CheckpointPin,
    run: Id,
}

fn home() -> Place {
    let purpose = Purpose::new("test.train_paired_result");
    Place::whole_world(Id::of(purpose, &[b"home world"]))
}

fn campaign() -> Id {
    let purpose = Purpose::new("test.train_paired_result");
    Id::of(purpose, &[b"campaign"])
}

/// The file of a version: the worker reads the weight from its last four bytes.
fn file(weight: f32) -> Vec<u8> {
    [b"one weight: ".as_slice(), &weight.to_le_bytes()].concat()
}

fn pin(name: &str, weight: f32) -> FilePin {
    let bytes = file(weight);
    FilePin {
        name: name.into(),
        bytes: bytes.len() as u64,
        hash: BlobHash::of(&bytes),
    }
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
            let evaluator = evaluator.clone();
            opening.ports.local.insert(ports::EVALUATOR, evaluator);
        });
    let mut vault = Vault::open(build);
    for pack in &packs {
        vault.install(pack);
    }
    let word = |word| Value::Name(Name::new(word));
    let filler = Value::Text(FILLER.into());
    vault.put_setting(pack_gpu_jobs::keys::SCOPE_FILLED_BY, filler);
    vault.put_setting(pack_gpu_jobs::keys::MACHINE_EXECUTION, word("on"));
    vault.put_setting(keys::PROBE_TOLERANCE, word("50"));
    vault.never_ask_for_reversible_work();
    vault
}

fn kept_base(vault: &mut Vault) -> CheckpointPin {
    let model = "decision/first@1".to_string();
    let keep = BaseFileIn {
        model: model.clone(),
        kind: FileKind::Weights,
        file: pin(RESULT, BASE),
        bytes: file(BASE),
    };
    let kept: FilePin = vault.owner(train::BASE_KEEP_FILE, &keep, home());
    let files = vec![(FileKind::Weights, kept)];
    vault.owner(train::BASE_KEEP, &BaseManifest { model, files }, home())
}

fn put(vault: &mut Vault, text: String) -> RowKey {
    let record = PutRecordInput {
        kind: Name::new("memory.record"),
        text,
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: Vec::new(),
        occurred: None,
    };
    vault.owner_at(PUT_RECORD, &record, home())
}

fn evaluation() -> ProbePlan {
    ProbePlan {
        harness: "decision/paired@1".into(),
        settings: b"more than twice the noise".to_vec(),
        cases: vec![ProbeCase {
            id: "probe-1".into(),
            input: BlobHash::of(PROBE.as_bytes()),
        }],
    }
}

/// The decision program over the run's rows, from the base, with its weights and an export of them to come back.
fn plan(base: &CheckpointPin) -> StartPlan {
    let command = ["python3", "-I", "-B", SCRIPT, "rows.jsonl", "settings.json"];
    let files = [RESULT, "base/model.safetensors"];
    StartPlan {
        argv: command.into_iter().chain(files).map(String::from).collect(),
        settings: b"{\"rate\": 0.5}\n".to_vec(),
        base: Base::Content(base.clone()),
        layout: Layout {
            nodes: 1,
            processes: 1,
            rows: "rows.jsonl".into(),
            settings: "settings.json".into(),
            base: Some("base".into()),
        },
        resources: gpu::Request {
            threads: 1,
            memory_mib: 512,
            disk_mib: 64,
            devices: Vec::new(),
            tools: Vec::new(),
            whole_machine: false,
        },
        placement: Vec::new(),
        destination: Destination::Here,
        evaluation: evaluation(),
        writes: vec![
            (FileKind::Weights, RESULT.into()),
            (FileKind::Weights, EXPORT.into()),
        ],
    }
}

/// A run on these rows, ended by the stand-in with the two files, and taken.
fn trained(vault: &mut Vault, rows: &[RowKey], base: &CheckpointPin) -> Id {
    let seat = Seat::Role {
        role: "chat".into(),
    };
    let chosen = PrepareChosen {
        args: PrepareArgs {
            seat,
            rows: rows.to_vec(),
            held_out_permille: 0,
        },
        choices: PrepareChoices {
            order: Order::Input,
            holdout: Holdout::Indices(HELD_OUT.collect()),
            ..PrepareChoices::default()
        },
    };
    let Prepared { run, .. } = vault.owner(train::PREPARE, &chosen, home());
    let program = FilePart {
        path: SCRIPT.into(),
        bytes: DECISION_PROGRAM.into(),
    };
    let shipped = SaveArgs {
        file: DECISION_SKILL.into(),
        files: vec![program],
        ..SaveArgs::default()
    };
    let Saved { skill, .. } = vault.owner(pack_skills::verbs::SAVE, &shipped, home());
    let start = SkillStart {
        run,
        skill,
        program: None,
        plan: plan(base),
    };
    let started: RunOutcome = vault.owner(train::START, &start, home());
    let RunState::Ordered { order } = started.state else {
        panic!("a start here is ordered: {started:?}")
    };
    ticks(vault);
    let seen: OrderSeen = vault.owner(jobs::ORDER_READ, &OrderRef { order }, home());
    let [(1, placement)] = seen.placements.as_slice() else {
        panic!("one placement: {seen:?}")
    };
    let finish = Finish {
        key: placement.key,
        outputs: vec![
            (RESULT.into(), file(TRAINED)),
            (EXPORT.into(), file(EXPORTED)),
        ],
    };
    done(vault.owner_answer(FINISH, &finish, log_place()), &FINISH);
    ticks(vault);
    let taken: RunOutcome = vault.owner(train::TAKE, &RunRef { run }, home());
    assert_eq!(taken.state, RunState::KeptUnproved);
    run
}

fn ticks(vault: &mut Vault) {
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
}

/// What one test of a run found.
fn found(seen: &TestSeen) -> &TestScored {
    match &seen.test.outcome {
        TestOutcome::Scored(found) => found,
        other => panic!("the test has a score: {other:?}"),
    }
}

/// The operation of a frame.
fn op(frame: &str) -> String {
    let frame: serde_json::Value = serde_json::from_str(frame).expect("a frame is JSON");
    frame["op"].as_str().expect("an operation").into()
}

/// The first sum over all logits in a frame, by its own text.
fn lse(frame: &str) -> f64 {
    let (_, rest) = frame.split_once("\"lse\":").expect("a sum");
    let (sum, _) = rest.split_once('}').expect("the end of a position");
    sum.parse().expect("a number")
}

impl Scene {
    fn open() -> Scene {
        let evaluator = Arc::new(Evaluator::default());
        let mut vault = vault(evaluator.clone());
        let base = kept_base(&mut vault);
        let texts = rows().into_iter().enumerate();
        let texts = texts.map(|(of, (x, yes))| {
            let y = u8::from(yes);
            format!("{{\"x\":{x},\"y\":{y},\"of\":{of}}}")
        });
        let rows: Vec<RowKey> = texts.map(|text| put(&mut vault, text)).collect();
        let run = trained(&mut vault, &rows, &base);
        Scene {
            vault,
            evaluator,
            rows,
            base,
            run,
        }
    }

    /// The test of the run against the base it started from.
    fn args(&self, metric: Metric, margin: Option<Margin>) -> TestArgs {
        let [no, yes] = [NO, YES].map(|(text, token)| AnswerText {
            text: text.into(),
            token,
        });
        TestArgs {
            run: self.run,
            campaign: Some(campaign()),
            incumbent: None,
            metric,
            margin,
            answers: Answers { no, yes },
            probes: vec![PROBE.into()],
        }
    }

    /// `train.test` over a worker that refuses this, and what the worker wrote.
    fn tests(&mut self, refuses: Refuses, args: &TestArgs) -> (RunState, Vec<Vec<String>>) {
        *self.evaluator.refuses.lock().unwrap() = Some(refuses);
        let ended: RunOutcome = self.vault.owner(train::TEST, args, home());
        let heard = std::mem::take(&mut *self.evaluator.heard.lock().unwrap());
        (ended.state, heard)
    }

    /// The run, once the vault is opened again.
    fn reads(&mut self) -> RunSeen {
        self.vault.reopen();
        let run = RunRef { run: self.run };
        self.vault.owner(train::READ, &run, home())
    }

    /// A record that a test wrote, as Memory shows it to the Owner.
    fn record(&mut self, id: Id) -> RecordBody {
        let key = record_key(RecordId(id));
        let seen: Option<SeenRow> = self.vault.owner(READ_ROW, &key, home());
        let row = seen.expect("the record stands").row;
        assert_eq!(row.kind, kinds::TEST_OUTPUT);
        row.read().expect("a record reads")
    }

    /// The machine stops as the evaluator is asked: the run stands `Testing`, with all that decides the outcome.
    fn what_a_test_is_made_of_is_pinned_before_a_version_is_asked(&mut self) {
        let args = self.args(Metric::Answers, None);
        let call = AssertUnwindSafe(|| self.vault.owner_answer(train::TEST, &args, home()));
        assert!(catch_unwind(call).is_err());
        let run = self.reads();
        let [TestSeen { key, test }] = &run.tests[..] else {
            panic!("one test: {:?}", run.tests)
        };
        assert_eq!(run.row.state, RunState::Testing { order: *key });
        assert_eq!((&test.outcome, &run.score), (&TestOutcome::Pending, &None));

        let cases = test.pinned.plan.cases.clone();
        let told: Vec<(u32, Id)> = cases.iter().map(|c| (c.at, c.occurrence)).collect();
        let held_out = HELD_OUT.map(|at| {
            let source = &self.rows[at as usize];
            let seen: Option<SeenRow> = self.vault.owner(READ_ROW, source, home());
            let version = seen.expect("a row of the Owner's").row.version();
            (at, assessment::occurrence(source, version))
        });
        assert_eq!(told, held_out.collect::<Vec<_>>());
        let [no, yes] = [NO, YES].map(|(text, token)| AnswerPin {
            token,
            text: BlobHash::of(text.as_bytes()),
        });
        let pinned = TestPinned {
            campaign: campaign(),
            candidate: run.row.checkpoint.expect("a taken run holds its result"),
            export: pin(EXPORT, EXPORTED),
            reference: pin(RESULT, TRAINED),
            incumbent: pure::checkpoint_digest(&self.base),
            incumbent_file: pin(RESULT, BASE),
            plan: TestPlan {
                evaluation: evaluation(),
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
                cases,
            },
        };
        assert_eq!(test.pinned, pinned);
        assert_eq!(*key, assessment::comparison(self.run, &pinned));
    }

    /// Each refusal of the worker's fails the same comparison by its own kind, with the worker's numbers and frames.
    fn a_refused_load_is_a_failure_of_its_own_kind_and_no_score(&mut self) {
        const GIB: u64 = 1 << 30;
        let reference = LoadedHandle {
            handle: "reference".into(),
            gpu_bytes: 3 * GIB,
            cache_pages: 0,
        };
        let no_room = TestFailure::InsufficientMemory {
            version: Served::Export,
            asked: 3 * GIB,
            free: GIB,
            budget: 4 * GIB,
            used: 3 * GIB,
            loaded: vec![reference],
        };
        let other_pins = TestFailure::PinMismatch {
            version: Served::Reference,
        };
        let args = self.args(Metric::Answers, None);
        let failures = [
            (Refuses::Pins, other_pins, words::PIN_MISMATCH),
            (Refuses::Room, no_room, words::INSUFFICIENT_MEMORY),
        ];
        for (before, (refuses, known, word)) in failures.into_iter().enumerate() {
            let (state, heard) = self.tests(refuses, &args);
            assert_eq!(state, RunState::TestFailed { word });
            let run = self.reads();
            assert_eq!((run.tests.len(), &run.score), (1, &None));
            let test = &run.tests[0].test;
            assert_eq!(test.outcome, TestOutcome::Failed(known));
            // What was said the time before stays beside it.
            assert_eq!(test.log.len(), before + 1);
            let frames = heard.concat();
            assert!(frames.iter().any(|frame| op(frame) == "refused"));
            assert_eq!(self.record(test.log[before]).text, frames.join("\n"));
        }
    }

    fn the_score_is_read_back_with_all_it_was_made_from(&mut self) {
        let args = self.args(Metric::Answers, None);
        let better = RunState::Scored { better: true };
        let (state, heard) = self.tests(Refuses::Nothing, &args);
        assert_eq!(state, better);
        // The same comparison is scored once: asked for again, no version is.
        let again = self.tests(Refuses::Nothing, &args);
        assert_eq!(again, (better, Vec::new()));

        let run = self.reads();
        let [seen] = &run.tests[..] else {
            panic!("one test: {:?}", run.tests)
        };
        let found = found(seen);
        assert_eq!(found.standing, Standing::FreshConfirmation);
        let finals = self.the_evidence_is_what_the_worker_wrote(seen, found, &heard);
        the_export_is_replayed(found, &finals);
        both_are_scored_and_the_result_wins(&run, found);
        self.each_answer_is_found_by_its_case(seen, found);
    }

    /// Each pair was loaded, run and unloaded in one talk. The four last answers stand byte for byte, each with its
    /// pin, and all else the worker wrote stands in the logs, after those of the two failures. Gives back those four.
    fn the_evidence_is_what_the_worker_wrote(
        &mut self,
        seen: &TestSeen,
        found: &TestScored,
        heard: &[Vec<String>],
    ) -> Vec<String> {
        let mut finals = Vec::new();
        let logs = &seen.test.log[2..];
        assert_eq!((heard.len(), logs.len()), (2, 2));
        for (pair, log) in heard.iter().zip(logs) {
            let ops: Vec<String> = pair.iter().map(|frame| op(frame)).collect();
            let run = ["accepted", "admitted", "final"];
            let known = [
                &["hello", "model.load", "model.load"][..],
                &run,
                &run,
                &["model.unload", "model.unload", "drained", "shutdown"],
            ];
            assert_eq!(ops, known.concat());
            let frames = pair.iter().cloned();
            let (last, rest): (Vec<_>, Vec<_>) = frames.partition(|frame| op(frame) == "final");
            assert_eq!(self.record(*log).text, rest.join("\n"));
            finals.extend(last);
        }
        let versions = [
            Served::Reference,
            Served::Export,
            Served::Candidate,
            Served::Incumbent,
        ];
        assert_eq!(found.evidence.len(), versions.len());
        for ((link, version), frame) in found.evidence.iter().zip(versions).zip(&finals) {
            let hash = BlobHash::of(frame.as_bytes());
            let told = (link.version, link.bytes, link.hash);
            assert_eq!(told, (version, frame.len() as u64, hash));
            assert_eq!(&self.record(link.record).text, frame);
        }
        finals
    }

    /// Every answer of both versions is a record of Memory's that is found by the campaign, the comparison, the plan,
    /// the version and the case.
    fn each_answer_is_found_by_its_case(&mut self, seen: &TestSeen, found: &TestScored) {
        let pinned = &seen.test.pinned;
        let versions = [(pinned.candidate, EXPORTED), (pinned.incumbent, BASE)];
        let cases = versions.iter().flat_map(|version| {
            let cases = pinned.plan.cases.iter();
            cases.map(move |case| (*version, case))
        });
        assert_eq!(found.outputs.len(), 24);
        for (link, ((version, weight), case)) in found.outputs.iter().zip(cases) {
            let (x, is_yes) = rows()[case.at as usize];
            let over = weight * x - 0.5;
            let margin = if is_yes { over } else { -over };
            let told = (link.version, link.at, link.occurrence);
            assert_eq!(told, (version, case.at, case.occurrence));
            let margin = f64::from(margin);
            assert_eq!((link.right, link.margin), (margin > 0.0, margin));
            let answer = self.record(link.output);
            let (text, _) = if over > 0.0 { YES } else { NO };
            assert_eq!(answer.text, text);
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

    /// Another metric with a margin of the caller's is another comparison, and on the same cases a measurement alone.
    /// To the last place the export is not its reference: the result wins again, and does not pass.
    fn cases_that_were_scored_before_are_only_measured_again(&mut self) {
        // The word `recipe` says no tolerance; a cleared Setting is the shipped 50 thousandths (good defaults B22).
        self.vault
            .put_setting(keys::PROBE_TOLERANCE, Value::Name(Name::new("recipe")));
        let margin = Margin::Thousandths(100);
        let args = self.args(Metric::Error, Some(margin));
        let (state, _) = self.tests(Refuses::Nothing, &args);
        assert_eq!(state, RunState::Scored { better: false });
        let run = self.reads();
        let [_, seen] = &run.tests[..] else {
            panic!("two tests: {:?}", run.tests)
        };
        let criterion = TestCriterion {
            metric: Metric::Error,
            margin,
            tolerance: 0,
        };
        assert_eq!(seen.test.pinned.plan.criterion, criterion);
        let found = found(seen);
        assert_eq!(found.standing, Standing::Measurement { seen_before: 12 });
        let answer = self.record(found.outputs[0].output);
        assert_eq!(answer.fields["purpose"], "measurement");
        // One case a source: the mean of what each case gained is the difference of the two Brier scores.
        let gain = found.incumbent.brier - found.candidate.brier;
        assert!((found.paired.gain - gain).abs() < 1e-9);
        assert_eq!(found.winner, Winner::Candidate);
        assert!(!found.probes[0].matched && !run.score.expect("a score").passed);
    }

    /// Of each of the two tests stand its row, 24 answers, four last frames and two logs; and one log of each time the
    /// first of them had failed.
    fn a_discard_of_the_run_takes_its_tests_and_their_records(&mut self) {
        let of_tests = [kinds::TEST, kinds::TEST_OUTPUT];
        let stand = |vault: &mut Vault| {
            let rows = vault.rows_and_reopen().into_iter();
            rows.filter(|(_, row)| of_tests.contains(&row.kind)).count()
        };
        assert_eq!(stand(&mut self.vault), 2 * (1 + 24 + 4 + 2) + 2);
        let run = RunRef { run: self.run };
        let answer = self.vault.owner_answer(train::DISCARD, &run, home());
        self.vault.done_or_confirmed(answer, &train::DISCARD);
        assert_eq!(stand(&mut self.vault), 0);
    }

    /// The machine stops in another test of the run, and a held-out row is erased before that test is asked for again.
    fn a_stopped_test_never_goes_on_after_an_erase_of_a_case(&mut self) {
        let args = self.args(Metric::Error, None);
        *self.evaluator.refuses.lock().unwrap() = None;
        let call = AssertUnwindSafe(|| self.vault.owner_answer(train::TEST, &args, home()));
        assert!(catch_unwind(call).is_err());
        let order = self.reads().tests[1].key;
        let case = &self.rows[HELD_OUT.start as usize];
        self.vault.erase(case, home());
        let again = self.vault.owner_answer(train::TEST, &args, home());
        assert_eq!(refused(again).word, words::PART_GONE);
        assert_eq!(self.reads().row.state, RunState::Testing { order });
    }

    /// Before it stand the run, the part it trained on, the two files of its result, its score and both its tests, and
    /// of what the first of them wrote the answers of the two versions to the eleven cases that are left.
    fn the_owners_discard_leaves_nothing_of_the_run(&mut self) {
        let of_the_run = [
            kinds::RUN,
            kinds::SET,
            kinds::RESULT,
            kinds::SCORE,
            kinds::TEST,
            kinds::TEST_OUTPUT,
        ];
        let stand = |vault: &mut Vault| {
            let rows = vault.rows_and_reopen();
            let of = |kind: &Name| rows.iter().filter(|(_, row)| row.kind == *kind).count();
            of_the_run.each_ref().map(of)
        };
        assert_eq!(stand(&mut self.vault), [1, 1, 2, 1, 2, 2 * 11]);
        let run = RunRef { run: self.run };
        let answer = self.vault.owner_answer(train::DISCARD, &run, home());
        self.vault.done_or_confirmed(answer, &train::DISCARD);
        assert_eq!(stand(&mut self.vault), [0; 6]);
    }
}

/// The export writes the ids of its reference, with the same argmax and logits within the tolerance; the differences
/// are those of the numbers the worker wrote, to the last place.
fn the_export_is_replayed(found: &TestScored, finals: &[String]) {
    let ids = vec![YES.1, END];
    let position = |argmax, logits, lse| PositionDelta {
        reference_argmax: argmax,
        export_argmax: argmax,
        logits,
        lse,
    };
    let logits = f64::from(TRAINED * 0.8) - f64::from(EXPORTED * 0.8);
    let sums = lse(&finals[0]) - lse(&finals[1]);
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

/// The numbers of the two versions, worked out by hand. Either is right on three of the four rows it is calibrated on,
/// each time by the same margin: calibrated, that margin says three to one.
fn both_are_scored_and_the_result_wins(run: &RunSeen, found: &TestScored) {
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
