//! A start by a skill's version. In a scratch vault the skill the pack ships is saved, its program is forked, and a run
//! of the fork is started from scratch at a service: what the service is sent is what the reopened run says it pinned.
//! And at a lead's place of work, a run whose one order a ticket places is followed to that order by every later act.

#[allow(dead_code)]
#[path = "model_training/connector.rs"]
mod connector;
#[path = "model_training/harness.rs"]
mod harness;
#[path = "../../pack-gpu-jobs/tests/laboratory/mod.rs"]
mod laboratory;
#[allow(dead_code, unused_imports)]
#[path = "../../pack-gpu-jobs/tests/laboratory/seats.rs"]
mod seats;

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::core_body::part_b::line::{self, LineArgs, LineSeen};
use core_gate::types::CallAnswer;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Loss, Value};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{BlobHash, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, FileDecl, HookOutcome,
    HookPoint, MoneyOut, PayerLine, Pin, Quote,
};
use core_vault::log::log_place;
use harness::{done, home, notes, prepare, refused};
use laboratory::{bytes, end, frame};
use pack_gpu_jobs::forms::{JobTicket, OrderState};
use pack_gpu_jobs::{verbs as jobs, words as ends};
use pack_model_training::forms::{
    Base, BaseFileIn, BaseManifest, CheckpointPin, ComputeAsk, Destination, FileKind, FilePin,
    Layout, PinnedPlan, PinnedVersion, PrepareArgs, Prepared, ProbeCase, ProbePlan, RunOutcome,
    RunRef, RunSeen, RunState, RunsOn, Seat, SkillStart, StartInput, StartOutsideArgs, StartPlan,
    TrainerSpec, gpu, skills as ours,
};
use pack_model_training::{DECISION_PROGRAM, DECISION_SKILL, pure, verbs, words};
use pack_skills::forms::{FilePart, ForkArgs, GetArgs, Got, Origin, SaveArgs, Saved, SkillState};
use pack_skills::verbs as skills;
use proofs_host::{Build, Unit, UnitClass, Vault, decode};
use seats::{INVALID, Job, Seats, place};
use serde::Serialize;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const SCRIPT: &str = "scripts/train.py";
const ROWS: &str = "rows.jsonl";
const SETTINGS: &str = "settings.json";
const RESULT: &str = "model.safetensors";
/// A skill that is a text alone.
const TEXT: &str = "---
name: judge-first
description: Says when a decision is worth training.
---
Train only what you can judge on rows you held out.
";
/// What the service asks for one send, and in what unit.
const PRICE: Name = Name::new("trainshop.price");
const CREDIT: Name = Name::new("trainshop.credit");

#[test]
fn train_skill_dispatch() {
    a_service_is_sent_what_the_reopened_run_pinned();
    a_run_follows_its_leads_ticket();
}

/// The stand-in service at a price. It keeps every ask it is sent, and while `drops` is set its line drops before the
/// service takes the run.
struct Shop {
    declaration: Declaration,
    service: connector::Connector,
    asks: Arc<Mutex<Vec<ComputeAsk>>>,
    drops: Arc<AtomicBool>,
}

impl Shop {
    fn new() -> Shop {
        let (mut declaration, service) = connector::connector(connector::Faults::default());
        let (five, none) = (Value::Int(5), Value::Int(0));
        let price = KeyDecl::new(PRICE, five, none, CompareRule::SmallerIsStricter);
        declaration.keys = vec![price];
        let train = &mut declaration.verbs[0];
        train.losses = vec![Loss::MoneyLeaving];
        let quote = Quote::Setting {
            key: PRICE,
            unit: CREDIT,
        };
        let payer = PayerLine::OfPlace;
        train.money = Some(MoneyOut { quote, payer });
        Shop {
            declaration,
            service,
            asks: Arc::default(),
            drops: Arc::default(),
        }
    }
}

impl CompiledBody for Shop {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if *name == self.declaration.verbs[0].name {
            let ask = decode(&decode::<ActInput>(input).args);
            self.asks.lock().unwrap().push(ask);
            if self.drops.load(Ordering::SeqCst) {
                let word = Name::new("trainshop.unreadable");
                return Err(Refusal::new(word, "the line dropped"));
            }
        }
        self.service.call(name, cx, view, input, core)
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// One act of the Owner's and his yes to every ask it opens, or what was refused on the way.
fn act(v: &mut Vault, verb: Name, args: &impl Serialize) -> Result<(), Vec<Refusal>> {
    let mut no = match v.owner_answer(verb, args, home()) {
        CallAnswer::Refused { refusal, .. } => vec![refusal],
        _ => Vec::new(),
    };
    for _ in 0..4 {
        if !v.open_asks().is_empty() {
            no.extend(v.confirm_every_open_ask().1);
        }
    }
    if no.is_empty() { Ok(()) } else { Err(no) }
}

fn script(program: &str) -> FilePart {
    FilePart {
        path: SCRIPT.into(),
        bytes: program.into(),
    }
}

/// The skill the pack ships, as a person saves it.
fn shipped() -> SaveArgs {
    SaveArgs {
        file: DECISION_SKILL.into(),
        files: vec![script(DECISION_PROGRAM)],
        ..SaveArgs::default()
    }
}

/// A run of the program from scratch, with settings of its own.
fn plan(destination: Destination) -> StartPlan {
    let command = "python3 -I -B scripts/train.py rows.jsonl settings.json model.safetensors";
    let probe = ProbeCase {
        id: "probe-1".into(),
        input: BlobHash::of(b"{\"x\":0.8}"),
    };
    StartPlan {
        argv: command.split(' ').map(String::from).collect(),
        settings: b"{\"rate\": 0.5}\n".to_vec(),
        base: Base::Scratch,
        layout: Layout {
            nodes: 1,
            processes: 1,
            rows: ROWS.into(),
            settings: SETTINGS.into(),
            base: None,
        },
        resources: gpu::Request {
            threads: 1,
            memory_mib: 512,
            disk_mib: 64,
            devices: Vec::new(),
            tools: Vec::new(),
            whole_machine: false,
        },
        placement: vec!["region-one".into()],
        destination,
        evaluation: ProbePlan {
            harness: "decision/paired@1".into(),
            settings: b"more than twice the noise".to_vec(),
            cases: vec![probe],
        },
        writes: vec![(FileKind::Weights, RESULT.into())],
    }
}

fn named(saved: &Saved) -> PinnedVersion {
    PinnedVersion {
        version: saved.skill,
        hash: saved.hash.clone(),
    }
}

fn pin_of(name: &str, bytes: &[u8]) -> FilePin {
    FilePin {
        name: name.into(),
        bytes: bytes.len() as u64,
        hash: BlobHash::of(bytes),
    }
}

fn pinned(run: &RunSeen) -> &PinnedPlan {
    let receipt = run.row.receipt.as_ref().unwrap();
    receipt.launch.plan.as_ref().unwrap()
}

fn a_service_is_sent_what_the_reopened_run_pinned() {
    let shop = Shop::new();
    let (asks, drops) = (shop.asks.clone(), shop.drops.clone());
    let packs = [
        proofs_test_client::declaration(),
        pack_skills::declaration(),
        pack_model_training::declaration(),
        shop.declaration.clone(),
    ];
    let [notes_pack, skills_pack, training, service] = packs.clone();
    let build = Build::default()
        .with_pack(notes_pack, proofs_test_client::body())
        .with_pack(skills_pack, pack_skills::body())
        .with_pack(training, pack_model_training::body())
        .with_pack(service, shop);
    let mut v = Vault::open(build);
    for pack in &packs {
        v.install(pack);
    }
    let owner = v.owner_person();
    let credit = Unit::new(UnitClass::Credit, CREDIT);
    let line = v.open_line_with_cap(owner, credit, home(), 100);
    let read = |v: &mut Vault, run| v.owner::<_, RunSeen>(verbs::READ, &RunRef { run }, home());

    // The pack declares the two files of the skill it ships. They are saved as they are, and the program is forked.
    for (path, text) in [("SKILL.md", DECISION_SKILL), (SCRIPT, DECISION_PROGRAM)] {
        let file = FileDecl::of(&format!("skills/train-decision/{path}"), text.as_bytes());
        assert!(packs[2].files.contains(&file), "{path}");
    }
    let shipped: Saved = v.owner(skills::SAVE, &shipped(), home());
    let at_rate = |rate: &str| DECISION_PROGRAM.replace("DEFAULT_RATE = 0.25", rate);
    let fork = |version: &str, program: &str| ForkArgs {
        parent: shipped.skill,
        name: "my-decision".into(),
        version: version.into(),
        file: None,
        files: Some(vec![script(program)]),
    };
    let program = at_rate("DEFAULT_RATE = 0.5");
    assert_ne!(program, DECISION_PROGRAM);
    let mine: Saved = v.owner(skills::FORK, &fork("2.0.0", &program), home());

    // The line to the service drops at the first send: by then the run has pinned all of it.
    let rows = notes(&mut v, 40, "a row to train on");
    let cut = prepare(&mut v, rows.clone());
    let filler = connector::PACK;
    let start = SkillStart {
        run: cut.run,
        skill: mine.skill,
        program: None,
        plan: plan(Destination::Outside {
            filler: filler.clone(),
        }),
    };
    drops.store(true, Ordering::SeqCst);
    act(&mut v, verbs::START_OUTSIDE, &start).unwrap_err();
    let bound = read(&mut v, cut.run);
    let (key, workload) = (cut.run, None);
    assert_eq!(bound.row.state, RunState::Dispatching { key, workload });
    // Then the fork's name moves on to another program, and it is that one the next start names.
    let next = at_rate("DEFAULT_RATE = 0.125");
    let newer: Saved = v.owner(skills::FORK, &fork("3.0.0", &next), home());
    drops.store(false, Ordering::SeqCst);
    let again = SkillStart {
        skill: newer.skill,
        ..start.clone()
    };
    act(&mut v, verbs::START_OUTSIDE, &again).unwrap();
    v.reopen();
    let run = read(&mut v, cut.run);
    let sent = asks.lock().unwrap().clone();
    let ask = sent.last().unwrap();
    assert!(sent.len() > 1 && sent.iter().all(|one| one == ask));
    let kept = pinned(&run);
    assert_eq!((kept, run.row.spec), (pinned(&bound), bound.row.spec));
    assert_eq!((&kept.plan, &kept.skill), (&start.plan, &named(&mine)));
    assert_eq!(run.row.training, cut.training);
    assert_eq!((&run.row.base, &ask.base), (&None, &Base::Scratch.pin()));
    assert_eq!(run.row.runs_on, RunsOn::Outside { filler });
    assert_eq!(run.row.state, RunState::SentOut { key });
    sent_as_pinned(ask, &run, &mine, &program);
    every_part_is_in_the_spec(&cut.training.hash, kept);
    let at = log_place();
    let paid: LineSeen = v.owner(line::READ, &LineArgs { line }, at);
    assert_eq!((paid.held, paid.spent), (0, 5), "the one send is paid");
    let whole = GetArgs {
        skill: mine.skill,
        text: true,
    };
    let got: Got = v.owner(skills::GET, &whole, home());
    assert_eq!(got.seen.state, SkillState::Replaced);
    skills_are_read_as_answered(got);
    either_form_is_read(&start);

    // A replaced version starts no other run, and a text alone starts none: it holds no program.
    let other = prepare(&mut v, rows);
    let saved = SaveArgs {
        file: TEXT.into(),
        ..SaveArgs::default()
    };
    let text: Saved = v.owner(skills::SAVE, &saved, home());
    let mut start = SkillStart {
        run: other.run,
        ..start
    };
    for skill in [mine.skill, text.skill] {
        start.skill = skill;
        let no = act(&mut v, verbs::START_OUTSIDE, &start).unwrap_err();
        assert!(no.iter().any(|no| no.word == words::SKILL_UNFIT), "{no:?}");
    }
    assert_eq!(asks.lock().unwrap().len(), sent.len());
    // With a program pinned by a version of its own the text starts one: here from a kept base.
    let base = kept_base(&mut v);
    start.program = Some(shipped.skill);
    start.plan.base = Base::Content(base.clone());
    start.plan.layout.base = Some("base".into());
    start.plan.argv.push("base/model.safetensors".into());
    act(&mut v, verbs::START_OUTSIDE, &start).unwrap();
    v.reopen();
    let run = read(&mut v, other.run);
    assert_eq!(pinned(&run).skill, named(&text));
    assert_eq!(
        (&pinned(&run).plan, run.row.base.as_ref()),
        (&start.plan, Some(&base))
    );
    let ask = asks.lock().unwrap().last().unwrap().clone();
    sent_as_pinned(&ask, &run, &shipped, DECISION_PROGRAM);
}

/// The service was sent what the run says of itself: the spec, the training part, the recipe, the probes, the base,
/// and the plan with its settings and outputs. The program beside it is `saved`: that version by its id, the whole
/// tree by its hash and the entry by its bytes.
#[track_caller]
fn sent_as_pinned(ask: &ComputeAsk, run: &RunSeen, saved: &Saved, program: &str) {
    let (row, pinned) = (&run.row, pinned(run));
    let sent = ask.selected.as_ref().unwrap();
    assert_eq!(&sent.plan, pinned);
    assert_eq!((ask.key, Some(ask.spec)), (run.run, row.spec));
    assert_eq!(ask.spec, pure::spec_of_plan(&row.training.hash, pinned));
    assert_eq!(ask.training, row.training);
    assert_eq!(
        (&ask.recipe, &row.recipe),
        (&pinned.skill.hash, &ask.recipe)
    );
    assert_eq!(
        (Some(&ask.probes), &ask.probes),
        (row.probes.as_ref(), &pinned.plan.evaluation)
    );
    assert_eq!(
        (&row.writes, &ask.base),
        (&pinned.plan.writes, &pinned.plan.base.pin())
    );
    assert_eq!(pinned.program, named(saved));
    assert_eq!(pinned.entry, pin_of(SCRIPT, program.as_bytes()));
    let files: Vec<FilePart> = decode(&bytes(&sent.files));
    assert_eq!(files, [script(program)]);
    assert_eq!(pack_skills::content_hash(&sent.text, &files), saved.hash);
}

/// A run that differs in the training part or in one part of the plan alone has a spec of its own.
fn every_part_is_in_the_spec(training: &BlobHash, kept: &PinnedPlan) {
    let edits: [fn(&mut PinnedPlan); 12] = [
        |p| p.skill.hash.push('0'),
        |p| p.program.hash.push('0'),
        |p| p.entry.bytes += 1,
        |p| p.plan.argv.push("-v".into()),
        |p| p.plan.settings.push(b' '),
        |p| p.plan.base = Base::Content(Base::Scratch.pin()),
        |p| p.plan.layout.processes += 1,
        |p| p.plan.resources.threads += 1,
        |p| p.plan.placement.clear(),
        |p| p.plan.destination = Destination::Here,
        |p| p.plan.evaluation.settings.clear(),
        |p| p.plan.writes[0].1.insert(0, 'a'),
    ];
    let other = pure::spec_of_plan(&BlobHash::of(b"other rows"), kept);
    let mut specs = BTreeSet::from([pure::spec_of_plan(training, kept), other]);
    for edit in edits {
        let mut plan = kept.clone();
        edit(&mut plan);
        specs.insert(pure::spec_of_plan(training, &plan));
    }
    assert_eq!(specs.len(), edits.len() + 2);
}

/// The forms of `skills` this pack spells again read each version as that pack answers it.
fn skills_are_read_as_answered(mut got: Got) {
    let hub = Origin::FromHub {
        hub_ref: "hub/decision@1".into(),
    };
    let pack = pack_model_training::PACK;
    for origin in [
        Origin::Written,
        Origin::FromTalk,
        hub,
        Origin::Shipped { pack },
    ] {
        got.seen.origin = origin;
        let read: ours::Got = decode(&bytes(&got));
        assert_eq!(format!("{read:?}"), format!("{got:?}"));
    }
}

/// A door hands over one object: with a skill and a plan it is a start by a version, and without either the start by a
/// recipe's name it was before, by position too.
fn either_form_is_read(start: &SkillStart) {
    let named = StartOutsideArgs {
        run: start.run,
        base: Base::Scratch.pin(),
        recipe: "lora-small".into(),
        filler: connector::PACK,
        probes: start.plan.evaluation.clone(),
        writes: start.plan.writes.clone(),
    };
    let told = |object| serde_json::from_value::<StartInput<StartOutsideArgs>>(object);
    let by_version = told(serde_json::to_value(start).unwrap()).unwrap();
    assert_eq!(by_version, StartInput::Skill(Box::new(start.clone())));
    let object = serde_json::to_value(&named).unwrap();
    let by_name = StartInput::Named(named.clone());
    assert_eq!(told(object.clone()).unwrap(), by_name);
    assert_eq!(
        decode::<StartInput<StartOutsideArgs>>(&bytes(&named)),
        by_name
    );
    let mut neither = object;
    neither["skill"] = serde_json::to_value(start.skill).unwrap();
    assert!(told(neither).is_err());
}

/// The Owner keeps a base of one file.
fn kept_base(v: &mut Vault) -> CheckpointPin {
    let (model, kind) = ("base/small@1".to_string(), FileKind::Weights);
    let file = pin_of(RESULT, b"a base model");
    let keep = BaseFileIn {
        model: model.clone(),
        kind,
        file: file.clone(),
        bytes: b"a base model".to_vec(),
    };
    let _: FilePin = v.owner(verbs::BASE_KEEP_FILE, &keep, home());
    let files = vec![(kind, file)];
    v.owner(verbs::BASE_KEEP, &BaseManifest { model, files }, home())
}

/// The lead's place of work, with the two packs beside those of the seats, and the lead's own version of the skill.
struct Scene {
    s: Seats,
    skill: Saved,
    rows: Vec<RowKey>,
}

/// One run that waits for its ticket: how it was started, the ticket for its order, and the state it was left in.
struct Waiting {
    start: SkillStart,
    job: Job,
    state: RunState,
}

impl Scene {
    fn open() -> Scene {
        let mut s = Seats::open();
        let machine = s.v.this_machine().id;
        let trainer = Name::new("train.scope.trainer");
        s.scope.tell(machine, |facts| facts.scopes.push(trainer));
        let (its_gpu, its_talk) = seats::now();
        let (build, _) = seats::build(&s.scope, its_gpu, its_talk);
        let added = [
            pack_skills::declaration(),
            pack_model_training::declaration(),
        ];
        let [skills_pack, training] = added.clone();
        s.v.build = build
            .with_pack(skills_pack, pack_skills::body())
            .with_pack(training, pack_model_training::body());
        s.v.reopen();
        for pack in &added {
            s.v.install(pack);
        }
        let may = [
            powers::WORK,
            skills::SAVE,
            skills::GET,
            verbs::PREPARE,
            verbs::START,
            verbs::PIN_DISPATCH,
            verbs::READ,
            verbs::TAKE,
            verbs::CANCEL,
            jobs::WORKLOAD_WITHDRAW,
            jobs::ORDER_FOR_TICKET,
            jobs::OUTPUT_READ,
        ];
        s.may(Holder::person(s.lead.person), &may);
        let rows = (0..40).map(|n| kept_row(&mut s, n)).collect();
        let skill = s.call(s.lead, skills::SAVE, &shipped());
        Scene { s, skill, rows }
    }

    /// The lead starts a run at this ticket. The start places nothing: it answers what the ticket has to name.
    fn started(&mut self, ticket: &JobTicket) -> (Prepared, SkillStart, RunState) {
        let Scene { s, skill, rows } = self;
        let prepare = PrepareArgs {
            seat: Seat::Role {
                role: "chat".into(),
            },
            rows: rows.clone(),
            held_out_permille: 300,
        };
        let cut: Prepared = s.call(s.lead, verbs::PREPARE, &prepare);
        let destination = Destination::Ticket {
            ticket: ticket.ticket,
            request: ticket.target.request,
        };
        let start = SkillStart {
            run: cut.run,
            skill: skill.skill,
            program: None,
            plan: StartPlan {
                placement: vec![s.v.this_machine().id.to_hex()],
                ..plan(destination)
            },
        };
        let RunOutcome { state, .. } = s.call(s.lead, verbs::START, &start);
        (cut, start, state)
    }

    /// A run that waits for its ticket, and the lead's ticket for it, not authorised yet.
    fn waiting(&mut self, tag: &str) -> Waiting {
        let mut job = self.s.job(tag);
        let (cut, start, state) = self.started(&job.ticket);
        let RunState::Ticketed { workload, .. } = state else {
            panic!("the run waits for its ticket: {state:?}")
        };
        let ticket = &mut job.ticket;
        let (lead, request) = (self.s.lead.person.0, ticket.target.request);
        let asked = RunState::Ticketed {
            workload,
            lead,
            request,
        };
        assert_eq!(state, asked);
        ticket.entry = SCRIPT.into();
        let settings = BlobHash::of(&start.plan.settings).0;
        ticket.inputs = vec![
            (ROWS.into(), cut.training.hash.0),
            (SETTINGS.into(), settings),
        ];
        ticket.model = "scratch".into();
        ticket.revision = self.skill.hash.clone();
        ticket.rule = start.plan.evaluation.harness.clone();
        ticket.verdict_file = RESULT.into();
        ticket.deliverable = RESULT.into();
        ticket.order.workload = workload;
        ticket.order.limits.machines = vec![self.s.v.this_machine().id];
        Waiting { start, job, state }
    }

    /// The lead cancels the run, or the Owner gives it up, with his yes when he is asked: the state it is left in.
    fn ended(&mut self, start: &SkillStart, verb: Name) -> RunState {
        let run = RunRef { run: start.run };
        let v = &mut self.s.v;
        let answer = if verb == verbs::CANCEL {
            v.call_as(&self.s.lead.key, verb.clone(), &run, place())
        } else {
            v.owner_answer(verb.clone(), &run, place())
        };
        v.done_or_confirmed(answer, &verb);
        self.read(start).row.state
    }

    fn read(&mut self, start: &SkillStart) -> RunSeen {
        let run = RunRef { run: start.run };
        self.s.call(self.s.lead, verbs::READ, &run)
    }
}

/// One of the lead's own words.
fn kept_row(s: &mut Seats, n: usize) -> RowKey {
    let record = PutRecordInput {
        kind: Name::new("memory.record"),
        text: format!("a row of the lead's {n}"),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: format!("row {n}").into_bytes(),
    };
    let put = ActInput {
        place: Some(place()),
        ..frame(bytes(&record))
    };
    let put = s.v.call(Some(s.lead.key), PUT_RECORD, put, place());
    decode(&done(put, &PUT_RECORD).0)
}

fn a_run_follows_its_leads_ticket() {
    let mut scene = Scene::open();
    let lead = scene.s.lead;
    // A later start follows the ticket to its order, and a take does, too.
    for (tag, verb) in [("resumed", verbs::START), ("taken", verbs::TAKE)] {
        let waiting = scene.waiting(tag);
        let run = waiting.start.run;
        let args = match verb == verbs::START {
            true => bytes(&waiting.start),
            false => bytes(&RunRef { run }),
        };
        let s = &mut scene.s;
        let next = |s: &mut Seats| {
            let answer =
                s.v.call(Some(lead.key), verb.clone(), frame(args.clone()), place());
            decode::<RunOutcome>(&done(answer, &verb).0).state
        };
        assert_eq!(next(s), waiting.state, "no ticket is authorised");
        s.authorize(lead, &waiting.job);
        assert_eq!(next(s), waiting.state, "the ticket has placed no order");
        let order = s.redeemed(&waiting.job).0;
        assert_eq!(next(s), RunState::Ordered { order });
        let seen = scene.read(&waiting.start);
        assert_eq!(seen.row.state, RunState::Ordered { order });
        assert_eq!(pinned(&seen).plan, waiting.start.plan);
        // The machine is launched with the plan the run pinned.
        let s = &mut scene.s;
        s.pass();
        let launch = s.scope.known().launches.last().unwrap().clone();
        let told: TrainerSpec = decode(&launch.spec);
        assert_eq!(
            (Some(told.spec), told.plan.as_ref()),
            (seen.row.spec, Some(pinned(&seen)))
        );
        assert!(launch.args.starts_with(&waiting.start.plan.argv));
        assert_eq!(launch.outputs, [RESULT]);
        // The order ends, and the run's result is taken by it.
        let placed = s.seen(order).placements[0].1.clone();
        let (exited, weights) = (end(ends::EXITED, Some(0), 1_500), b"trained weights");
        s.scope
            .ended(placed.machine, placed.key, exited, &[(RESULT, weights)]);
        s.pass();
        let taken: RunOutcome = s.call(lead, verbs::TAKE, &RunRef { run });
        assert_eq!(taken.state, RunState::KeptUnproved);
        let seen = scene.read(&waiting.start);
        assert_eq!(seen.files, [pin_of(RESULT, weights)]);
        assert_eq!(seen.row.receipt.unwrap().launch.order, Some(order));
    }

    // A run that ends while it waits takes the order of its ticket with it, and from then on the ticket places none. A
    // second run at the same ticket has no part in that order: it neither runs by it nor ends it.
    let given_up = RunState::GivenUp {
        why: words::GIVEN_UP,
    };
    for (verb, left) in [
        (verbs::CANCEL, RunState::Cancelled),
        (verbs::GIVE_UP, given_up),
    ] {
        let first = scene.waiting(&format!("{verb} after the order"));
        scene.s.authorize(lead, &first.job);
        let order = scene.s.redeemed(&first.job).0;
        let (_, second, _) = scene.started(&first.job.ticket);
        let word = scene.s.no(lead, verbs::START, &second);
        assert_eq!(word, words::ORDER_REFUSED);
        assert_eq!(scene.ended(&second, verb.clone()), left);
        let stands = scene.s.seen(order).state.state;
        assert!(matches!(stands, OrderState::Open { .. }), "{stands:?}");
        assert_eq!(scene.ended(&first.start, verb.clone()), left);
        assert_eq!(scene.s.seen(order).state.state, OrderState::Cancelled);
        let waiting = scene.waiting(&format!("{verb} before the order"));
        scene.s.authorize(lead, &waiting.job);
        assert_eq!(scene.ended(&waiting.start, verb), left);
        assert_eq!(refused(scene.s.redeem(&waiting.job, |_| {})).word, INVALID);
    }

    // An order that may stand on another machine than the plan names is not the run's: it is only ended with it.
    let mut waiting = scene.waiting("anywhere");
    waiting.job.ticket.order.limits.machines.clear();
    scene.s.authorize(lead, &waiting.job);
    let order = scene.s.redeemed(&waiting.job).0;
    let word = scene.s.no(lead, verbs::START, &waiting.start);
    assert_eq!(word, words::ORDER_REFUSED);
    let left = scene.ended(&waiting.start, verbs::CANCEL);
    assert_eq!(left, RunState::Cancelled);
    assert_eq!(scene.s.seen(order).state.state, OrderState::Cancelled);
}
