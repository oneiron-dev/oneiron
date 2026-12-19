//! A real Gate journals the launch and reads the scope through its injected
//! port. Drive the same port directly to vary one wire field or restart it.

use core_base::{
    Id, Purpose,
    register::{Name, Refusal},
};
use core_gate::effect::{LookUp, OutsidePort, SendOutcome, WireRequest};
use core_gate::{
    tick::TickBudget,
    types::{CallId, ReceiptEnd},
};
use core_pack_api::decls::{
    checkin::classes::REVERSIBLE_WORK,
    secret::{RequestClass, RequestShape},
};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    FarAnswer, HookOutcome, HookPoint, Pin, PortCall, PortDecl, PortOperation, Reach, RequestFrame,
    Undo, VerbDecl, Version,
};
use core_rows::{
    scope::{Moment, Place},
    store::{BlobHash, View},
};
use core_secret::{Keystore, PublicKey, PurposeSigner, Signature, verify};
use host_node::outside::rented::*;
use proofs_host::{Machine, decode, done, frame, open};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, MutexGuard};

const HOST: &str = "linux-scope.host";
const PORT: Name = Name::new("trialscope.host");
const LAUNCH: Name = Name::new("trialscope.launch");
const STATUS: Name = Name::new("trialscope.status");
const START: Name = Name::new("trialscope.host.launch");
const READ: Name = Name::new("trialscope.host.look_up");
const EXPIRED: u64 = 7000;
const RELEASED: u64 = 2100;
const NORMAL: Name = Name::new("gpu.exited");
const DATA: &[u8] = b"result";

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.rented"), &[label.as_bytes()])
}

fn bytes(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

fn declaration() -> Declaration {
    let mut d = Declaration::new(Name::new("trialscope"), Version::new(1, 0, 0));
    const FORM: Name = Name::new("trialscope.form");
    const KEEP: Name = Name::new("trialscope.keep");
    d.body = BodyForm::Compiled;
    d.effects.push(EffectDecl {
        name: KEEP,
        guarded: false,
    });
    let mut port = PortDecl::new(PORT, FORM, FORM);
    for (verb, operation, path, reach, class) in [
        (
            LAUNCH,
            START,
            "/scope/launch",
            Reach::EffectOutside,
            RequestClass::Send,
        ),
        (
            STATUS,
            READ,
            "/scope/look_up",
            Reach::ReadOutside,
            RequestClass::Read,
        ),
    ] {
        port.operations
            .push(PortOperation::new(operation.clone(), reach, FORM, FORM));
        d.verbs.push(
            VerbDecl::write(verb, FORM, FORM, REVERSIBLE_WORK, Undo::OneWay, &[KEEP])
                .calling(PORT, operation),
        );
        d.requests.shapes.push(RequestShape {
            host: HOST.into(),
            method: "POST".into(),
            path: path.into(),
            class,
        });
    }
    d.ports_offered.push(port);
    d
}

struct Caller;
impl CompiledBody for Caller {
    fn pin(&self) -> Pin {
        declaration().pin()
    }
    fn call(
        &self,
        verb: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let (op, path) = if *verb == LAUNCH {
            (START, "/scope/launch")
        } else {
            (READ, "/scope/look_up")
        };
        let request = RequestFrame {
            host: HOST.into(),
            method: "POST".into(),
            path: path.into(),
            body: decode::<ActInput>(input).args,
            ..Default::default()
        };
        let answer = core.call_port(&PortCall::new(PORT, op), &request.encode(), None);
        let output = if *verb == LAUNCH {
            bytes(&answer.journalled()?)
        } else {
            answer.answered()?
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

#[derive(Debug, Deserialize, PartialEq, Eq)]
enum State {
    NotKnown,
    Running {
        cutoff_at: Option<Moment>,
    },
    Stopping,
    Ended {
        end: (Name, u64, Option<i32>, Option<BlobHash>),
        outputs: Vec<(String, BlobHash, u64)>,
    },
    CannotTell,
}

type Facts = (
    Id,
    Vec<Name>,
    Vec<Name>,
    Vec<(String, String)>,
    Vec<String>,
    Vec<(String, Name, u64, Vec<String>, Option<Id>, Option<Moment>)>,
    u32,
    u32,
    u64,
    u64,
    u64,
    Vec<(Id, Option<Moment>)>,
    Vec<Id>,
    bool,
    Option<Moment>,
);

fn running() -> State {
    State::Running {
        cutoff_at: Some(Moment(EXPIRED)),
    }
}

fn launch_bytes(names: &[&str]) -> Vec<u8> {
    // ScopeLaunch with a device claim and a tool, in the pack's wire order.
    let claim = (Name::new("gpu"), 1u32, 8u64, vec!["f16"], 0u8);
    let request = (
        2u32,
        512u64,
        300u64,
        vec![claim],
        vec![("compiler", "1")],
        false,
    );
    bytes(&(
        id("key"),
        Name::new("gpu.rented"),
        b"spec".as_slice(),
        vec!["-q"],
        request,
        vec!["unit-1"],
        Some(Moment(EXPIRED)),
        vec![Name::new("gpu.require.file_wall")],
        Name::new("gpu.closed"),
        names,
    ))
}

fn post(op: &str, payload: Vec<u8>) -> WireRequest {
    WireRequest {
        act: CallId::of(&[op.as_bytes()]).0,
        number: 0,
        destination: HOST.into(),
        method: "POST".into(),
        path: format!("/scope/{op}"),
        payload,
        query: vec![],
        headers: vec![],
        header: None,
        is_look_up: false,
        within_ms: None,
    }
}

fn keyed(op: &str) -> WireRequest {
    post(op, bytes(&id("key")))
}
fn output(name: &str, from: u64, len: u64) -> WireRequest {
    post("output", bytes(&(id("key"), name, from, len)))
}
fn receipt(request: &WireRequest) -> WireRequest {
    let op = request.path.strip_prefix("/scope/").unwrap();
    WireRequest {
        method: "GET".into(),
        path: "/scope/receipt".into(),
        is_look_up: true,
        payload: vec![],
        query: vec![
            ("key".into(), id("key").to_hex()),
            ("op".into(), op.into()),
            ("act".into(), request.act.to_hex()),
        ],
        ..request.clone()
    }
}

fn ok(answer: &[u8]) -> Vec<u8> {
    let far = FarAnswer::read(answer).unwrap();
    assert_eq!(far.status, 200);
    far.body
}

fn asset() -> Asset {
    Asset {
        account: id("account"),
        key: id("key"),
        label: "trial".into(),
        resource: "slot-1".into(),
        box_id: id("box"),
    }
}

fn object(name: &str) -> Object {
    Object {
        name: name.into(),
        hash: BlobHash::of(DATA),
        bytes: DATA.len() as u64,
        link: false,
    }
}

fn exit(names: &[&str]) -> Exit {
    Exit {
        at: 4700,
        cause: NORMAL,
        code: Some(0),
        stream_complete: true,
        outputs: names.iter().map(|name| object(name)).collect(),
    }
}

struct Provider {
    ready: Option<Ready>,
    starts: Vec<(Asset, Vec<u8>, u64)>,
    signals: Vec<(Asset, Vec<u8>)>,
    stops: Vec<Asset>,
    exit: Option<Exit>,
    data: Vec<u8>,
    ranges: Vec<(String, u64, u64)>,
    inventory: Inventory,
    deletes: Vec<(Asset, Vec<String>)>,
    confirmed: bool,
}

struct Recorded(Mutex<Provider>);
impl Transport for Recorded {
    fn ready(&self) -> Option<Ready> {
        self.0.lock().unwrap().ready.clone()
    }
    fn start(&self, asset: &Asset, launch: &[u8], until: u64) {
        self.0
            .lock()
            .unwrap()
            .starts
            .push((asset.clone(), launch.to_vec(), until));
    }
    fn signal(&self, asset: &Asset, signal: &[u8]) {
        self.0
            .lock()
            .unwrap()
            .signals
            .push((asset.clone(), signal.to_vec()));
    }
    fn stop(&self, asset: &Asset) {
        self.0.lock().unwrap().stops.push(asset.clone());
    }
    fn end(&self) -> Option<Exit> {
        self.0.lock().unwrap().exit.clone()
    }
    fn range(&self, name: &str, from: u64, len: u64) -> Option<Vec<u8>> {
        let mut p = self.0.lock().unwrap();
        p.ranges.push((name.into(), from, len));
        Some(
            p.data
                .iter()
                .skip(from as usize)
                .take(len as usize)
                .copied()
                .collect(),
        )
    }
    fn inventory(&self) -> Inventory {
        self.0.lock().unwrap().inventory.clone()
    }
    fn delete(&self, asset: &Asset, linked: &[String]) -> bool {
        let mut p = self.0.lock().unwrap();
        p.deletes.push((asset.clone(), linked.to_vec()));
        p.confirmed
    }
}

struct Slot {
    assignment: Option<(Assignment, Signature)>,
    issuer: PublicKey,
    now: u64,
    paused: bool,
    revoked: bool,
    public: Option<Vec<u8>>,
    clean: bool,
    record: Option<Vec<u8>>,
}
struct Home {
    paired: PurposeSigner,
    slot: Mutex<Slot>,
}
impl Custody for Home {
    fn assignment(&self) -> Option<(Assignment, Signature)> {
        self.slot.lock().unwrap().assignment.clone()
    }
    fn issuer(&self) -> PublicKey {
        self.slot.lock().unwrap().issuer
    }
    fn signer(&self) -> &PurposeSigner {
        &self.paired
    }
    fn now(&self) -> u64 {
        self.slot.lock().unwrap().now
    }
    fn paused(&self) -> bool {
        self.slot.lock().unwrap().paused
    }
    fn revoked(&self) -> bool {
        self.slot.lock().unwrap().revoked
    }
    fn public_input(&self, launch: &[u8]) -> bool {
        self.slot.lock().unwrap().public.as_deref() == Some(launch)
    }
    fn scan(&self, name: &str, data: &[u8]) -> bool {
        self.slot.lock().unwrap().clean && !name.is_empty() && data == DATA
    }
    fn committed(&self, key: Id, obj: &Object, receipt: Id) -> bool {
        key == id("key") && obj == &object(&obj.name) && receipt == id(&obj.name)
    }
    fn load(&self) -> Option<Vec<u8>> {
        self.slot.lock().unwrap().record.clone()
    }
    fn save(&self, record: &[u8]) {
        self.slot.lock().unwrap().record = Some(record.to_vec());
    }
}

struct Rig {
    scope: Arc<RentedScope>,
    provider: Arc<Recorded>,
    home: Arc<Home>,
    launch: WireRequest,
}

impl Rig {
    fn new(names: &[&str], disposable: bool) -> Self {
        Self::issued(names, disposable, false, |_| {})
    }
    fn issued(
        names: &[&str],
        disposable: bool,
        self_issued: bool,
        adjust: impl FnOnce(&mut Assignment),
    ) -> Self {
        let mut keys = Keystore::in_memory();
        let owner = keys.generate();
        let device = if self_issued { owner } else { keys.generate() };
        let issuer = keys.signer_for(&owner, AUTHORIZE).unwrap();
        let paired = keys.signer_for(&device, OBSERVE).unwrap();
        let launch = post("launch", launch_bytes(names));
        let mut a = Assignment {
            vault: id("vault"),
            place: id("place"),
            machine: paired.public().id(),
            asset: asset(),
            act: launch.act,
            number: launch.number,
            pin: BlobHash::of(&launch.payload),
            device: "unit-1".into(),
            lease: id("lease"),
            until: EXPIRED,
            generation: 3,
            disposable,
        };
        adjust(&mut a);
        let signature = issuer.sign(&bytes(&a));
        let ready = Ready {
            asset: asset(),
            device: a.device.clone(),
            generation: a.generation,
            cutoff: EXPIRED,
            tree_kill: true,
            empty_proof: true,
            isolated: true,
        };
        let home = Arc::new(Home {
            paired,
            slot: Mutex::new(Slot {
                assignment: Some((a, signature)),
                issuer: issuer.public(),
                now: RELEASED,
                paused: false,
                revoked: false,
                public: Some(launch.payload.clone()),
                clean: true,
                record: None,
            }),
        });
        let provider = Arc::new(Recorded(Mutex::new(Provider {
            ready: Some(ready),
            starts: vec![],
            signals: vec![],
            stops: vec![],
            exit: None,
            data: DATA.to_vec(),
            ranges: vec![],
            inventory: Inventory {
                complete: true,
                assets: vec![asset()],
                linked: vec!["disk".into(), "address".into()],
                resolved: true,
            },
            deletes: vec![],
            confirmed: false,
        })));
        let scope = Arc::new(RentedScope::new(id("key"), provider.clone(), home.clone()));
        Self {
            scope,
            provider,
            home,
            launch,
        }
    }

    fn slot(&self) -> MutexGuard<'_, Slot> {
        self.home.slot.lock().unwrap()
    }
    fn remote(&self) -> MutexGuard<'_, Provider> {
        self.provider.0.lock().unwrap()
    }
    fn reopen(&mut self) {
        self.slot().assignment = None;
        self.scope = Arc::new(RentedScope::new(
            id("key"),
            self.provider.clone(),
            self.home.clone(),
        ));
    }
    fn send(&self, request: &WireRequest) -> Vec<u8> {
        match self.scope.send(request.act, &bytes(request)) {
            SendOutcome::Sent { answer } => ok(&answer),
            other => panic!("{}: {other:?}", request.path),
        }
    }
    fn state(&self, request: &WireRequest) -> State {
        decode(&self.send(request))
    }
    fn refused(&self, request: &WireRequest) {
        let result = self.scope.send(request.act, &bytes(request));
        assert!(matches!(result, SendOutcome::Failed { .. }), "{result:?}");
    }
    fn unknown(&self, request: &WireRequest) {
        assert_eq!(
            self.scope.look_up(request.act, &bytes(request)),
            LookUp::CannotTell
        );
    }
    fn taken(&self, request: &WireRequest) -> State {
        let ask = receipt(request);
        match self.scope.look_up(ask.act, &bytes(&ask)) {
            LookUp::Answered { answer } => decode(&ok(&answer)),
            other => panic!("{other:?}"),
        }
    }
    fn evidence(&self) -> Observation {
        let (observation, signature) = self.scope.observation().unwrap();
        let paired = self.home.signer().public();
        assert_eq!(observation.assignment.machine, paired.id());
        assert!(verify(&paired, OBSERVE, &bytes(&observation), &signature));
        assert!(!verify(
            &paired,
            AUTHORIZE,
            &bytes(&observation),
            &signature
        ));
        observation
    }
    fn finish(&self, exit: Exit) {
        self.slot().now = exit.at;
        self.remote().exit = Some(exit);
        self.scope.tick();
    }

    fn through_gate(&self) {
        let machine = Machine::new();
        let mut opening = machine.opening();
        opening.compiled.push(declaration());
        opening.bodies.push(Arc::new(Caller));
        opening.ports.outside.insert(PORT, self.scope.clone());
        let mut host = open(opening);
        let install = Name::new("pack.install");
        let answer = host
            .call_with_this_machines_key(
                CallId::of(&[b"install"]),
                install.clone(),
                frame(declaration().encode()),
                core_vault::log::log_place(),
            )
            .unwrap();
        done(answer, &install);
        machine.at(1100);
        let report = host.tick(TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        machine.at(2000);
        let place = Place::whole_world(id("place"));
        let sent = host
            .call_with_this_machines_key(
                CallId(self.launch.act),
                LAUNCH,
                frame(self.launch.payload.clone()),
                place,
            )
            .unwrap();
        let (key, receipt) = done(sent, &LAUNCH);
        assert_eq!(receipt.end, ReceiptEnd::IntentWritten);
        assert_eq!(
            decode::<core_pack_api::RequestKey>(&key).act,
            self.launch.act
        );
        assert!(self.remote().starts.is_empty());
        machine.at(RELEASED);
        let report = host.tick(TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        assert_eq!(
            self.remote().starts,
            [(asset(), self.launch.payload.clone(), EXPIRED)]
        );
        machine.at(2200);
        let seen = host
            .call_with_this_machines_key(
                CallId::of(&[b"status"]),
                STATUS,
                frame(bytes(&id("key"))),
                place,
            )
            .unwrap();
        assert_eq!(decode::<State>(&ok(&done(seen, &STATUS).0)), running());
        host.close();
    }
}

fn release_fences() {
    let r = Rig::new(&["out"], false);
    let ready = r.remote().ready.clone().unwrap();
    r.remote().ready = None;
    r.refused(&r.launch);
    for bad in [
        Ready {
            cutoff: 0,
            ..ready.clone()
        },
        Ready {
            cutoff: EXPIRED + 1,
            ..ready.clone()
        },
        Ready {
            tree_kill: false,
            ..ready.clone()
        },
        Ready {
            empty_proof: false,
            ..ready.clone()
        },
        Ready {
            isolated: false,
            ..ready.clone()
        },
        Ready {
            generation: 4,
            ..ready.clone()
        },
        Ready {
            device: "other".into(),
            ..ready.clone()
        },
        Ready {
            asset: Asset {
                account: id("other"),
                ..asset()
            },
            ..ready.clone()
        },
    ] {
        r.remote().ready = Some(bad);
        r.refused(&r.launch);
    }
    r.remote().ready = Some(ready);
    r.slot().paused = true;
    r.refused(&r.launch);
    r.slot().paused = false;
    r.slot().revoked = true;
    r.refused(&r.launch);
    r.slot().revoked = false;
    r.slot().now = EXPIRED;
    r.refused(&r.launch);
    r.slot().now = RELEASED;
    r.slot().public = None;
    r.refused(&r.launch);
    r.slot().public = Some(r.launch.payload.clone());
    r.refused(&WireRequest {
        number: 1,
        ..r.launch.clone()
    });
    r.refused(&WireRequest {
        act: id("wrong"),
        ..r.launch.clone()
    });
    r.refused(&WireRequest {
        destination: String::new(),
        ..r.launch.clone()
    });
    r.refused(&post("look_up", bytes(&id("foreign"))));
    r.slot().assignment.as_mut().unwrap().0.place = id("tampered");
    r.refused(&r.launch);
    r.slot().assignment = None;
    r.refused(&r.launch);
    assert!(r.remote().starts.is_empty());
    assert!(r.home.load().is_none());

    for invalid in [
        Rig::issued(&[], false, true, |_| {}),
        Rig::issued(&[], false, false, |a| a.machine = id("foreign")),
        Rig::issued(&[], false, false, |a| a.asset.key = id("foreign")),
        Rig::issued(&[], false, false, |a| a.pin = BlobHash::of(b"spec")),
        Rig::new(&["../out"], false),
        Rig::new(&["out", "out"], false),
    ] {
        invalid.refused(&invalid.launch);
        assert!(invalid.remote().starts.is_empty());
    }
}

fn mismatched_receipts(r: &Rig) {
    let valid = receipt(&r.launch);
    r.unknown(&WireRequest {
        number: 1,
        ..valid.clone()
    });
    for i in 0..3 {
        let mut wrong = valid.clone();
        wrong.query[i].1 = if i == 1 {
            "stop".into()
        } else {
            id("other").to_hex()
        };
        r.unknown(&wrong);
    }
    let mut swapped = valid;
    swapped.query.swap(0, 2);
    r.unknown(&swapped);
    r.unknown(&receipt(&WireRequest {
        act: id("foreign"),
        ..r.launch.clone()
    }));
}

#[test]
fn signed_scope() {
    release_fences();
    let mut r = Rig::new(&["out"], false);
    let a = r.home.assignment().unwrap().0;
    let describe = post("describe", vec![]);
    let facts: Facts = decode(&r.send(&describe));
    assert_eq!(facts.0, a.machine);
    assert!(facts.13);
    r.refused(&post("describe", vec![0]));
    r.unknown(&receipt(&r.launch));
    assert_eq!(r.state(&keyed("look_up")), State::NotKnown);
    r.through_gate();
    assert_eq!(r.taken(&r.launch), running());
    mismatched_receipts(&r);
    let signal = WireRequest {
        destination: "another.example".into(),
        number: 5,
        ..post("signal", bytes(&(id("key"), 0u8, 75u8)))
    };
    assert_eq!(r.state(&signal), running());
    r.reopen();
    assert_eq!(r.state(&signal), running());
    assert_eq!(r.taken(&signal), running());
    r.refused(&WireRequest {
        payload: bytes(&(id("key"), 1u8)),
        ..signal.clone()
    });
    assert_eq!(r.remote().signals, [(asset(), signal.payload)]);
    assert_eq!(r.state(&r.launch), running());
    r.refused(&WireRequest {
        act: id("new"),
        ..r.launch.clone()
    });
    assert_eq!(r.remote().starts.len(), 1);
    assert!(r.scope.observation().is_none());
    r.slot().now = EXPIRED - 1;
    r.scope.tick();
    assert!(r.remote().stops.is_empty());
    r.slot().now = EXPIRED;
    r.scope.tick();
    r.reopen();
    r.scope.tick();
    assert_eq!(r.remote().stops, [asset()]);
    assert_eq!(r.state(&keyed("look_up")), State::Stopping);
    let end = Exit {
        at: EXPIRED + 10,
        cause: Name::new("gpu.time_limit"),
        stream_complete: false,
        ..exit(&["out"])
    };
    r.finish(end.clone());
    let observation = r.evidence();
    assert_eq!(observation.assignment, a);
    assert_eq!(observation.released, RELEASED);
    assert_eq!(observation.end, end);
    assert!(observation.loss && !observation.success);
    assert_eq!(
        r.state(&keyed("look_up")),
        State::Ended {
            end: (end.cause, end.at - RELEASED, Some(0), None),
            outputs: vec![("out".into(), BlobHash::of(DATA), 6)]
        }
    );
    assert_eq!(r.taken(&r.launch), r.state(&keyed("look_up")));
}

fn bad_outputs() {
    let r = Rig::new(&["out"], false);
    assert_eq!(r.state(&r.launch), running());
    r.finish(exit(&["out"]));
    for ask in [
        output("../out", 0, 6),
        output("unknown", 0, 6),
        output("out", 1, 6),
        output("out", 1, u64::MAX),
    ] {
        r.refused(&ask);
    }
    assert!(r.remote().ranges.is_empty());
    let whole = output("out", 0, 6);
    r.remote().data.pop();
    r.refused(&whole);
    assert!(!r.scope.acknowledge("out", id("out")));
    r.remote().data = b"forged".to_vec();
    r.refused(&whole);
    assert!(!r.scope.acknowledge("out", id("out")));
    r.remote().data = DATA.to_vec();
    r.slot().clean = false;
    r.refused(&whole);
    assert!(!r.scope.acknowledge("out", id("out")));
    assert!(!r.evidence().success);
    assert!(!r.scope.down());
    assert!(r.remote().deletes.is_empty());
}

#[test]
fn custody_before_delete() {
    bad_outputs();
    let mut r = Rig::new(&["out", "log"], false);
    r.through_gate();
    r.finish(exit(&["out", "log"]));
    let forget = keyed("forget");
    r.refused(&forget);
    r.unknown(&receipt(&forget));
    assert!(!r.scope.acknowledge("out", id("out")));
    assert_eq!(r.send(&output("out", 3, 3)), b"ult");
    r.reopen();
    r.remote().exit = None;
    assert!(!r.scope.acknowledge("out", id("out")));
    assert_eq!(r.send(&output("out", 0, 3)), b"res");
    assert_eq!(
        r.remote().ranges,
        [("out".into(), 3, 3), ("out".into(), 0, 3)]
    );
    r.reopen();
    assert!(!r.scope.acknowledge("out", id("log")));
    assert!(!r.scope.acknowledge("log", id("log")));
    assert!(!r.scope.down());
    r.refused(&forget);
    assert!(r.evidence().proofs.is_empty());
    assert!(r.scope.acknowledge("out", id("out")));
    assert_eq!(r.send(&output("log", 0, 6)), DATA);
    r.slot().now = EXPIRED;
    r.refused(&forget);
    r.unknown(&receipt(&forget));
    assert!(!r.scope.down());
    assert!(r.remote().deletes.is_empty());
    assert!(!r.evidence().success);
    r.reopen();
    assert!(r.scope.acknowledge("out", id("out")));
    assert_eq!(r.evidence().proofs, [("out".into(), id("out"))]);
    assert!(r.scope.acknowledge("log", id("log")));
    let observed = r.evidence();
    assert!(observed.success && !observed.loss);
    assert_eq!(observed.proofs.len(), 2);
    assert!(matches!(r.state(&forget), State::Ended { .. }));
    assert!(r.remote().deletes.is_empty());
    r.reopen();
    assert_eq!(r.evidence(), observed);
    assert_eq!(r.taken(&forget), r.state(&forget));
    assert!(!r.scope.down());
    assert_eq!(r.remote().deletes.len(), 1);
    r.remote().inventory.assets.clear();
    r.remote().inventory.linked.clear();
    assert!(r.scope.down());
}

fn expiry() {
    for end in [
        Exit {
            stream_complete: false,
            ..exit(&["out"])
        },
        Exit {
            outputs: vec![Object {
                link: true,
                ..object("out")
            }],
            ..exit(&[])
        },
        exit(&["alien"]),
        exit(&["../out"]),
        exit(&["out", "out"]),
    ] {
        let r = Rig::new(&["out"], true);
        assert_eq!(r.state(&r.launch), running());
        let stream = end.stream_complete;
        r.finish(end);
        r.slot().now = EXPIRED;
        if stream {
            r.refused(&output("out", 0, 6));
            assert!(r.remote().ranges.is_empty());
        }
        assert!(!r.scope.down());
        assert!(!r.evidence().success);
        assert!(r.remote().deletes.is_empty());
    }
    let r = Rig::new(&["out"], true);
    assert_eq!(r.state(&r.launch), running());
    r.finish(exit(&["out"]));
    assert!(!r.scope.down());
    assert!(r.remote().deletes.is_empty());
    r.slot().now = EXPIRED;
    assert!(!r.scope.down());
    assert_eq!(r.remote().deletes.len(), 1);
    assert!(!r.evidence().success);
}

fn collisions(r: &Rig) {
    let unrelated = Asset {
        account: id("b"),
        key: id("k"),
        label: "other".into(),
        resource: "slot-2".into(),
        box_id: id("c"),
    };
    for collision in [
        Asset {
            account: asset().account,
            ..unrelated.clone()
        },
        Asset {
            key: asset().key,
            ..unrelated.clone()
        },
        Asset {
            label: asset().label,
            ..unrelated.clone()
        },
        Asset {
            resource: asset().resource,
            ..unrelated.clone()
        },
        Asset {
            box_id: asset().box_id,
            ..unrelated.clone()
        },
    ] {
        r.remote().inventory.assets = vec![asset(), collision.clone()];
        assert!(!r.scope.down());
        r.remote().inventory.assets = vec![collision];
        assert!(!r.scope.down());
    }
    assert!(r.remote().deletes.is_empty());
    r.remote().inventory.assets = vec![asset(), unrelated];
}

#[test]
fn resume_cleanup() {
    expiry();
    let paused = Rig::new(&[], false);
    paused.remote().ready.as_mut().unwrap().cutoff = EXPIRED - 1;
    assert_eq!(paused.state(&paused.launch), running());
    paused.slot().paused = true;
    paused.scope.tick();
    assert_eq!(paused.remote().stops, [asset()]);

    let mut r = Rig::new(&["out"], false);
    r.through_gate();
    let stop = keyed("stop");
    assert_eq!(r.state(&stop), State::Stopping);
    r.reopen();
    assert_eq!(r.state(&stop), State::Stopping);
    assert_eq!(r.taken(&stop), State::Stopping);
    assert_eq!(r.remote().stops, [asset()]);
    assert!(!r.scope.down());
    r.finish(Exit {
        cause: Name::new("gpu.stopped"),
        ..exit(&["out"])
    });
    assert_eq!(r.send(&output("out", 0, 6)), DATA);
    assert!(!r.scope.down());
    assert!(r.scope.acknowledge("out", id("out")));
    r.reopen();
    assert!(!r.evidence().success);
    collisions(&r);
    assert!(!r.scope.down());
    let expected = (asset(), vec!["disk".into(), "address".into()]);
    assert_eq!(r.remote().deletes, [expected.clone()]);
    r.reopen();
    r.remote().inventory.resolved = false;
    assert!(!r.scope.down());
    assert_eq!(r.remote().deletes.len(), 1);
    r.remote().inventory.resolved = true;
    r.remote().confirmed = true;
    assert!(!r.scope.down());
    assert_eq!(r.remote().deletes, [expected.clone(), expected]);
    r.remote().inventory.assets.clear();
    assert!(!r.scope.down());
    r.remote().inventory.linked.clear();
    r.remote().inventory.complete = false;
    assert!(!r.scope.down());
    r.remote().inventory.complete = true;
    assert!(r.scope.down());
    assert_eq!(r.remote().deletes.len(), 2);
}
