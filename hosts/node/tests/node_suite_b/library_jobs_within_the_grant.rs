//! Library approval, queue execution and return share one frozen ticket.
use crate::{
    laboratory::{self, Scope, card, id},
    seats::team::{self, Team},
};
use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, file_hash};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, pack_holder, powers};
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::View;
use host_node::library_job::{self, Error, Preset, filing, freeze, pinned_args, prepare};
use pack_gpu_jobs::{self as gpu, forms::*, jobs, keys, kinds, verbs, words};
use pack_model_library as library;
use pack_model_library::forms::{Build, Entry, Hub, List, PlanRevision, Put, PutResult, Read};
use pack_model_library::job::{
    self, Approve, Counted, End as Back, Evidence, JobSeen, Jobs, Limit, Machines, Moved, Policy,
    Query, Return, Stage,
};
use pack_notes as notes;
use pack_tasks::{self as tasks, forms as task};
use proofs_host::{Vault, decode, done, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;

const HOUR: u64 = 3_600_000;
const GPU: job::Preset = job::Preset::Gpu { gpus: 1 };
const SCOPE: Name = Name::new("testscope");
const DEVICE: &str = "gpu-0";
/// The words of the research. They stand where they are kept, and never in a library job.
const GOAL: &str = "Find out whether the smaller build forgets the harbour names";
const VERDICT: &str = "worse by two points on the harbour names";

fn place() -> Place {
    Place {
        relationship: Axis::One(id("work relationship")),
        ..Place::whole_world(id("work"))
    }
}

fn other_place() -> Place {
    Place::whole_world(id("other work"))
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

struct House {
    v: Vault,
    scope: Scope,
    team: Team,
    machine: Id,
    plan: PlanRevision,
}

impl House {
    fn new() -> House {
        let scope = Scope::default();
        let (decl, body) = laboratory::named(SCOPE, scope.clone(), crate::SCOPE_OPS, &[]);
        let mut v = Vault::open(
            proofs_host::Build::default()
                .with_pack(tasks::declaration(), tasks::body())
                .with_pack(notes::declaration(), notes::body())
                .with_pack(gpu::declaration(), gpu::body())
                .with_pack(library::declaration(), library::body())
                .with_pack(decl, body),
        );
        for pack in v.build.compiled.clone() {
            v.install(&pack);
        }
        v.never_ask_for_reversible_work();
        let this_machine = v.this_machine();
        let machine = this_machine.id;
        scope.known().home = Some(machine);
        scope.tell(machine, |facts| {
            facts.scopes = vec![Name::new("test.local")];
            facts.devices = vec![DeviceFacts {
                memory_mib: 16_384,
                ..card(DEVICE, None)
            }];
            facts.threads_total = 8;
            facts.threads_free = 8;
            facts.memory_total_mib = 16_384;
            facts.memory_free_mib = 16_384;
            facts.disk_free_mib = 65_536;
        });
        for (key, value) in [
            (
                keys::SCOPE_FILLED_BY,
                Value::Text(SCOPE.as_str().to_string()),
            ),
            (keys::MACHINE_EXECUTION, Value::Name(Name::new("on"))),
        ] {
            v.put_setting_at(key, SettingPlace::Machine(machine), value);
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
        let here = Reach::At(place());
        v.give(pack_holder(&gpu::PACK), None, &task_reads, here);
        v.give(this_machine, None, &of_the_machine, here);
        v.give(
            Holder::person(carrier.person),
            None,
            &both(&of_the_carrier),
            here,
        );
        let grant = v
            .grant(Holder::person(lead.person), None, &both(&of_the_lead), here)
            .0;
        let room = v.make_room(place(), &[lead.person]);
        let team = Team {
            place: place(),
            lead,
            carrier,
            grant,
            room,
        };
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
            team,
            machine,
            plan: list.plan.unwrap(),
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
            house.v.put_setting(key, value);
        }
        house
    }

    fn lead<T: Serialize, O: DeserializeOwned>(&mut self, verb: Name, args: &T) -> O {
        self.v
            .done_by(Some(self.team.lead.key), verb, args, place())
    }

    fn lead_asks<T: Serialize>(&mut self, verb: Name, args: &T) -> CallAnswer {
        self.v.call_as(&self.team.lead.key, verb, args, place())
    }

    fn revision(&mut self, path: &ReturnPath) -> Result<Id, Error> {
        library_job::request_revision(&self.v.host().gate().store_snapshot(), path)
    }

    /// Everything the lead makes before asking the library: the dispatched goal, the pinned
    /// workload and the request note. All of it is ordinary work of the packs that own it.
    fn preset(&mut self, name: &str, takes: job::Preset, run_ms: u64) -> Preset {
        let mut create = task::CreateArgs::line("Judge a library choice");
        create.brief.objective = format!("{GOAL} ({name})");
        let ticket = id(name);
        let (target, assignment) = self.team.dispatch(&mut self.v, ticket, create, false);
        let revision = self.revision(&target).unwrap();

        let rule = file_hash(b"higher is better, two seeds");
        let small = self.plan.entries[0].smaller.clone().unwrap();
        let pin = WorkloadPin {
            spec: b"judge the smaller build".to_vec(),
            scope_form: Name::new("test.local"),
            args: pinned_args("judge", &small, &rule, &evidence(), takes),
            request: Request {
                threads: 1,
                memory_mib: 512,
                disk_mib: 128,
                devices: match takes {
                    job::Preset::Gpu { gpus } => vec![DeviceClaim {
                        count: gpus,
                        ..laboratory::exclusive_gpu(512)
                    }],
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
        let carrier = Some(self.team.carrier.key);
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

    fn as_machine<T: Serialize, O: DeserializeOwned>(&mut self, verb: Name, args: &T) -> O {
        let answer = self.v.as_the_machine(verb.clone(), args, place());
        decode(&done(answer, &verb).0)
    }

    fn pass(&mut self, of: Name) -> PassReport {
        let report = self.v.owner(of, &(), place());
        assert!(
            self.scope
                .known()
                .asked
                .iter()
                .all(|(op, _, _)| op == "launch")
        );
        report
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
        let end = laboratory::end(words::EXITED, Some(0), occupied_ms);
        let files = outputs
            .each_ref()
            .map(|(file, text)| (*file, text.as_bytes()));
        let outputs = self
            .scope
            .ended(self.machine, placement.key, end.clone(), &files);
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
            outputs,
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
        &house.team.carrier.key,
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
    house.v.put_setting(library::RUN_MS_PER_JOB, hours(3));
    let answer = house.approve(&long);
    over(answer, &library::RUN_MS_PER_JOB);
    house.v.put_setting(library::RUN_MS_PER_JOB, hours(4));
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
    let lead = house.team.lead.key;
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
    path.lead = house.team.carrier.person.0;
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
    now.assignment =
        team::assignment(&mut house.v, house.team.lead, place(), preset.target.task).unwrap();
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
    let [launch] = house.scope.known().launches.clone().try_into().unwrap();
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
    assert!(house.scope.known().launches.is_empty());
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
    let [launch] = house.scope.known().launches.clone().try_into().unwrap();
    assert!(launch.devices.is_empty());
    assert_eq!(launch.args[launch.args.len() - 2..], ["facts", "6"]);
}
