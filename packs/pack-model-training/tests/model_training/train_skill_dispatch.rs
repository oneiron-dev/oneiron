#[path = "../../../pack-gpu-jobs/tests/laboratory/mod.rs"]
mod laboratory;
#[allow(dead_code, unused_imports)]
#[path = "../../../pack-gpu-jobs/tests/laboratory/seats.rs"]
mod seats;

use crate::base::{pin_of, weights as kept_base};
use crate::connector;
use crate::harness::{cut_of, done, home, notes, prepare, record, refused};
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::core_body::part_b::line::{self, LineArgs, LineSeen};
use core_gate::types::CallAnswer;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Loss, Value};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::store::{BlobHash, RowKey};
use core_pack_api::{ActInput, FileDecl, MoneyOut, PayerLine, Quote};
use core_vault::log::log_place;
use laboratory::{bytes, end};
use pack_gpu_jobs::forms::{JobTicket, OrderState};
use pack_gpu_jobs::{verbs as jobs, words as ends};
use pack_model_training::forms::{
    Base, ComputeAsk, Destination, FileKind, Layout, PinnedPlan, PinnedVersion, Prepared, ProbeCase,
    ProbePlan, RunOutcome, RunRef, RunSeen, RunState, RunsOn, SkillStart, StartInput, StartOutsideArgs,
    StartPlan, TrainerSpec, gpu,
};
use pack_model_training::{DECISION_PROGRAM, DECISION_SKILL, pure, verbs, words};
use pack_skills::forms::{FilePart, ForkArgs, GetArgs, Got, SaveArgs, Saved, SkillState};
use pack_skills::verbs as skills;
use proofs_host::{Unit, UnitClass, Vault, decode, openings::overlaid};
use seats::{INVALID, Job, Seats, place};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub(super) const SCRIPT: &str = "scripts/train.py";
const ROWS: &str = "rows.jsonl";
const SETTINGS: &str = "settings.json";
const RESULT: &str = "model.safetensors";
const TEXT: &str = "---
name: judge-first
description: Says when a decision is worth training.
---
Train only what you can judge on rows you held out.
";
const PRICE: Name = Name::new("trainshop.price");
const CREDIT: Name = Name::new("trainshop.credit");

#[test]
fn train_skill_dispatch() {
    a_service_is_sent_what_the_reopened_run_pinned();
    a_run_follows_its_leads_ticket();
}

fn send_skill(v: &mut Vault, start: &SkillStart) -> Result<(), Vec<Refusal>> {
    let mut refused = match v.owner_answer(verbs::START_OUTSIDE, start, home()) {
        CallAnswer::Refused { refusal, .. } => vec![refusal],
        CallAnswer::Held { .. } | CallAnswer::Done { .. } => Vec::new(),
    };
    let mut answered = BTreeSet::new();
    while let Some(ask) = v.open_asks().first() {
        assert!(answered.insert(ask.ask), "dispatch repeated the same approval");
        refused.extend(v.confirm_every_open_ask().1);
    }
    if refused.is_empty() { Ok(()) } else { Err(refused) }
}

fn script(program: &str) -> FilePart {
    FilePart { path: SCRIPT.into(), bytes: program.into() }
}

fn shipped() -> SaveArgs {
    SaveArgs { file: DECISION_SKILL.into(), files: vec![script(DECISION_PROGRAM)], ..SaveArgs::default() }
}

pub(super) fn plan(destination: Destination) -> StartPlan {
    let command = "python3 -I -B scripts/train.py rows.jsonl settings.json model.safetensors";
    let probe = ProbeCase { id: "probe-1".into(), input: BlobHash::of(b"{\"x\":0.8}") };
    StartPlan {
        argv: command.split(' ').map(String::from).collect(),
        settings: b"{\"rate\": 0.5}\n".to_vec(),
        base: Base::Scratch,
        layout: Layout { nodes: 1, processes: 1, rows: ROWS.into(), settings: SETTINGS.into(), base: None },
        resources: gpu::Request { threads: 1, memory_mib: 512, disk_mib: 64, ..gpu::Request::default() },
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
    PinnedVersion { version: saved.skill, hash: saved.hash.clone() }
}

fn pinned(run: &RunSeen) -> &PinnedPlan {
    let receipt = run.row.receipt.as_ref().unwrap();
    receipt.launch.plan.as_ref().unwrap()
}

fn a_service_is_sent_what_the_reopened_run_pinned() {
    let (mut declaration, service) = connector::connector(connector::Reply::Normal);
    let price = KeyDecl::new(PRICE, Value::Int(5), Value::Int(0), CompareRule::SmallerIsStricter);
    declaration.keys = vec![price];
    let train = &mut declaration.verbs[0];
    train.losses = vec![Loss::MoneyLeaving];
    let quote = Quote::Setting { key: PRICE, unit: CREDIT };
    train.money = Some(MoneyOut { quote, payer: PayerLine::OfPlace });
    let send = train.name.clone();
    let asks = Arc::<Mutex<Vec<ComputeAsk>>>::default();
    let drops = Arc::<AtomicBool>::default();
    let (log, offline) = (asks.clone(), drops.clone());
    let accepted = service.trains.clone();
    let shop = overlaid(&declaration, service, move |_, name, _, _, input, _| {
        if name != &send {
            return None;
        }
        log.lock().unwrap().push(decode(&decode::<ActInput>(input).args));
        offline
            .load(Ordering::SeqCst)
            .then(|| Err(Refusal::new(Name::new("trainshop.unreadable"), "the line dropped")))
    });
    let training = pack_model_training::declaration();
    let build = crate::harness::with_jobs()
        .with_pack(pack_skills::declaration(), pack_skills::body())
        .with_pack(training.clone(), pack_model_training::body())
        .with_pack(declaration, shop);
    let mut v = crate::harness::installed(build);
    crate::harness::confirm_rights(&mut v);
    let owner = v.owner_person();
    let credit = Unit::new(UnitClass::Credit, CREDIT);
    let line = v.open_line_with_cap(owner, credit, home(), 100);
    let read = |v: &mut Vault, run| v.owner::<_, RunSeen>(verbs::READ, &RunRef { run }, home());

    for (path, text) in [("SKILL.md", DECISION_SKILL), (SCRIPT, DECISION_PROGRAM)] {
        let file = FileDecl::of(&format!("skills/train-decision/{path}"), text.as_bytes());
        assert!(training.files.contains(&file), "{path}");
    }
    let shipped: Saved = v.owner(skills::SAVE, &shipped(), home());
    let at_rate = |rate: &str| DECISION_PROGRAM.replace("DEFAULT_RATE = 0.25", rate);
    let fork = |version: &str, program: &str| ForkArgs {
        parent: shipped.skill,
        name: "my-decision".into(),
        version: version.into(),
        file: None,
        files: Some(vec![script(program)]),
        also: None,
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
        plan: plan(Destination::Outside { filler: filler.clone() }),
    };
    drops.store(true, Ordering::SeqCst);
    send_skill(&mut v, &start).unwrap_err();
    assert_eq!(accepted.lock().unwrap().len(), 0);
    let bound = read(&mut v, cut.run);
    let (key, workload) = (cut.run, None);
    assert_eq!(bound.row.state, RunState::Dispatching { key, workload });
    // Then the fork's name moves on to another program, and it is that one the next start names.
    let next = at_rate("DEFAULT_RATE = 0.125");
    let newer: Saved = v.owner(skills::FORK, &fork("3.0.0", &next), home());
    drops.store(false, Ordering::SeqCst);
    let again = SkillStart { skill: newer.skill, ..start.clone() };
    send_skill(&mut v, &again).unwrap();
    v.reopen();
    let run = read(&mut v, cut.run);
    assert_eq!(accepted.lock().unwrap().len(), 1);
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
    let whole = GetArgs { skill: mine.skill, text: true };
    let got: Got = v.owner(skills::GET, &whole, home());
    assert_eq!(got.seen.state, SkillState::Replaced);
    either_form_is_read(&start);

    // A replaced version starts no other run, and a text alone starts none: it holds no program.
    let other = prepare(&mut v, rows);
    let saved = SaveArgs { file: TEXT.into(), ..SaveArgs::default() };
    let text: Saved = v.owner(skills::SAVE, &saved, home());
    let mut start = SkillStart { run: other.run, ..start };
    for skill in [mine.skill, text.skill] {
        start.skill = skill;
        let no = send_skill(&mut v, &start).unwrap_err();
        assert!(no.iter().any(|no| no.word == words::SKILL_UNFIT), "{no:?}");
    }
    assert_eq!(asks.lock().unwrap().len(), sent.len());
    assert_eq!(accepted.lock().unwrap().len(), 1);
    // With a program pinned by a version of its own the text starts one: here from a kept base.
    let base = kept_base(&mut v);
    start.program = Some(shipped.skill);
    start.plan.base = Base::Content(base.clone());
    start.plan.layout.base = Some("base".into());
    start.plan.argv.push("base/model.safetensors".into());
    send_skill(&mut v, &start).unwrap();
    v.reopen();
    let run = read(&mut v, other.run);
    assert_eq!(pinned(&run).skill, named(&text));
    assert_eq!((&pinned(&run).plan, run.row.base.as_ref()), (&start.plan, Some(&base)));
    let ask = asks.lock().unwrap().last().unwrap().clone();
    assert_eq!(accepted.lock().unwrap().len(), 2);
    sent_as_pinned(&ask, &run, &shipped, DECISION_PROGRAM);
}

#[track_caller]
fn sent_as_pinned(ask: &ComputeAsk, run: &RunSeen, saved: &Saved, program: &str) {
    let (row, pinned) = (&run.row, pinned(run));
    let sent = ask.selected.as_ref().unwrap();
    assert_eq!(&sent.plan, pinned);
    assert_eq!((ask.key, Some(ask.spec)), (run.run, row.spec));
    assert_eq!(ask.spec, pure::spec_of_plan(&row.training.hash, pinned));
    assert_eq!(ask.training, row.training);
    assert_eq!((&ask.recipe, &row.recipe), (&pinned.skill.hash, &ask.recipe));
    assert_eq!((Some(&ask.probes), &ask.probes), (row.probes.as_ref(), &pinned.plan.evaluation));
    assert_eq!((&row.writes, &ask.base), (&pinned.plan.writes, &pinned.plan.base.pin()));
    assert_eq!(pinned.program, named(saved));
    assert_eq!(pinned.entry, pin_of(SCRIPT, program.as_bytes()));
    assert_eq!(sent.files, [script(program)]);
    assert_eq!(pack_skills::content_hash(&sent.text, &sent.files), saved.hash);
}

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
    assert_eq!(decode::<StartInput<StartOutsideArgs>>(&bytes(&named)), by_name);
    let mut neither = object;
    neither["skill"] = serde_json::to_value(start.skill).unwrap();
    assert!(told(neither).is_err());
}

struct Scene {
    s: Seats,
    skill: Saved,
    rows: Vec<RowKey>,
}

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
        let added = [pack_skills::declaration(), pack_model_training::declaration()];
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

    fn started(&mut self, ticket: &JobTicket) -> (Prepared, SkillStart, RunState) {
        let Scene { s, skill, rows } = self;
        let prepare = cut_of(rows.clone(), 300);
        let cut: Prepared = s.call(s.lead, verbs::PREPARE, &prepare);
        let destination = Destination::Ticket { ticket: ticket.ticket, request: ticket.target.request };
        let start = SkillStart {
            run: cut.run,
            skill: skill.skill,
            program: None,
            plan: StartPlan { placement: vec![s.v.this_machine().id.to_hex()], ..plan(destination) },
        };
        let RunOutcome { state, .. } = s.call(s.lead, verbs::START, &start);
        (cut, start, state)
    }

    fn waiting(&mut self, tag: &str) -> Waiting {
        let mut job = self.s.job(tag);
        let (cut, start, state) = self.started(&job.ticket);
        let RunState::Ticketed { workload, .. } = state else {
            panic!("the run waits for its ticket: {state:?}")
        };
        let ticket = &mut job.ticket;
        let (lead, request) = (self.s.lead.person.0, ticket.target.request);
        let asked = RunState::Ticketed { workload, lead, request };
        assert_eq!(state, asked);
        ticket.entry = SCRIPT.into();
        let settings = BlobHash::of(&start.plan.settings).0;
        ticket.inputs = vec![(ROWS.into(), cut.training.hash.0), (SETTINGS.into(), settings)];
        ticket.model = "scratch".into();
        ticket.revision = self.skill.hash.clone();
        ticket.rule = start.plan.evaluation.harness.clone();
        ticket.verdict_file = RESULT.into();
        ticket.deliverable = RESULT.into();
        ticket.order.workload = workload;
        ticket.order.limits.machines = vec![self.s.v.this_machine().id];
        Waiting { start, job, state }
    }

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

fn kept_row(s: &mut Seats, n: usize) -> RowKey {
    let record = PutRecordInput {
        source: Source::UserStated,
        origin: format!("row {n}").into_bytes(),
        ..record(&format!("a row of the lead's {n}"))
    };
    decode(&done(s.v.call_at(Some(s.lead), PUT_RECORD, &record, place()), &PUT_RECORD).0)
}

fn a_run_follows_its_leads_ticket() {
    let mut scene = Scene::open();
    let lead = scene.s.lead;
    for (tag, verb) in [("resumed", verbs::START), ("taken", verbs::TAKE)] {
        let waiting = scene.waiting(tag);
        let run = waiting.start.run;
        let s = &mut scene.s;
        let next = |s: &mut Seats| {
            let answer: RunOutcome = if verb == verbs::START {
                s.call(lead, verbs::START, &waiting.start)
            } else {
                s.call(lead, verbs::TAKE, &RunRef { run })
            };
            answer.state
        };
        assert_eq!(next(s), waiting.state, "no ticket is authorised");
        s.authorize(lead, &waiting.job);
        assert_eq!(next(s), waiting.state, "the ticket has placed no order");
        let order = s.redeemed(&waiting.job).0;
        assert_eq!(next(s), RunState::Ordered { order });
        let seen = scene.read(&waiting.start);
        assert_eq!(seen.row.state, RunState::Ordered { order });
        assert_eq!(pinned(&seen).plan, waiting.start.plan);
        let s = &mut scene.s;
        s.pass();
        let launch = s.scope.known().launches.last().unwrap().clone();
        let told: TrainerSpec = decode(&launch.spec);
        assert_eq!((Some(told.spec), told.plan.as_ref()), (seen.row.spec, Some(pinned(&seen))));
        assert!(launch.args.starts_with(&waiting.start.plan.argv));
        assert_eq!(launch.outputs, [RESULT]);
        let placed = s.seen(order).placements[0].1.clone();
        let (exited, weights) = (end(ends::EXITED, Some(0), 1_500), b"trained weights");
        s.scope.ended(placed.machine, placed.key, exited, &[(RESULT, weights)]);
        s.pass();
        let taken: RunOutcome = s.call(lead, verbs::TAKE, &RunRef { run });
        assert_eq!(taken.state, RunState::KeptUnproved);
        let seen = scene.read(&waiting.start);
        assert_eq!(seen.files, [pin_of(RESULT, weights)]);
        assert_eq!(seen.row.receipt.unwrap().launch.order, Some(order));
    }

    // A run that ends while it waits takes the order of its ticket with it, and from then on the ticket places none. A
    // second run at the same ticket has no part in that order: it neither runs by it nor ends it.
    let given_up = RunState::GivenUp { why: words::GIVEN_UP };
    for (verb, left) in [(verbs::CANCEL, RunState::Cancelled), (verbs::GIVE_UP, given_up)] {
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
