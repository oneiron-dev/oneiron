//! A temporary peer observed through the real pack. The only stand-ins are its two ports.
use core_gate::core_body::part_b::machine::{self, MachineArgs, MachineSeen, ShowLinkArgs};
use core_gate::open::Start;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::{DELETE_ITEMS, REVERSIBLE_WORK};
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
use pack_gpu_jobs::{body, declaration, jobs, keys, kinds, ports, scope_bounds, verbs, words};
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
    downs: u32,
}

fn bytes(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

impl Provider {
    fn describe(&self) -> ScopeFacts {
        let running = if !self.quiet
            && matches!(self.status, Some(ScopeState::Running { .. }))
            && let Some(&key) = self.launches.last().or(self.recovered.as_ref())
        {
            vec![RunningHere {
                key,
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

    fn down(&mut self, ask: RentDown) -> Vec<u8> {
        assert_eq!(self.box_id, Some(ask.key));
        self.downs += 1;
        if self.gone {
            bytes(&RentState::Gone {
                billed_ms: Some(10_000),
            })
        } else {
            bytes(&RentState::Up {
                resource: "resource-only".into(),
                rate: 1,
                machine: self.machine,
            })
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
            "test-lane.stop" => {
                assert_eq!(Some(decode::<ScopeKey>(&data).key), p.recovered);
                bytes(&ScopeState::Stopping)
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
            "test-lane.down" => p.down(decode(&data)),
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

fn pack_with_down(ask_on_down: bool) -> Declaration {
    let mut d = pack();
    let down = if ask_on_down {
        VerbDecl::write(
            Name::new("test-lane.down"),
            form::RENT_DOWN,
            form::RENT_STATE,
            DELETE_ITEMS,
            Undo::OneWay,
            &[EFFECT],
        )
    } else {
        VerbDecl::write(
            Name::new("test-lane.down"),
            form::RENT_DOWN,
            form::RENT_STATE,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[EFFECT],
        )
    }
    .filling(ports::RENT, ports::RENT_DOWN);
    d.grant_asked.powers.insert(down.name.clone());
    d.verbs.push(down);
    d
}

struct StandInDecl(StandIn, Pin);

impl CompiledBody for StandInDecl {
    fn pin(&self) -> Pin {
        self.1.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        self.0.call(name, cx, view, input, core)
    }

    fn hook(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.0.hook(name, cx, view, point)
    }
}

fn is_drained(a: &LaneAdmission) -> bool {
    let check = r#"
from runpy import run_path
from sys import argv
drained = run_path('../../tools/lane/day_retire.py')['drained']
counts = ('active', 'unconfirmed', 'outputs_pending', 'accounting_pending')
a = dict(
    draining=argv[1] == 'true',
    epoch=argv[2] or None,
    ack=argv[3] or None,
    allowed=[] if argv[4] == '0' else ['pin'],
)
a.update(zip(counts, map(int, argv[5:])))
print('True' if drained(a) else 'False')
"#;
    let out = Command::new("python3")
        .args(["-I", "-B", "-c", check])
        .arg(if a.draining { "true" } else { "false" })
        .arg(a.epoch.map(|id| id.to_hex()).unwrap_or_default())
        .arg(a.ack.map(|id| id.to_hex()).unwrap_or_default())
        .arg(a.allowed.len().to_string())
        .args(
            [
                a.active,
                a.unconfirmed,
                a.outputs_pending,
                a.accounting_pending,
            ]
            .map(|n| n.to_string()),
        )
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    match std::str::from_utf8(&out.stdout).unwrap().trim() {
        "True" => true,
        "False" => false,
        other => panic!("unexpected drained output: {other:?}"),
    }
}

fn box_rows_and_marks(vault: &mut Vault) -> (Vec<(Id, BoxRow)>, usize) {
    let rows = vault.stored_rows();
    vault.reopen();
    let boxes = rows
        .iter()
        .filter(|(key, _)| key.table == kinds::BOX)
        .map(|(_, row)| (row.version(), row.read_in_form::<BoxRow>().unwrap()))
        .collect();
    let marks = rows
        .iter()
        .filter(|(key, _)| key.table == kinds::BOX_DOWN)
        .count();
    (boxes, marks)
}

fn settle_to_done(
    vault: &mut Vault,
    provider: &Mutex<Provider>,
    m: Id,
    order_id: Id,
    occupied_ms: u64,
) {
    let end = End {
        cause: words::EXITED,
        occupied_ms,
        exit: Some(0),
        checkpoint: None,
    };
    provider.lock().unwrap().status = Some(ScopeState::Ended {
        end: end.clone(),
        outputs: vec![ScopeOutput {
            name: "result".into(),
            hash: BlobHash::of(BYTES),
            bytes: BYTES.len() as u64,
        }],
    });
    run(vault, jobs::LOOP_SERVE);
    let pending = admission(vault, m);
    assert_eq!(pending.outputs_pending, 1);
    assert!(!is_drained(&pending));
    let mid: OrderSeen = vault.owner(verbs::ORDER_READ, &OrderRef { order: order_id }, place());
    assert!(mid.attempts[0].1.end.is_none());

    provider.lock().unwrap().output_ready = true;
    run(vault, jobs::LOOP_SERVE);
    run(vault, jobs::LOOP_PLACE);
    let done_seen: OrderSeen =
        vault.owner(verbs::ORDER_READ, &OrderRef { order: order_id }, place());
    assert_eq!(done_seen.state.state, OrderState::Done);
    assert_eq!(done_seen.attempts[0].1.end, Some(end));
    assert_eq!(done_seen.outputs.len(), 1);
    assert_eq!(done_seen.outputs[0].2.hash, BlobHash::of(BYTES));
    assert_eq!(done_seen.outputs[0].2.bytes, BYTES.len() as u64);
    assert!(done_seen.outputs[0].2.refused.is_none());

    let clear = admission(vault, m);
    assert_eq!(
        (
            clear.active,
            clear.unconfirmed,
            clear.outputs_pending,
            clear.accounting_pending,
        ),
        (0, 0, 0, 0)
    );
    assert!(clear.draining && clear.epoch.is_some() && clear.ack == clear.epoch);
    assert!(is_drained(&clear));
}

#[test]
fn drain_resolves_interrupted_and_legacy_keys_before_end() {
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
    set(
        &mut vault,
        keys::SCOPE_FILLED_BY,
        Value::Text(FILLER.to_string()),
    );
    work_roles(&mut vault, &[ROLE]);
    switch(&mut vault, "on");
    run(&mut vault, jobs::LOOP_SERVE);
    let w = pin(&mut vault, place(), 1);
    entries(&mut vault, m, &[w]);

    // (a1) Interrupted launch, open start window, draining set, quiet description omits key,
    // lookup reports Running.
    let o1 = order(&mut vault, w, None);
    assert_eq!(run(&mut vault, jobs::LOOP_PLACE).placed, [(o1, 1, m)]);
    let before1: OrderSeen = vault.owner(verbs::ORDER_READ, &OrderRef { order: o1 }, place());
    assert!(before1.attempts.is_empty());
    let key1 = before1.placements[0].1.key;
    {
        let mut p = provider.lock().unwrap();
        p.recovered = Some(key1);
        p.quiet = true;
        p.output_ready = false;
        p.status = Some(ScopeState::Running { cutoff_at: None });
    }
    switch(&mut vault, "draining");
    assert!(run(&mut vault, jobs::LOOP_SERVE).launched.is_empty());
    let seen1: OrderSeen = vault.owner(verbs::ORDER_READ, &OrderRef { order: o1 }, place());
    assert_eq!(seen1.attempts.len(), 1);
    assert_eq!(seen1.attempts[0].1.key, key1);
    assert_eq!(seen1.attempts[0].1.phase, AttemptPhase::Running);
    assert!(
        seen1.attempts[0].1.end.is_none(),
        "must not commit false zero-second EXECUTION_OFF end"
    );
    let a1 = admission(&mut vault, m);
    assert!(a1.draining && a1.epoch.is_some() && a1.ack == a1.epoch && a1.allowed.is_empty());
    assert_eq!(
        (
            a1.active,
            a1.unconfirmed,
            a1.outputs_pending,
            a1.accounting_pending
        ),
        (1, 0, 0, 0)
    );
    assert!(!is_drained(&a1));
    settle_to_done(&mut vault, &provider, m, o1, 91);

    // (a2) Interrupted launch, open start window, draining set, quiet description omits key,
    // lookup reports CannotTell.
    {
        let mut p = provider.lock().unwrap();
        p.recovered = None;
        p.quiet = false;
        p.output_ready = false;
        p.status = None;
    }
    switch(&mut vault, "on");
    run(&mut vault, jobs::LOOP_SERVE);
    let o2 = order(&mut vault, w, None);
    assert_eq!(run(&mut vault, jobs::LOOP_PLACE).placed, [(o2, 1, m)]);
    let before2: OrderSeen = vault.owner(verbs::ORDER_READ, &OrderRef { order: o2 }, place());
    assert!(before2.attempts.is_empty());
    let key2 = before2.placements[0].1.key;
    {
        let mut p = provider.lock().unwrap();
        p.recovered = Some(key2);
        p.quiet = true;
        p.output_ready = false;
        p.status = Some(ScopeState::CannotTell);
    }
    switch(&mut vault, "draining");
    assert!(run(&mut vault, jobs::LOOP_SERVE).launched.is_empty());
    let seen2: OrderSeen = vault.owner(verbs::ORDER_READ, &OrderRef { order: o2 }, place());
    assert_eq!(seen2.attempts.len(), 1);
    assert_eq!(seen2.attempts[0].1.key, key2);
    assert_eq!(seen2.attempts[0].1.phase, AttemptPhase::Unconfirmed);
    assert!(
        seen2.attempts[0].1.end.is_none(),
        "CannotTell lookup must keep attempt outstanding"
    );
    let a2 = admission(&mut vault, m);
    assert!(a2.draining && a2.epoch.is_some() && a2.ack == a2.epoch && a2.allowed.is_empty());
    assert_eq!(
        (
            a2.active,
            a2.unconfirmed,
            a2.outputs_pending,
            a2.accounting_pending
        ),
        (0, 1, 0, 0)
    );
    assert!(!is_drained(&a2));
    provider.lock().unwrap().status = Some(ScopeState::Running { cutoff_at: None });
    run(&mut vault, jobs::LOOP_SERVE);
    let running2 = admission(&mut vault, m);
    assert_eq!((running2.active, running2.unconfirmed), (1, 0));
    assert!(!is_drained(&running2));
    settle_to_done(&mut vault, &provider, m, o2, 63);

    // (b) Empty-role legacy order whose scope explicitly lists the running key.
    {
        let mut p = provider.lock().unwrap();
        p.recovered = None;
        p.quiet = false;
        p.output_ready = false;
        p.status = None;
    }
    switch(&mut vault, "on");
    run(&mut vault, jobs::LOOP_SERVE);
    let legacy_args = PlaceArgs {
        wishes: Wishes {
            role: String::new(),
            ..Default::default()
        },
        ..order_args(w, None)
    };
    let o3 = vault
        .owner::<_, OrderOutcome>(verbs::ORDER_PLACE, &legacy_args, place())
        .order;
    assert_eq!(run(&mut vault, jobs::LOOP_PLACE).placed, [(o3, 1, m)]);
    let before3: OrderSeen = vault.owner(verbs::ORDER_READ, &OrderRef { order: o3 }, place());
    assert!(before3.row.wishes.role.is_empty());
    assert!(before3.attempts.is_empty());
    let key3 = before3.placements[0].1.key;
    {
        let mut p = provider.lock().unwrap();
        p.recovered = Some(key3);
        p.quiet = false;
        p.output_ready = false;
        p.status = Some(ScopeState::Running { cutoff_at: None });
    }
    switch(&mut vault, "draining");
    assert!(run(&mut vault, jobs::LOOP_SERVE).launched.is_empty());
    let seen3: OrderSeen = vault.owner(verbs::ORDER_READ, &OrderRef { order: o3 }, place());
    assert_eq!(seen3.attempts.len(), 1);
    assert_eq!(seen3.attempts[0].1.key, key3);
    assert_eq!(seen3.attempts[0].1.phase, AttemptPhase::Running);
    assert!(
        seen3.attempts[0].1.end.is_none(),
        "empty-role legacy order must not commit false EXECUTION_OFF end"
    );
    let a3 = admission(&mut vault, m);
    assert!(a3.draining && a3.epoch.is_some() && a3.ack == a3.epoch && a3.allowed.is_empty());
    assert_eq!(
        (
            a3.active,
            a3.unconfirmed,
            a3.outputs_pending,
            a3.accounting_pending
        ),
        (1, 0, 0, 0)
    );
    assert!(!is_drained(&a3));
    settle_to_done(&mut vault, &provider, m, o3, 42);
    assert!(provider.lock().unwrap().launches.is_empty());
    peer.close();
}

#[test]
fn letting_go_preserves_confirmed_term_observer() {
    for ask_on_down in [false, true] {
        let provider = Arc::new(Mutex::new(Provider::default()));
        let decl = pack_with_down(ask_on_down);
        let build = Build::default().with_pack(declaration(), body()).with_pack(
            decl.clone(),
            StandInDecl(StandIn(provider.clone()), decl.pin()),
        );
        let mut vault = Vault::open(build);
        vault.install(&declaration());
        vault.install(&decl);
        let machine = Machine::new();
        let mut opening = machine.opening();
        opening.start = Start::Joining;
        let mut peer = proofs_host::open(opening);
        let m = pair(&mut vault, &mut peer);
        let other = id("other-machine");

        let payer = vault.owner_person();
        let line = vault.open_line_with_cap(
            payer,
            Unit::new(UnitClass::Cash, UNIT_OF_PAYER),
            place(),
            100_000,
        );
        let account = id("rental-account");
        let account_key = format!("{FILLER}/{}", account.to_hex());
        let lines = Value::List(vec![Value::Text(line.0.to_hex())]);
        set(
            &mut vault,
            keys::RENT_ACCOUNTS,
            Value::Map([(account_key, lines)].into()),
        );
        set(
            &mut vault,
            keys::RENT_DOWN_AGAIN_AFTER_MS,
            Value::Int(200_000),
        );

        // Pre-placement rental with no single-machine limit.
        let w = pin(&mut vault, place(), 1);
        let o = order(&mut vault, w, Some(line.0));
        let seen: OrderSeen = vault.owner(verbs::ORDER_READ, &OrderRef { order: o }, place());
        assert!(seen.row.limits.machines.is_empty());
        assert!(seen.placements.is_empty());

        let rent_args = RentArgs {
            order: o,
            n: 1,
            provider: FILLER,
            account,
            class: "one".into(),
            region: "local".into(),
        };
        let quote: BoxQuote = vault.owner(verbs::BOX_QUOTE, &rent_args, place());
        let frame = ActInput {
            payer: Some(line.0),
            amount: Some(quote.amount),
            args: bytes(&rent_args),
            ..Default::default()
        };
        done(
            vault.owner_frame(verbs::BOX_RENT, frame, place()),
            &verbs::BOX_RENT,
        );

        // First Up identifies no machine yet.
        assert!(provider.lock().unwrap().machine.is_none());
        tick(&mut vault);
        let (boxes, marks) = box_rows_and_marks(&mut vault);
        assert_eq!(boxes.len(), 1);
        assert_eq!(boxes[0].1.state, BoxState::Up);
        assert_eq!(boxes[0].1.machine, None);
        assert_eq!(marks, 0);
        let before = admission(&mut vault, m);
        assert_eq!(before.accounting_pending, 1);
        assert!(before.expiry.is_none());

        // Close the unplaced order so take-down becomes due and starts LettingGo.
        let cancel = CancelArgs {
            order: o,
            why: words::STOPPED,
            key: None,
        };
        let _: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &cancel, place());
        let asks_before = vault.open_asks().len();
        tick(&mut vault);

        let (boxes_before, marks_before) = box_rows_and_marks(&mut vault);
        if ask_on_down {
            assert_eq!(vault.open_asks().len() - asks_before, 1);
            assert_eq!(provider.lock().unwrap().downs, 0);
            assert_eq!(marks_before, 1);
            assert_eq!(boxes_before[0].1.state, BoxState::Up);
            assert_eq!(boxes_before[0].1.machine, None);
        } else {
            assert_eq!(provider.lock().unwrap().downs, 1);
            assert_eq!(marks_before, 0);
            assert_eq!(boxes_before[0].1.state, BoxState::LettingGo);
            assert_eq!(boxes_before[0].1.machine, None);
        }

        // During the retry wait, provider reports Up identifying machine M with a confirmed term.
        let exp1 = Moment(vault.now() + 400_000);
        let exp2 = Moment(vault.now() + 250_000);
        {
            let mut p = provider.lock().unwrap();
            p.machine = Some(m);
            p.term = Some((true, 2, exp1));
        }
        tick(&mut vault);

        let (boxes_after, marks_after) = box_rows_and_marks(&mut vault);
        if ask_on_down {
            assert_eq!(
                boxes_after[0].0, boxes_before[0].0,
                "held take-down must not rewrite the box row"
            );
            assert_eq!(boxes_after[0].1.state, BoxState::Up);
            assert_eq!(marks_after, 1);
            assert_eq!(vault.open_asks().len() - asks_before, 1);
            assert_eq!(provider.lock().unwrap().downs, 0);
        } else {
            assert_eq!(
                boxes_after[0].1.state,
                BoxState::LettingGo,
                "must stay LettingGo and never revive to Up"
            );
            assert_eq!(boxes_after[0].1.machine, Some(m));
            assert_eq!(provider.lock().unwrap().downs, 1);
        }

        let observed = admission(&mut vault, m);
        assert_eq!(observed.accounting_pending, 1);
        assert_eq!(
            observed.expiry,
            Some(LaneExpiry {
                revision: 2,
                expires_at: exp1,
            })
        );
        let unrelated = admission(&mut vault, other);
        assert_eq!(unrelated.accounting_pending, 0);
        assert!(unrelated.expiry.is_none());

        // An unconfirmed term is ignored; a newer confirmed term advances expiry.
        provider.lock().unwrap().term = Some((false, 9, Moment(vault.now() + 10_000)));
        tick(&mut vault);
        assert_eq!(
            admission(&mut vault, m).expiry,
            Some(LaneExpiry {
                revision: 2,
                expires_at: exp1,
            })
        );
        provider.lock().unwrap().term = Some((true, 3, exp2));
        tick(&mut vault);
        assert_eq!(
            admission(&mut vault, m).expiry,
            Some(LaneExpiry {
                revision: 3,
                expires_at: exp2,
            })
        );

        if ask_on_down {
            // Approving the held ask sends ONE take-down request; the envelope stayed valid.
            let (receipts, refused) = vault.confirm_every_open_ask();
            assert!(refused.is_empty(), "{refused:?}");
            assert!(
                receipts
                    .iter()
                    .all(|r| r.word.as_ref().map(Name::as_str) != Some("gate.envelope_changed")),
                "{receipts:?}"
            );
            assert_eq!(vault.open_asks().len(), asks_before);
            assert_eq!(provider.lock().unwrap().downs, 1);
            let still_out = admission(&mut vault, m);
            assert_eq!(still_out.accounting_pending, 1);
            assert_eq!(
                still_out.expiry,
                Some(LaneExpiry {
                    revision: 3,
                    expires_at: exp2,
                })
            );
        } else {
            assert_eq!(provider.lock().unwrap().downs, 1);
        }

        // Once the provider confirms Gone, accounting and expiry clear.
        provider.lock().unwrap().gone = true;
        tick(&mut vault);
        let (boxes_final, marks_final) = box_rows_and_marks(&mut vault);
        assert_eq!(boxes_final[0].1.state, BoxState::Gone);
        assert_eq!(marks_final, 0);
        let settled = admission(&mut vault, m);
        assert_eq!(settled.accounting_pending, 0);
        assert!(settled.expiry.is_none());
        peer.close();
    }
}

fn test_vault() -> (Vault, Arc<Mutex<Provider>>) {
    let provider = Arc::new(Mutex::new(Provider::default()));
    let mut decl = pack_with_down(true);
    let stop = VerbDecl::write(
        Name::new("test-lane.stop"),
        form::SCOPE_KEY,
        form::SCOPE_STATE,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[EFFECT],
    )
    .filling(ports::SCOPE, ports::SCOPE_STOP);
    decl.grant_asked.powers.insert(stop.name.clone());
    decl.verbs.push(stop);
    let build = Build::default().with_pack(declaration(), body()).with_pack(
        decl.clone(),
        StandInDecl(StandIn(provider.clone()), decl.pin()),
    );
    let mut vault = Vault::open(build);
    vault.install(&declaration());
    vault.install(&decl);
    (vault, provider)
}

fn read_order(v: &mut Vault, order: Id) -> OrderSeen {
    v.owner(verbs::ORDER_READ, &OrderRef { order }, place())
}

fn cancel_order(v: &mut Vault, order: Id) {
    let cancel = CancelArgs {
        order,
        why: words::STOPPED,
        key: None,
    };
    let _: OrderOutcome = v.owner(verbs::ORDER_CANCEL, &cancel, place());
}

fn quiet_decline(v: &mut Vault, provider: &Mutex<Provider>, m: Id) -> (Id, Id) {
    provider.lock().unwrap().machine = Some(m);
    set(v, keys::SCOPE_FILLED_BY, Value::Text(FILLER.to_string()));
    work_roles(v, &[ROLE]);
    switch(v, "on");
    run(v, jobs::LOOP_SERVE);
    let w = pin(v, place(), 1);
    entries(v, m, &[w]);
    let order = order(v, w, None);
    assert_eq!(run(v, jobs::LOOP_PLACE).placed, [(order, 1, m)]);
    let placed = read_order(v, order);
    assert!(placed.attempts.is_empty());
    let key = placed.placements[0].1.key;
    {
        let mut p = provider.lock().unwrap();
        p.recovered = Some(key);
        p.quiet = true;
        p.status = Some(ScopeState::CannotTell);
    }
    switch(v, "draining");
    assert!(run(v, jobs::LOOP_SERVE).launched.is_empty());
    let seen = read_order(v, order);
    let attempt = &seen.attempts[0].1;
    assert_eq!(attempt.key, key);
    assert_eq!(attempt.phase, AttemptPhase::Unconfirmed);
    assert!(attempt.end.is_none());
    (order, key)
}

#[test]
fn cancel_waits_for_interrupted_key_and_collects_its_result() {
    let (mut v, provider) = test_vault();
    let m = id("worker");
    let (order, key) = quiet_decline(&mut v, &provider, m);
    cancel_order(&mut v, order);
    assert!(run(&mut v, jobs::LOOP_PLACE).closed.is_empty());
    let pending = read_order(&mut v, order);
    assert!(matches!(pending.state.state, OrderState::Open { .. }));
    assert!(pending.attempts[0].1.end.is_none());
    let blocked = admission(&mut v, m);
    assert_eq!(blocked.unconfirmed, 1);
    assert!(!is_drained(&blocked));

    provider.lock().unwrap().status = Some(ScopeState::Running { cutoff_at: None });
    assert_eq!(run(&mut v, jobs::LOOP_SERVE).stopped, [(order, 1)]);
    let stopping = read_order(&mut v, order);
    assert_eq!(stopping.attempts[0].1.key, key);
    assert_eq!(stopping.attempts[0].1.phase, AttemptPhase::Stopping);
    assert!(stopping.attempts[0].1.end.is_none());
    assert_eq!(admission(&mut v, m).active, 1);

    let end = End {
        cause: words::STOPPED,
        occupied_ms: 73,
        exit: None,
        checkpoint: None,
    };
    let output = ScopeOutput {
        name: "result".into(),
        hash: BlobHash::of(BYTES),
        bytes: BYTES.len() as u64,
    };
    {
        let mut p = provider.lock().unwrap();
        p.status = Some(ScopeState::Ended {
            end: end.clone(),
            outputs: vec![output.clone()],
        });
        p.output_ready = true;
    }
    run(&mut v, jobs::LOOP_SERVE);
    assert_eq!(run(&mut v, jobs::LOOP_PLACE).closed, [order]);
    let seen = read_order(&mut v, order);
    assert_eq!(seen.state.state, OrderState::Cancelled);
    assert_eq!(seen.attempts[0].1.key, key);
    assert_eq!(seen.attempts[0].1.end, Some(end));
    let [(n, name, saved)] = seen.outputs.as_slice() else {
        panic!("expected the cancelled attempt's output");
    };
    assert_eq!((*n, name), (1, &output.name));
    assert_eq!((saved.hash, saved.bytes), (output.hash, output.bytes));
    assert!(saved.refused.is_none());
    assert!(is_drained(&admission(&mut v, m)));
    assert!(provider.lock().unwrap().launches.is_empty());
}

#[test]
fn absent_key_inside_start_window_keeps_the_decline_cause() {
    let (mut v, provider) = test_vault();
    let (order, key) = quiet_decline(&mut v, &provider, id("worker"));
    provider.lock().unwrap().status = Some(ScopeState::NotKnown);
    run(&mut v, jobs::LOOP_SERVE);
    let seen = read_order(&mut v, order);
    let attempt = &seen.attempts[0].1;
    assert_eq!(attempt.key, key);
    let end = attempt.end.as_ref().unwrap();
    assert_eq!(end.cause, words::EXECUTION_OFF);
    assert_eq!(end.occupied_ms, 0);
    run(&mut v, jobs::LOOP_PLACE);
    let counts = read_order(&mut v, order).state.tries_by_cause;
    assert_eq!(counts.get(words::EXECUTION_OFF.as_str()), Some(&1));
    assert!(!counts.contains_key(words::START_WINDOW_PASSED.as_str()));
}

fn rent_before_placement(v: &mut Vault) -> Id {
    let payer = v.owner_person();
    let line = v.open_line_with_cap(
        payer,
        Unit::new(UnitClass::Cash, UNIT_OF_PAYER),
        place(),
        100_000,
    );
    let account = id("rental-account");
    let account_key = format!("{FILLER}/{}", account.to_hex());
    let lines = Value::List(vec![Value::Text(line.0.to_hex())]);
    set(
        v,
        keys::RENT_ACCOUNTS,
        Value::Map([(account_key, lines)].into()),
    );
    set(v, keys::RENT_DOWN_AGAIN_AFTER_MS, Value::Int(200_000));

    // Pre-placement rental with no single-machine limit.
    let w = pin(v, place(), 1);
    let order = order(v, w, Some(line.0));
    let seen = read_order(v, order);
    assert!(seen.row.limits.machines.is_empty());
    assert!(seen.placements.is_empty());

    let rent_args = RentArgs {
        order,
        n: 1,
        provider: FILLER,
        account,
        class: "one".into(),
        region: "local".into(),
    };
    let quote: BoxQuote = v.owner(verbs::BOX_QUOTE, &rent_args, place());
    let frame = ActInput {
        payer: Some(line.0),
        amount: Some(quote.amount),
        args: bytes(&rent_args),
        ..Default::default()
    };
    done(
        v.owner_frame(verbs::BOX_RENT, frame, place()),
        &verbs::BOX_RENT,
    );
    order
}

fn held_versions(v: &mut Vault) -> (Id, Id) {
    let rows = v.stored_rows();
    v.reopen();
    let version = |kind: Name| {
        let mut found = rows.iter().filter(|(key, _)| key.table == kind);
        let (_, row) = found.next().unwrap();
        assert!(found.next().is_none());
        row.version()
    };
    (version(kinds::BOX), version(kinds::BOX_DOWN))
}

#[test]
fn held_delete_links_machine_and_term_from_separate_lookups() {
    let (mut v, provider) = test_vault();
    let m = id("worker");
    let order = rent_before_placement(&mut v);
    tick(&mut v);
    let (boxes, marks) = box_rows_and_marks(&mut v);
    assert_eq!(boxes[0].1.state, BoxState::Up);
    assert_eq!(boxes[0].1.machine, None);
    assert_eq!(marks, 0);
    cancel_order(&mut v, order);
    let before = v.open_asks().len();
    tick(&mut v);
    let held = v.open_asks();
    assert_eq!(held.len(), before + 1);
    let versions = held_versions(&mut v);

    provider.lock().unwrap().machine = Some(m);
    tick(&mut v);
    assert_eq!(held_versions(&mut v), versions);
    assert_eq!(v.open_asks(), held);
    let first = admission(&mut v, m);
    assert_eq!(first.accounting_pending, 1);
    assert!(first.expiry.is_none());

    let expires_at = Moment(v.now() + 400_000);
    {
        let mut p = provider.lock().unwrap();
        p.machine = None;
        p.term = Some((true, 2, expires_at));
    }
    tick(&mut v);
    assert_eq!(held_versions(&mut v), versions);
    assert_eq!(v.open_asks(), held);
    assert_eq!(provider.lock().unwrap().downs, 0);
    let observed = admission(&mut v, m);
    assert_eq!(observed.accounting_pending, 1);
    assert_eq!(
        observed.expiry,
        Some(LaneExpiry {
            revision: 2,
            expires_at,
        })
    );
    let other = admission(&mut v, id("other-machine"));
    assert_eq!(other.accounting_pending, 0);
    assert!(other.expiry.is_none());
}
