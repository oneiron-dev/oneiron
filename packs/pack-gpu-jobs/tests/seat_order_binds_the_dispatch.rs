//! Direct Gate calls on a private, rooted copy. No serving loop, device or network.
use core_gate::core_body::part_a::scope;
use core_gate::core_body::part_b::grant;
use core_gate::types::{CallAnswer, Receipt};
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, pack_holder, powers};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::{ActInput, FormNames};
use pack_gpu_jobs::{self as gpu, forms::*, kinds, verbs, words};
use pack_notes as notes;
use pack_tasks::{self as tasks, forms as task};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::Serialize;

fn id(text: &str) -> Id {
    Id::of(Purpose::new("gpu.test_seat"), &[text.as_bytes()])
}
/// The place of the work. Its relationship axis names no room: the return room is the one
/// `scope.make_room` makes here.
fn place() -> Place {
    Place {
        relationship: Axis::One(id("relationship axis")),
        ..Place::whole_world(id("work"))
    }
}
fn bytes<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}
fn frame(args: Vec<u8>) -> ActInput {
    ActInput {
        args,
        ..Default::default()
    }
}

fn installed() -> Vault {
    let mut v = Vault::open(
        Build::default()
            .with_pack(gpu::declaration(), gpu::body())
            .with_pack(tasks::declaration(), tasks::body())
            .with_pack(notes::declaration(), notes::body()),
    );
    v.install(&tasks::declaration());
    v.install(&notes::declaration());
    v.install(&gpu::declaration());
    v.never_ask_for_reversible_work();
    // The house Grant holds only what bound work reads: the two task reads and memory.read.
    v.give(
        pack_holder(&gpu::PACK),
        None,
        &[tasks::verbs::GET, tasks::verbs::BRIEF, powers::READ],
        Reach::At(place()),
    );
    v
}

fn give_task_reads(v: &mut Vault, who: LetIn) {
    v.give(
        Holder::person(who.person),
        None,
        &[tasks::verbs::GET, tasks::verbs::BRIEF],
        Reach::At(place()),
    );
}

/// A non-owner lead with scoped powers, and a narrow carrier: memory.read and
/// gpu.order.by_key, the two task reads when asked, and later gpu.order.place_bound.
fn seats(v: &mut Vault, task_reads: bool) -> (LetIn, LetIn, Id) {
    let lead = v.let_in("Lead", None);
    let carrier = v.let_in("Carrier", None);
    let reach = Reach::At(place());
    let lead_powers = [
        powers::READ,
        tasks::verbs::GET,
        tasks::verbs::BRIEF,
        tasks::verbs::DISPATCH,
        notes::verbs::CREATE,
        verbs::WORKLOAD_PIN,
        verbs::ORDER_AUTHORIZE,
        verbs::ORDER_READ,
        verbs::ORDER_BY_KEY,
        verbs::ORDER_BOUND,
    ];
    v.give(Holder::person(lead.person), None, &lead_powers, reach);
    v.give(
        Holder::person(carrier.person),
        None,
        &[powers::READ, verbs::ORDER_BY_KEY],
        reach,
    );
    if task_reads {
        give_task_reads(v, carrier);
    }
    let shown: grant::Shown = v.owner(grant::SHOW, &(), core_vault::log::log_place());
    let authority = shown
        .grants
        .into_iter()
        .find(|(g, _)| {
            g.holder == Holder::person(lead.person) && g.powers.contains(&verbs::ORDER_AUTHORIZE)
        })
        .unwrap()
        .0;
    assert_eq!(authority.reach, reach);
    (lead, carrier, authority.id.0)
}

/// A move on a roster by the Owner: it reads its place from the frame.
fn owner_move<T: Serialize>(v: &mut Vault, verb: Name, args: &T) -> Vec<u8> {
    let move_at = ActInput {
        place: Some(place()),
        ..frame(bytes(args))
    };
    done(v.owner_frame(verb.clone(), move_at, place()), &verb).0
}

/// The one room of the place, as `scope.make_room` returned it, with the lead in it now:
/// the lead's own `scope.read_rooms` shows it standing there.
fn room(v: &mut Vault, lead: LetIn) -> Id {
    let room: Id = decode(&owner_move(v, scope::MAKE_ROOM, &scope::Nothing));
    let add = scope::RoomAdd {
        room,
        who: lead.person.0,
        history: scope::History::Full,
        role: None,
    };
    owner_move(v, scope::ADD_TO_ROOM, &add);
    let rooms: Vec<scope::ScopeRoom> =
        v.done_by(Some(lead.key), scope::READ_ROOMS, &scope::Nothing, place());
    assert!(
        rooms
            .iter()
            .any(|seen| seen.room == room && seen.place == place() && seen.in_now)
    );
    assert_ne!(place().relationship, Axis::One(room));
    room
}

fn get(v: &mut Vault, lead: LetIn, args: Vec<u8>) -> Vec<u8> {
    done(
        v.call(Some(lead.key), tasks::verbs::GET, frame(args), place()),
        &tasks::verbs::GET,
    )
    .0
}

fn projection(v: &mut Vault, lead: LetIn, task: Id) -> (task::TaskSeen, Option<DispatchSeen>) {
    let plain = get(v, lead, bytes(&task::TaskRef { task }));
    let query = DispatchQuery {
        task,
        dispatch_view: true,
    };
    assert_eq!(
        bytes(&query),
        bytes(&task::DispatchQuery {
            task,
            dispatch_view: true
        })
    );
    let reply = get(v, lead, bytes(&query));
    let (prefix, len) = reply.split_last_chunk::<4>().unwrap();
    let (head, tail) = prefix.split_at(prefix.len() - u32::from_le_bytes(*len) as usize);
    assert_eq!(head, plain);
    let given: Option<task::DispatchSeen> = decode(tail);
    assert_eq!(bytes(&given), tail);
    (decode(head), decode(tail))
}

fn dispatch(v: &mut Vault, lead: LetIn, to: Id) -> DispatchSeen {
    let mut create = task::CreateArgs::line("Score a local answer");
    create.brief.objective = "Compare the two reports".into();
    let task::Created { task, .. } = v.owner(tasks::verbs::CREATE, &create, place());
    assert!(projection(v, lead, task).1.is_none());
    let dispatched: task::Dispatched = v.done_by(
        Some(lead.key),
        tasks::verbs::DISPATCH,
        &task::DispatchArgs {
            gives: vec![task::AssignArgs { task, to }],
        },
        place(),
    );
    assert_eq!(dispatched.moved[0].state, task::TaskState::Assigned);
    let (task_seen, assignment) = projection(v, lead, task);
    let seen = assignment.unwrap();
    assert_eq!(task_seen.attempt, None);
    assert_eq!(task_seen.assignee, Some(to));
    assert_eq!((seen.attempt, seen.by, seen.to), (None, lead.person.0, to));
    let brief: task::BriefSeen = v.done_by(
        Some(lead.key),
        tasks::verbs::BRIEF,
        &task::BriefRef { task, revision: 0 },
        place(),
    );
    assert_eq!(seen.digest, file_hash(&bytes(&brief.brief)));
    assert_eq!(seen.revision, brief.newest);
    assert!(seen.versions.windows(2).all(|pair| pair[0].0 < pair[1].0));
    assert!(seen.versions.iter().any(|(key, _)| key == &task_seen.key));
    assert!(
        seen.versions
            .iter()
            .any(|(key, _)| key.table == tasks::kinds::FACT
                && key.key.ends_with(&seen.given.to_stored()))
    );
    seen
}

fn note(v: &mut Vault, lead: LetIn, ticket: Id) -> Id {
    let text = format!("ticket:{}", ticket.to_hex());
    let args = notes::forms::CreateArgs {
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
    let made: notes::forms::Created =
        v.done_by(Some(lead.key), notes::verbs::CREATE, &args, place());
    made.note
}

/// The pin's own arguments name the job: each part one whole element, and each input its
/// name directly followed by its hash in lower-case hex. `spec` is the scope's own form.
fn pinned_args(parts: [&str; 4], inputs: &[(String, [u8; 32])]) -> Vec<String> {
    let mut args: Vec<String> = parts.map(String::from).to_vec();
    for (name, hash) in inputs {
        args.extend([name.clone(), hex::encode(hash)]);
    }
    args
}

struct CopyJob {
    v: Vault,
    lead: LetIn,
    carrier: LetIn,
    ticket: JobTicket,
    pin: WorkloadPin,
}

impl CopyJob {
    fn new(cpu: bool) -> Self {
        Self::seated(cpu, true)
    }

    fn seated(cpu: bool, task_reads: bool) -> Self {
        let mut v = installed();
        let (lead, carrier, grant) = seats(&mut v, task_reads);
        let room = room(&mut v, lead);
        let assignment = dispatch(&mut v, lead, carrier.person.0);
        let ticket = id("opaque ticket");
        let request = note(&mut v, lead, ticket);
        let target = ReturnPath {
            place: place(),
            lead: lead.person.0,
            carrier: carrier.person.0,
            room,
            request,
            task: assignment.task,
            dispatch: assignment.given,
            attempt: assignment.attempt,
            grant,
        };
        let entry = if cpu { "summarise" } else { "compare" };
        let inputs = if cpu {
            vec![("ledger".into(), file_hash(b"local rows"))]
        } else {
            vec![
                ("first".into(), file_hash(b"input one")),
                ("second".into(), file_hash(b"input two")),
            ]
        };
        let (model, revision, rule, output) = if cpu {
            ("ledger-reader", "local-3", "total", "totals.txt")
        } else {
            ("scorer", "local-1", "higher", "verdict.json")
        };
        let devices = if cpu {
            vec![]
        } else {
            vec![DeviceClaim {
                kind: Name::new("gpu"),
                count: 1,
                memory_mib: 512,
                features: vec![],
                sharing: Sharing::Exclusive,
            }]
        };
        let pin = WorkloadPin {
            spec: format!("the scope's own form of {entry}").into_bytes(),
            scope_form: Name::new("local"),
            args: pinned_args([entry, model, revision, rule], &inputs),
            request: Request {
                threads: 1,
                memory_mib: 512,
                disk_mib: 128,
                devices,
                ..Default::default()
            },
            network: NETWORK_NONE,
            require: vec![],
            outputs: vec![output.into()],
            retry_safe: false,
            resumable: false,
        };
        let (out, receipt) = done(
            v.call_as(&lead.key, verbs::WORKLOAD_PIN, &pin, place()),
            &verbs::WORKLOAD_PIN,
        );
        let WorkloadRef { workload } = decode(&out);
        let machines = if cpu { vec![receipt.machine] } else { vec![] };
        let order = PlaceArgs {
            workload,
            request: None,
            cutoff_ms: Some(1000),
            limits: Limits {
                machines,
                ..Default::default()
            },
            wishes: Wishes::default(),
            class: OrderClass::Normal,
            wait: if cpu {
                Wait::No
            } else {
                Wait::Until(Moment(v.now() + 60000))
            },
            retry_on: vec![],
            rent_from: None,
            after: None,
            output_to: Some(request),
        };
        let ticket = JobTicket {
            ticket,
            target,
            assignment,
            need: "Give the lead an auditable result".into(),
            prompt: entry.into(),
            difficulty: Difficulty::Easy,
            deliverable: output.into(),
            budget: 500,
            unit: "steps".into(),
            deadline: Moment(v.now() + 120000),
            entry: entry.into(),
            inputs,
            model: model.into(),
            revision: revision.into(),
            rule: rule.into(),
            verdict_file: output.into(),
            recipient: lead.person.0,
            order,
        };
        Self {
            v,
            lead,
            carrier,
            ticket,
            pin,
        }
    }

    fn grant_redemption(&mut self) {
        self.v.give(
            Holder::person(self.carrier.person),
            None,
            &[verbs::ORDER_PLACE_BOUND],
            Reach::At(place()),
        );
    }
    fn authorize(&mut self) -> Id {
        let (out, receipt) = done(
            self.v.call_as(
                &self.lead.key,
                verbs::ORDER_AUTHORIZE,
                &self.ticket,
                place(),
            ),
            &verbs::ORDER_AUTHORIZE,
        );
        assert_eq!(decode::<Id>(&out), self.ticket.ticket);
        assert!(receipt.under.contains(&self.ticket.target.grant));
        receipt.call.0
    }
    fn redemption(&self) -> Redemption {
        Redemption {
            ticket: self.ticket.ticket,
            request: self.ticket.target.request,
            expected: Some(self.ticket.clone()),
        }
    }
    fn deliver(&mut self, args: &Redemption) -> CallAnswer {
        self.v
            .call_as(&self.carrier.key, verbs::ORDER_PLACE_BOUND, args, place())
    }
    fn place(&mut self, args: &Redemption) -> (OrderOutcome, Receipt) {
        let (out, receipt) = done(self.deliver(args), &verbs::ORDER_PLACE_BOUND);
        assert_eq!(receipt.actor, Holder::person(self.carrier.person));
        assert_eq!(receipt.for_whom, receipt.actor);
        (decode(&out), receipt)
    }
    fn bound(&mut self, order: Id) -> BoundOrder {
        self.v.done_by(
            Some(self.lead.key),
            verbs::ORDER_BOUND,
            &OrderRef { order },
            place(),
        )
    }
    fn orders(&mut self) -> Vec<OrderListed> {
        self.v.owner(verbs::ORDER_LIST, &(), place())
    }
    fn revise(&mut self) -> task::Revised {
        let mut args = task::ReviseArgs::of(self.ticket.target.task);
        args.objective = Some("A different report".into());
        self.v.owner(tasks::verbs::REVISE, &args, place())
    }
}

fn denied(answer: CallAnswer, word: Name) {
    assert_eq!(refused(answer).word, word);
}

#[test]
fn dispatch_before_try() {
    let mut job = CopyJob::new(false);
    let task = job.ticket.target.task;
    let plain = bytes(&task::TaskRef { task });
    let ordinary = get(&mut job.v, job.lead, plain.clone());
    for suffix in [vec![0], vec![1, 0], vec![2]] {
        assert_eq!(
            get(&mut job.v, job.lead, [plain.clone(), suffix].concat()),
            ordinary
        );
    }
    let auth = job.authorize();
    job.grant_redemption();
    let (out, receipt) = job.place(&job.redemption());
    assert!(receipt.changed.iter().any(|key| key.table == kinds::ORDER));
    assert!(
        receipt
            .changed
            .iter()
            .any(|key| key.table == kinds::BINDING)
    );
    let bound = job.bound(out.order);
    assert_eq!(bound.ticket, job.ticket);
    assert_eq!(bound.authorised_by, auth);
    assert_eq!(bound.order.row.request, job.pin.request);
    assert_eq!(bound.order.row.output_to, Some(job.ticket.target.request));
    let (today, gift) = projection(&mut job.v, job.lead, task);
    assert_eq!(today.state, task::TaskState::Assigned);
    assert_eq!(gift, Some(bound.ticket.assignment));
}

// Two independent turns contend at the host's single writer. Both have already
// decided to deliver before either can see a receipt.
fn race(job: &mut CopyJob) -> [(OrderOutcome, Receipt); 2] {
    use std::sync::{Barrier, Mutex};
    let submit = Mutex::new(job);
    let start = Barrier::new(2);
    let send = || {
        let args = submit.lock().unwrap().redemption();
        start.wait();
        submit.lock().unwrap().place(&args)
    };
    std::thread::scope(|s| {
        let first = s.spawn(send);
        let second = send();
        [first.join().unwrap(), second]
    })
}

#[test]
fn redeem_once_across_turns() {
    let mut job = CopyJob::new(false);
    let auth = job.authorize();
    let args = job.redemption();
    denied(job.deliver(&args), core_grant::words::MISSING_POWER);
    job.grant_redemption();
    denied(
        job.v.call_as(
            &job.carrier.key,
            verbs::ORDER_AUTHORIZE,
            &job.ticket,
            place(),
        ),
        core_grant::words::MISSING_POWER,
    );
    denied(
        job.v.call_as(
            &job.carrier.key,
            verbs::ORDER_PLACE,
            &job.ticket.order,
            place(),
        ),
        core_grant::words::MISSING_POWER,
    );
    // While no order stands at the lead's request key every fault is an invalid binding.
    denied(
        job.v.owner_answer(verbs::ORDER_PLACE_BOUND, &args, place()),
        words::INVALID_BINDING,
    );
    let mut extra = bytes(&args);
    extra.extend(bytes(&vec![7u8]));
    denied(
        job.v.call(
            Some(job.carrier.key),
            verbs::ORDER_PLACE_BOUND,
            frame(extra),
            place(),
        ),
        words::INVALID_BINDING,
    );
    let mut changed = job.ticket.clone();
    changed.order.wishes.role = "different".into();
    let faults = [
        Redemption {
            ticket: id("unknown ticket"),
            ..args.clone()
        },
        Redemption {
            request: id("another request"),
            ..args.clone()
        },
        Redemption {
            expected: Some(changed.clone()),
            ..args.clone()
        },
    ];
    for fault in &faults {
        denied(job.deliver(fault), words::INVALID_BINDING);
    }
    assert!(job.orders().is_empty());
    let [(first, a), (second, b)] = race(&mut job);
    assert_eq!(first, second);
    assert_ne!(a.call, b.call);
    assert_eq!(
        a.changed
            .iter()
            .chain(&b.changed)
            .filter(|key| key.table == kinds::ORDER)
            .count(),
        1
    );
    job.v.reopen();
    let (again, retry) = job.place(&Redemption {
        expected: None,
        ..args.clone()
    });
    assert_eq!(first, again);
    assert!(!retry.changed.iter().any(|key| key.table == kinds::ORDER));
    assert_eq!(job.bound(first.order).authorised_by, auth);
    let orders = job.orders();
    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0].order, first.order);
    // Once the order stands, a different expected ticket names another order at that key.
    denied(
        job.deliver(&Redemption {
            expected: Some(changed.clone()),
            ..args
        }),
        words::KEY_OF_ANOTHER_ORDER,
    );
    denied(
        job.v
            .call_as(&job.lead.key, verbs::ORDER_AUTHORIZE, &changed, place()),
        words::KEY_OF_ANOTHER_ORDER,
    );
}

#[test]
fn frozen_after_revision() {
    let mut job = CopyJob::new(false);
    let auth = job.authorize();
    job.grant_redemption();
    let args = job.redemption();
    let (first, _) = job.place(&args);
    let before = job.bound(first.order);
    let revised = job.revise();
    assert_eq!(revised.revision, job.ticket.assignment.revision + 1);
    job.v.reopen();
    let (task, today) = projection(&mut job.v, job.lead, revised.task);
    assert_eq!(task.state, task::TaskState::Assigned);
    let today = today.unwrap();
    assert_ne!(before.ticket.assignment.digest, today.digest);
    assert_eq!(today.given, before.ticket.assignment.given);
    assert_eq!(job.place(&args).0, first);
    job.authorize();
    assert_eq!(job.bound(first.order), before);
    assert_eq!(before.authorised_by, auth);
    assert_eq!(before.ticket.inputs, job.ticket.inputs);
    let mut changed = job.ticket.clone();
    changed.assignment = today;
    denied(
        job.deliver(&Redemption {
            expected: Some(changed),
            ..args
        }),
        words::KEY_OF_ANOTHER_ORDER,
    );
    assert_eq!(job.orders().len(), 1);
}

#[test]
fn stale_before_redemption() {
    let mut job = CopyJob::new(false);
    job.grant_redemption();
    let mut wrong = job.ticket.clone();
    wrong.target.grant = id("not the basis");
    denied(
        job.v
            .call_as(&job.lead.key, verbs::ORDER_AUTHORIZE, &wrong, place()),
        words::INVALID_BINDING,
    );
    let mut wrong = job.ticket.clone();
    wrong.inputs[0].1 = file_hash(b"different bytes");
    denied(
        job.v
            .call_as(&job.lead.key, verbs::ORDER_AUTHORIZE, &wrong, place()),
        words::INVALID_BINDING,
    );
    // The id on the place's relationship axis is no room of the place.
    let mut wrong = job.ticket.clone();
    wrong.target.room = id("relationship axis");
    denied(
        job.v
            .call_as(&job.lead.key, verbs::ORDER_AUTHORIZE, &wrong, place()),
        words::INVALID_BINDING,
    );
    job.authorize();
    job.revise();
    denied(job.deliver(&job.redemption()), words::INVALID_BINDING);
    assert!(job.orders().is_empty());
}

#[test]
fn replaced_assignment_is_not_a_dispatch() {
    let mut job = CopyJob::new(true);
    job.grant_redemption();
    job.authorize();
    let task = job.ticket.assignment.task;
    let moved: task::Moved = job.v.owner(
        tasks::verbs::REASSIGN,
        &task::AssignArgs {
            task,
            to: job.lead.person.0,
        },
        place(),
    );
    assert_eq!(moved.state, task::TaskState::Assigned);
    assert!(projection(&mut job.v, job.lead, task).1.is_none());
    denied(job.deliver(&job.redemption()), words::INVALID_BINDING);
}

#[test]
fn carrier_needs_the_two_task_reads() {
    let mut job = CopyJob::seated(true, false);
    job.authorize();
    job.grant_redemption();
    let refusal = refused(job.deliver(&job.redemption()));
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER);
    assert!(job.orders().is_empty());
    // No notes power under the carrier: the two task reads are all it lacked.
    give_task_reads(&mut job.v, job.carrier);
    let (placed, _) = job.place(&job.redemption());
    assert_eq!(job.orders().len(), 1);
    assert_eq!(job.bound(placed.order).ticket, job.ticket);
}

#[test]
fn local_cpu_order() {
    let mut job = CopyJob::new(true);
    job.authorize();
    job.grant_redemption();
    let (first, receipt) = job.place(&job.redemption());
    let key: CallerKey = job.ticket.target.request.to_stored().to_vec();
    let found: OrderFound = job
        .v
        .done_by(Some(job.lead.key), verbs::ORDER_BY_KEY, &key, place());
    let other: OrderFound =
        job.v
            .done_by(Some(job.carrier.key), verbs::ORDER_BY_KEY, &key, place());
    assert_eq!(other, None);
    let order_ref = OrderRef { order: first.order };
    let order: OrderSeen =
        job.v
            .done_by(Some(job.lead.key), verbs::ORDER_READ, &order_ref, place());
    assert_eq!(found, Some(order.clone()));
    assert_eq!(job.bound(first.order).order, order);
    assert_eq!(order.row.limits.machines, vec![receipt.machine]);
    assert!(order.row.request.devices.is_empty());
    assert_eq!(order.row.network, NETWORK_NONE);
    assert_eq!(order.row.rent_from, None);
    denied(
        job.v.owner_answer(verbs::ORDER_BOUND, &order_ref, place()),
        words::INVALID_BINDING,
    );
    // Even with general placement power a caller cannot repurpose a reserved key.
    job.v.give(
        Holder::person(job.lead.person),
        None,
        &[verbs::ORDER_PLACE],
        Reach::At(place()),
    );
    let mut ordinary = bytes(&job.ticket.order);
    ordinary.extend(bytes(&key));
    denied(
        job.v.call(
            Some(job.lead.key),
            verbs::ORDER_PLACE,
            frame(ordinary),
            place(),
        ),
        words::KEY_OF_ANOTHER_ORDER,
    );
    let separate: OrderOutcome = job.v.done_by(
        Some(job.lead.key),
        verbs::ORDER_PLACE,
        &job.ticket.order,
        place(),
    );
    assert_ne!(first.order, separate.order);
}

/// The public surface and old frames stand: every declared form is walked, and an
/// ordinary keyed order placed by the old frame reads back after a reopen and replays
/// unchanged. A redemption at a key an ordinary order holds names another order.
#[test]
fn ordinary_frames_read_back() {
    let mut forms = FormNames::default();
    gpu::forms(&mut forms);
    forms.against(&gpu::declaration()).unwrap();
    let mut job = CopyJob::new(true);
    let pin = WorkloadPin {
        spec: b"original scope bytes".to_vec(),
        scope_form: Name::new("host"),
        args: vec![],
        request: Request::default(),
        network: NETWORK_NONE,
        require: vec![],
        outputs: vec![],
        retry_safe: false,
        resumable: false,
    };
    let WorkloadRef { workload } = job.v.owner(verbs::WORKLOAD_PIN, &pin, place());
    let args = PlaceArgs {
        workload,
        request: None,
        cutoff_ms: None,
        limits: Limits::default(),
        wishes: Wishes::default(),
        class: OrderClass::Normal,
        wait: Wait::Open,
        retry_on: vec![],
        rent_from: None,
        after: None,
        output_to: None,
    };
    let key = b"old order".to_vec();
    let raw = frame([bytes(&args), bytes(&key)].concat());
    let out = done(
        job.v.owner_frame(verbs::ORDER_PLACE, raw.clone(), place()),
        &verbs::ORDER_PLACE,
    )
    .0;
    let order_ref = OrderRef {
        order: decode::<OrderOutcome>(&out).order,
    };
    let before: OrderSeen = job.v.owner(verbs::ORDER_READ, &order_ref, place());
    job.v.reopen();
    let after: OrderFound = job.v.owner(verbs::ORDER_BY_KEY, &key, place());
    assert_eq!(after, Some(before));
    assert_eq!(
        done(
            job.v.owner_frame(verbs::ORDER_PLACE, raw, place()),
            &verbs::ORDER_PLACE
        )
        .0,
        out
    );
    denied(
        job.v.owner_answer(verbs::ORDER_BOUND, &order_ref, place()),
        words::INVALID_BINDING,
    );
    // The lead's own ordinary order at the request key: the ticket cannot take that key.
    job.v.give(
        Holder::person(job.lead.person),
        None,
        &[verbs::ORDER_PLACE],
        Reach::At(place()),
    );
    let mut ordinary = bytes(&job.ticket.order);
    ordinary.extend(bytes(&job.ticket.target.request.to_stored().to_vec()));
    done(
        job.v.call(
            Some(job.lead.key),
            verbs::ORDER_PLACE,
            frame(ordinary),
            place(),
        ),
        &verbs::ORDER_PLACE,
    );
    denied(
        job.v
            .call_as(&job.lead.key, verbs::ORDER_AUTHORIZE, &job.ticket, place()),
        words::KEY_OF_ANOTHER_ORDER,
    );
}

#[test]
fn replacement_grant_is_not_the_recorded_basis() {
    let mut job = CopyJob::new(false);
    job.authorize();
    let revoke = core_grant::fold::TakeBack {
        grant: core_grant::GrantId(job.ticket.target.grant),
    };
    let result = job
        .v
        .owner_answer(grant::TAKE_BACK, &revoke, core_vault::log::log_place());
    job.v.done_or_confirmed(result, &grant::TAKE_BACK);
    job.v.give(
        Holder::person(job.lead.person),
        None,
        &[verbs::ORDER_AUTHORIZE, powers::READ],
        Reach::At(place()),
    );
    denied(
        job.v
            .call_as(&job.lead.key, verbs::ORDER_AUTHORIZE, &job.ticket, place()),
        words::INVALID_BINDING,
    );
}

#[test]
fn accepting_changes_the_dispatch_snapshot_not_the_giver() {
    let mut job = CopyJob::new(true);
    job.grant_redemption();
    job.authorize();
    let task = job.ticket.target.task;
    job.v.give(
        Holder::person(job.carrier.person),
        None,
        &[tasks::verbs::ACCEPT],
        Reach::At(place()),
    );
    let taken: task::Moved = job.v.done_by(
        Some(job.carrier.key),
        tasks::verbs::ACCEPT,
        &task::TaskRef { task },
        place(),
    );
    let (seen, now) = projection(&mut job.v, job.lead, task);
    let now = now.unwrap();
    assert_eq!(seen.state, task::TaskState::Taken);
    assert_eq!(now.attempt, Some(taken.attempt.unwrap()));
    assert_eq!(now.given, job.ticket.assignment.given);
    assert_eq!(now.by, job.ticket.target.lead);
    assert_ne!(now.versions, job.ticket.assignment.versions);
    denied(job.deliver(&job.redemption()), words::INVALID_BINDING);
    // A second request for this try has a ticket and key of its own: no conflict.
    job.ticket.ticket = id("during first try");
    let request = note(&mut job.v, job.lead, job.ticket.ticket);
    job.ticket.order.output_to = Some(request);
    job.ticket.target.request = request;
    job.ticket.assignment = now;
    denied(
        job.v
            .call_as(&job.lead.key, verbs::ORDER_AUTHORIZE, &job.ticket, place()),
        words::INVALID_BINDING,
    );
    job.ticket.target.attempt = taken.attempt;
    job.authorize();
    let (out, _) = job.place(&job.redemption());
    assert_eq!(job.bound(out.order).ticket.target.attempt, taken.attempt);
    assert_eq!(projection(&mut job.v, job.lead, task).0, seen);
}
