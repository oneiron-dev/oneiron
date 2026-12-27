//! Jobs bound to their lead's order on the cards of the GPU pool, through the base host: the enrolled machine carries
//! the pool, the issuer holds the units, and the provider and the worker are recordings that reach nothing.

use core_gate::meter::Stage as Metered;
use core_gate::types::Times;
use core_grant::{GrantId, Reach};
use core_line::{Unit, UnitClass};
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, pack_holder, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_vault::log::log_place;
use host_node::outside::pool::{Answer, Recording};
use host_node::outside::pool_worker::{Exchange, Recording as Workers};
use host_node::pool::booking::Desk;
use host_node::pool_io::{PortError, Room, Settings, Storage};
use pack_budget_presets::policy;
use pack_gpu_jobs::fleet::admission::Generation;
use pack_gpu_jobs::fleet::card::{
    self, Book, Booking, BookingSeen, Claim, ClaimAsk, Exit, Facts, Files, How, Missed, NotStarted,
    Outcome, Stage, Withdraw,
};
use pack_gpu_jobs::fleet::disk;
use pack_gpu_jobs::fleet::pool::{
    self, Account, Cash, Ended, Ending, Period, Pool, PoolAsk, Reading,
};
use pack_gpu_jobs::fleet::snapshot::{Load, Sample, Stamp};
use pack_gpu_jobs::fleet::window::{self, Authorisation, JobOptions, WindowFact};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::scope_bounds::MINIMUM_CONTRACT;
use pack_gpu_jobs::{fleet, verbs, words};
use pack_notes as notes;
use pack_tasks::{self as tasks, forms as task};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::num::NonZeroU64;
use std::sync::{Arc, Mutex};

const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;
/// Twenty to eight in the evening in Japan.
const DAWN: u64 = 1_000_000 * MINUTE;
const BIG: Name = Name::new("big");
const SMALL: Name = Name::new("small");
const VERDICT: &str = "verdict.json";
/// A bound that the worker here does not enforce.
const MEMORY_CAP: Name = Name::new("gpu.require.memory_cap");
const BOOT: Generation = Generation {
    membership: 1,
    boot: 1,
};

fn id(text: &str) -> Id {
    Id::of(Purpose::new("test.fleet_card"), &[text.as_bytes()])
}

fn account(name: &str) -> Account {
    Account {
        provider: "prov".into(),
        name: name.into(),
    }
}

/// A grant of the day with this many units left, two slots and no way to be charged money.
fn grant(name: &str, balance: u64) -> Reading {
    let from = DAWN - HOUR;
    Reading {
        account: account(name),
        at: Moment(0),
        period: Period {
            from: Moment(from),
            until: Moment(from + 24 * HOUR),
        },
        unit: Name::new("unit"),
        granted: 10_000,
        balance,
        slots: 2,
        cash: Cash::Impossible,
        runtimes: Vec::new(),
        letting_go: Vec::new(),
        ended: Vec::new(),
    }
}

/// A worker that reads the form of the jobs here and enforces all that every one of them requires.
fn facts() -> Facts {
    Facts {
        scope_forms: vec![Name::new("local")],
        enforces: [MINIMUM_CONTRACT, REQUIRE_DEFAULT].concat(),
        threads: 8,
        memory_mib: 32_768,
        disk_mib: 65_536,
        tools: Vec::new(),
        devices: vec![DeviceFacts {
            id: "gpu0".into(),
            kind: Name::new("gpu"),
            memory_mib: 16_384,
            features: Vec::new(),
            held_by: None,
            busy_until: None,
        }],
        checkpoints: false,
    }
}

/// Where the files of the jobs come home: a room of so many bytes, and what was written.
#[derive(Clone, Default)]
struct Folder(Arc<Mutex<(u64, BTreeMap<String, Vec<u8>>)>>);

impl Folder {
    fn has_room_for(&self, bytes: u64) {
        self.0.lock().expect("a folder").0 = bytes;
    }

    fn files(&self) -> BTreeMap<String, Vec<u8>> {
        self.0.lock().expect("a folder").1.clone()
    }
}

impl Storage for Folder {
    fn room(&self, _to: &str) -> Room {
        let bytes = self.0.lock().expect("a folder").0;
        Room {
            quota: bytes,
            free: bytes,
        }
    }

    fn write(&mut self, to: &str, name: &str, bytes: &[u8]) -> Result<(), PortError> {
        let mut kept = self.0.lock().expect("a folder");
        kept.1.insert(format!("{to}/{name}"), bytes.to_vec());
        Ok(())
    }
}

/// One company: its place, the lead that authorises its jobs and the one its tickets name as their carrier, with the
/// Grant each works under.
#[derive(Clone, Copy)]
struct Company {
    place: Place,
    lead: LetIn,
    carrier: LetIn,
    grant: GrantId,
    intake: GrantId,
    room: Id,
}

/// What a lead settles of a job before it is authorised.
struct Draft {
    pin: WorkloadPin,
    order: PlaceArgs,
    options: Option<JobOptions>,
}

/// A job its lead authorised. Its order has this id once the carrier redeems the ticket.
struct Job {
    ticket: JobTicket,
}

struct Home {
    vault: Vault,
    provider: Arc<Recording>,
    workers: Arc<Workers>,
    folder: Folder,
}

impl Home {
    /// A vault whose machine is enrolled and registered to carry the pool of these accounts, and one company whose
    /// line may pay at each. No data may go anywhere yet.
    fn new(accounts: &[&str]) -> (Home, Company) {
        let provider = Arc::new(Recording::default());
        let workers = Arc::new(Workers::default());
        let folder = Folder::default();
        folder.has_room_for(1 << 20);
        let (asked, told, home) = (provider.clone(), workers.clone(), folder.clone());
        let build = Build::default()
            .with_pack(
                pack_budget_presets::declaration(),
                pack_budget_presets::BudgetBody::new(),
            )
            .with_pack(tasks::declaration(), tasks::body())
            .with_pack(notes::declaration(), notes::body())
            .with_pack(pack_gpu_jobs::declaration(), pack_gpu_jobs::body())
            .opening_with(move |opening| {
                let desk = Desk::new(told.clone(), Box::new(home.clone()));
                host_node::pool::install_with_desk(opening, BOOT, asked.clone(), desk);
            });
        let packs = build.compiled.clone();
        let mut vault = Vault::open(build);
        vault.machine.at(DAWN - 30 * MINUTE);
        for pack in &packs {
            vault.install(pack);
        }
        vault.never_ask_for_reversible_work();
        let mut home = Home {
            vault,
            provider,
            workers,
            folder,
        };
        let first = home.company("first");
        let owner = home.vault.owner_person();
        let unit = Unit {
            class: UnitClass::Credit,
            name: Name::new("unit"),
        };
        let place = first.place;
        let line = home.vault.open_line_with_cap(owner, unit, place, 1_000_000);
        let lines = Value::List(vec![Value::Text(line.0.to_hex())]);
        let entry = |name: &&str| (account(name).text(), lines.clone());
        let allowed = Value::Map(accounts.iter().map(entry).collect());
        home.vault.put_setting(pool::ACCOUNTS, allowed);
        let rates = [("prov/big", 3), ("prov/small", 1)];
        let rates = rates.map(|(kind, units)| (kind.to_owned(), Value::Int(units)));
        home.vault
            .put_setting(pool::RATES, Value::Map(BTreeMap::from(rates)));
        let me = home.vault.this_machine();
        let carries = [
            fleet::REPORT,
            pool::READ,
            pool::ASK,
            pool::REPORT,
            pool::CLAIM,
            pool::TOLD,
            pool::SETTLED,
            card::BOOK,
            card::DUE,
            card::TURN,
        ];
        let maxima = BTreeMap::from([(line.0, 1_000_000)]);
        home.vault
            .give_with_line_maxima(me, None, &carries, Reach::Vault, maxima);
        home.vault
            .put_setting(pool::CARRIER, Value::Text(me.id.to_hex()));
        home.enrol(me.id);
        home.vault.machine.at(DAWN);
        home.sign_limits(owner.0, first.place);
        (home, first)
    }

    /// A call that is done, by one of the company at its place.
    fn call<T: Serialize, O: DeserializeOwned>(
        &mut self,
        who: LetIn,
        verb: Name,
        args: &T,
        place: Place,
    ) -> O {
        self.vault.done_by(Some(who.key), verb, args, place)
    }

    /// The word a call is refused with.
    fn no<T: Serialize>(&mut self, who: LetIn, verb: Name, args: &T, place: Place) -> Name {
        refused(self.vault.call_as(&who.key, verb, args, place)).word
    }

    /// Lets `minutes` pass; the Schedule and the pool have their turn in each.
    fn pass(&mut self, minutes: u64) {
        for _ in 0..minutes {
            self.vault.tick_after(MINUTE);
        }
    }

    /// The machine reports a sample of itself and the pack's observation job publishes it.
    fn enrol(&mut self, machine: Id) {
        let sample = Sample {
            stamp: Stamp {
                machine,
                membership: BOOT.membership,
                boot: BOOT.boot,
                seq: 1,
                at: Moment(self.vault.now()),
            },
            load: Load {
                threads: None,
                ram: None,
                unheld_mib: None,
                load_milli: None,
                pressure: None,
                cards: Vec::new(),
                running: Vec::new(),
                strengths: Vec::new(),
            },
            probes: Vec::new(),
        };
        let told = self
            .vault
            .as_the_machine(fleet::REPORT, &sample, log_place());
        done(told, &fleet::REPORT);
        for _ in 0..3 {
            self.vault.tick_after(31_000);
        }
    }

    /// The Owner signs that the pool may spend what the day's grants hold.
    fn sign_limits(&mut self, owner: Id, place: Place) {
        let limit = policy::Limit {
            scope: policy::Scope {
                line: policy::LineKey {
                    provider: "prov".into(),
                    payer: owner,
                    class: policy::Class::Credit,
                    unit: Name::new("unit"),
                },
                place,
                account: None,
                person: None,
                tree: None,
                project: None,
                purpose: None,
            },
            aliases: Vec::new(),
            owner,
            kind: policy::Kind::Authority,
            from: Moment(0),
            until: Moment(DAWN + 48 * HOUR),
            zone: "UTC".into(),
            windows: Vec::new(),
            cap: 100_000,
            max_price: None,
            slots: None,
            permission: id("permission"),
        };
        let change = policy::Change {
            source: "pool".into(),
            place,
            revision: 1,
            replaces: None,
            words: "The pool may spend the grants".into(),
            spoken_at: Moment(self.vault.now()),
            limits: vec![limit],
        };
        let verb = pack_budget_presets::verbs::LIMITS_CHANGE;
        let signed = self.vault.owner_answer(verb.clone(), &change, place);
        self.vault.done_or_confirmed(signed, &verb);
    }

    /// The Owner lets the companies' files go to a runtime of the account.
    fn data_may_go(&mut self, name: &str, companies: &[Company]) {
        let world = |company: &Company| Value::Text(company.place.world.to_hex());
        let worlds = Value::List(companies.iter().map(world).collect());
        let map = BTreeMap::from([(account(name).text(), worlds)]);
        self.vault.put_setting(card::DATA, Value::Map(map));
    }

    fn company(&mut self, name: &str) -> Company {
        let place = Place {
            relationship: Axis::One(id(&format!("{name} axis"))),
            ..Place::whole_world(id(name))
        };
        let lead = self.vault.let_in(&format!("{name} lead"), None);
        let carrier = self.vault.let_in(&format!("{name} carrier"), None);
        let reads = [tasks::verbs::GET, tasks::verbs::BRIEF, powers::READ];
        let leads = [
            tasks::verbs::DISPATCH,
            notes::verbs::CREATE,
            verbs::WORKLOAD_PIN,
            verbs::WORKLOAD_WITHDRAW,
            verbs::ORDER_AUTHORIZE,
            verbs::ORDER_BOUND,
            verbs::ORDER_READ,
            verbs::ORDER_CANCEL,
            card::WITHDRAW,
        ];
        let carries = [
            verbs::ORDER_PLACE_BOUND,
            pool::ASK,
            card::BOOK,
            card::CLAIM,
            card::WITHDRAW,
        ];
        let mut may = |who: Holder, powers: &[Name]| {
            let powers = [&reads[..], powers].concat();
            self.vault.grant(who, None, &powers, Reach::At(place))
        };
        may(pack_holder(&pack_gpu_jobs::PACK), &[]);
        let grant = may(Holder::person(lead.person), &leads);
        let intake = may(Holder::person(carrier.person), &carries);
        Company {
            place,
            lead,
            carrier,
            grant,
            intake,
            room: self.vault.make_room(place, &[lead.person]),
        }
    }

    /// A job of twenty minutes at most on one GPU, given to the company's carrier and authorised by its lead. It
    /// waits for so many hours, and with none it takes what there is now.
    fn job(&mut self, of: Company, name: &str, hours: u64) -> Job {
        self.job_of(of, name, hours, |_| {})
    }

    /// The same with another workload, another order, or options its lead binds to the ticket.
    fn job_of(
        &mut self,
        of: Company,
        name: &str,
        hours: u64,
        change: impl FnOnce(&mut Draft),
    ) -> Job {
        let Company { place, lead, .. } = of;
        let mut create = task::CreateArgs::line("Score a local answer");
        create.brief.objective = format!("Compare the reports of {name}");
        let task::Created { task, .. } = self.vault.owner(tasks::verbs::CREATE, &create, place);
        let to = of.carrier.person.0;
        let gives = vec![task::AssignArgs { task, to }];
        let dispatch = task::DispatchArgs { gives };
        let _: task::Dispatched = self.call(lead, tasks::verbs::DISPATCH, &dispatch, place);
        let query = DispatchQuery {
            task,
            dispatch_view: true,
        };
        let get = tasks::verbs::GET;
        let reply = self.vault.call_as(&lead.key, get.clone(), &query, place);
        let reply = done(reply, &get).0;
        let (prefix, len) = reply.split_last_chunk::<4>().expect("a length");
        let (_, tail) = prefix.split_at(prefix.len() - u32::from_le_bytes(*len) as usize);
        let assignment = decode::<Option<DispatchSeen>>(tail).expect("a dispatch");
        let ticket = id(&format!("ticket of {name}"));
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
        let noted: notes::forms::Created = self.call(lead, notes::verbs::CREATE, &note, place);
        let input = file_hash(name.as_bytes());
        let args = [name, "scorer", "local-1", "higher", "report"].map(String::from);
        let now = self.vault.now();
        let mut draft = Draft {
            pin: WorkloadPin {
                spec: format!("the scope's own form of {name}").into_bytes(),
                scope_form: Name::new("local"),
                args: [&args[..], &[hex::encode(&input)]].concat(),
                request: Request {
                    threads: 1,
                    memory_mib: 512,
                    disk_mib: 128,
                    devices: vec![DeviceClaim {
                        kind: Name::new("gpu"),
                        count: 1,
                        memory_mib: 512,
                        features: vec![],
                        sharing: Sharing::Exclusive,
                    }],
                    ..Default::default()
                },
                network: NETWORK_NONE,
                require: vec![],
                outputs: vec![VERDICT.into()],
                retry_safe: false,
                resumable: false,
            },
            order: PlaceArgs {
                workload: id("not pinned yet"),
                request: None,
                cutoff_ms: Some(20 * MINUTE),
                limits: Limits::default(),
                wishes: Wishes::default(),
                class: OrderClass::Normal,
                wait: match hours {
                    0 => Wait::No,
                    _ => Wait::Until(Moment(now + hours * HOUR)),
                },
                retry_on: vec![],
                rent_from: None,
                after: None,
                output_to: Some(noted.note),
            },
            options: None,
        };
        change(&mut draft);
        let pinned: WorkloadRef = self.call(lead, verbs::WORKLOAD_PIN, &draft.pin, place);
        draft.order.workload = pinned.workload;
        let ticket = JobTicket {
            ticket,
            target: ReturnPath {
                place,
                lead: lead.person.0,
                carrier: to,
                room: of.room,
                request: noted.note,
                task,
                dispatch: assignment.given,
                attempt: assignment.attempt,
                grant: of.grant.0,
            },
            assignment,
            need: "Give the lead an auditable result".into(),
            prompt: name.into(),
            difficulty: Difficulty::Easy,
            deliverable: VERDICT.into(),
            budget: 500,
            unit: "steps".into(),
            deadline: Moment(now + (hours + 4) * HOUR),
            entry: name.into(),
            inputs: vec![("report".into(), input)],
            model: "scorer".into(),
            revision: "local-1".into(),
            rule: "higher".into(),
            verdict_file: VERDICT.into(),
            recipient: lead.person.0,
            order: draft.order,
        };
        let asked = match draft.options.map(Box::new) {
            None => Authorisation::Ticket(Box::new(ticket.clone())),
            Some(options) => Authorisation::Job {
                ticket: Box::new(ticket.clone()),
                options,
            },
        };
        let verb = verbs::ORDER_AUTHORIZE;
        let told = self.vault.call_as(&lead.key, verb.clone(), &asked, place);
        done(told, &verb);
        Job { ticket }
    }

    /// The carrier redeems the ticket: the one way its order is placed.
    fn redeem(&mut self, of: Company, job: &Job) -> Id {
        let redemption = Redemption {
            ticket: job.ticket.ticket,
            request: job.ticket.target.request,
            expected: None,
        };
        let verb = verbs::ORDER_PLACE_BOUND;
        let placed: OrderOutcome = self.call(of.carrier, verb, &redemption, of.place);
        placed.order
    }

    /// The carrier books the job, half an hour by its own estimate.
    fn book(&mut self, of: Company, job: &Job, how: How) -> Id {
        self.call(of.carrier, card::BOOK, &job.book(how), of.place)
    }

    /// The same, and it redeems the ticket.
    fn enter(&mut self, of: Company, job: &Job, how: How) -> Id {
        let order = self.book(of, job, how);
        assert_eq!(self.redeem(of, job), order, "one job has one order");
        order
    }

    fn run(&mut self, of: Company, name: &str, hours: u64, how: How) -> Id {
        let job = self.job(of, name, hours);
        self.enter(of, &job, how)
    }

    /// One of the company takes the job back. It answers where the job stood.
    fn withdraw(&mut self, of: Company, who: LetIn, back: &Withdraw) -> Stage {
        self.call(who, card::WITHDRAW, back, of.place)
    }

    fn assign(&mut self, runtime: &str) {
        self.provider.answer(Answer::Assigned {
            runtime: runtime.into(),
            at: Moment(self.vault.now()),
        });
    }

    /// The pool as the Owner is shown it, with the last `history` bookings that are over.
    fn seen(&mut self, history: u32) -> Pool {
        self.vault
            .owner(pool::READ, &PoolAsk { history }, log_place())
    }

    fn booked(&mut self, order: Id) -> BookingSeen {
        let mut seen = self.seen(10).bookings.into_iter();
        seen.find(|one| one.order == order)
            .expect("the booking is shown")
    }

    fn stage(&mut self, order: Id) -> Stage {
        self.booked(order).standing.stage
    }

    fn blocked(&mut self, order: Id) -> Vec<Name> {
        let blocked = self.booked(order).standing.blocked.into_iter();
        blocked.map(|blocker| blocker.word).collect()
    }

    /// Why it was not started on the card it had last.
    fn missed(&mut self, order: Id) -> Missed {
        let missed = self.booked(order).standing.missed;
        missed.into_iter().last().expect("it had a card").why
    }

    /// The order's own state, as its lead reads it.
    fn state(&mut self, of: Company, order: Id) -> OrderState {
        let ask = OrderRef { order };
        let seen: BoundOrder = self.call(of.lead, verbs::ORDER_BOUND, &ask, of.place);
        seen.order.state.state
    }

    /// The status of the order, as the Owner reads it.
    fn status(&mut self, of: Company, order: Id) -> OrderStatusSeen {
        let ask = OrderRef { order };
        self.vault.owner(verbs::ORDER_STATUS, &ask, of.place)
    }

    /// The lead cancels the order of a booked job: it is open until the booking is over.
    fn cancel(&mut self, of: Company, order: Id, kind: Option<StopKind>) {
        let cancel = CancelRequest {
            order,
            why: words::STOPPED,
            key: None,
            kind,
        };
        let verb = verbs::ORDER_CANCEL;
        let stood: OrderOutcome = self.call(of.lead, verb, &cancel, of.place);
        assert!(matches!(stood.state, OrderState::Open { .. }));
    }

    /// The stop that was sent to a cancelled job, and the one that ended it.
    fn cancelled(&mut self, of: Company, order: Id) -> (Option<StopKind>, Option<StopKind>) {
        let ask = OrderRef { order };
        let seen: OrderSeen = self.call(of.lead, verbs::ORDER_READ, &ask, of.place);
        assert_eq!(seen.state.state, OrderState::Cancelled);
        let cancel = seen.cancelled.expect("the cancel is shown");
        (cancel.sent, cancel.ended_by)
    }

    /// Whether each long wait for a start still goes on: the order's own, and those of a queue it stands in.
    fn waits(&mut self, of: Company, order: Id) -> Vec<bool> {
        let ask = (order, waits::SELECTOR);
        let read: WaitHistory = self.call(of.lead, verbs::ORDER_READ, &ask, of.place);
        read.events.iter().map(|event| event.active).collect()
    }

    /// The jobs in the order they were started, each with its runtime.
    fn started(&self) -> Vec<(String, Id)> {
        let starts = self.workers.starts().into_iter();
        starts.map(|(runtime, job)| (runtime, job.key)).collect()
    }

    /// The kinds of stop its worker was asked for, each time it changed.
    fn stops(&self, order: Id) -> Vec<StopKind> {
        let kind = |exchange| match exchange {
            Exchange::Stopped(_, job, kind) if job == order => Some(kind),
            _ => None,
        };
        let mut kinds: Vec<_> = self
            .workers
            .exchanges()
            .into_iter()
            .filter_map(kind)
            .collect();
        kinds.dedup();
        kinds
    }
}

impl Job {
    fn book(&self, how: How) -> Book {
        Book {
            ticket: self.ticket.ticket,
            request: self.ticket.target.request,
            estimate_ms: 30 * MINUTE,
            how,
        }
    }

    fn withdraw(&self, order: Id, why: &str) -> Withdraw {
        Withdraw {
            order,
            request: self.ticket.target.request,
            why: why.into(),
        }
    }
}

/// The options of a job whose lead says no more than its kind.
fn score() -> JobOptions {
    JobOptions::of_kind(Name::new("score"))
}

fn direct(name: &str) -> How {
    How::Direct {
        account: account(name),
        kinds: vec![BIG, SMALL],
    }
}

fn shared(wait_ms: Option<u64>) -> How {
    How::Shared {
        kinds: vec![BIG],
        wait_ms,
    }
}

fn held_for(words: &[Name], missed: &Missed) -> bool {
    matches!(missed, Missed::Held(why) if why.iter().map(|blocker| &blocker.word).eq(words))
}

fn whole(bytes: &[u8]) -> Option<Files> {
    Some(Files {
        home_bytes: bytes.len() as u64,
        left: Vec::new(),
    })
}

/// How a job that ran ended: its exit, the time it held its card, its units and its files.
fn ran(stage: &Stage) -> (Exit, u64, u64, Option<Files>) {
    match stage {
        Stage::Over {
            outcome:
                Outcome::Ran {
                    exit,
                    held_ms,
                    units,
                    files,
                    ..
                },
            ..
        } => (*exit, *held_ms, *units, files.clone()),
        other => panic!("it did not run to an end: {other:?}"),
    }
}

fn never_started(stage: &Stage) -> NotStarted {
    match stage {
        Stage::Over {
            outcome: Outcome::DidNotStart(why),
            ..
        } => *why,
        other => panic!("it is not over unstarted: {other:?}"),
    }
}

#[test]
fn direct_uses_bound_account() {
    let (mut home, us) = Home::new(&["one", "two"]);
    home.provider.show(grant("one", 100));
    home.provider.show(grant("two", 5_000));

    // The booking is the ticket's own: neither its lead nor a wrong request books it, and one order has one.
    let job = home.job(us, "compare", 8);
    let book = job.book(direct("one"));
    let word = home.no(us.lead, card::BOOK, &book, us.place);
    assert_eq!(word, core_grant::words::MISSING_POWER);
    let wrong = Book {
        request: id("another request"),
        ..book.clone()
    };
    let word = home.no(us.carrier, card::BOOK, &wrong, us.place);
    assert_eq!(word, words::INVALID_BINDING);
    let unpriced = job.book(direct("three"));
    let word = home.no(us.carrier, card::BOOK, &unpriced, us.place);
    assert_eq!(word, pool::NOT_PERMITTED);
    // No pooled card keeps a machine to itself for a timing, a machine or its disks that are named, or the list of
    // workloads a role has on each machine.
    type Change = fn(&mut Draft);
    let unfit: [(&str, Change); 5] = [
        ("timing", |job| job.pin.request.whole_machine = true),
        ("a disk", |job| job.pin.require = vec![disk::BOUND]),
        ("one machine", |job| {
            job.order.limits.machines = vec![id("a machine")]
        }),
        ("a role", |job| job.order.wishes.role = "scorer".into()),
        ("storage", |job| {
            let storage = Some(window::Storage::Role(Name::new("scratch")));
            job.options = Some(JobOptions { storage, ..score() })
        }),
    ];
    for (name, change) in unfit {
        let book = home.job_of(us, name, 8, change).book(direct("one"));
        let word = home.no(us.carrier, card::BOOK, &book, us.place);
        assert_eq!(word, card::UNFIT, "{name}");
    }
    let order = home.book(us, &job, direct("one"));
    let again = job.book(direct("two"));
    assert_eq!(
        home.no(us.carrier, card::BOOK, &again, us.place),
        card::BOOKED
    );

    // Nothing is asked for a job whose order is not placed or whose files may not go there.
    home.pass(1);
    assert_eq!(home.blocked(order), [card::NOT_PLACED, card::NO_DATA_GRANT]);
    assert_eq!(home.redeem(us, &job), order);
    home.pass(1);
    assert_eq!(home.blocked(order), [card::NO_DATA_GRANT]);
    assert_eq!(home.provider.asks(), []);
    let state = home.state(us, order);
    let OrderState::Open { blocked, .. } = state else {
        panic!("it waits");
    };
    let words: Vec<_> = blocked.into_iter().map(|blocker| blocker.word).collect();
    assert_eq!(words, [card::NO_DATA_GRANT, card::BOOKED]);

    // Forty minutes (the estimate and the setup) of the kind wanted most cost more than the account has left, so the
    // next kind is asked for. A refusal is asked again there and nowhere else, ten minutes later.
    home.data_may_go("one", &[us]);
    home.provider.answer(Answer::Refused {
        status: 503,
        why: "no".into(),
        at: Moment(home.vault.now()),
    });
    home.pass(1);
    assert_eq!(home.provider.asks().len(), 1);
    home.pass(8);
    assert_eq!(home.provider.asks().len(), 1);
    home.assign("r1");
    home.pass(3);
    let asks = home.provider.asks();
    assert_eq!(asks.len(), 2);
    for ask in &asks {
        assert_eq!((&ask.account, &ask.kind), (&account("one"), &SMALL));
    }
    let held = asks[1].key;
    let metered = |home: &mut Home| {
        let now = Moment(home.vault.now());
        let times = Times {
            recording: now,
            authority: now,
        };
        let seen = home.vault.host().gate().read_metered(held, times);
        let seen = seen.expect("a meter").expect("a hold");
        (seen.stage, seen.hold.amount, seen.hold.charged)
    };
    assert_eq!(metered(&mut home), (Metered::Accepted, 40, 0));
    assert_eq!(home.stage(order), Stage::Queued { card: held });

    // A worker that does not enforce a bound of the workload holds the job. It is never started under less.
    let mut less = facts();
    less.enforces.pop();
    home.workers.show("r1", less);
    home.pass(2);
    assert_eq!(home.blocked(order), [words::BOUND_MISSING]);
    assert_eq!(home.started(), []);
    home.workers.show("r1", facts());
    home.pass(1);
    let (runtime, told) = home.workers.starts().pop().expect("a start");
    assert_eq!((runtime.as_str(), told.key), ("r1", order));
    assert_eq!(told.args[0], "compare");
    assert_eq!(told.devices, ["gpu0"]);
    let Stage::Started(run) = home.stage(order) else {
        panic!("it was started");
    };
    assert_eq!(
        (run.card, &run.rate.kind, run.rate.units),
        (held, &SMALL, 1)
    );

    // Another process of the host watches the job and does not start it again.
    home.pass(5);
    home.vault.reopen();
    home.pass(5);
    assert_eq!(home.started(), [("r1".to_owned(), order)]);
    assert!(matches!(home.stage(order), Stage::Started(_)));

    // Its runtime is kept until every file is home. A file the workload does not name stays away.
    home.folder.has_room_for(2);
    let left: [(&str, &[u8]); 2] = [(VERDICT, b"yes"), ("stray.txt", b"no")];
    home.workers.end(order, 0, &left);
    home.pass(2);
    let Stage::Returning { files, .. } = home.stage(order) else {
        panic!("its files are not home");
    };
    let short = vec![(format!("part of {VERDICT}"), 3)];
    assert_eq!(files.expect("a first try").left, short);
    assert_eq!(home.workers.let_go(), Vec::<String>::new());
    home.folder.has_room_for(1 << 20);
    home.pass(1);
    let (exit, held_ms, units, files) = ran(&home.stage(order));
    assert_eq!((exit, files), (Exit::Code(0), whole(b"yes")));
    assert_eq!(units, held_ms.div_ceil(MINUTE));
    let came = BTreeMap::from([(format!("{}/{VERDICT}", order.to_hex()), b"yes".to_vec())]);
    assert_eq!(home.folder.files(), came);
    let mut let_go = home.workers.let_go();
    let_go.dedup();
    assert_eq!(let_go, ["r1"], "asked for until the provider confirms it");
    home.pass(1);
    assert_eq!(home.state(us, order), OrderState::Done);

    // The provider confirms the end, and the issuer's own settlement is written beside the job.
    let end = |runtime: &str, at: u64| Reading {
        ended: vec![Ended {
            key: runtime.into(),
            at: Moment(at),
            why: Ending::Released,
        }],
        ..grant("one", 60)
    };
    let gone = end("r1", home.vault.now());
    home.provider.show(gone);
    home.pass(2);
    let (stage, _, charged) = metered(&mut home);
    assert_eq!(stage, Metered::Settled);
    let charges = home.booked(order).standing.charges;
    assert_eq!(charges.len(), 1);
    assert_eq!((charges[0].card, charges[0].charged), (held, charged));
    assert!(
        charged > units,
        "the runtime was held before and after the job"
    );
    assert_eq!(charged, charges[0].held_ms.div_ceil(MINUTE));

    // A job that never ran has no work of its own, and what its runtime cost is told apart from that.
    home.assign("r2");
    let mut bare = facts();
    bare.devices.clear();
    home.workers.show("r2", bare);
    let idle = home.run(us, "no gpu", 0, direct("one"));
    home.pass(2);
    let seen = home.booked(idle).standing;
    assert_eq!(never_started(&seen.stage), NotStarted::NoRuntime);
    assert_eq!(seen.missed[0].why, Missed::NoGpu);
    assert_eq!(home.workers.let_go().last().map(String::as_str), Some("r2"));
    home.pass(3);
    let gone = end("r2", home.vault.now());
    home.provider.show(gone);
    home.pass(2);
    let charges = home.booked(idle).standing.charges;
    assert!(charges.len() == 1 && charges[0].charged >= 3, "{charges:?}");
    let state = home.state(us, idle);
    assert!(matches!(state, OrderState::GivenUp { why } if why == words::NEVER_STARTED));
    assert_eq!(home.started().len(), 1);

    // One whose worker lacks a bound to the end of its runtime does not pay for another, though its order waits. The
    // pool asks an account once in ten minutes.
    home.provider.show(grant("one", 100));
    home.pass(5);
    home.assign("r3");
    home.workers.show("r3", facts());
    let capped = home.job_of(us, "capped", 8, |job| job.pin.require = vec![MEMORY_CAP]);
    let capped = home.enter(us, &capped, direct("one"));
    home.pass(2);
    assert_eq!(home.blocked(capped), [words::BOUND_MISSING]);
    assert_eq!(home.provider.asks().len(), 4);
    home.pass(30);
    let stage = home.stage(capped);
    assert_eq!(never_started(&stage), NotStarted::NoRuntime);
    assert!(held_for(&[words::BOUND_MISSING], &home.missed(capped)));
    assert_eq!(home.workers.let_go().last().map(String::as_str), Some("r3"));
    let asks = home.provider.asks();
    assert_eq!(asks.len(), 4);
    assert!(asks.iter().all(|ask| ask.account == account("one")));
}

#[test]
fn held_claim_and_wait() {
    let (mut home, us) = Home::new(&["one"]);
    let them = home.company("second");
    let gone = home.company("third");
    home.data_may_go("one", &[us, them, gone]);
    home.provider.show(grant("one", 5_000));

    // Jobs wait for their company's turn, and none of them makes the pool ask for a runtime. The two oldest cannot
    // start: the booker of one may book no more, and the worker here lacks a bound that the other requires.
    let barred = home.run(gone, "barred", 8, shared(None));
    home.vault.take_back(gone.intake);
    home.pass(1);
    let capped = home.job_of(them, "capped", 8, |job| job.pin.require = vec![MEMORY_CAP]);
    let capped = home.enter(them, &capped, shared(None));
    home.pass(1);
    let ours = home.run(us, "ours", 8, shared(None));
    home.pass(1);
    let ours_next = home.job(us, "ours next", 8);
    let ours_later = home.enter(us, &ours_next, shared(None));
    home.pass(1);
    let theirs = home.job_of(them, "theirs", 8, |job| job.options = Some(score()));
    let theirs = home.enter(them, &theirs, shared(None));

    // A job waits for a day unless it asks for longer, and for a week at most. These have no order, so no turn.
    for (wait_ms, hours) in [(None, 24), (Some(168 * HOUR), 168)] {
        let patient = home.job(them, &format!("{hours} hours"), 300);
        let order = home.book(them, &patient, shared(wait_ms));
        let Booking { at, until, .. } = home.booked(order).booking;
        assert_eq!(until.0, at.0 + hours * HOUR);
    }
    let too_long = home.job(them, "too long", 300);
    let long = too_long.book(shared(Some(169 * HOUR)));
    let word = home.no(them.carrier, card::BOOK, &long, them.place);
    assert_eq!(word, words::REQUEST_SHAPE);
    let named = home.job(us, "named", 8);
    let nowhere = named.book(How::Named {
        card: id("no card"),
    });
    let word = home.no(us.carrier, card::BOOK, &nowhere, us.place);
    assert_eq!(word, card::NO_CLAIM);
    let nowhere = ClaimAsk {
        card: id("no card"),
        lasts_ms: None,
    };
    let word = home.no(us.carrier, card::CLAIM, &nowhere, us.place);
    assert_eq!(word, card::NO_SUCH_CARD);
    home.pass(2);
    for order in [barred, capped, ours, ours_later, theirs] {
        assert_eq!(home.stage(order), Stage::Waiting);
        assert_eq!(home.blocked(order), [card::NO_CARD]);
    }
    assert_eq!(home.provider.asks(), []);

    // The pool holds one card for ten hours. The job that waited longest of those that can start has it, and nobody
    // claims it from there. The others gave it back.
    let keep = pool::Ask {
        kinds: vec![BIG],
        run_ms: 10 * HOUR,
        until: Moment(DAWN + 20 * HOUR),
        kept: true,
        account: None,
    };
    let _: Id = home.call(us.carrier, pool::ASK, &keep, us.place);
    home.assign("c1");
    home.workers.show("c1", facts());
    home.pass(2);
    let on = |order: Id| ("c1".to_owned(), order);
    assert_eq!(home.started(), [on(ours)]);
    assert!(held_for(&[card::NOT_ALLOWED], &home.missed(barred)));
    assert!(held_for(&[words::BOUND_MISSING], &home.missed(capped)));
    let cards = home.seen(10).cards;
    assert!(cards.len() == 1 && cards[0].held && cards[0].taken);
    let card = cards[0].card;
    let claim = ClaimAsk {
        card,
        lasts_ms: None,
    };
    assert_eq!(
        home.no(us.carrier, card::CLAIM, &claim, us.place),
        card::BUSY
    );

    // The next turn is the other company's, though a job of ours is older.
    home.pass(3);
    let yes: [(&str, &[u8]); 1] = [(VERDICT, b"yes")];
    home.workers.end(ours, 0, &yes);
    home.pass(2);
    let (exit, _, units, files) = ran(&home.stage(ours));
    assert_eq!((exit, files), (Exit::Code(0), whole(b"yes")));
    assert!(
        units >= 9 && units % 3 == 0,
        "three units a minute: {units}"
    );
    assert_eq!(home.started(), [on(ours), on(theirs)]);
    assert_eq!(home.stage(ours_later), Stage::Waiting);

    // Only the job's own people take it back, by the request it answers and with a reason; and only one that is booked.
    let colleague = home.vault.let_in("a colleague", None);
    let may = [powers::READ, card::WITHDRAW];
    let holder = Holder::person(colleague.person);
    home.vault.give(holder, None, &may, Reach::At(us.place));
    let mut back = ours_next.withdraw(ours_later, "not needed");
    for (who, place) in [(them.lead, them.place), (colleague, us.place)] {
        let word = home.no(who, card::WITHDRAW, &back, place);
        assert_eq!(word, card::NO_SUCH_BOOKING);
    }
    let unbooked = home.redeem(them, &too_long);
    let unbooked = too_long.withdraw(unbooked, "not needed");
    let word = home.no(them.lead, card::WITHDRAW, &unbooked, them.place);
    assert_eq!(word, card::NO_SUCH_BOOKING);
    back.request = id("another request");
    let word = home.no(us.lead, card::WITHDRAW, &back, us.place);
    assert_eq!(word, card::NO_SUCH_BOOKING);
    let back = ours_next.withdraw(ours_later, " ");
    let word = home.no(us.lead, card::WITHDRAW, &back, us.place);
    assert_eq!(word, words::REQUEST_SHAPE);
    let back = ours_next.withdraw(ours_later, "not needed");
    assert_eq!(home.withdraw(us, us.lead, &back), Stage::Waiting);
    home.pass(2);
    let stage = home.stage(ours_later);
    assert_eq!(never_started(&stage), NotStarted::Withdrawn);
    assert_eq!(home.state(us, ours_later), OrderState::Cancelled);

    // A lane claims the free card for four hours, at once and alone.
    home.workers.end(theirs, 0, &yes);
    home.pass(1);
    let claimed: Claim = home.call(us.carrier, card::CLAIM, &claim, us.place);
    assert_eq!(claimed.until.0, claimed.at.0 + 4 * HOUR);
    for company in [us, them] {
        let word = home.no(company.carrier, card::CLAIM, &claim, company.place);
        assert_eq!(word, card::BUSY);
    }
    let half_an_hour = Some(30 * MINUTE);
    let shut_out = home.run(them, "shut out", 8, shared(half_an_hour));
    let not_theirs = home.job(them, "not theirs", 8);
    let not_theirs = not_theirs.book(How::Named { card });
    let word = home.no(them.carrier, card::BOOK, &not_theirs, them.place);
    assert_eq!(word, card::NO_CLAIM);

    // Its jobs stand in line there, one at a time. One that cannot start lets the others pass, and is taken back.
    let lacking = home.job_of(us, "lacking", 8, |job| job.pin.require = vec![MEMORY_CAP]);
    let held = home.enter(us, &lacking, How::Named { card });
    home.pass(1);
    let first = home.enter(us, &named, How::Named { card });
    home.pass(1);
    let second = home.run(us, "second in line", 8, How::Named { card });
    home.pass(2);
    assert_eq!(home.started()[2..], [on(first)]);
    assert_eq!(home.blocked(held), [words::BOUND_MISSING]);
    let back = lacking.withdraw(held, "not on this card");
    let stood = home.withdraw(us, us.carrier, &back);
    assert_eq!(stood, Stage::Queued { card });
    home.pass(1);
    let stage = home.stage(held);
    assert_eq!(never_started(&stage), NotStarted::Withdrawn);
    assert_eq!(home.stage(second), Stage::Queued { card });

    // One that runs is over when its worker has stopped it, and not before.
    let back = named.withdraw(first, "a mistake");
    let stood = home.withdraw(us, us.lead, &back);
    assert!(matches!(stood, Stage::Started(_)));
    home.pass(2);
    assert_eq!(home.stops(first), [StopKind::Graceful]);
    assert!(matches!(home.stage(first), Stage::Started(_)));
    home.workers.end(first, 143, &[]);
    home.pass(2);
    let (exit, _, units, _) = ran(&home.stage(first));
    assert!(exit == Exit::Code(143) && units > 0);
    assert_eq!(home.state(us, first), OrderState::Cancelled);
    assert_eq!(home.started()[2..], [on(first), on(second)]);

    // A job whose turn does not come in its time is over, and never starts after that.
    home.workers.end(second, 0, &yes);
    home.pass(30);
    let stage = home.stage(shut_out);
    assert_eq!(never_started(&stage), NotStarted::TimeOver);
    let state = home.state(them, shut_out);
    assert!(matches!(state, OrderState::GivenUp { why } if why == words::WAIT_OVER));
    assert_eq!(home.started().len(), 4);

    // Those that cannot start still wait, and of those that are over the read shows as many as it is asked for.
    for order in [barred, capped] {
        assert_eq!(home.stage(order), Stage::Waiting);
    }
    let few = home.seen(1);
    let is_over = |one: &&BookingSeen| matches!(one.standing.stage, Stage::Over { .. });
    let over: Vec<Id> = few
        .bookings
        .iter()
        .filter(is_over)
        .map(|one| one.order)
        .collect();
    assert_eq!(over, [second]);
    assert_eq!(few.bookings.len(), 5);

    // No job asked for a runtime of its own, and none let go of the pool's card.
    assert_eq!(home.provider.asks().len(), 1);
    assert_eq!(home.workers.let_go(), Vec::<String>::new());
    assert!(home.seen(10).cards.iter().any(|one| one.card == card));
}

/// What a lead binds to the ticket, and what they do to the job later, holds on a card of the pool as on a machine of
/// the vault.
#[test]
fn a_pooled_job_keeps_its_leads_terms() {
    let (mut home, us) = Home::new(&["one"]);
    home.data_may_go("one", &[us]);
    home.provider.show(grant("one", 5_000));
    let hours = [("opens", "20:00"), ("closes", "22:00")];
    let hours = hours.map(|(entry, at)| (entry.to_owned(), Value::Text(at.into())));
    let hours = Value::Map(BTreeMap::from(hours));
    home.vault.put_setting(window::HOURS, hours);
    let five_minutes = Value::Int(5 * MINUTE as i64);
    home.vault.put_setting(waits::AFTER_MS, five_minutes);

    // One job waits for the evening's hours, and no runtime is asked for meanwhile. It is over twelve minutes after
    // they open, though its workload may run for twenty.
    let opening = Moment(DAWN + 20 * MINUTE);
    let end = Moment(opening.0 + 12 * MINUTE);
    let evening = home.job_of(us, "in the evening", 8, |job| {
        job.options = Some(JobOptions {
            start: window::Start::Window,
            estimate_ms: NonZeroU64::new(10 * MINUTE),
            end: Some(end),
            ..score()
        })
    });
    let order = home.enter(us, &evening, direct("one"));
    home.assign("r1");
    home.workers.show("r1", facts());
    home.pass(8);
    assert_eq!(home.blocked(order), [words::WINDOW_CLOSED]);
    let state = home.state(us, order);
    assert!(matches!(state, OrderState::Open { earliest, .. } if earliest == Some(opening)));
    assert_eq!(home.waits(us, order), [true]);
    let seen = home.status(us, order);
    let why = Some(words::WINDOW_CLOSED);
    assert_eq!((seen.phase, seen.reason), (StatusPhase::Waiting, why));

    // A card is needed for the longest of the estimates and the cutoff. The carrier's own estimate is half an hour.
    let minutes = |minutes: u64| NonZeroU64::new(minutes * MINUTE);
    for (name, cutoff, estimate, timeout, needed) in [
        ("a long cutoff", 50, None, None, 50),
        ("a long estimate", 20, minutes(45), None, 45),
        ("a short run", 50, None, minutes(10), 30),
    ] {
        let job = home.job_of(us, name, 8, |job| {
            job.order.cutoff_ms = Some(cutoff * MINUTE);
            job.options = Some(JobOptions {
                estimate_ms: estimate,
                timeout_ms: timeout,
                ..score()
            })
        });
        let order = home.book(us, &job, shared(None));
        let booking = home.booked(order).booking;
        let whole = (booking.work_ms, booking.run_ms);
        assert_eq!(whole, (needed * MINUTE, (needed + 10) * MINUTE), "{name}");
    }

    // A job of a workload that was withdrawn never starts, and is not booked any more.
    let [waiting, late] = ["waiting", "late"].map(|name| home.job(us, name, 8));
    let withdrawn = home.enter(us, &waiting, shared(None));
    for job in [&waiting, &late] {
        let workload = job.ticket.order.workload;
        let gone = WorkloadRef { workload };
        let _: WorkloadRef = home.call(us.lead, verbs::WORKLOAD_WITHDRAW, &gone, us.place);
    }
    let book = late.book(shared(None));
    let word = home.no(us.carrier, card::BOOK, &book, us.place);
    assert_eq!(word, words::WORKLOAD_WITHDRAWN);
    // One whose end comes while it waits is over then, and needs a card for no longer.
    let soon = Moment(home.vault.now() + 3 * MINUTE);
    let short = home.job_of(us, "soon over", 8, |job| {
        job.options = Some(JobOptions {
            end: Some(soon),
            ..score()
        })
    });
    let short = home.enter(us, &short, shared(None));
    let Booking { at, work_ms, .. } = home.booked(short).booking;
    assert_eq!(at.0 + work_ms, soon.0);
    // One its lead cancels before it started was ended by the request alone.
    let unwanted = home.run(us, "unwanted", 8, shared(None));
    home.cancel(us, unwanted, None);
    home.pass(5);
    let stage = home.stage(unwanted);
    assert_eq!(never_started(&stage), NotStarted::Withdrawn);
    let asked = Some(StopKind::Graceful);
    assert_eq!(home.cancelled(us, unwanted), (None, asked));
    for (order, how, why) in [
        (
            withdrawn,
            NotStarted::WorkloadWithdrawn,
            words::WORKLOAD_WITHDRAWN,
        ),
        (short, NotStarted::TimeOver, words::END_PASSED),
    ] {
        assert_eq!(never_started(&home.stage(order)), how);
        assert_eq!(home.state(us, order), OrderState::GivenUp { why });
    }

    // At the opening it asks and starts, and its worker is told of its end. A job that runs waits in no queue.
    assert_eq!(home.provider.asks(), []);
    while home.vault.now() < opening.0 + 7 * MINUTE {
        home.pass(1);
    }
    let [(_, told)] = &home.workers.starts()[..] else {
        panic!("one job was started");
    };
    assert_eq!((told.key, told.cutoff_at), (order, Some(end)));
    assert_eq!(home.waits(us, order), [false]);
    let seen = home.status(us, order);
    let left = end.0 - home.vault.now();
    assert_eq!(
        (seen.phase, seen.blocker, seen.remaining_ms),
        (StatusPhase::Running, None, Some(left))
    );

    // Its lead stops it, gracefully and then by force. The next process of the host still knows how, and the order
    // tells what ended it.
    for (kind, stops) in [
        (None, &[StopKind::Graceful][..]),
        (
            Some(StopKind::Force),
            &[StopKind::Graceful, StopKind::Force],
        ),
    ] {
        home.cancel(us, order, kind);
        assert_eq!(home.status(us, order).phase, StatusPhase::Stopping);
        home.pass(1);
        assert_eq!(home.stops(order), stops);
    }
    let rows = home.vault.rows_and_reopen().into_iter();
    let told = rows.filter(|(key, _)| key.table == window::FACTS);
    let told: Vec<_> = told.map(|(_, row)| row.read_in_form().ok()).collect();
    assert!(
        matches!(
            told[..],
            [Some(WindowFact::Deferred { until, .. }), Some(WindowFact::Opened { .. })]
                if until == opening
        ),
        "{told:?}"
    );
    home.workers.end(order, 137, &[]);
    home.pass(2);
    let Stage::Over {
        outcome: Outcome::Ran { exit, stopped, .. },
        ..
    } = home.stage(order)
    else {
        panic!("it ran and is over");
    };
    let force = Some(StopKind::Force);
    assert_eq!((exit, stopped), (Exit::Code(137), force));
    assert_eq!(home.cancelled(us, order), (force, force));

    // A job whose worker does not stop it in time is asked to stop by the pool.
    home.assign("r2");
    home.workers.show("r2", facts());
    let long = home.run(us, "too long", 8, direct("one"));
    for _ in 0..64 {
        if home.started().contains(&("r2".to_owned(), long)) {
            break;
        }
        home.pass(1);
    }
    assert!(
        home.started().contains(&("r2".to_owned(), long)),
        "the long job did not start on r2 within 64 ticks"
    );
    home.pass(19);
    assert_eq!(home.stops(long), []);
    home.pass(2);
    assert_eq!(home.stops(long), [StopKind::Graceful]);
}

/// The next process of the host takes up a job that has run for longer than a runner may be silent, and its worker does
/// not answer at first. The job runs on, and the time it held its card still counts from its start.
#[test]
fn reopened_old_job_survives_empty_status_read() {
    let (mut home, us) = Home::new(&["one"]);
    home.data_may_go("one", &[us]);
    home.provider.show(grant("one", 5_000));
    home.assign("r1");
    home.workers.show("r1", facts());
    let order = home.run(us, "old", 8, direct("one"));
    home.pass(12);
    let Stage::Started(run) = home.stage(order) else {
        panic!("it was started");
    };
    let age_ms = home.vault.now() - run.at.0;
    assert!(age_ms > 1_000 * Settings::default().heartbeat_silence_s);

    home.workers.hide("r1");
    home.vault.reopen();
    home.pass(1);
    assert_eq!(home.stage(order), Stage::Started(run));
    // The new process saw nothing there. It asked the worker to follow the job again, and not to stop it.
    let last = home.workers.exchanges().pop();
    assert!(matches!(last, Some(Exchange::Attached(_, job)) if job == order));
    assert_eq!(home.stops(order), []);

    home.workers.show("r1", facts());
    home.workers.end(order, 0, &[]);
    home.pass(2);
    let (exit, held_ms, ..) = ran(&home.stage(order));
    assert_eq!(exit, Exit::Code(0));
    assert!(held_ms > age_ms, "{held_ms} ms of more than {age_ms}");
}

/// A runtime of its own that came without a GPU is the last a job asks for, though its order waits for hours yet: the
/// next would lack one too, and cost units all the same.
#[test]
fn waiting_direct_order_stops_asking_after_no_gpu() {
    let (mut home, us) = Home::new(&["one"]);
    home.data_may_go("one", &[us]);
    home.provider.show(grant("one", 5_000));
    home.assign("r1");
    let mut bare = facts();
    bare.devices.clear();
    home.workers.show("r1", bare);
    let order = home.run(us, "no gpu", 8, direct("one"));

    // The pool asks an account once in ten minutes, so a second ask would have left by now.
    home.pass(30);
    let seen = home.booked(order);
    assert!(seen.booking.waits);
    assert_eq!(never_started(&seen.standing.stage), NotStarted::NoRuntime);
    assert_eq!(seen.standing.missed[0].why, Missed::NoGpu);
    let asks = home.provider.asks().len();
    assert_eq!((seen.standing.asks, asks), (1, 1));
}
