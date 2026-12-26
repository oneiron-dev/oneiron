//! Library jobs from the asking to the one return, over the real Gate and the packs as they are:
//! the library holds, an operator approves, and the GPU queue's own bound order runs on a scope
//! kept in memory. No device, network or model. The figures here are the test Owner's Settings; no
//! pack and no host compiles one.

use core_gate::core_body::part_a::{scope, setting};
use core_gate::core_body::part_b::grant;
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, pack_holder, powers};
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::{BlobHash, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use core_people::Presented;
use core_people::proof::PURPOSE_CALLER_PROOF;
use core_secret::{KeyHandle, Keystore};
use host_node::library_job::{self, Error, Preset, filing, freeze, pinned_args, prepare};
use pack_gpu_jobs::{self as gpu, forms::*, jobs, keys, kinds, ports, scope_bounds, verbs, words};
use pack_model_library as library;
use pack_model_library::forms::{Build, Entry, Hub, List, PlanRevision, Put, PutResult, Read};
use pack_model_library::job::{
    self, Approve, Counted, End as Back, Evidence, JobSeen, Jobs, Limit, Machines, Moved, Policy,
    Query, Return, Stage,
};
use pack_notes as notes;
use pack_tasks::{self as tasks, forms as task};
use proofs_host::{LetIn, Vault, decode, done, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const HOUR: u64 = 3_600_000;
const GPU: job::Preset = job::Preset::Gpu { gpus: 1 };
const SCOPE: Name = Name::new("testscope");
const DEVICE: &str = "gpu-0";
/// The words of the research. They stand where they are kept, and never in a library job.
const GOAL: &str = "Find out whether the smaller build forgets the harbour names";
const VERDICT: &str = "worse by two points on the harbour names";

fn id(text: &str) -> Id {
    Id::of(Purpose::new("test.library_jobs"), &[text.as_bytes()])
}

fn place() -> Place {
    Place {
        relationship: Axis::One(id("work relationship")),
        ..Place::whole_world(id("work"))
    }
}

fn other_place() -> Place {
    Place::whole_world(id("other work"))
}

fn bytes<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

fn frame(args: Vec<u8>) -> ActInput {
    ActInput {
        args,
        ..ActInput::default()
    }
}

fn evidence() -> Vec<Evidence> {
    let piece = |role: &str| Evidence {
        role: role.into(),
        digest: file_hash(role.as_bytes()),
    };
    vec![piece("held-out"), piece("baseline")]
}

fn entry(name: &str) -> Entry {
    let build = |repo: String| Build {
        repo,
        revision: "rev-1".into(),
        format: "gguf".into(),
        size_bytes: Some(20),
    };
    Entry {
        choice_id: Some(name.into()),
        hub: Hub::Public,
        original: build(format!("example/{name}")),
        smaller: Some(build(format!("example/{name}-small"))),
        alternative: None,
        classification: "chat".into(),
        evidence: "public model card".into(),
        rationale: "compare size".into(),
        held_description: None,
        owner_take: None,
        protected: false,
        proposed: true,
        proposal_rank: Some(1),
        destination: Some(format!("models/{name}")),
    }
}

// ---- One machine's scope, in memory ----

struct Run {
    launch: ScopeLaunch,
    ended: Option<(End, Vec<(String, Vec<u8>)>)>,
}

#[derive(Default)]
struct Runs {
    machine: Option<Id>,
    runs: BTreeMap<Id, Run>,
}

/// It offers one GPU, and a launched key runs until the test ends it.
#[derive(Clone, Default)]
struct Scope(Arc<Mutex<Runs>>);

impl Scope {
    fn declaration() -> Declaration {
        let effect = Name::new("testscope.run");
        let entry = |op: &str| Name::parse(&format!("testscope.{op}")).unwrap();
        let read = |op, input, output, port| {
            VerbDecl::read(entry(op), input, output).filling(ports::SCOPE, port)
        };
        let write = |op, input, port| {
            let fx = [effect.clone()];
            let out = names::SCOPE_STATE;
            VerbDecl::write(entry(op), input, out, REVERSIBLE_WORK, Undo::Unstated, &fx)
                .filling(ports::SCOPE, port)
        };
        let mut d = Declaration::new(SCOPE, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: effect.clone(),
            guarded: false,
        }];
        d.ports_filled = vec![ports::SCOPE];
        let (key, state) = (names::SCOPE_KEY, names::SCOPE_STATE);
        let (ask, output) = (names::SCOPE_OUTPUT_ASK, names::SCOPE_OUTPUT_BYTES);
        d.verbs = vec![
            read(
                "describe",
                names::NOTHING,
                names::SCOPE_FACTS,
                ports::SCOPE_DESCRIBE,
            ),
            read("look_up", key.clone(), state, ports::SCOPE_LOOK_UP),
            read("output", ask, output, ports::SCOPE_OUTPUT),
            write("launch", names::SCOPE_LAUNCH, ports::SCOPE_LAUNCH),
            write("stop", key.clone(), ports::SCOPE_STOP),
            write("signal", names::SCOPE_SIGNAL, ports::SCOPE_SIGNAL),
            write("forget", key, ports::SCOPE_FORGET),
        ];
        d.grant_asked.powers = d.verbs.iter().map(|verb| verb.name.clone()).collect();
        d
    }

    fn end(&self, key: Id, occupied_ms: u64, outputs: &[(&str, String)]) -> End {
        let end = End {
            cause: words::EXITED,
            occupied_ms,
            exit: Some(0),
            checkpoint: None,
        };
        let owned = |(name, text): &(&str, String)| (name.to_string(), text.clone().into_bytes());
        let outputs = outputs.iter().map(owned).collect();
        let mut state = self.0.lock().unwrap();
        state.runs.get_mut(&key).unwrap().ended = Some((end.clone(), outputs));
        end
    }

    fn launched(&self) -> Vec<ScopeLaunch> {
        let state = self.0.lock().unwrap();
        state.runs.values().map(|run| run.launch.clone()).collect()
    }
}

impl Runs {
    fn facts(&self) -> ScopeFacts {
        let holder = self.runs.iter().find(|(_, run)| run.ended.is_none());
        let bounds = REQUIRE_DEFAULT.iter().chain(scope_bounds::MINIMUM_CONTRACT);
        let ended = self.runs.iter().filter(|(_, run)| run.ended.is_some());
        let running = self.runs.iter().filter(|(_, run)| run.ended.is_none());
        ScopeFacts {
            machine: self.machine.unwrap(),
            scopes: vec![Name::new("test.local")],
            bounds: bounds.cloned().collect(),
            tools: vec![],
            warm: vec![],
            devices: vec![DeviceFacts {
                id: DEVICE.into(),
                kind: Name::new("gpu"),
                memory_mib: 16_384,
                features: vec![],
                held_by: holder
                    .filter(|(_, run)| !run.launch.devices.is_empty())
                    .map(|(key, _)| *key),
                busy_until: None,
            }],
            threads_total: 8,
            threads_free: 8,
            memory_total_mib: 16_384,
            memory_free_mib: 16_384,
            disk_free_mib: 65_536,
            running: running
                .map(|(key, run)| RunningHere {
                    key: *key,
                    cutoff_at: run.launch.cutoff_at,
                })
                .collect(),
            ended: ended.map(|(key, _)| *key).collect(),
            ready: true,
            drained_since: None,
        }
    }

    fn state(&self, key: Id) -> ScopeState {
        match self.runs.get(&key) {
            None => ScopeState::NotKnown,
            Some(Run {
                ended: Some((end, outputs)),
                ..
            }) => ScopeState::Ended {
                end: end.clone(),
                outputs: outputs.iter().map(output_of).collect(),
            },
            Some(run) => ScopeState::Running {
                cutoff_at: run.launch.cutoff_at,
            },
        }
    }
}

fn output_of((name, data): &(String, Vec<u8>)) -> ScopeOutput {
    ScopeOutput {
        name: name.clone(),
        hash: BlobHash(file_hash(data)),
        bytes: data.len() as u64,
    }
}

impl CompiledBody for Scope {
    fn pin(&self) -> Pin {
        Self::declaration().pin()
    }

    fn call(
        &self,
        name: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = postcard::from_bytes::<ActInput>(input).unwrap().args;
        let key = |args: &[u8]| postcard::from_bytes::<ScopeKey>(args).unwrap().key;
        let mut state = self.0.lock().unwrap();
        let output = match name.as_str() {
            "testscope.describe" => bytes(&state.facts()),
            "testscope.launch" => {
                let launch: ScopeLaunch = postcard::from_bytes(&args).unwrap();
                let key = launch.key;
                let run = Run {
                    launch,
                    ended: None,
                };
                state.runs.entry(key).or_insert(run);
                bytes(&state.state(key))
            }
            "testscope.output" => {
                let ask: ScopeOutputAsk = postcard::from_bytes(&args).unwrap();
                let outputs = &state.runs[&ask.key].ended.as_ref().unwrap().1;
                let (_, data) = outputs.iter().find(|(name, _)| *name == ask.name).unwrap();
                data[ask.from as usize..(ask.from + ask.len) as usize].to_vec()
            }
            "testscope.look_up" => bytes(&state.state(key(&args))),
            "testscope.forget" => {
                state.runs.remove(&key(&args));
                bytes(&ScopeState::NotKnown)
            }
            other => panic!("no order here is stopped or signalled: {other}"),
        };
        Ok(Answer {
            output,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![])
    }
}

// ---- The house ----

struct House {
    v: Vault,
    scope: Scope,
    lead: LetIn,
    carrier: LetIn,
    grant: Id,
    room: Id,
    machine: Id,
    plan: PlanRevision,
    calls: u64,
}

impl House {
    fn new() -> House {
        let scope = Scope::default();
        let mut v = Vault::open(
            proofs_host::Build::default()
                .with_pack(tasks::declaration(), tasks::body())
                .with_pack(notes::declaration(), notes::body())
                .with_pack(gpu::declaration(), gpu::body())
                .with_pack(library::declaration(), library::body())
                .with_pack(Scope::declaration(), scope.clone()),
        );
        for pack in [
            tasks::declaration(),
            notes::declaration(),
            gpu::declaration(),
            library::declaration(),
            Scope::declaration(),
        ] {
            v.install(&pack);
        }
        v.never_ask_for_reversible_work();
        let this_machine = v.this_machine();
        let machine = this_machine.id;
        scope.0.lock().unwrap().machine = Some(machine);
        for (key, value) in [
            (
                keys::SCOPE_FILLED_BY,
                Value::Text(SCOPE.as_str().to_string()),
            ),
            (keys::MACHINE_EXECUTION, Value::Name(Name::new("on"))),
        ] {
            let at = SettingPlace::Machine(machine);
            let set = v.set_signed_at(None, key, at, value);
            v.done_or_confirmed(set, &setting::SET);
        }

        let lead = v.let_in("Lead", None);
        let carrier = v.let_in("Carrier", None);
        let task_reads = [powers::READ, tasks::verbs::GET, tasks::verbs::BRIEF];
        let of_the_lead = [
            tasks::verbs::DISPATCH,
            notes::verbs::CREATE,
            notes::verbs::EDIT,
            verbs::WORKLOAD_PIN,
            verbs::ORDER_AUTHORIZE,
            verbs::ORDER_READ,
            verbs::ORDER_BOUND,
            verbs::ORDER_CANCEL,
            verbs::RESULT_READ,
            library::READ,
            library::JOB_REQUEST,
            library::JOB_RETURN,
            library::JOB_READ,
        ];
        let of_the_carrier = [verbs::ORDER_BY_KEY, verbs::ORDER_PLACE_BOUND];
        let of_the_machine = [verbs::RESULT_OBSERVE, verbs::RESULT_FINISH];
        let both = |own: &[Name]| [&task_reads[..], own].concat();
        for (holder, powers) in [
            (pack_holder(&gpu::PACK), both(&[])),
            (this_machine, of_the_machine.to_vec()),
            (Holder::person(lead.person), both(&of_the_lead)),
            (Holder::person(carrier.person), both(&of_the_carrier)),
        ] {
            v.give(holder, None, &powers, Reach::At(place()));
        }
        let shown: grant::Shown = v.owner(grant::SHOW, &(), core_vault::log::log_place());
        let mut grants = shown.grants.into_iter().map(|(grant, _)| grant);
        let grant = grants.find(|g| g.powers.contains(&verbs::ORDER_AUTHORIZE));

        let mut owner_moves = |verb: Name, args: Vec<u8>| {
            let at = ActInput {
                place: Some(place()),
                ..frame(args)
            };
            done(v.owner_frame(verb.clone(), at, place()), &verb).0
        };
        let room: Id = decode(&owner_moves(scope::MAKE_ROOM, bytes(&scope::Nothing)));
        let add = scope::RoomAdd {
            room,
            who: lead.person.0,
            history: scope::History::Full,
            role: None,
        };
        owner_moves(scope::ADD_TO_ROOM, bytes(&add));

        let first = Put {
            expected: None,
            source: "catalogue".into(),
            floor_bytes: 3,
            entries: vec![entry("chat")],
        };
        let _: PutResult = v.owner(library::PUT, &first, place());
        let list: List = v.owner(library::READ, &Read::default(), place());
        House {
            v,
            scope,
            lead,
            carrier,
            grant: grant.unwrap().id.0,
            room,
            machine,
            plan: list.plan.unwrap(),
            calls: 0,
        }
    }

    /// The Owner's own figures: 6 GPU-hours a day, one active, 4 hours a job, 10 facts a day and
    /// this one machine.
    fn with_limits() -> House {
        let mut house = House::new();
        let machine = Value::List(vec![Value::Text(house.machine.to_hex())]);
        for (key, value) in [
            (library::GPU_MS_PER_DAY, hours(6)),
            (library::ACTIVE_JOBS, Value::Int(1)),
            (library::RUN_MS_PER_JOB, hours(4)),
            (library::FACTS_PER_DAY, Value::Int(10)),
            (library::GPU_MACHINES, machine),
        ] {
            house.set(key, value);
        }
        house
    }

    fn set(&mut self, key: Name, value: Value) {
        let set = self.v.set(None, key, value);
        self.v.done_or_confirmed(set, &setting::SET);
    }

    fn lead<T: Serialize, O: DeserializeOwned>(&mut self, verb: Name, args: &T) -> O {
        self.v.done_by(Some(self.lead.key), verb, args, place())
    }

    fn lead_asks<T: Serialize>(&mut self, verb: Name, args: &T) -> CallAnswer {
        self.v.call_as(&self.lead.key, verb, args, place())
    }

    fn assignment(&mut self, task: Id) -> DispatchSeen {
        let query = DispatchQuery {
            task,
            dispatch_view: true,
        };
        let answer = self.lead_asks(tasks::verbs::GET, &query);
        let reply = done(answer, &tasks::verbs::GET).0;
        let (prefix, len) = reply.split_last_chunk::<4>().unwrap();
        let tail = &prefix[prefix.len() - u32::from_le_bytes(*len) as usize..];
        decode::<Option<DispatchSeen>>(tail).unwrap()
    }

    fn revision(&mut self, path: &ReturnPath) -> Result<Id, Error> {
        library_job::request_revision(&self.v.host().gate().store_snapshot(), path)
    }

    /// Everything the lead makes before asking the library: the dispatched goal, the pinned
    /// workload and the request note. All of it is ordinary work of the packs that own it.
    fn preset(&mut self, name: &str, takes: job::Preset, run_ms: u64) -> Preset {
        let mut create = task::CreateArgs::line("Judge a library choice");
        create.brief.objective = format!("{GOAL} ({name})");
        let task::Created { task, .. } = self.v.owner(tasks::verbs::CREATE, &create, place());
        let to = self.carrier.person.0;
        let gives = vec![task::AssignArgs { task, to }];
        let dispatch = task::DispatchArgs { gives };
        let _: task::Dispatched = self.lead(tasks::verbs::DISPATCH, &dispatch);
        let assignment = self.assignment(task);

        let ticket = id(name);
        let text = format!("ticket:{}", ticket.to_hex());
        let note = notes::forms::CreateArgs {
            kind: "observation".into(),
            title: format!("request job: {text}"),
            text,
            tags: vec!["request".into(), "request-job".into()],
            about: vec![],
            overrides: Default::default(),
            source: Source::UserStated,
            written_from: vec![],
            origin: None,
        };
        let made: notes::forms::Created = self.lead(notes::verbs::CREATE, &note);
        let target = ReturnPath {
            place: place(),
            lead: self.lead.person.0,
            carrier: to,
            room: self.room,
            request: made.note,
            task,
            dispatch: assignment.given,
            attempt: assignment.attempt,
            grant: self.grant,
        };
        let revision = self.revision(&target).unwrap();

        let rule = file_hash(b"higher is better, two seeds");
        let small = self.plan.entries[0].smaller.clone().unwrap();
        let claim = |gpus| DeviceClaim {
            kind: Name::new("gpu"),
            count: gpus,
            memory_mib: 512,
            features: vec![],
            sharing: Sharing::Exclusive,
        };
        let pin = WorkloadPin {
            spec: b"judge the smaller build".to_vec(),
            scope_form: Name::new("test.local"),
            args: pinned_args("judge", &small, &rule, &evidence(), takes),
            request: Request {
                threads: 1,
                memory_mib: 512,
                disk_mib: 128,
                devices: match takes {
                    job::Preset::Gpu { gpus } => vec![claim(gpus)],
                    job::Preset::Facts { .. } => vec![],
                },
                ..Request::default()
            },
            network: NETWORK_NONE,
            require: REQUIRE_DEFAULT.to_vec(),
            outputs: vec!["verdict.txt".into(), "report.md".into()],
            retry_safe: false,
            resumable: false,
        };
        let WorkloadRef { workload } = self.lead(verbs::WORKLOAD_PIN, &pin);
        Preset {
            ticket,
            takes,
            plan: self.plan.clone(),
            choice: "chat".into(),
            rule,
            evidence: evidence(),
            workload,
            pin,
            revision,
            machine: self.machine,
            run_ms,
            target,
            assignment,
        }
    }

    fn request(&mut self, preset: &Preset) -> Moved {
        let ask = freeze(preset).unwrap();
        let held: Moved = self.lead(library::JOB_REQUEST, &ask);
        assert_eq!(held.stage, Stage::Held);
        held
    }

    fn approve(&mut self, preset: &Preset) -> CallAnswer {
        let yes = Approve {
            ticket: preset.ticket,
            snapshot: self.job(preset.ticket).snapshot,
        };
        self.v.owner_answer(library::JOB_APPROVE, &yes, place())
    }

    fn approved(&mut self, preset: &Preset) -> JobSeen {
        done(self.approve(preset), &library::JOB_APPROVE);
        let seen = self.job(preset.ticket);
        assert!(matches!(seen.job.stage, Stage::Approved(_)));
        seen
    }

    fn jobs(&mut self) -> Jobs {
        self.lead(library::JOB_READ, &Query::default())
    }

    fn job(&mut self, ticket: Id) -> JobSeen {
        let query = Query {
            ticket: Some(ticket),
        };
        let read: Jobs = self.lead(library::JOB_READ, &query);
        let [job] = read.jobs.try_into().unwrap();
        job
    }

    fn start_by(&self) -> Moment {
        Moment(self.v.now() + HOUR)
    }

    /// The lead authorises the prepared ticket at the queue, and the carrier redeems it there.
    fn order(&mut self, ticket: &JobTicket) -> Id {
        let named: Id = self.lead(verbs::ORDER_AUTHORIZE, ticket);
        assert_eq!(named, ticket.ticket);
        let redemption = Redemption {
            ticket: ticket.ticket,
            request: ticket.target.request,
            expected: Some(ticket.clone()),
        };
        let carrier = Some(self.carrier.key);
        let verb = verbs::ORDER_PLACE_BOUND;
        let first: OrderOutcome = self.v.done_by(carrier, verb.clone(), &redemption, place());
        let again: OrderOutcome = self.v.done_by(carrier, verb, &redemption, place());
        assert_eq!(first.order, again.order);
        first.order
    }

    fn queue_rows(&mut self) -> Vec<Name> {
        let view = self.v.host().gate().store_snapshot();
        let tables = [kinds::ORDER, kinds::TICKET, kinds::BINDING];
        let stands = |table: &Name| !view.scan(table, &[]).is_empty();
        tables.into_iter().filter(stands).collect()
    }

    /// A call this machine signs with its own key, as the queue's measured end comes in.
    fn as_machine<T: Serialize, O: DeserializeOwned>(&mut self, verb: Name, args: &T) -> O {
        self.calls += 1;
        let call = CallId::of(&[b"the machine's own call", &self.calls.to_le_bytes()]);
        let public = self.v.host().gate().peer_signer().unwrap().public();
        let kept = Keystore::read(&self.v.machine.keys()).unwrap();
        let signer = kept.signer_for(&KeyHandle(public.id()), PURPOSE_CALLER_PROOF);
        let challenge = self.v.host().challenge(call);
        let signature = signer.unwrap().sign(&challenge.message());
        let answer = self.v.host().call(CallReq {
            call,
            verb: verb.clone(),
            input: frame(bytes(args)).encode(),
            presented: Presented::Key {
                key: public,
                signature,
            },
            for_whom: None,
            place: place(),
        });
        decode(&done(answer, &verb).0)
    }

    fn pass(&mut self, of: Name) -> PassReport {
        self.v.owner(of, &(), place())
    }

    /// The queue's own loops run the order to its end, and the machine publishes what it measured.
    fn run(&mut self, order: Id, ticket: &JobTicket, occupied_ms: u64) -> ResultRecord {
        self.pass(jobs::LOOP_SERVE);
        let placed = self.pass(jobs::LOOP_PLACE).placed;
        assert_eq!(placed, [(order, 1, self.machine)]);
        assert_eq!(self.pass(jobs::LOOP_SERVE).launched, [(order, 1)]);
        let seen: OrderSeen = self.lead(verbs::ORDER_READ, &OrderRef { order });
        let (placement, attempt) = (&seen.placements[0].1, &seen.attempts[0].1);
        self.v.machine.later(occupied_ms);
        let outputs = [
            ("verdict.txt", format!("{VERDICT}\n")),
            ("report.md", format!("# {GOAL}\n{VERDICT}\n")),
        ];
        let end = self.scope.end(placement.key, occupied_ms, &outputs);
        self.pass(jobs::LOOP_SERVE);
        self.pass(jobs::LOOP_PLACE);
        let measured = EndEvidence {
            attempt: AttemptRef { order, n: 1 },
            key: placement.key,
            machine: placement.machine,
            devices: placement.devices.clone(),
            start: attempt.started_at,
            empty: Moment(attempt.started_at.0 + occupied_ms),
            end,
            evidence: id("the machine's meter"),
            evaluated_model: ticket.model.clone(),
            worker_model: None,
            outputs: outputs
                .iter()
                .map(|(name, text)| output_of(&(name.to_string(), text.clone().into_bytes())))
                .collect(),
            charge: None,
        };
        let cost: Cost = self.as_machine(verbs::RESULT_OBSERVE, &measured);
        assert_eq!(cost.seconds, occupied_ms.div_ceil(1_000));
        let finish = Finish {
            order,
            last: Some(1),
            verdict: VERDICT.into(),
        };
        self.as_machine(verbs::RESULT_FINISH, &finish)
    }
}

fn hours(hours: u64) -> Value {
    Value::Int((hours * HOUR) as i64)
}

fn over(answer: CallAnswer, key: &Name) {
    let refusal = refused(answer);
    assert_eq!(refusal.word, library::JOB_OVER_LIMIT, "{refusal}");
    assert!(refusal.why.contains(key.as_str()), "{refusal}");
}

// ---- library_preset_scoped ----

#[test]
fn library_preset_scoped() {
    a_limit_nobody_set_is_no_limit();
    a_request_holds_and_the_owner_s_limits_count_it();
    a_facts_job_has_its_own_limit_and_claims_no_gpu();
    an_approved_job_runs_only_as_it_was_approved();
}

fn a_limit_nobody_set_is_no_limit() {
    let mut house = House::new();
    let unset = Policy {
        gpu_ms_per_day: Limit::NotSet,
        active: Limit::NotSet,
        run_ms_per_job: Limit::NotSet,
        facts_per_day: Limit::NotSet,
        gpu_machines: Machines::NotSet,
    };
    // Ninety hours of eight GPUs, twice, and a thousand facts: nobody set a limit, and none is
    // made up.
    for (name, takes) in [
        ("first", job::Preset::Gpu { gpus: 8 }),
        ("second", job::Preset::Gpu { gpus: 8 }),
        ("third", job::Preset::Facts { facts: 1_000 }),
    ] {
        let preset = house.preset(name, takes, 90 * HOUR);
        house.request(&preset);
        house.approved(&preset);
    }
    let read = house.jobs();
    assert_eq!(read.policy, unset);
    assert_eq!((read.counted.active, read.counted.held), (3, 0));
    assert_eq!(read.counted.day_gpu_ms, 2 * 8 * 90 * HOUR);
}

fn a_request_holds_and_the_owner_s_limits_count_it() {
    let mut house = House::with_limits();
    let long = house.preset("long", GPU, 4 * HOUR);
    let held = house.request(&long);

    // Asking is no leave to run: nothing stands at the queue, no ticket can be made of the job, the
    // carrier has nothing to redeem, and the lead cannot approve for themself.
    assert!(house.queue_rows().is_empty());
    let (seen, start_by) = (house.job(long.ticket), house.start_by());
    assert_eq!(prepare(&long, &seen, start_by), Err(Error::Held));
    let redemption = Redemption {
        ticket: long.ticket,
        request: long.target.request,
        expected: None,
    };
    let early = house.v.call_as(
        &house.carrier.key,
        verbs::ORDER_PLACE_BOUND,
        &redemption,
        place(),
    );
    refused(early);
    let yes = Approve {
        ticket: long.ticket,
        snapshot: held.snapshot,
    };
    let word = refused(house.lead_asks(library::JOB_APPROVE, &yes)).word;
    assert_eq!(word.as_str(), "grant.missing_power");
    assert!(house.queue_rows().is_empty());

    // The same call again is the same job, after a restart too.
    house.v.reopen();
    assert_eq!(house.request(&long), held);
    assert_eq!(house.jobs().counted.held, 1);

    // The hold is counted while it waits: 4 and 3 are more than the day's 6, 4 and 2 are not.
    let more = freeze(&house.preset("more", GPU, 3 * HOUR)).unwrap();
    let answer = house.lead_asks(library::JOB_REQUEST, &more);
    over(answer, &library::GPU_MS_PER_DAY);
    let short = house.preset("short", GPU, 2 * HOUR);
    house.request(&short);
    let read = house.jobs();
    assert_eq!((read.counted.held, read.counted.active), (2, 0));
    assert_eq!(
        (read.counted.held_gpu_ms, read.counted.day_gpu_ms),
        (6 * HOUR, 0)
    );

    // One job may not run longer than its own limit, nor name a machine the Owner did not.
    let mut other = more.clone();
    other.run_ms = 4 * HOUR + 1;
    let answer = house.lead_asks(library::JOB_REQUEST, &other);
    over(answer, &library::RUN_MS_PER_JOB);
    let mut away = more;
    (away.run_ms, away.machine) = (1, id("a rented machine"));
    let answer = house.lead_asks(library::JOB_REQUEST, &away);
    over(answer, &library::GPU_MACHINES);

    // A limit drawn tighter while the job waits is the one that is judged.
    house.set(library::RUN_MS_PER_JOB, hours(3));
    let answer = house.approve(&long);
    over(answer, &library::RUN_MS_PER_JOB);
    house.set(library::RUN_MS_PER_JOB, hours(4));
    house.approved(&long);
    let answer = house.approve(&short);
    over(answer, &library::ACTIVE_JOBS);
    let approved = house.approved(&long);
    assert_eq!(house.jobs().counted.active, 1);

    // Another place shows none of it, and its lead has no power there.
    let there: Jobs = house
        .v
        .owner(library::JOB_READ, &Query::default(), other_place());
    assert_eq!((there.jobs, there.counted), (vec![], Counted::default()));
    let ask = approved.job.ask;
    let lead = house.lead.key;
    let away = house
        .v
        .call_as(&lead, library::JOB_REQUEST, &ask, other_place());
    refused(away);
}

fn a_facts_job_has_its_own_limit_and_claims_no_gpu() {
    let mut house = House::with_limits();
    let facts = |facts| job::Preset::Facts { facts };
    let many = freeze(&house.preset("many", facts(11), HOUR)).unwrap();
    let answer = house.lead_asks(library::JOB_REQUEST, &many);
    over(answer, &library::FACTS_PER_DAY);
    let six = house.preset("six", facts(6), HOUR);
    house.request(&six);
    let five = freeze(&house.preset("five", facts(5), HOUR)).unwrap();
    let answer = house.lead_asks(library::JOB_REQUEST, &five);
    over(answer, &library::FACTS_PER_DAY);

    let approved = house.approved(&six);
    let read = house.jobs().counted;
    assert_eq!((read.day_facts, read.day_gpu_ms), (6, 0));
    let ticket = prepare(&six, &approved, house.start_by()).unwrap();
    assert_eq!(ticket.budget, HOUR / 1_000);

    // A pin with a GPU under a facts job is not what was estimated, and the other way round. An
    // entry without weights has nothing to load on a GPU, and still facts to take.
    for (name, made, said) in [("a", GPU, facts(1)), ("b", facts(1), GPU)] {
        let mut preset = house.preset(name, made, HOUR);
        let mut bare = preset.clone();
        bare.plan.entries[0].hub = Hub::NoWeights;
        let refused = (made == GPU).then_some(Error::Design);
        assert_eq!(freeze(&bare).err(), refused);
        preset.takes = said;
        assert_eq!(freeze(&preset), Err(Error::Estimate));
    }
}

fn an_approved_job_runs_only_as_it_was_approved() {
    let mut house = House::with_limits();
    let preset = house.preset("exact", GPU, 4 * HOUR);
    house.request(&preset);
    let seen = house.approved(&preset);
    let start_by = house.start_by();
    let other = house.preset("another", GPU, 4 * HOUR);

    let changed = |change: &dyn Fn(&mut Preset)| {
        let mut preset = preset.clone();
        change(&mut preset);
        prepare(&preset, &seen, start_by)
    };
    let cases: [(Error, &dyn Fn(&mut Preset)); 16] = [
        (Error::Pin, &|p| p.workload = id("another pin")),
        (Error::Pin, &|p| p.pin.network = Name::new("open")),
        (Error::Pin, &|p| p.pin.spec = b"another program".to_vec()),
        (Error::Design, &|p| p.rule = [0; 32]),
        (Error::Design, &|p| p.choice = "nowhere".into()),
        (Error::Design, &|p| p.plan.digest = id("another plan")),
        (Error::Design, &|p| p.plan.entries[0].protected = true),
        (Error::Design, &|p| p.evidence[0].digest = [0; 32]),
        (Error::Design, &|p| p.evidence[0].role = "training".into()),
        (Error::Revision, &|p| p.revision = id("an edited note")),
        (Error::Host, &|p| p.machine = id("another machine")),
        (Error::Who, &|p| p.target.lead = id("another lead")),
        (Error::Goal, &|p| p.assignment.digest = [0; 32]),
        (Error::Estimate, &|p| p.run_ms += 1),
        (Error::Return, &|p| p.target.room = id("another room")),
        (Error::Return, &|p| p.ticket = id("another ticket")),
    ];
    for (n, (error, change)) in cases.into_iter().enumerate() {
        assert_eq!(changed(change), Err(error), "case {n}");
    }
    // A job approved for one dispatch is no leave for another one like it.
    assert_eq!(prepare(&other, &seen, start_by), Err(Error::Revision));

    // A yes that was given at another place is none here.
    let mut there = seen.clone();
    there.snapshot = job::snapshot(&other_place(), &seen.job);
    let away = prepare(&preset, &there, start_by);
    assert_eq!(away, Err(Error::Return));

    let ticket = changed(&|_| {}).unwrap();
    assert_eq!(ticket.order.limits.machines, [house.machine]);
    assert_eq!(ticket.order.cutoff_ms, Some(4 * HOUR));
    assert!(ticket.order.retry_on.is_empty() && ticket.order.rent_from.is_none());
    assert_eq!(
        (ticket.budget, ticket.model.as_str()),
        (4 * 3_600, "example/chat-small")
    );

    // What was frozen is read again, not taken from the asking: the note is the lead's own, and an
    // edit of its words or a revised goal after the yes stops the job.
    let mut path = preset.target.clone();
    path.lead = house.carrier.person.0;
    assert_eq!(house.revision(&path), Err(Error::Revision));
    let edit = notes::forms::EditArgs {
        note: preset.target.request,
        text: "ticket: another one".into(),
    };
    let _: notes::forms::Edited = house.lead(notes::verbs::EDIT, &edit);
    let mut now = preset.clone();
    now.revision = house.revision(&preset.target).unwrap();
    assert_eq!(prepare(&now, &seen, start_by), Err(Error::Revision));

    let mut revise = task::ReviseArgs::of(preset.target.task);
    revise.objective = Some("Find out something else".into());
    let _: task::Revised = house.v.owner(tasks::verbs::REVISE, &revise, place());
    let mut now = preset.clone();
    now.assignment = house.assignment(preset.target.task);
    assert_eq!(prepare(&now, &seen, start_by), Err(Error::Goal));
}

// ---- frozen_run_report ----

#[test]
fn frozen_run_report() {
    a_frozen_job_runs_once_and_its_result_returns_once();
    an_order_that_never_ran_returns_as_a_negative_filing();
}

fn a_frozen_job_runs_once_and_its_result_returns_once() {
    let mut house = House::with_limits();
    let preset = house.preset("frozen", GPU, 4 * HOUR);
    house.request(&preset);
    let approved = house.approved(&preset);

    // The plan moves on after the yes. The job keeps the design it was approved with, and the
    // plan's own revision still shows it.
    let next = Put {
        expected: Some(house.plan.digest),
        source: "a later catalogue".into(),
        floor_bytes: 3,
        entries: vec![entry("chat-two")],
    };
    let _: PutResult = house.v.owner(library::PUT, &next, place());
    let frozen = house.job(preset.ticket);
    assert_eq!(frozen, approved);
    let query = Read {
        revision: Some(frozen.job.ask.design.plan),
    };
    let kept: List = house.lead(library::READ, &query);
    let mut preset = preset;
    preset.plan = kept.plan.unwrap();
    let ticket = prepare(&preset, &frozen, house.start_by()).unwrap();

    let order = house.order(&ticket);
    let bound: BoundOrder = house.lead(verbs::ORDER_BOUND, &OrderRef { order });
    assert_eq!(bound.ticket, ticket);
    let record = house.run(order, &ticket, 90 * 60_000);
    assert_eq!(record.state, OrderState::Done);
    let [launch] = house.scope.launched().try_into().unwrap();
    assert_eq!(launch.args, preset.pin.args);
    assert_eq!(launch.devices, [DEVICE]);

    // Until it is returned the job is active; the return carries a reference and nothing it says.
    assert_eq!(house.jobs().counted.active, 1);
    let mut elsewhere = record.clone();
    elsewhere.order = id("another order");
    assert_eq!(filing(&frozen, &ticket, &elsewhere), Err(Error::Return));
    let mut running = record.clone();
    running.state = OrderState::Placed { n: 1 };
    assert_eq!(filing(&frozen, &ticket, &running), Err(Error::Open));
    // A lead can bind another order to the same note: what it gives is not this job's result.
    let others: [&dyn Fn(&mut JobTicket); 5] = [
        &|t| t.ticket = id("another ticket"),
        &|t| t.order.workload = id("another pin"),
        &|t| t.order.limits.machines.clear(),
        &|t| t.order.cutoff_ms = None,
        &|t| t.order.retry_on = vec![words::STOPPED],
    ];
    for change in others {
        let mut other = ticket.clone();
        change(&mut other);
        let filed = filing(&frozen, &other, &record);
        assert_eq!(filed, Err(Error::Return));
    }
    let back = filing(&frozen, &bound.ticket, &record).unwrap();
    let Back::Result { handle, .. } = back.end else {
        panic!("a finished order has a result: {back:?}")
    };
    assert_eq!(handle, record.handle);
    let once: Moved = house.lead(library::JOB_RETURN, &back);
    house.v.reopen();
    let again: Moved = house.lead(library::JOB_RETURN, &back);
    assert_eq!(once, again);
    let other = Return {
        ticket: back.ticket,
        end: Back::Negative {
            why: words::CANCELLED,
        },
    };
    let changed = refused(house.lead_asks(library::JOB_RETURN, &other));
    assert_eq!(changed.word, library::JOB_CONFLICT);

    // The design stands as it was approved, the day's hours stay counted, and no second run can be
    // made of the job.
    let ended = house.job(preset.ticket);
    assert_eq!(ended.job.ask, approved.job.ask);
    assert_eq!(ended.snapshot, approved.snapshot);
    let counted = house.jobs().counted;
    assert_eq!((counted.active, counted.day_gpu_ms), (0, 4 * HOUR));
    let late = prepare(&preset, &ended, house.start_by());
    assert_eq!(late, Err(Error::Ended));
    let again = house.approve(&preset);
    assert_eq!(refused(again).word, library::JOB_CONFLICT);

    // The words of the goal and of the result stand where they are kept, and in no library row.
    for text in [GOAL, VERDICT] {
        let tables = house.v.tables_holding(text.as_bytes());
        assert!(!tables.is_empty(), "the test's own words are stored");
        let ours = tables.iter().find(|table| table.starts_with("library."));
        assert_eq!(ours, None);
    }
}

fn an_order_that_never_ran_returns_as_a_negative_filing() {
    let mut house = House::with_limits();
    let preset = house.preset("cancelled", GPU, 4 * HOUR);
    house.request(&preset);
    let seen = house.approved(&preset);
    let ticket = prepare(&preset, &seen, house.start_by()).unwrap();
    let order = house.order(&ticket);
    let cancel = CancelArgs {
        order,
        why: Name::new("lead.withdrew"),
        key: None,
    };
    let gone: OrderOutcome = house.lead(verbs::ORDER_CANCEL, &cancel);
    assert_eq!(gone.state, OrderState::Cancelled);
    let finish = Finish {
        order,
        last: None,
        verdict: words::CANCELLED.as_str().into(),
    };
    let record: ResultRecord = house.as_machine(verbs::RESULT_FINISH, &finish);

    let back = filing(&seen, &ticket, &record).unwrap();
    let why = words::CANCELLED;
    assert_eq!(back.end, Back::Negative { why });
    let once: Moved = house.lead(library::JOB_RETURN, &back);
    let again: Moved = house.lead(library::JOB_RETURN, &back);
    assert_eq!(once, again);
    let Stage::Returned { end, .. } = once.stage else {
        panic!("an approved job comes back with its one end: {once:?}")
    };
    assert_eq!(end, back.end);
    assert!(house.scope.launched().is_empty());
    assert_eq!(house.jobs().counted.active, 0);
}

// ---- the limit in a facts job's pin ----

#[test]
fn a_facts_pin_with_another_limit_or_none_is_refused() {
    let mut house = House::with_limits();
    let thousand = house.preset("thousand", job::Preset::Facts { facts: 1_000 }, HOUR);
    let mut one = thousand.clone();
    one.takes = job::Preset::Facts { facts: 1 };
    let mut unlimited = one.clone();
    let args = &mut unlimited.pin.args;
    let bound = args.split_off(args.len() - 2);
    assert_eq!(bound, ["facts", "1000"]);
    let WorkloadRef { workload } = house.lead(verbs::WORKLOAD_PIN, &unlimited.pin);
    unlimited.workload = workload;

    // The library sees a pin as an id and cannot tell: an ask written by hand for one fact is held,
    // and the operator's yes charges the day with one.
    let mut ask = freeze(&thousand).unwrap();
    ask.preset = one.takes;
    let _: Moved = house.lead(library::JOB_REQUEST, &ask);
    let seen = house.approved(&one);
    assert_eq!(house.jobs().counted.day_facts, 1);

    for preset in [&one, &unlimited] {
        assert_eq!(freeze(preset), Err(Error::Design));
        let ticket = prepare(preset, &seen, house.start_by());
        assert_eq!(ticket, Err(Error::Design));
    }
}

#[test]
fn a_facts_run_is_told_the_limit_its_day_is_charged() {
    let mut house = House::with_limits();
    let facts = |facts| job::Preset::Facts { facts };
    let six = house.preset("six", facts(6), HOUR);
    house.request(&six);
    let seen = house.approved(&six);
    assert_eq!(house.jobs().counted.day_facts, 6);
    let five = freeze(&house.preset("five", facts(5), HOUR)).unwrap();
    let answer = house.lead_asks(library::JOB_REQUEST, &five);
    over(answer, &library::FACTS_PER_DAY);

    let ticket = prepare(&six, &seen, house.start_by()).unwrap();
    let order = house.order(&ticket);
    house.run(order, &ticket, 60_000);
    let [launch] = house.scope.launched().try_into().unwrap();
    assert_eq!(launch.args[launch.args.len() - 2..], ["facts", "6"]);
}
