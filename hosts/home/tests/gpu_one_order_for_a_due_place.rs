//! A due wake takes the ordinary order path, without claiming the wake or
//! granting the scope leave to start it.
use core_gate::core_body::part_a::{
    scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, RoomAdd},
    setting::SET,
};
use core_gate::core_body::part_b::{
    grant::{SHOW, Shown},
    machine::NAME_AGENT,
};
use core_gate::types::{CallAnswer, CallId, CallReq, Times};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, Reach, pack_holder, powers::READ};
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    FormNames, FormWalker, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version, read_input,
};
use fleet::snapshot::{Capacity, Load, Sample, Stamp};
use gpu::forms::*;
use host_home as _;
use pack_gpu_jobs::{self as gpu, fleet, jobs, keys, ports, scope_bounds, verbs};
use pack_talk::{
    self as talk,
    forms::WakeArgs,
    placed::{GuardedWake, encode_read_args},
};
use proofs_host::{Build, LetIn, Vault, decode, done};
use serde::{Serialize, de::DeserializeOwned};
use std::sync::{Arc, Mutex};

fn id(tag: &str) -> Id {
    Id::of(Purpose::new("gpu.due_test"), &[tag.as_bytes()])
}
fn place() -> Place {
    Place::whole_world(id("paper"))
}
fn bytes<T: Serialize>(v: &T) -> Vec<u8> {
    postcard::to_allocvec(v).unwrap()
}
fn frame(args: Vec<u8>) -> ActInput {
    ActInput {
        args,
        ..Default::default()
    }
}
fn set(v: &mut Vault, key: Name, value: Value) {
    done(v.set_signed_at(None, key, SettingPlace::Vault, value), &SET);
}
fn agent(v: &mut Vault, name: &str, room: Id, member: bool) -> LetIn {
    let who = v.let_in_agent(name, member.then_some(place()));
    let named = (who.person.0, v.host().gate().machine(), None::<Id>);
    let ans = v.owner_answer(NAME_AGENT, &named, place());
    v.done_or_confirmed(ans, &NAME_AGENT);
    let add = RoomAdd {
        room,
        who: who.person.0,
        history: History::Full,
        role: None,
    };
    done(
        v.owner_frame(
            ADD_TO_ROOM,
            ActInput {
                place: Some(place()),
                ..frame(bytes(&add))
            },
            place(),
        ),
        &ADD_TO_ROOM,
    );
    who
}
fn note(v: &mut Vault, title: &str, tags: &[&str]) {
    let args = pack_notes::forms::CreateArgs {
        kind: "observation".into(),
        title: title.into(),
        text: format!("A clock decision: {title}"),
        tags: tags.iter().map(|s| s.to_string()).collect(),
        about: vec![],
        overrides: Default::default(),
        source: Source::Observed,
        written_from: vec![],
        origin: None,
    };
    let _: pack_notes::forms::Created = v.owner(pack_notes::verbs::CREATE, &args, place());
}
const ENTRY: &str = "orchid-2";
fn kit() -> Tool {
    Tool {
        name: "resident-kit".into(),
        version: ENTRY.into(),
    }
}
fn template() -> WorkloadPin {
    WorkloadPin {
        spec: bytes(&(ENTRY, "a".repeat(40), "b".repeat(64), id("epoch"))),
        scope_form: Name::new("gpu.resident"),
        args: vec![],
        request: Request {
            threads: 2,
            memory_mib: 256,
            disk_mib: 64,
            tools: vec![kit()],
            ..Default::default()
        },
        network: NETWORK_NONE,
        require: vec![],
        outputs: vec![],
        retry_safe: false,
        resumable: false,
    }
}

struct Rig {
    vault: Vault,
    lead: LetIn,
    carrier: LetIn,
    args: WakeArgs,
    activity: Arc<Mutex<Activity>>,
}
impl Rig {
    fn new() -> Self {
        let activity = Arc::new(Mutex::new(Activity::default()));
        let port = Ports::new(activity.clone());
        let decl = port.decl.clone();
        let mut v = Vault::open(
            Build::default()
                .with_pack(gpu::declaration(), gpu::body())
                .with_pack(talk::declaration(), talk::body())
                .with_pack(pack_notes::declaration(), pack_notes::body())
                .with_pack(decl.clone(), port),
        );
        for d in [
            gpu::declaration(),
            talk::declaration(),
            pack_notes::declaration(),
            decl,
        ] {
            v.install(&d);
        }
        v.never_ask_for_reversible_work();
        for key in [keys::LOOP_SERVE_EVERY, keys::LOOP_PLACE_EVERY] {
            set(
                &mut v,
                key,
                Trigger::Every {
                    period_ms: 3_600_000,
                    first: None,
                }
                .to_value(),
            );
        }
        set(
            &mut v,
            fleet::EVERY,
            Trigger::Every {
                period_ms: 1000,
                first: None,
            }
            .to_value(),
        );
        let (room, _) = done(
            v.owner_frame(
                MAKE_ROOM,
                ActInput {
                    place: Some(place()),
                    ..frame(bytes(&Nothing))
                },
                place(),
            ),
            &MAKE_ROOM,
        );
        let room = decode(&room);
        let lead_in = agent(&mut v, "poet", room, true);
        let lead = lead_in.person.0;
        let carrier = agent(&mut v, "courier", room, false);
        let holder = Holder::person(carrier.person);
        v.give(
            holder,
            None,
            &[
                verbs::ORDER_PLACE_BOUND,
                talk::powers::WAKE_READ,
                talk::powers::WAKE_TAKE,
                READ,
            ],
            Reach::At(place()),
        );
        v.give(
            pack_holder(&gpu::PACK),
            None,
            &[talk::powers::WAKE_READ, READ],
            Reach::At(place()),
        );
        let shown: Shown = v.owner(SHOW, &(), place());
        let authority = shown
            .grants
            .iter()
            .find(|(g, _)| g.holder == holder && g.powers.contains(&verbs::ORDER_PLACE_BOUND))
            .unwrap()
            .0
            .id
            .0;
        let WorkloadRef { workload } = v.owner(verbs::WORKLOAD_PIN, &template(), place());
        let binding = [
            ("room", room),
            ("lead", lead),
            ("carrier", carrier.person.0),
            ("workload", workload),
            ("authority", authority),
        ];
        let binding = Value::Map(
            binding
                .into_iter()
                .map(|(k, id)| (k.to_string(), Value::Text(id.to_hex())))
                .collect(),
        );
        set(
            &mut v,
            talk::keys::WAKE_PLACEMENT,
            Value::Map([(place().world.to_hex(), binding)].into()),
        );
        let clock = Value::Map(
            [
                ("gap_s".into(), Value::Int(2)),
                ("per_hour".into(), Value::Int(4)),
                ("deadline_s".into(), Value::Int(37)),
            ]
            .into(),
        );
        set(
            &mut v,
            talk::keys::WAKE_CLOCK,
            Value::Map([(place().world.to_hex(), clock)].into()),
        );
        note(&mut v, "resumed", &["wake-pause"]);
        note(&mut v, "timer 0", &["wake"]);
        let args = WakeArgs {
            room,
            lead,
            page: None,
            expect_entry: None,
        };
        Self {
            vault: v,
            lead: lead_in,
            carrier,
            args,
            activity,
        }
    }
    fn read(&mut self) -> GuardedWake {
        let name = talk::verbs::WAKE_READ;
        let ans = self.vault.call(
            Some(self.carrier.key),
            name.clone(),
            frame(encode_read_args(&self.args)),
            place(),
        );
        decode(&done(ans, &name).0)
    }
    fn submit(&mut self, args: Vec<u8>) -> CallAnswer {
        self.vault.call(
            Some(self.carrier.key),
            verbs::ORDER_PLACE_BOUND,
            frame(args),
            place(),
        )
    }
    fn open(&mut self, seen: &GuardedWake) -> OrderOutcome {
        decode(&done(self.submit(wire(seen, ENTRY)), &verbs::ORDER_PLACE_BOUND).0)
    }
    fn pass(&mut self) -> PassReport {
        self.vault.owner(jobs::LOOP_PLACE, &(), place())
    }
    fn order(&mut self, order: Id) -> OrderSeen {
        self.vault
            .owner(verbs::ORDER_READ, &OrderRef { order }, place())
    }
    fn waits(&mut self, order: Id) -> WaitHistory {
        let mut args = bytes(&OrderRef { order });
        args.extend_from_slice(waits::TAG);
        let ans = self
            .vault
            .owner_frame(verbs::ORDER_READ, frame(args), place());
        decode(&done(ans, &verbs::ORDER_READ).0)
    }
    fn set_clock(&mut self, deadline_s: i64) {
        let clock = Value::Map(
            [
                ("gap_s".into(), Value::Int(2)),
                ("per_hour".into(), Value::Int(4)),
                ("deadline_s".into(), Value::Int(deadline_s)),
            ]
            .into(),
        );
        set(
            &mut self.vault,
            talk::keys::WAKE_CLOCK,
            Value::Map([(place().world.to_hex(), clock)].into()),
        );
    }
    fn ready_machine(&mut self, workload: Id) -> Id {
        let home = &mut self.vault;
        let here = home.this_machine();
        self.activity.lock().unwrap().home = Some(here.id);
        for key in [keys::SCOPE_FILLED_BY, keys::DECIDE_FILLED_BY] {
            set(home, key, Value::Text(PORT_PACK.into()));
        }
        set(home, keys::MACHINE_EXECUTION, Value::Name(Name::new("on")));
        set(
            home,
            keys::MACHINE_WORK_ROLES,
            Value::List(vec![Value::Text("agents".into())]),
        );
        let entries = [(
            format!("{}/agents", here.id.to_hex()),
            Value::List(vec![Value::Text(workload.to_hex())]),
        )];
        set(home, keys::LANE_ENTRIES, Value::Map(entries.into()));
        home.give(here, None, &[fleet::REPORT], Reach::Vault);
        report(home, 1, 100);
        assert!(home.tick_after(1500).refused.is_empty());
        let _: PassReport = home.owner(jobs::LOOP_SERVE, &(), place());
        here.id
    }
}
fn wire(seen: &GuardedWake, entry: &str) -> Vec<u8> {
    let clock = seen.line.clock.as_ref().unwrap();
    bytes(&(
        *b"wake",
        seen.binding.room,
        seen.binding.lead,
        seen.revision,
        &clock.stop_revision,
        seen.line.takes,
        clock.due_token.as_ref().unwrap(),
        entry,
        seen.binding.workload,
    ))
}

#[test]
fn changed_control_replaces_only_an_unused_plan() {
    let mut r = Rig::new();
    let before = r.read();
    let old = r.open(&before).order;
    note(&mut r.vault, "paused", &["wake-pause"]);
    note(&mut r.vault, "resumed", &["wake-pause"]);
    let after = r.read();
    assert_eq!(before.line.takes, after.line.takes);
    assert!(matches!(
        r.submit(wire(&before, ENTRY)),
        CallAnswer::Refused { .. }
    ));
    let new = r.open(&after).order;
    assert_ne!(old, new);
    assert!(matches!(
        r.order(old).state.state,
        OrderState::GivenUp { .. }
    ));
    assert!(matches!(r.order(new).state.state, OrderState::Open { .. }));
    assert_eq!(r.open(&after).order, new);
}

#[test]
fn two_due_reads_one_open_order() {
    let mut r = Rig::new();
    let first = r.read();
    assert!(first.admitted && first.active.is_none());
    let second = r.read();
    assert!(matches!(
        r.submit(wire(&first, "different")),
        CallAnswer::Refused { .. }
    ));
    let mut bad = wire(&first, ENTRY);
    bad.push(0);
    assert!(matches!(r.submit(bad), CallAnswer::Refused { .. }));
    let order = r.open(&first);
    assert!(matches!(order.state, OrderState::Open { .. }));
    r.vault.reopen();
    assert_eq!(order, r.open(&second));
    set(&mut r.vault, waits::AFTER_MS, Value::Int(0));
    assert_eq!(r.pass().waiting, 1);
    let before = r.order(order.order);
    assert_eq!(before.row.request, template().request);
    assert_eq!(before.row.cutoff_ms, Some(37000));
    assert_eq!(before.row.wishes.role, "agents");
    assert_eq!(before.row.wait, Wait::Open);
    assert!(matches!(before.state.state,OrderState::Open{ref blocked,..} if !blocked.is_empty()));
    let history = r.waits(order.order);
    assert_eq!(
        history
            .events
            .iter()
            .filter(|e| !e.queue && e.active)
            .count(),
        1
    );
    note(&mut r.vault, "later 0", &["wake", "wake-entry:orchid-2"]);
    let changed = r.read();
    assert_ne!(first.line.clock, changed.line.clock);
    assert!(matches!(
        r.submit(wire(&first, ENTRY)),
        CallAnswer::Refused { .. }
    ));
    assert_eq!(r.open(&changed).order, order.order);
    r.pass();
    assert_eq!(r.waits(order.order), history);
    assert_eq!(r.order(order.order).row, before.row);
    let listed: Vec<OrderListed> = r.vault.owner(verbs::ORDER_LIST, &(), place());
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].order, order.order);
    assert_eq!(r.read().line.takes, first.line.takes);
    note(&mut r.vault, "paused", &["wake-pause"]);
    assert!(matches!(
        r.submit(wire(&changed, ENTRY)),
        CallAnswer::Refused { .. }
    ));
}

const PORT_PACK: &str = "paper-scope";
#[derive(Default)]
struct Activity {
    home: Option<Id>,
    launches: Vec<Id>,
    choices: usize,
}
struct Ports {
    decl: Declaration,
    activity: Arc<Mutex<Activity>>,
}
impl Ports {
    fn new(activity: Arc<Mutex<Activity>>) -> Self {
        let mut decl = Declaration::new(Name::new(PORT_PACK), Version::new(0, 1, 0));
        let name = |s: &str| Name::parse(&format!("{PORT_PACK}.{s}")).unwrap();
        let fx = name("work");
        decl.body = BodyForm::Compiled;
        decl.effects = vec![EffectDecl {
            name: fx.clone(),
            guarded: false,
        }];
        let read = |s: &str, op, input, output| {
            VerbDecl::read(name(s), input, output).filling(ports::SCOPE, op)
        };
        let write = |s: &str, op, input| {
            VerbDecl::write(
                name(s),
                input,
                names::SCOPE_STATE,
                REVERSIBLE_WORK,
                Undo::Unstated,
                std::slice::from_ref(&fx),
            )
            .filling(ports::SCOPE, op)
        };
        decl.ports_filled = vec![ports::SCOPE, ports::DECIDE];
        decl.verbs = vec![
            read(
                "describe",
                ports::SCOPE_DESCRIBE,
                names::NOTHING,
                names::SCOPE_FACTS,
            ),
            read(
                "output",
                ports::SCOPE_OUTPUT,
                names::SCOPE_OUTPUT_ASK,
                names::SCOPE_OUTPUT_BYTES,
            ),
            read(
                "lookup",
                ports::SCOPE_LOOK_UP,
                names::SCOPE_KEY,
                names::SCOPE_STATE,
            ),
            write("launch", ports::SCOPE_LAUNCH, names::SCOPE_LAUNCH),
            write("signal", ports::SCOPE_SIGNAL, names::SCOPE_SIGNAL),
            write("stop", ports::SCOPE_STOP, names::SCOPE_KEY),
            write("forget", ports::SCOPE_FORGET, names::SCOPE_KEY),
            VerbDecl::read(name("decide"), names::SLOT_ASK, names::SLOT_ANSWER)
                .filling(ports::DECIDE, ports::DECIDE_CHOOSE),
        ];
        decl.grant_asked.powers = decl.verbs.iter().map(|v| v.power.clone()).collect();
        Self { decl, activity }
    }
}
fn facts(machine: Id, warm: bool) -> ScopeFacts {
    ScopeFacts {
        machine,
        scopes: vec![template().scope_form],
        bounds: [
            REQUIRE_DEFAULT,
            scope_bounds::MINIMUM_CONTRACT,
            &[fleet::admission::READER_BOUND],
        ]
        .concat(),
        tools: vec![kit()],
        warm: if warm {
            vec!["a".repeat(40), "b".repeat(64)]
        } else {
            vec![]
        },
        devices: vec![],
        threads_total: 16,
        threads_free: 16,
        memory_total_mib: 8192,
        memory_free_mib: 8192,
        disk_free_mib: 32000,
        running: vec![],
        ended: vec![],
        ready: true,
        drained_since: None,
    }
}
impl CompiledBody for Ports {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self.decl.verbs.iter().find(|v| &v.name == name).unwrap();
        let frame = read_input(verb, &cx.place, input)?;
        let mut activity = self.activity.lock().unwrap();
        let output = match name.as_str().rsplit('.').next().unwrap() {
            "describe" => {
                let home = activity.home.unwrap();
                let machine = if cx.actor == Holder::machine(cx.actor.id) {
                    cx.actor.id
                } else {
                    home
                };
                bytes(&facts(machine, machine != home))
            }
            "decide" => {
                let ask: SlotAsk = decode(&frame.args);
                activity.choices += 1;
                bytes(&SlotAnswer {
                    pick: ask.default,
                    why: "fixture".into(),
                })
            }
            "launch" => {
                let launch: ScopeLaunch = decode(&frame.args);
                activity.launches.push(launch.key);
                bytes(&ScopeState::Running {
                    cutoff_at: launch.cutoff_at,
                })
            }
            "lookup" | "stop" | "signal" | "forget" => bytes(&ScopeState::NotKnown),
            _ => return Err(Refusal::new(gpu::words::NO_SUCH_ENTRY, "no output")),
        };
        Ok(Answer {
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
        Ok(vec![])
    }
}

fn report(v: &mut Vault, seq: u64, pressure: u32) {
    let now = Moment(v.now());
    let machine = v.this_machine().id;
    let capacity = |total| {
        Some(Capacity {
            total,
            free: total,
            leased: 0,
            ceiling: total,
        })
    };
    let sample = Sample {
        stamp: Stamp {
            machine,
            membership: 1,
            boot: 1,
            seq,
            at: now,
        },
        load: Load {
            threads: capacity(16),
            ram: capacity(8192),
            unheld_mib: None,
            load_milli: None,
            pressure: Some(pressure),
            cards: vec![],
            running: vec![],
            strengths: vec![],
        },
        probes: vec![],
    };
    let call = CallId::of(&[b"reading", machine.as_bytes(), &seq.to_le_bytes()]);
    let times = Times {
        recording: now,
        authority: now,
    };
    let presented = v.host().gate().present_machine_key(call, times).unwrap();
    let ans = v.host().call(CallReq {
        call,
        verb: fleet::REPORT,
        input: frame(bytes(&sample)).encode(),
        presented,
        for_whom: None,
        place: place(),
    });
    done(ans, &fleet::REPORT);
}
fn advertise(home: &mut Vault, peer: &mut Vault) {
    let _: PassReport = home.owner(jobs::LOOP_SERVE, &(), place());
    done(
        peer.as_this_machine(jobs::LOOP_SERVE, &(), place()),
        &jobs::LOOP_SERVE,
    );
    home.exchange_after_an_erase_with(peer);
}

#[test]
fn agents_choose_by_fit_and_warmth() {
    let mut r = Rig::new();
    let wake = r.read();
    let order = r.open(&wake).order;
    let home = &mut r.vault;
    let here = home.this_machine();
    r.activity.lock().unwrap().home = Some(here.id);
    for key in [keys::SCOPE_FILLED_BY, keys::DECIDE_FILLED_BY] {
        set(home, key, Value::Text(PORT_PACK.into()));
    }
    set(home, keys::MACHINE_EXECUTION, Value::Name(Name::new("on")));
    set(
        home,
        keys::MACHINE_WORK_ROLES,
        Value::List(vec![Value::Text("agents".into())]),
    );
    let mut peer = home.pair_a_second_machine();
    let there = peer.this_machine();
    let entries = [here, there].map(|m| {
        (
            format!("{}/agents", m.id.to_hex()),
            Value::List(vec![Value::Text(wake.binding.workload.to_hex())]),
        )
    });
    set(home, keys::LANE_ENTRIES, Value::Map(entries.into()));
    home.give(here, None, &[fleet::REPORT], Reach::Vault);
    home.give(
        there,
        None,
        &[fleet::REPORT, jobs::LOOP_SERVE],
        Reach::Vault,
    );
    home.give_a_full_copy(&mut peer);
    advertise(home, &mut peer);
    let cold: PassReport = home.owner(jobs::LOOP_PLACE, &(), place());
    assert_eq!(cold.waiting, 1);
    report(home, 1, 100);
    report(&mut peer, 1, 200);
    home.exchange_after_an_erase_with(&mut peer);
    assert!(home.tick_after(1500).refused.is_empty());
    home.exchange_after_an_erase_with(&mut peer);
    advertise(home, &mut peer);
    let machines: Vec<MachineSeen> = home.owner(verbs::MACHINE_LIST, &(), place());
    let placed = r.pass();
    let seen = r.order(order);
    assert_eq!(
        placed.placed,
        vec![(order, 1, there.id)],
        "{:?}",
        seen.state
    );
    let offers: Vec<_> = machines.iter().map(|m| (m.machine, &m.offer)).collect();
    let (winner, decision) = gpu::place::place(&seen.row, &offers, 6).unwrap();
    assert_eq!(winner, there.id);
    assert_eq!(decision.options.len(), 2);
    assert_eq!(seen.placements.len(), 1);
    assert_eq!(seen.placements[0].1.placed, decision);
    assert!(!seen.placements[0].1.ranked.why.is_empty());
    r.vault.exchange_after_an_erase_with(&mut peer);
    advertise(&mut r.vault, &mut peer);
    let log = r.activity.lock().unwrap();
    assert!(log.launches.is_empty());
    assert_eq!(log.choices, 0);
    drop(log);
    assert!(
        r.order(order)
            .attempts
            .iter()
            .all(|(_, a)| a.launch_not_asked)
    );
}

#[test]
fn door_keeps_redemption_and_closes_the_wake_shape() {
    let decl = gpu::declaration();
    let mut walked = FormNames::default();
    gpu::forms(&mut walked);
    walked.against(&decl).unwrap();
    let verb = decl
        .verbs
        .iter()
        .find(|v| v.name == verbs::ORDER_PLACE_BOUND)
        .unwrap();
    assert_eq!(verb.output, names::ORDER_OUTCOME);
    struct Check(Name);
    impl FormWalker for Check {
        fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
            if name == self.0 {
                round_trip::<T>();
            }
        }
        fn bytes(&mut self, name: Name) {
            assert_ne!(name, self.0);
        }
    }
    gpu::forms(&mut Check(verb.input.clone()));
}
fn round_trip<T: Serialize + DeserializeOwned>() {
    use serde_json::{from_value, json, to_value};
    let plain = Redemption {
        ticket: id("ticket"),
        request: id("request"),
        expected: None,
    };
    let wake = json!({"wake":{
        "room":id("room"),"lead":id("lead"),"revision":id("revision"),
        "control":"resume","prior":17,"token":"due","entry":ENTRY,"workload":id("pin")
    }});
    let raw = bytes(&(
        *b"wake",
        id("room"),
        id("lead"),
        id("revision"),
        "resume",
        17u64,
        "due",
        ENTRY,
        id("pin"),
    ));
    for (json, mut wire) in [(json!(plain), bytes(&plain)), (wake.clone(), raw)] {
        assert_eq!(bytes(&from_value::<T>(json.clone()).unwrap()), wire);
        assert_eq!(
            to_value(postcard::from_bytes::<T>(&wire).unwrap()).unwrap(),
            json
        );
        wire.push(0);
        assert!(postcard::from_bytes::<T>(&wire).is_err());
        wire.truncate(wire.len() - 2);
        assert!(postcard::from_bytes::<T>(&wire).is_err());
    }
    for key in [
        "machine", "path", "request", "args", "role", "wishes", "expected",
    ] {
        let mut invalid = wake.clone();
        invalid["wake"][key] = json!(null);
        assert!(from_value::<T>(invalid).is_err());
    }
    let mut mixed = json!(plain);
    mixed["wake"] = wake["wake"].clone();
    assert!(from_value::<T>(mixed).is_err());
    let mut short = wake;
    short["wake"].as_object_mut().unwrap().remove("entry");
    assert!(from_value::<T>(short).is_err());
}

#[test]
fn cancelled_unused_wake_order_allows_replacement_and_blocks_member_cancel() {
    let mut r = Rig::new();
    let first = r.read();
    let o1 = r.open(&first);
    assert!(matches!(o1.state, OrderState::Open { .. }));
    let initial = r.order(o1.order);
    assert!(initial.placements.is_empty());
    assert!(initial.attempts.is_empty());

    // An unrelated ordinary MEMBER at place must not cancel, read, list, or read outputs of O1.
    let bystander = r.vault.let_in("bystander", Some(place()));
    let cancel_args = CancelArgs {
        order: o1.order,
        why: gpu::words::STOPPED,
        key: None,
    };
    let refused_cancel = r.vault.call(
        Some(bystander.key),
        verbs::ORDER_CANCEL,
        frame(bytes(&cancel_args)),
        place(),
    );
    assert!(
        matches!(
            refused_cancel,
            CallAnswer::Refused { ref refusal, .. } if refusal.word == gpu::words::NO_SUCH_ORDER
        ),
        "{refused_cancel:?}"
    );
    let refused_read = r.vault.call(
        Some(bystander.key),
        verbs::ORDER_READ,
        frame(bytes(&OrderRef { order: o1.order })),
        place(),
    );
    assert!(
        matches!(
            refused_read,
            CallAnswer::Refused { ref refusal, .. } if refusal.word == gpu::words::NO_SUCH_ORDER
        ),
        "{refused_read:?}"
    );
    let refused_output = r.vault.call(
        Some(bystander.key),
        verbs::OUTPUT_READ,
        frame(bytes(&OutputAsk {
            order: o1.order,
            n: 1,
            name: None,
            from: 0,
            len: 0,
        })),
        place(),
    );
    assert!(
        matches!(
            refused_output,
            CallAnswer::Refused { ref refusal, .. } if refusal.word == gpu::words::NO_SUCH_ORDER
        ),
        "{refused_output:?}"
    );
    let bystander_list_ans = r.vault.call(
        Some(bystander.key),
        verbs::ORDER_LIST,
        frame(bytes(&())),
        place(),
    );
    let bystander_list: Vec<OrderListed> = decode(&done(bystander_list_ans, &verbs::ORDER_LIST).0);
    assert!(bystander_list.is_empty());

    // Proved lead still has read/list visibility on O1.
    let lead_read_ans = r.vault.call(
        Some(r.lead.key),
        verbs::ORDER_READ,
        frame(bytes(&OrderRef { order: o1.order })),
        place(),
    );
    let lead_seen: OrderSeen = decode(&done(lead_read_ans, &verbs::ORDER_READ).0);
    assert_eq!(lead_seen.order, o1.order);
    let lead_list_ans = r.vault.call(
        Some(r.lead.key),
        verbs::ORDER_LIST,
        frame(bytes(&())),
        place(),
    );
    let lead_list: Vec<OrderListed> = decode(&done(lead_list_ans, &verbs::ORDER_LIST).0);
    assert_eq!(lead_list.len(), 1);
    assert_eq!(lead_list[0].order, o1.order);

    // O1 remains open after the refused member cancel.
    let still_open = r.order(o1.order);
    assert!(matches!(still_open.state.state, OrderState::Open { .. }));
    assert!(still_open.cancelled.is_none());

    // Owner cancels O1: becomes Cancelled while the wake remains untaken.
    let cancelled: OrderOutcome = r.vault.owner(verbs::ORDER_CANCEL, &cancel_args, place());
    assert_eq!(
        cancelled,
        OrderOutcome {
            order: o1.order,
            state: OrderState::Cancelled,
        }
    );
    let after_cancel = r.order(o1.order);
    assert_eq!(after_cancel.state.state, OrderState::Cancelled);
    assert!(after_cancel.cancelled.is_some());
    assert!(after_cancel.placements.is_empty());
    assert!(after_cancel.attempts.is_empty());
    assert_eq!(r.read().line.takes, first.line.takes);

    // Resubmitting under unchanged (revision, control, cutoff), including a newer due token,
    // returns Cancelled cleanly without resurrecting O1.
    assert_eq!(
        r.open(&first),
        OrderOutcome {
            order: o1.order,
            state: OrderState::Cancelled,
        }
    );
    note(&mut r.vault, "later 0", &["wake", "wake-entry:orchid-2"]);
    let newer = r.read();
    assert_ne!(first.line.clock, newer.line.clock);
    assert_eq!(first.revision, newer.revision);
    assert_eq!(
        first.line.clock.as_ref().unwrap().stop_revision,
        newer.line.clock.as_ref().unwrap().stop_revision
    );
    assert_eq!(
        r.open(&newer),
        OrderOutcome {
            order: o1.order,
            state: OrderState::Cancelled,
        }
    );
    assert_eq!(r.order(o1.order).state.state, OrderState::Cancelled);

    // Owner pauses and resumes control so the carrier can open a replacement O2 != O1.
    note(&mut r.vault, "paused", &["wake-pause"]);
    note(&mut r.vault, "resumed", &["wake-pause"]);
    let after = r.read();
    assert_eq!(after.line.takes, first.line.takes);
    assert_ne!(
        after.line.clock.as_ref().unwrap().stop_revision,
        first.line.clock.as_ref().unwrap().stop_revision
    );
    let machine = r.ready_machine(after.binding.workload);
    let o2 = r.open(&after);
    assert_ne!(o2.order, o1.order);
    assert!(matches!(o2.state, OrderState::Open { .. }));
    assert_eq!(r.order(o1.order).state.state, OrderState::Cancelled);
    assert!(matches!(
        r.order(o2.order).state.state,
        OrderState::Open { .. }
    ));

    // gpu.loop.place places O2 cleanly while leaving O1 Cancelled.
    let placed = r.pass();
    assert_eq!(placed.placed, vec![(o2.order, 1, machine)]);
    assert_eq!(r.order(o2.order).state.state, OrderState::Placed { n: 1 });
    assert_eq!(r.order(o1.order).state.state, OrderState::Cancelled);
}

#[test]
fn updated_wake_clock_deadline_supersedes_unused_wake_order() {
    let mut r = Rig::new();
    let first = r.read();
    let o1 = r.open(&first);
    assert!(matches!(o1.state, OrderState::Open { .. }));
    assert_eq!(r.order(o1.order).row.cutoff_ms, Some(37_000));

    // Owner updates talk.wake.clock deadline_s from 37 to 60 without changing placement or control.
    r.set_clock(60);
    let machine = r.ready_machine(first.binding.workload);
    let after = r.read();
    assert_eq!(after.revision, first.revision);
    assert_eq!(
        after.line.clock.as_ref().unwrap().stop_revision,
        first.line.clock.as_ref().unwrap().stop_revision
    );
    assert_eq!(after.line.clock.as_ref().unwrap().deadline_s, 60);
    assert_eq!(after.line.takes, first.line.takes);

    // gpu.loop.place must not place stale O1.
    let stale_pass = r.pass();
    assert!(stale_pass.placed.is_empty());
    let seen_stale = r.order(o1.order);
    assert!(seen_stale.placements.is_empty());
    assert!(matches!(
        seen_stale.state.state,
        OrderState::Open { ref blocked, .. }
            if blocked.iter().any(|b| b.word == gpu::words::INVALID_BINDING)
    ));

    // Carrier calls gpu.order.place_bound: supersedes unused O1 as GivenUp(INVALID_BINDING)
    // and opens replacement O2 != O1 with cutoff_ms = Some(60_000).
    let o2 = r.open(&after);
    assert_ne!(o2.order, o1.order);
    assert!(matches!(o2.state, OrderState::Open { .. }));
    assert_eq!(
        r.order(o1.order).state.state,
        OrderState::GivenUp {
            why: gpu::words::INVALID_BINDING,
        }
    );
    assert_eq!(r.order(o2.order).row.cutoff_ms, Some(60_000));

    // gpu.loop.place places O2 cleanly.
    let placed = r.pass();
    assert_eq!(placed.placed, vec![(o2.order, 1, machine)]);
    assert_eq!(r.order(o2.order).state.state, OrderState::Placed { n: 1 });

    // Once placed, a further talk.wake.clock update must never supersede O2.
    r.set_clock(90);
    let later = r.read();
    assert_eq!(later.line.clock.as_ref().unwrap().deadline_s, 90);
    assert!(matches!(
        r.submit(wire(&later, ENTRY)),
        CallAnswer::Refused { .. }
    ));
    assert_eq!(r.order(o2.order).state.state, OrderState::Placed { n: 1 });
}
