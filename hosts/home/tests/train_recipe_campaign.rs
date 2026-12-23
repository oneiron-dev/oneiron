//! A resident improves the skill that a small decision is trained by, as Coach's recipe `improve` has it. She forks the
//! skill's program, opens a campaign on the goal, and the experiment loop scores the fork against its parent from what
//! `train.test` measured of the run that followed each. The runs go through the laboratory's job stand-in, and the
//! evaluator is Home's, over a stand-in for its worker that computes.
#![cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]

#[path = "../../../packs/pack-model-training/tests/model_training/trainer_scope.rs"]
mod trainer_scope;

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::host::LocalPort;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, Reach, pack_holder};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{Source, TABLE_ENTITY};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{BlobHash, RowKey};
use host_home::training_serve::DeviceEvaluator;
use pack_experiment_loop::forms::{
    AuthorArgs, AxisFrom, AxisKind, AxisMeasured, CampaignState, CandidateState, CaseDraft,
    CasePurpose, CohortRef, CohortState, Confirmed, Exposed, ForkArgs as Propose, GoalAxis,
    Measured, OpenArgs, ScoreArgs, Scorer, Target, VerdictAsk, VerdictWord, Verdicts, VersionHash,
    output_digest,
};
use pack_experiment_loop::verbs as experiment;
use pack_gpu_jobs::forms::{OrderRef, OrderSeen};
use pack_model_training::forms::{
    AnswerText, Answers, Base, BaseFileIn, BaseManifest, CheckpointPin, Destination, FileKind,
    FilePin, Holdout, Layout, Metric, Order, PrepareArgs, PrepareChoices, PrepareChosen, Prepared,
    ProbeCase, ProbePlan, RunOutcome, RunRef, RunState, Seat, SkillStart, StartPlan, TestArgs, gpu,
};
use pack_model_training::{DECISION_PROGRAM, DECISION_SKILL, gpu as jobs, ports, verbs as train};
use pack_skills::experiment_forms::OCCUPIED_MS;
use pack_skills::forms::{FilePart, ForkArgs, Moved, SaveArgs, Saved, SkillState, VersionArgs};
use pack_skills::verbs as skills;
use proofs_host::models::decision_worker::{DecisionWorker, NO, Refuses, YES};
use proofs_host::{Build, KeyHandle, Vault, done, log_place, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::ops::Range;
use std::sync::Arc;
use trainer_scope::{FILLER, FINISH, Finish};

const TEST: Purpose = Purpose::new("test.train_recipe_campaign");
const SCRIPT: &str = "scripts/train.py";
const WEIGHTS: &str = "model.safetensors";
const PROBE: &str = "{\"x\":0.8}";
const RIGHT: &str = "answers_right";

/// The rows each run learns from, those the resident measures on, and those kept sealed for the verdict.
const LEARNT: Range<usize> = 0..4;
const SHOWN: Range<usize> = 4..6;
const SEALED: Range<usize> = 6..16;

/// The weight both runs start from.
const BASE: f32 = 0.25;

/// The `x` of each row and whether its right answer is yes, in their order.
fn rows() -> Vec<(f32, bool)> {
    let some = [
        (4, 1.0, true),
        (1, 0.6, true),
        (1, 0.25, false),
        (6, 0.6, true),
        (3, 0.25, false),
        (1, 0.25, true),
    ];
    let rows = some.into_iter();
    rows.flat_map(|(n, x, yes)| vec![(x, yes); n]).collect()
}

/// The weight the program writes, by its own rule, when it takes steps of this rate over the rows it learns from. The
/// worker says yes to `{"x":x}` where the weight times x is more than one half.
fn learnt(rate: f32) -> f32 {
    let step = |w: f32, (x, yes): &(f32, bool)| w + rate * (f32::from(*yes) - w * x) * x;
    rows()[LEARNT].iter().fold(BASE, step)
}

/// MUST PROVE: a fork of the skill's program is proposed in a campaign, both versions are scored from the answers that
/// their own runs gave case by case, and the verdict stands for the fork's hash on the campaign's goal.
#[test]
fn train_recipe_campaign() {
    let mut scene = Scene::open();
    let shipped = SaveArgs {
        file: DECISION_SKILL.into(),
        files: vec![script(DECISION_PROGRAM)],
        ..SaveArgs::default()
    };
    let parent: Saved = scene.owner(skills::SAVE, &shipped);
    let bolder = DECISION_PROGRAM.replace("DEFAULT_RATE = 0.25", "DEFAULT_RATE = 0.5");
    assert_ne!(bolder, DECISION_PROGRAM);
    let change = ForkArgs {
        parent: parent.skill,
        name: "train-decision-bolder".into(),
        version: "1.0.0".into(),
        file: None,
        files: Some(vec![script(&bolder)]),
    };
    let fork: Saved = scene.coach(skills::FORK, &change);

    let thing = version_row(&parent);
    let goal = scene.put("More of the rows are answered rightly, at no more machine time.");
    let axis = |name: &str, kind, from| GoalAxis {
        name: name.into(),
        kind,
        from,
    };
    let open = OpenArgs {
        target: Target {
            filler: pack_skills::PACK,
            thing: thing.clone(),
        },
        goal: goal.clone(),
        goal_revision: 1,
        axes: vec![
            axis(RIGHT, AxisKind::Primary, AxisFrom::Cases),
            axis(OCCUPIED_MS, AxisKind::Floor, AxisFrom::Run),
        ],
        incumbent: hash(&parent),
        scorer: Scorer::Digest,
        axis_filler: None,
        replaces: None,
    };
    let CampaignState { campaign, .. } = scene.coach(experiment::OPEN, &open);
    let propose = Propose {
        campaign,
        parent: hash(&parent),
        change: Some(version_row(&fork)),
    };
    let CandidateState { candidate, .. } = scene.coach(experiment::FORK, &propose);
    assert_eq!(candidate.hash, hash(&fork));

    let shown = scene.cut(&thing, CasePurpose::Development, SHOWN);
    let shown: CohortState = scene.coach(experiment::CASES_AUTHOR, &shown);
    let measure = ScoreArgs {
        candidate,
        cohort: shown.cohort,
    };
    let early = scene
        .vault
        .call_as(&scene.coach, experiment::MEASURE, &measure, home());
    assert_eq!(refused(early).word.as_str(), "skills.not_measured");

    // A run follows a version in use, so the Owner lets the fork stand beside its parent. No verdict did that.
    let admit = VersionArgs { skill: fork.skill };
    let admitted: Moved = scene.owner(skills::ADMIT, &admit);
    assert_eq!((admitted.state, admitted.other), (SkillState::InUse, None));
    for (version, rate) in [(&parent, 0.25), (&fork, 0.5)] {
        let run = scene.trained(version.skill, learnt(rate));
        scene.tested(run, campaign);
    }
    let scored = |before, after| {
        // One second of the machine for either run, on the axis's scale: an hour is one half.
        let cost = 999_722;
        let of = |name: &str, kind, before, after| AxisMeasured {
            name: name.into(),
            kind,
            before,
            after,
        };
        vec![
            of(RIGHT, AxisKind::Primary, before, after),
            of(OCCUPIED_MS, AxisKind::Floor, cost, cost),
        ]
    };
    let measured: Measured = scene.coach(experiment::MEASURE, &measure);
    assert_eq!(
        (measured.cases, measured.axes),
        (2, scored(500_000, 1_000_000))
    );

    // Another than the fork's writer confirms. The training pack tells him of her runs inside the loop's act only where
    // he opened its two reads to it.
    let train_reads: Vec<Name> = [train::LIST, train::READ]
        .into_iter()
        .map(|verb| core_pack_api::act_power_name(verb.as_str()).expect("train act power"))
        .collect();
    for pack in [&pack_experiment_loop::PACK, &pack_skills::PACK] {
        scene
            .vault
            .grant(pack_holder(pack), None, &train_reads, Reach::Vault);
    }
    let sealed = scene.cut(&thing, CasePurpose::HeldOut, SEALED);
    let CohortState { cohort, .. } = scene.owner(experiment::CASES_AUTHOR, &sealed);
    let seal = CohortRef { cohort };
    let sealing = scene
        .vault
        .owner_answer(experiment::CASES_SEAL, &seal, home());
    scene
        .vault
        .done_or_confirmed(sealing, &experiment::CASES_SEAL);
    let confirm = ScoreArgs { candidate, cohort };
    let _: CandidateState = scene.owner(experiment::READY, &candidate);
    let _: Exposed = scene.owner(experiment::EXPOSE, &confirm);
    let said: Confirmed = scene.owner(experiment::CONFIRM, &confirm);

    let asked = VerdictAsk::OfCandidate(candidate);
    let Verdicts { verdicts } = scene.coach(experiment::VERDICT_GET, &asked);
    let [verdict] = &verdicts[..] else {
        panic!("one verdict of the fork: {verdicts:?}")
    };
    assert_eq!(
        (verdict.verdict, verdict.word),
        (said.verdict, VerdictWord::Better)
    );
    let between = (verdict.incumbent, verdict.candidate);
    assert_eq!(between, (hash(&parent), hash(&fork)));
    assert_eq!((&verdict.goal, &verdict.target.thing), (&goal, &thing));
    assert_eq!(
        (verdict.cases, &verdict.axes),
        (10, &scored(300_000, 900_000))
    );
}

/// Home's evaluator, over a worker that computes each answer from the weight in a version's file.
struct Evaluator;

impl LocalPort for Evaluator {
    fn call(&self, operation: &Name, request: &[u8]) -> Result<Vec<u8>, Refusal> {
        let worker = DecisionWorker::new(Refuses::Nothing);
        DeviceEvaluator::new(worker.launcher(), worker.runtime(), worker.settings())
            .call(operation, request)
    }
}

struct Scene {
    vault: Vault,
    /// The resident that runs the recipe: an agent of the vault, at home here.
    coach: KeyHandle,
    base: CheckpointPin,
    /// The Owner's rows, in their order.
    rows: Vec<RowKey>,
}

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

fn version_row(version: &Saved) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, version.skill)
}

fn hash(version: &Saved) -> VersionHash {
    hex::decode(&version.hash).expect("a content hash in hex")
}

fn script(program: &str) -> FilePart {
    FilePart {
        path: SCRIPT.into(),
        bytes: program.into(),
    }
}

/// The file of a weight: the worker reads its last four bytes.
fn file(weight: f32) -> Vec<u8> {
    [b"one weight: ".as_slice(), &weight.to_le_bytes()].concat()
}

/// The program over the run's rows, from the base, with the settings it has by itself.
fn plan(base: &CheckpointPin) -> StartPlan {
    let command = ["python3", "-I", "-B", SCRIPT, "rows.jsonl", "settings.json"];
    let files = [WEIGHTS, "base/model.safetensors"];
    let probe = ProbeCase {
        id: "probe-1".into(),
        input: BlobHash::of(PROBE.as_bytes()),
    };
    StartPlan {
        argv: command.into_iter().chain(files).map(String::from).collect(),
        settings: b"{}\n".to_vec(),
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
        evaluation: ProbePlan {
            harness: "decision/paired@1".into(),
            settings: b"more than twice the noise".to_vec(),
            cases: vec![probe],
        },
        writes: vec![(FileKind::Weights, WEIGHTS.into())],
    }
}

impl Scene {
    fn open() -> Scene {
        let (scope, trainer) = trainer_scope::filler();
        let packs = [
            pack_gpu_jobs::declaration(),
            pack_skills::declaration(),
            pack_model_training::declaration(),
            pack_experiment_loop::declaration(),
            scope,
        ];
        let [orders, skills, trains, tries, scope] = packs.clone();
        let build = Build::default()
            .with_pack(orders, pack_gpu_jobs::body())
            .with_pack(skills, pack_skills::body())
            .with_pack(trains, pack_model_training::body())
            .with_pack(tries, pack_experiment_loop::body())
            .with_pack(scope, trainer)
            .opening_with(|opening| {
                let local = &mut opening.ports.local;
                local.insert(ports::EVALUATOR, Arc::new(Evaluator));
            });
        let mut vault = Vault::open(build);
        for pack in &packs {
            vault.install(pack);
        }
        let filler = Value::Text(FILLER.into());
        vault.put_setting(pack_gpu_jobs::keys::SCOPE_FILLED_BY, filler);
        let on = Value::Name(Name::new("on"));
        vault.put_setting(pack_gpu_jobs::keys::MACHINE_EXECUTION, on);
        vault.never_ask_for_reversible_work();

        let coach = vault.let_in_agent("Coach", Some(home()));
        vault.name_agent(coach.person);
        // What the Coach is given, the nested steps of a measure, and the verbs its skill is trained by.
        let more = [
            experiment::RUN_KEEP,
            experiment::OUTPUT_DIGEST,
            train::PREPARE,
            train::START,
            train::PIN_DISPATCH,
            train::TAKE,
            train::TEST,
            train::PIN_TEST,
        ];
        let powers = [&pack_coach::declaration::agent_powers()[..], &more].concat();
        let holder = Holder::person(coach.person);
        vault.give(holder, None, &powers, Reach::At(home()));

        let base = kept_base(&mut vault);
        let mut scene = Scene {
            vault,
            coach: coach.key,
            base,
            rows: Vec::new(),
        };
        for (of, (x, yes)) in rows().into_iter().enumerate() {
            let y = u8::from(yes);
            let row = scene.put(&format!("{{\"x\":{x},\"y\":{y},\"of\":{of}}}"));
            scene.rows.push(row);
        }
        scene
    }

    fn owner<T: Serialize, O: DeserializeOwned>(&mut self, verb: Name, args: &T) -> O {
        self.vault.owner(verb, args, home())
    }

    fn coach<T: Serialize, O: DeserializeOwned>(&mut self, verb: Name, args: &T) -> O {
        self.vault.done_by(Some(self.coach), verb, args, home())
    }

    /// A record of the Owner's.
    fn put(&mut self, text: &str) -> RowKey {
        let record = PutRecordInput {
            kind: Name::new("memory.record"),
            text: text.into(),
            fields: Default::default(),
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: Vec::new(),
            occurred: None,
        };
        self.vault.owner_at(PUT_RECORD, &record, home())
    }

    /// Cases for the skill, one of each of these rows: its label is the digest of the row's right answer, and each row
    /// is a family of its own.
    fn cut(&self, thing: &RowKey, purpose: CasePurpose, rows_of: Range<usize>) -> AuthorArgs {
        let case = |at: usize| {
            let (answer, _) = if rows()[at].1 { YES } else { NO };
            CaseDraft {
                source: self.rows[at].clone(),
                family: Id::of(TEST, &[b"family", &at.to_le_bytes()]),
                label: Some(output_digest(answer)),
            }
        };
        AuthorArgs {
            thing: thing.clone(),
            purpose,
            cases: rows_of.map(case).collect(),
        }
    }

    /// A run that follows this version, ended by the stand-in with this weight, and taken.
    fn trained(&mut self, skill: Id, weight: f32) -> Id {
        let held_out = SHOWN.chain(SEALED).map(|at| at as u32);
        let chosen = PrepareChosen {
            args: PrepareArgs {
                seat: Seat::Role {
                    role: "chat".into(),
                },
                rows: self.rows.clone(),
                held_out_permille: 0,
            },
            choices: PrepareChoices {
                order: Order::Input,
                holdout: Holdout::Indices(held_out.collect()),
                ..PrepareChoices::default()
            },
        };
        let Prepared { run, .. } = self.coach(train::PREPARE, &chosen);
        let start = SkillStart {
            run,
            skill,
            program: None,
            plan: plan(&self.base),
        };
        let started: RunOutcome = self.coach(train::START, &start);
        let RunState::Ordered { order } = started.state else {
            panic!("a start here is ordered: {started:?}")
        };
        self.ticks();
        let seen: OrderSeen = self.coach(jobs::ORDER_READ, &OrderRef { order });
        let [(1, placement)] = seen.placements.as_slice() else {
            panic!("one placement: {seen:?}")
        };
        let finish = Finish {
            key: placement.key,
            outputs: vec![(WEIGHTS.into(), file(weight))],
        };
        let ended = self.vault.owner_answer(FINISH, &finish, log_place());
        done(ended, &FINISH);
        self.ticks();
        let taken: RunOutcome = self.coach(train::TAKE, &RunRef { run });
        assert_eq!(taken.state, RunState::KeptUnproved);
        run
    }

    /// The run's result and the base answer every held-out row, under the campaign's id.
    fn tested(&mut self, run: Id, campaign: Id) {
        let [no, yes] = [NO, YES].map(|(text, token)| AnswerText {
            text: text.into(),
            token,
        });
        let args = TestArgs {
            run,
            campaign: Some(campaign),
            incumbent: None,
            metric: Metric::Answers,
            margin: None,
            answers: Answers { no, yes },
            probes: vec![PROBE.into()],
        };
        let ended: RunOutcome = self.coach(train::TEST, &args);
        let has_a_score = matches!(ended.state, RunState::Scored { .. });
        assert!(has_a_score, "{ended:?}");
    }

    fn ticks(&mut self) {
        for _ in 0..3 {
            self.vault.tick_after(31_000);
        }
    }
}

fn kept_base(vault: &mut Vault) -> CheckpointPin {
    let model = "decision/first@1".to_string();
    let bytes = file(BASE);
    let keep = BaseFileIn {
        model: model.clone(),
        kind: FileKind::Weights,
        file: FilePin {
            name: WEIGHTS.into(),
            bytes: bytes.len() as u64,
            hash: BlobHash::of(&bytes),
        },
        bytes,
    };
    let kept: FilePin = vault.owner(train::BASE_KEEP_FILE, &keep, home());
    let files = vec![(FileKind::Weights, kept)];
    vault.owner(train::BASE_KEEP, &BaseManifest { model, files }, home())
}
