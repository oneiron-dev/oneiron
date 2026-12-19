//! A temporary peer observed through the real pack. The only stand-ins are its two ports.
use core_gate::core_body::part_b::machine::{self, MachineArgs, MachineSeen, ShowLinkArgs};
use core_gate::open::Start;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::{Batch, BlobHash, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, PortAnswer, PortCall, Undo, VerbDecl, Version,
};
use pack_gpu_jobs::declaration::UNIT_OF_PAYER;
use pack_gpu_jobs::forms::{names as form, *};
use pack_gpu_jobs::{body, declaration, jobs, keys, ports, scope_bounds, verbs, words};
use proofs_host::{Build, Machine, Unit, UnitClass, Vault, decode, done, refused};
use serde::Serialize;
use std::process::Command;
use std::sync::{Arc, Mutex};

const FILLER: Name = Name::new("test-lane");
const EFFECT: Name = Name::new("test-lane.run");
const RENTAL: Name = Name::new("test-lane.rental");
const TELL: Name = Name::new("test-lane.tell");
const ROLE: &str = "training";
const BYTES: &[u8] = b"finished";

fn id(text: &str) -> Id {
    Id::of(Purpose::new("test-lane.id"), &[text.as_bytes()])
}

fn place() -> Place {
    Place::whole_world(id("project world"))
}

fn pack() -> Declaration {
    let mut d = Declaration::new(FILLER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_filled = vec![ports::SCOPE, ports::RENT];
    d.kinds = vec![KindDecl::new(RENTAL, RENTAL, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: EFFECT,
        guarded: false,
    }];
    let write = |name, input, output| {
        VerbDecl::write(
            name,
            input,
            output,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[EFFECT],
        )
    };
    d.jobs = vec![
        JobDecl::new(TELL, When::Every { period_ms: 30_000 })
            .may_be_taken_again()
            .under_power(TELL),
    ];
    d.verbs = vec![
        write(TELL, form::NOTHING, form::NOTHING)
            .calling(ports::RENT, ports::RENT_UP_TOLD)
            .calling(ports::RENT, ports::RENT_REPORT),
        VerbDecl::read(
            Name::new("test-lane.describe"),
            form::NOTHING,
            form::SCOPE_FACTS,
        )
        .filling(ports::SCOPE, ports::SCOPE_DESCRIBE),
        write(
            Name::new("test-lane.launch"),
            form::SCOPE_LAUNCH,
            form::SCOPE_STATE,
        )
        .filling(ports::SCOPE, ports::SCOPE_LAUNCH),
        VerbDecl::read(
            Name::new("test-lane.status"),
            form::SCOPE_KEY,
            form::SCOPE_STATE,
        )
        .filling(ports::SCOPE, ports::SCOPE_LOOK_UP),
        VerbDecl::read(
            Name::new("test-lane.output"),
            form::SCOPE_OUTPUT_ASK,
            form::SCOPE_OUTPUT_BYTES,
        )
        .filling(ports::SCOPE, ports::SCOPE_OUTPUT),
        VerbDecl::read(
            Name::new("test-lane.quote"),
            form::RENT_QUOTE_ASK,
            form::RENT_TERMS,
        )
        .filling(ports::RENT, ports::RENT_QUOTE),
        write(Name::new("test-lane.up"), form::RENT_UP, form::RENT_STATE)
            .filling(ports::RENT, ports::RENT_UP),
        VerbDecl::read(
            Name::new("test-lane.lookup"),
            form::RENT_LOOK_UP,
            form::RENT_STATE,
        )
        .filling(ports::RENT, ports::RENT_LOOK_UP),
    ];
    d.grant_asked.powers = d.verbs.iter().map(|v| v.name.clone()).collect();
    d
}

#[derive(Default)]
struct Provider {
    machine: Option<Id>,
    launches: Vec<Id>,
    status: Option<ScopeState>,
    recovered: Option<Id>,
    sweep: Option<RentReport>,
    output_ready: bool,
    retained: Vec<Id>,
    box_id: Option<Id>,
    term: Option<(bool, u64, Moment)>,
    gone: bool,
    quiet: bool,
}

fn bytes(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

impl Provider {
    fn describe(&self) -> ScopeFacts {
        let running = if !self.quiet && matches!(self.status, Some(ScopeState::Running { .. })) {
            vec![RunningHere {
                key: *self.launches.last().unwrap(),
                cutoff_at: None,
            }]
        } else {
            vec![]
        };
        ScopeFacts {
            machine: self.machine.unwrap(),
            scopes: vec![FILLER],
            bounds: REQUIRE_DEFAULT
                .iter()
                .chain(scope_bounds::MINIMUM_CONTRACT)
                .cloned()
                .collect(),
            tools: vec![],
            warm: vec![],
            devices: vec![],
            threads_total: 2,
            threads_free: 2,
            memory_total_mib: 64,
            memory_free_mib: 64,
            disk_free_mib: 512,
            running,
            ended: self.retained.clone(),
            ready: true,
            drained_since: None,
        }
    }

    fn lookup(&self, ask: RentLookUp) -> Vec<u8> {
        assert_eq!(self.box_id, Some(ask.key));
        if self.gone {
            return bytes(&RentState::Gone {
                billed_ms: Some(10_000),
            });
        }
        let mut out = bytes(&RentState::Up {
            resource: "resource-only".into(),
            rate: 1,
            machine: self.machine,
        });
        if let Some(term) = self.term {
            out.extend(bytes(&term));
        }
        out
    }

    fn tell(&self, core: &dyn CoreCalls, view: &dyn View) {
        let Some(key) = self.box_id else { return };
        let row = view.get(&RowKey::by_id(RENTAL, key)).unwrap();
        if let Some(report) = &self.sweep {
            let port = PortCall::new(ports::RENT, ports::RENT_REPORT)
                .filled_by(pack_gpu_jobs::PACK)
                .at(row.place);
            let reply = core.call_port(&port, &bytes(report), None);
            assert!(matches!(reply, PortAnswer::Answered(_)), "{reply:?}");
            return;
        }
        let port = PortCall::new(ports::RENT, ports::RENT_UP_TOLD)
            .filled_by(pack_gpu_jobs::PACK)
            .at(row.place);
        let told = UpTold {
            key,
            sent: true,
            word: String::new(),
            not_confirmed: false,
        };
        let reply = core.call_port(&port, &bytes(&told), None);
        assert!(matches!(reply, PortAnswer::Answered(_)), "{reply:?}");
    }
}

struct StandIn(Arc<Mutex<Provider>>);

impl CompiledBody for StandIn {
    fn pin(&self) -> Pin {
        pack().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let data = decode::<ActInput>(input).args;
        let mut p = self.0.lock().unwrap();
        let mut batch = Batch::new();
        let output = match name.as_str() {
            "test-lane.describe" => bytes(&p.describe()),
            "test-lane.launch" => {
                p.launches.push(decode::<ScopeLaunch>(&data).key);
                let running = ScopeState::Running { cutoff_at: None };
                p.status = Some(running.clone());
                bytes(&running)
            }
            "test-lane.status" => {
                let key = decode::<ScopeKey>(&data).key;
                if p.launches.contains(&key) || p.recovered == Some(key) {
                    bytes(p.status.as_ref().unwrap())
                } else {
                    bytes(&ScopeState::NotKnown)
                }
            }
            "test-lane.output" if p.output_ready => BYTES.to_vec(),
            "test-lane.output" => return Err(Refusal::new(words::NO_SCOPE, "not available yet")),
            "test-lane.quote" => bytes(&RentTerms {
                class: "one".into(),
                region: "local".into(),
                rate: 1,
                startup_ms: 1000,
                teardown_ms: 1000,
                rounding_ms: 1000,
                provider_ends_box: true,
                quoted_at: cx.at,
                kept_disk_rate: None,
            }),
            "test-lane.up" => {
                let key = decode::<RentUp>(&data).key;
                p.box_id = Some(key);
                batch = batch.put(Draft::of(
                    RowKey::by_id(RENTAL, key),
                    RENTAL,
                    cx.place,
                    &key,
                ));
                bytes(&RentState::Asked)
            }
            "test-lane.tell" => {
                p.tell(core, view);
                vec![]
            }
            "test-lane.lookup" => p.lookup(decode(&data)),
            _ => panic!("unexpected provider call {name}"),
        };
        Ok(Answer {
            batch,
            output,
            ..Default::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        unreachable!()
    }
}

fn set(v: &mut Vault, key: Name, value: Value) {
    let answer = v.set(None, key, value);
    v.done_or_confirmed(answer, &Name::new("setting.set"));
}

fn switch(v: &mut Vault, state: &'static str) {
    set(v, keys::MACHINE_EXECUTION, Value::Name(Name::new(state)));
}

fn pair(v: &mut Vault, peer: &mut proofs_host::Host) -> Id {
    let at = core_vault::log::log_place();
    let job = (id("lane"), Moment(v.now() + 3_600_000));
    let link = ShowLinkArgs {
        reach: Reach::At(place()),
        answer: None,
        temporary: Some(decode(&bytes(&job))),
    };
    let offer = v.owner(machine::SHOW_LINK, &link, at);
    let response = peer.answer_pairing(&offer).unwrap();
    let joined: Id = v.owner(machine::REDEEM, &response, at);
    assert_eq!(joined, peer.gate().machine());
    joined
}

fn machines(v: &mut Vault) -> Vec<MachineSeen> {
    v.owner(machine::READ, &(), core_vault::log::log_place())
}

fn admission(v: &mut Vault, machine: Id) -> LaneAdmission {
    v.owner(verbs::MACHINE_ADMISSION, &(machine, ROLE, place()), place())
}

fn tick(v: &mut Vault) {
    let tick = v.tick_after(31_000);
    assert!(tick.refused.is_empty(), "{:?}", tick.refused);
}

fn run(v: &mut Vault, job: Name) -> PassReport {
    v.owner(job, &(), place())
}

fn pin(v: &mut Vault, at: Place, threads: u32) -> Id {
    let workload = WorkloadPin {
        spec: b"train".to_vec(),
        scope_form: FILLER,
        args: vec![],
        request: Request {
            threads,
            ..Default::default()
        },
        network: NETWORK_NONE,
        require: vec![],
        outputs: vec!["result".into()],
        retry_safe: false,
        resumable: false,
    };
    let pinned: WorkloadRef = v.owner(verbs::WORKLOAD_PIN, &workload, at);
    pinned.workload
}

fn order_args(workload: Id, rent_from: Option<Id>) -> PlaceArgs {
    PlaceArgs {
        workload,
        request: None,
        cutoff_ms: rent_from.map(|_| 600_000),
        limits: Limits::default(),
        wishes: Wishes {
            role: ROLE.into(),
            ..Default::default()
        },
        class: OrderClass::Normal,
        wait: Wait::Open,
        retry_on: vec![],
        rent_from,
        after: None,
        output_to: None,
    }
}

fn order(v: &mut Vault, workload: Id, rent_from: Option<Id>) -> Id {
    let args = order_args(workload, rent_from);
    let outcome: OrderOutcome = v.owner(verbs::ORDER_PLACE, &args, place());
    outcome.order
}

fn work_roles(v: &mut Vault, roles: &[&str]) {
    let roles = roles.iter().map(|role| Value::Text(role.to_string()));
    set(v, keys::MACHINE_WORK_ROLES, Value::List(roles.collect()));
}

fn entries(v: &mut Vault, machine: Id, pins: &[Id]) {
    let key = format!("{}/{ROLE}", machine.to_hex());
    let values = Value::List(pins.iter().map(|id| Value::Text(id.to_hex())).collect());
    set(v, keys::LANE_ENTRIES, Value::Map([(key, values)].into()));
}

fn admission_changes(v: &mut Vault, p: &Mutex<Provider>, m: Id, w: Id) {
    let narrow = Place {
        facet: Axis::One(id("facet")),
        ..place()
    };
    let elsewhere = pin(v, narrow, 1);
    let too_big = pin(v, place(), 3);
    work_roles(v, &["inference"]);
    switch(v, "on");
    run(v, jobs::LOOP_SERVE);
    let on = admission(v, m);
    assert!(on.allowed.is_empty());
    assert!(
        on.epoch.is_some() && on.ack == on.epoch,
        "the pass ran under this revision"
    );
    entries(v, m, &[w, elsewhere, too_big]);
    assert!(
        admission(v, m).allowed.is_empty(),
        "a role this machine does not take"
    );
    // An empty work_roles list authorises no lane role.
    work_roles(v, &[]);
    run(v, jobs::LOOP_SERVE);
    assert!(admission(v, m).allowed.is_empty());
    work_roles(v, &[ROLE]);
    run(v, jobs::LOOP_SERVE);
    let admitted = admission(v, m);
    let reserve = Value::Map([("threads".into(), Value::Int(2))].into());
    set(v, keys::MACHINE_KEEP_FREE, reserve);
    assert!(
        admission(v, m).allowed.is_empty(),
        "honour the tighter ceiling immediately"
    );
    let huge = Value::Int(i64::from(u32::MAX) + 1);
    let reserve = Value::Map([("threads".into(), huge)].into());
    set(v, keys::MACHINE_KEEP_FREE, reserve);
    assert!(admission(v, m).allowed.is_empty(), "no wrap to zero");
    set(v, keys::MACHINE_KEEP_FREE, Value::Map(Default::default()));
    set(v, keys::SCOPE_FILLED_BY, Value::Text(String::new()));
    assert!(
        admission(v, m).allowed.is_empty(),
        "an advert alone is not a scope"
    );
    set(
        v,
        keys::SCOPE_FILLED_BY,
        Value::Text("another-scope".into()),
    );
    assert!(
        admission(v, m).allowed.is_empty(),
        "a different filler did not make this offer"
    );
    set(v, keys::SCOPE_FILLED_BY, Value::Text(FILLER.to_string()));
    assert_eq!(admitted.allowed, [w], "{admitted:?}");
    let wrong: LaneAdmission = v.owner(verbs::MACHINE_ADMISSION, &(m, "other", place()), place());
    assert!(wrong.allowed.is_empty());
    refused(v.owner_answer(verbs::MACHINE_ADMISSION, &(m, ROLE, narrow), place()));
    refused(v.owner_answer(verbs::MACHINE_ADMISSION, &(m, ROLE, place(), 1u8), place()));
    let member = v.let_in("Bea", Some(place()));
    refused(v.call_as(
        &member.key,
        verbs::MACHINE_ADMISSION,
        &(m, ROLE, place()),
        place(),
    ));

    let member_id = core_pack_api::decls::grant::Holder::person(member.person);
    v.give(
        member_id,
        None,
        &[verbs::MACHINE_ADMISSION],
        Reach::At(place()),
    );
    let by_member = v.call_as(
        &member.key,
        verbs::MACHINE_ADMISSION,
        &(m, ROLE, place()),
        place(),
    );
    assert_eq!(refused(by_member).word, words::NOT_ISSUER);
    // A request can be smaller than its pin. That cannot turn an excluded digest
    // into an eligible lane entry. Nor can a wider order name a narrower pin.
    let small = PlaceArgs {
        request: Some(Request {
            threads: 1,
            ..Default::default()
        }),
        wait: Wait::No,
        ..order_args(too_big, None)
    };
    let _: OrderOutcome = v.owner(verbs::ORDER_PLACE, &small, place());
    let wrong_place = PlaceArgs {
        wait: Wait::No,
        ..order_args(elsewhere, None)
    };
    let _: OrderOutcome = v.owner(verbs::ORDER_PLACE, &wrong_place, place());
    assert!(run(v, jobs::LOOP_PLACE).placed.is_empty());
    // Pausing serving with an empty scope filler lets placing use the still-fresh advert;
    // revoking the pin before serving resumes still blocks launch at zero seconds.
    set(v, keys::SCOPE_FILLED_BY, Value::Text(String::new()));
    let queued = order(v, w, None);
    tick(v);
    let placed_read: OrderSeen = v.owner(verbs::ORDER_READ, &OrderRef { order: queued }, place());
    assert_eq!(placed_read.state.state, OrderState::Placed { n: 1 });
    assert!(placed_read.attempts.is_empty());
    entries(v, m, &[]);
    set(v, keys::SCOPE_FILLED_BY, Value::Text(FILLER.to_string()));
    tick(v);
    assert!(
        p.lock().unwrap().launches.is_empty(),
        "a fresh offer is not permission"
    );
    let read: OrderSeen = v.owner(verbs::ORDER_READ, &OrderRef { order: queued }, place());
    assert_eq!(read.attempts[0].1.end.as_ref().unwrap().occupied_ms, 0);
    // A closed lane blocks the start; the order is back among the waiting, not given up.
    assert!(run(v, jobs::LOOP_PLACE).placed.is_empty());
    let read: OrderSeen = v.owner(verbs::ORDER_READ, &OrderRef { order: queued }, place());
    assert!(
        matches!(read.state.state, OrderState::Open { .. }),
        "{:?}",
        read.state
    );
}

// The scope took the key while cut off; only its status knows the outcome.
fn recovered_key(v: &mut Vault, p: &Mutex<Provider>, m: Id, w: Id) {
    entries(v, m, &[w]);
    let id = order(v, w, None);
    assert_eq!(run(v, jobs::LOOP_PLACE).placed, [(id, 1, m)]);
    let read = |v: &mut Vault| -> OrderSeen {
        v.owner(verbs::ORDER_READ, &OrderRef { order: id }, place())
    };
    let key = read(v).placements[0].1.key;
    let end = End {
        cause: words::EXITED,
        occupied_ms: 81,
        exit: Some(0),
        checkpoint: None,
    };
    p.lock().unwrap().recovered = Some(key);
    p.lock().unwrap().retained.push(key);
    p.lock().unwrap().status = Some(ScopeState::Ended {
        end: end.clone(),
        outputs: vec![],
    });
    entries(v, m, &[]);
    assert!(run(v, jobs::LOOP_SERVE).launched.is_empty());
    assert_eq!(read(v).attempts[0].1.end, Some(end));
    assert_eq!(admission(v, m).outputs_pending, 0);
    p.lock().unwrap().retained.clear();
    assert!(p.lock().unwrap().launches.is_empty());
}

// A drain and a cancel stop a placement this machine never launched: it ends at zero
// seconds, and the order closes. Nothing of it is left to block retirement.
fn cancel_untaken(v: &mut Vault, p: &Mutex<Provider>, m: Id, w: Id) {
    entries(v, m, &[w]);
    let order = order(v, w, None);
    assert_eq!(run(v, jobs::LOOP_PLACE).placed, [(order, 1, m)]);
    switch(v, "draining");
    let cancel = CancelArgs {
        order,
        why: words::STOPPED,
        key: None,
    };
    let _: OrderOutcome = v.owner(verbs::ORDER_CANCEL, &cancel, place());
    assert!(run(v, jobs::LOOP_SERVE).launched.is_empty());
    run(v, jobs::LOOP_PLACE);
    let read: OrderSeen = v.owner(verbs::ORDER_READ, &OrderRef { order }, place());
    assert_eq!(read.attempts[0].1.end.as_ref().unwrap().occupied_ms, 0);
    assert_eq!(read.state.state, OrderState::Cancelled);
    let stopped = admission(v, m);
    assert_eq!(stopped.ack, stopped.epoch);
    assert_eq!((stopped.active, stopped.unconfirmed), (0, 0));
    assert!(p.lock().unwrap().launches.is_empty());
    switch(v, "on");
    run(v, jobs::LOOP_SERVE);
}

fn drain(v: &mut Vault, p: &Mutex<Provider>, m: Id, w: Id) {
    entries(v, m, &[w]);
    let running = order(v, w, None);
    assert_eq!(run(v, jobs::LOOP_PLACE).placed, [(running, 1, m)]);
    assert_eq!(run(v, jobs::LOOP_SERVE).launched, [(running, 1)]);
    let seen: OrderSeen = v.owner(verbs::ORDER_READ, &OrderRef { order: running }, place());
    assert_eq!(seen.attempts[0].1.phase, AttemptPhase::Running);
    assert_eq!(admission(v, m).active, 1);
    // The scope may report no running process while the key has no end yet.
    p.lock().unwrap().quiet = true;
    assert!(run(v, jobs::LOOP_SERVE).launched.is_empty());
    let quiet = admission(v, m);
    assert_eq!((quiet.active, quiet.unconfirmed), (1, 0), "still visible");
    p.lock().unwrap().quiet = false;
    let queued = order(v, w, None);
    assert_eq!(run(v, jobs::LOOP_PLACE).placed, [(queued, 1, m)]);
    switch(v, "draining");
    let before = admission(v, m);
    assert!(before.draining && before.allowed.is_empty() && before.ack.is_none());
    order(v, w, None);
    assert!(run(v, jobs::LOOP_PLACE).placed.is_empty());
    p.lock().unwrap().status = Some(ScopeState::CannotTell);
    assert!(run(v, jobs::LOOP_SERVE).launched.is_empty());
    let first = admission(v, m);
    assert!(first.epoch.is_some());
    assert_eq!(first.epoch, first.ack);
    assert_eq!(first.unconfirmed, 1, "the old key has no end yet");
    assert_eq!(first.active, 0, "the declined start is no obligation");
    set(
        v,
        keys::SCOPE_FILLED_BY,
        Value::Text("another-scope".into()),
    );
    assert!(
        admission(v, m).ack.is_none(),
        "not this scope's observation"
    );
    set(v, keys::SCOPE_FILLED_BY, Value::Text(FILLER.to_string()));
    assert_eq!(p.lock().unwrap().launches.len(), 1);
    switch(v, "on");
    switch(v, "draining");
    let second = admission(v, m);
    assert_ne!(second.epoch, first.epoch);
    assert!(second.ack.is_none());
    p.lock().unwrap().status = Some(ScopeState::Ended {
        end: End {
            cause: words::EXITED,
            occupied_ms: 77,
            exit: Some(0),
            checkpoint: None,
        },
        outputs: vec![ScopeOutput {
            name: "result".into(),
            hash: BlobHash::of(BYTES),
            bytes: BYTES.len() as u64,
        }],
    });
    // Let the vault-wide serving job acknowledge this epoch and collect the old key.
    tick(v);
    let pending = admission(v, m);
    assert_eq!(pending.ack, second.epoch);
    assert_eq!(pending.outputs_pending, 1);
    assert_eq!(pending.active, 0);
    p.lock().unwrap().output_ready = true;
    tick(v);
    run(v, jobs::LOOP_PLACE);
    let read: OrderSeen = v.owner(verbs::ORDER_READ, &OrderRef { order: running }, place());
    assert_eq!(read.state.state, OrderState::Done);
    assert_eq!(read.outputs[0].2.hash, BlobHash::of(BYTES));
    assert_eq!(read.attempts[0].1.end.as_ref().unwrap().occupied_ms, 77);
    assert_eq!(p.lock().unwrap().launches, [read.attempts[0].1.key]);
}

fn rental(v: &mut Vault, p: &Mutex<Provider>, m: Id, w: Id) {
    let payer = v.owner_person();
    let line = v.open_line_with_cap(
        payer,
        Unit::new(UnitClass::Cash, UNIT_OF_PAYER),
        place(),
        100_000,
    );
    let account = id("account");
    let key = format!("{FILLER}/{}", account.to_hex());
    let lines = Value::List(vec![Value::Text(line.0.to_hex())]);
    set(v, keys::RENT_ACCOUNTS, Value::Map([(key, lines)].into()));
    let members = machines(v);
    let rent = |v: &mut Vault| {
        let args = RentArgs {
            order: order(v, w, Some(line.0)),
            n: 1,
            provider: FILLER,
            account,
            class: "one".into(),
            region: "local".into(),
        };
        let quote: BoxQuote = v.owner(verbs::BOX_QUOTE, &args, place());
        let frame = ActInput {
            payer: Some(line.0),
            amount: Some(quote.amount),
            args: bytes(&args),
            ..Default::default()
        };
        done(
            v.owner_frame(verbs::BOX_RENT, frame, place()),
            &verbs::BOX_RENT,
        );
    };
    rent(v);
    assert_eq!(
        admission(v, m).accounting_pending,
        1,
        "create still outstanding"
    );
    tick(v);
    run(v, jobs::LOOP_PLACE);
    let up = admission(v, m);
    assert_eq!(up.accounting_pending, 1);
    assert!(up.expiry.is_none());
    let long = Moment(v.now() + 500_000);
    let short = Moment(v.now() + 200_000);
    for (observation, expected) in [
        ((true, 2, long), (2, long)),
        ((false, 4, short), (2, long)),
        ((true, 3, short), (3, short)),
        ((true, 2, long), (3, short)),
        ((true, 3, long), (3, short)),
    ] {
        p.lock().unwrap().term = Some(observation);
        run(v, jobs::LOOP_PLACE);
        let term = admission(v, m).expiry.unwrap();
        assert_eq!((term.revision, term.expires_at), expected);
    }
    assert_eq!(machines(v), members);
    p.lock().unwrap().gone = true;
    run(v, jobs::LOOP_PLACE);
    assert_eq!(admission(v, m).accounting_pending, 0);

    // A negative observation before any Up or create callback cannot release the box.
    // Once the provider confirms Up, revisions advance and a later Gone settles it.
    rent(v);
    p.lock().unwrap().gone = true;
    run(v, jobs::LOOP_PLACE);
    assert_eq!(admission(v, m).accounting_pending, 1);
    p.lock().unwrap().gone = false;
    p.lock().unwrap().term = Some((true, 1, short));
    run(v, jobs::LOOP_PLACE);
    let pending = admission(v, m);
    assert_eq!(pending.accounting_pending, 1);
    assert_eq!(pending.expiry.unwrap().revision, 1);
    p.lock().unwrap().gone = true;
    run(v, jobs::LOOP_PLACE);
    let settled = admission(v, m);
    assert_eq!(settled.accounting_pending, 0);
    assert!(settled.expiry.is_none());
    assert_eq!(machines(v), members);

    // A sweep can find a still-billed box without a local order. Only a whole
    // report that no longer shows the box clears that obligation.
    let orphan = ReportedBox {
        resource: "unknown".into(),
        key_label: key_label(id("untracked")),
        status: "up".into(),
    };
    for (whole, boxes, count) in [
        (true, vec![orphan], 1),
        (false, vec![], 1),
        (true, vec![], 0),
    ] {
        p.lock().unwrap().sweep = Some(RentReport {
            account,
            whole,
            boxes,
        });
        tick(v);
        let read = admission(v, m);
        assert_eq!(read.accounting_pending, count);
        assert!(read.expiry.is_none());
    }
}

fn shared_capacity(v: &mut Vault, p: &Mutex<Provider>, m: Id, w: Id) {
    let full = pin(v, place(), 2);
    // The eligible digests come in the order of the Owner's list.
    entries(v, m, &[full, w]);
    switch(v, "on");
    run(v, jobs::LOOP_SERVE);
    assert_eq!(admission(v, m).allowed, [full, w]);
    entries(v, m, &[w, full]);
    assert_eq!(admission(v, m).allowed, [w, full]);
    entries(v, m, &[full]);
    assert_eq!(admission(v, m).allowed, [full]);
    // Two placing passes see the same advert before the machine serves either.
    for _ in 0..2 {
        let id = order(v, full, None);
        assert_eq!(run(v, jobs::LOOP_PLACE).placed, [(id, 1, m)]);
    }
    let before = p.lock().unwrap().launches.len();
    assert_eq!(run(v, jobs::LOOP_SERVE).launched.len(), 1);
    assert_eq!(p.lock().unwrap().launches.len(), before + 1);
    switch(v, "draining");
    p.lock().unwrap().status = Some(ScopeState::Ended {
        end: End {
            cause: words::EXITED,
            occupied_ms: 100,
            exit: Some(0),
            checkpoint: None,
        },
        outputs: vec![],
    });
    p.lock()
        .unwrap()
        .retained
        .push(id("payload without an end"));
    run(v, jobs::LOOP_SERVE);
    let pending = admission(v, m);
    assert_eq!(pending.active, 0);
    assert_eq!(pending.outputs_pending, 1);
    p.lock().unwrap().retained.clear();
    run(v, jobs::LOOP_SERVE);
    run(v, jobs::LOOP_PLACE);
}

fn retire(v: &mut Vault, m: Id) {
    let a = admission(v, m);
    assert!(a.draining && a.allowed.is_empty() && a.blockers.contains(&words::MACHINE_DRAINING));
    let check = r#"
from runpy import run_path
from sys import argv
drained = run_path('../../tools/lane/day_retire.py')['drained']
counts = ('active','unconfirmed','outputs_pending','accounting_pending')
a = dict(draining=True, epoch=argv[1], ack=argv[2], allowed=[], blockers=['gpu.machine_draining'])
a.update(zip(counts, map(int, argv[3:])))
assert drained(a) is True
for k in counts:
    for bad in (False, True, 1, -1, 0.0, '0', None):
        assert drained({**a, k: bad}) is False
for k in (*counts, 'epoch', 'ack', 'allowed', 'draining'):
    assert drained({key:v for key,v in a.items() if key != k}) is False
for bad in (None, {}, (), False, ['pin']):
    assert drained(dict(a, allowed=bad)) is False
assert not drained(dict(a, ack='old')) and not drained(dict(a, ack='', epoch=''))
assert not drained(dict(a, draining=1)) and not drained(None)
"#;
    let status = Command::new("python3")
        .args(["-I", "-B", "-c", check])
        .arg(a.epoch.unwrap().to_hex())
        .arg(a.ack.unwrap().to_hex())
        .args(
            [
                a.active,
                a.unconfirmed,
                a.outputs_pending,
                a.accounting_pending,
            ]
            .map(|n| n.to_string()),
        )
        .status()
        .unwrap();
    assert!(
        status.success(),
        "no normal removal without acknowledged quiescence"
    );
    let machine = machines(v)
        .into_iter()
        .find(|s| s.machine.0 == m)
        .unwrap()
        .machine;
    let removed = v.owner_answer(
        machine::REMOVE,
        &MachineArgs { machine },
        core_vault::log::log_place(),
    );
    v.done_or_confirmed(removed, &machine::REMOVE);
    assert!(machines(v).iter().all(|s| s.machine.0 != m));
}

#[test]
fn lane_piece() {
    let d = declaration();
    let read = d
        .verbs
        .iter()
        .find(|v| v.name == verbs::MACHINE_ADMISSION)
        .unwrap();
    assert!(d.is_direct_only(read) && !read.is_write());
    let mut walked = core_pack_api::forms::FormNames::default();
    pack_gpu_jobs::forms(&mut walked);
    walked.against(&d).unwrap();
    assert_eq!(read.input, form::ADMISSION_ARGS);
    assert_eq!(read.output, form::LANE_ADMISSION);
    let provider = Arc::new(Mutex::new(Provider::default()));
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(pack(), StandIn(provider.clone()));
    let mut vault = Vault::open(build);
    vault.install(&declaration());
    vault.install(&pack());
    let machine = Machine::new();
    let mut opening = machine.opening();
    opening.start = Start::Joining;
    let mut peer = proofs_host::open(opening);
    let m = pair(&mut vault, &mut peer);
    provider.lock().unwrap().machine = Some(m);
    let no_scope = admission(&mut vault, m);
    assert!(no_scope.allowed.is_empty() && no_scope.blockers.contains(&words::EXECUTION_OFF));
    assert!(no_scope.blockers.contains(&words::NO_SCOPE));
    set(
        &mut vault,
        keys::SCOPE_FILLED_BY,
        Value::Text(FILLER.to_string()),
    );
    run(&mut vault, jobs::LOOP_SERVE);
    let paired = admission(&mut vault, m);
    assert!(paired.allowed.is_empty() && paired.blockers.contains(&words::EXECUTION_OFF));
    let w = pin(&mut vault, place(), 1);
    admission_changes(&mut vault, &provider, m, w);
    recovered_key(&mut vault, &provider, m, w);
    cancel_untaken(&mut vault, &provider, m, w);
    drain(&mut vault, &provider, m, w);
    rental(&mut vault, &provider, m, w);
    shared_capacity(&mut vault, &provider, m, w);
    retire(&mut vault, m);
    peer.close();
}
