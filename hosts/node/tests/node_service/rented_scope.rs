//! The port to a rented machine (`outside::rented`): it releases one signed launch and no other, keeps the results in
//! the house's custody before it lets the machine go, and stops, observes and deletes over any number of restarts.

use core_base::register::Name;
use core_base::{Id, Purpose};
use core_gate::effect::{LookUp, OutsidePort, SendOutcome, WireRequest};
use core_pack_api::FarAnswer;
use core_rows::scope::Moment;
use core_rows::store::BlobHash;
use core_secret::{Keystore, PublicKey, PurposeSigner, Signature, verify};
use host_node::outside::rented::*;
use proofs_host::decode;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, MutexGuard};

const EXPIRED: u64 = 7000;
const RELEASED: u64 = 2100;
const DATA: &[u8] = b"result";

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.rented"), &[label.as_bytes()])
}

fn bytes(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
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

const RUNNING: State = State::Running {
    cutoff_at: Some(Moment(EXPIRED)),
};

fn post(op: &str, payload: Vec<u8>) -> WireRequest {
    WireRequest {
        act: id(op),
        number: 0,
        destination: "linux-scope.host".into(),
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

/// A launch in the pack's wire order, with a device claim and a tool, that says these outputs.
fn launch(outputs: &[&str]) -> WireRequest {
    let claim = (Name::new("gpu"), 1u32, 8u64, vec!["f16"], 0u8);
    let request = (
        2u32,
        512u64,
        300u64,
        vec![claim],
        vec![("compiler", "1")],
        false,
    );
    let require = vec![Name::new("gpu.require.file_wall")];
    let ask = (
        id("key"),
        Name::new("gpu.rented"),
        b"spec".as_slice(),
        vec!["-q"],
        request,
        vec!["unit-1"],
        Some(Moment(EXPIRED)),
        require,
        Name::new("gpu.closed"),
        outputs,
    );
    post("launch", bytes(&ask))
}

fn keyed(op: &str) -> WireRequest {
    post(op, bytes(&id("key")))
}

fn output(name: &str, from: u64, len: u64) -> WireRequest {
    post("output", bytes(&(id("key"), name, from, len)))
}

/// The question what became of a request.
fn receipt(of: &WireRequest) -> WireRequest {
    let op = of.path.strip_prefix("/scope/").unwrap().to_string();
    let query = vec![
        ("key".into(), id("key").to_hex()),
        ("op".into(), op),
        ("act".into(), of.act.to_hex()),
    ];
    WireRequest {
        method: "GET".into(),
        path: "/scope/receipt".into(),
        is_look_up: true,
        payload: vec![],
        query,
        ..of.clone()
    }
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
        cause: Name::new("gpu.exited"),
        code: Some(0),
        stream_complete: true,
        outputs: names.iter().map(|name| object(name)).collect(),
    }
}

/// The far side and the house: what they answer, and what they were told.
struct Both {
    ready: Option<Ready>,
    exit: Option<Exit>,
    data: Vec<u8>,
    inventory: Inventory,
    confirmed: bool,
    starts: Vec<(Asset, u64)>,
    signals: usize,
    stops: usize,
    ranges: usize,
    deletes: Vec<Vec<String>>,
    assignment: Option<(Assignment, Signature)>,
    issuer: PublicKey,
    now: u64,
    paused: bool,
    revoked: bool,
    public: bool,
    clean: bool,
    record: Option<Vec<u8>>,
}

struct Rented {
    state: Mutex<Both>,
    paired: PurposeSigner,
}

impl Rented {
    fn at(&self) -> MutexGuard<'_, Both> {
        self.state.lock().unwrap()
    }
}

impl Transport for Rented {
    fn ready(&self) -> Option<Ready> {
        self.at().ready.clone()
    }
    fn start(&self, asset: &Asset, _: &[u8], until: u64) {
        self.at().starts.push((asset.clone(), until));
    }
    fn signal(&self, _: &Asset, _: &[u8]) {
        self.at().signals += 1;
    }
    fn stop(&self, _: &Asset) {
        self.at().stops += 1;
    }
    fn end(&self) -> Option<Exit> {
        self.at().exit.clone()
    }
    fn range(&self, _: &str, from: u64, len: u64) -> Option<Vec<u8>> {
        let mut far = self.at();
        far.ranges += 1;
        Some(
            far.data
                .iter()
                .skip(from as usize)
                .take(len as usize)
                .copied()
                .collect(),
        )
    }
    fn inventory(&self) -> Inventory {
        self.at().inventory.clone()
    }
    fn delete(&self, _: &Asset, linked: &[String]) -> bool {
        let mut far = self.at();
        far.deletes.push(linked.to_vec());
        far.confirmed
    }
}

impl Custody for Rented {
    fn assignment(&self) -> Option<(Assignment, Signature)> {
        self.at().assignment.clone()
    }
    fn issuer(&self) -> PublicKey {
        self.at().issuer
    }
    fn signer(&self) -> &PurposeSigner {
        &self.paired
    }
    fn now(&self) -> u64 {
        self.at().now
    }
    fn paused(&self) -> bool {
        self.at().paused
    }
    fn revoked(&self) -> bool {
        self.at().revoked
    }
    fn public_input(&self, _: &[u8]) -> bool {
        self.at().public
    }
    fn scan(&self, _: &str, data: &[u8]) -> bool {
        self.at().clean && data == DATA
    }
    fn committed(&self, _: Id, of: &Object, receipt: Id) -> bool {
        receipt == id(&of.name)
    }
    fn load(&self) -> Option<Vec<u8>> {
        self.at().record.clone()
    }
    fn save(&self, record: &[u8]) {
        self.at().record = Some(record.to_vec());
    }
}

struct Rig {
    scope: RentedScope,
    both: Arc<Rented>,
    launch: WireRequest,
}

impl Rig {
    fn new(outputs: &[&str], disposable: bool) -> Rig {
        Rig::issued(outputs, disposable, false, |_| {})
    }

    fn issued(
        outputs: &[&str],
        disposable: bool,
        self_issued: bool,
        adjust: impl FnOnce(&mut Assignment),
    ) -> Rig {
        let mut keys = Keystore::in_memory();
        let owner = keys.generate();
        let device = if self_issued { owner } else { keys.generate() };
        let issuer = keys.signer_for(&owner, AUTHORIZE).unwrap();
        let paired = keys.signer_for(&device, OBSERVE).unwrap();
        let launch = launch(outputs);
        let mut assignment = Assignment {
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
        adjust(&mut assignment);
        let signature = issuer.sign(&bytes(&assignment));
        let ready = Ready {
            asset: asset(),
            device: "unit-1".into(),
            generation: 3,
            cutoff: EXPIRED,
            tree_kill: true,
            empty_proof: true,
            isolated: true,
        };
        let inventory = Inventory {
            complete: true,
            assets: vec![asset()],
            linked: vec!["disk".into(), "address".into()],
            resolved: true,
        };
        let state = Mutex::new(Both {
            ready: Some(ready),
            exit: None,
            data: DATA.to_vec(),
            inventory,
            confirmed: false,
            starts: vec![],
            signals: 0,
            stops: 0,
            ranges: 0,
            deletes: vec![],
            assignment: Some((assignment, signature)),
            issuer: issuer.public(),
            now: RELEASED,
            paused: false,
            revoked: false,
            public: true,
            clean: true,
            record: None,
        });
        let both = Arc::new(Rented { state, paired });
        Rig {
            scope: RentedScope::new(id("key"), both.clone(), both.clone()),
            both,
            launch,
        }
    }

    fn launched(outputs: &[&str], disposable: bool) -> Rig {
        let rig = Rig::new(outputs, disposable);
        assert_eq!(rig.state(&rig.launch), RUNNING);
        rig
    }

    fn at(&self) -> MutexGuard<'_, Both> {
        self.both.at()
    }

    /// The host starts again: the assignment was read once, and only its own record is left.
    fn reopen(&mut self) {
        self.at().assignment = None;
        self.scope = RentedScope::new(id("key"), self.both.clone(), self.both.clone());
    }

    fn send(&self, request: &WireRequest) -> Vec<u8> {
        let SendOutcome::Sent { answer } = self.scope.send(request.act, &bytes(request)) else {
            panic!("{} is sent", request.path)
        };
        FarAnswer::read(&answer).unwrap().body
    }

    fn state(&self, request: &WireRequest) -> State {
        decode(&self.send(request))
    }

    fn refused(&self, request: &WireRequest) {
        let outcome = self.scope.send(request.act, &bytes(request));
        assert!(matches!(outcome, SendOutcome::Failed { .. }), "{outcome:?}");
    }

    /// What the port tells of a request that was sent before; none when it cannot tell.
    fn became(&self, asked: &WireRequest) -> Option<State> {
        match self.scope.look_up(asked.act, &bytes(asked)) {
            LookUp::Answered { answer } => Some(decode(&FarAnswer::read(&answer).unwrap().body)),
            other => {
                assert_eq!(other, LookUp::CannotTell);
                None
            }
        }
    }

    fn evidence(&self) -> Observation {
        let (observation, signature) = self.scope.observation().unwrap();
        assert!(verify(
            &self.both.paired.public(),
            OBSERVE,
            &bytes(&observation),
            &signature
        ));
        observation
    }

    fn finish(&self, exit: Exit) {
        self.at().now = exit.at;
        self.at().exit = Some(exit);
        self.scope.tick();
    }
}

/// Nothing starts while one condition of the release does not stand, nor for another request than the signed one.
fn release_fences() {
    let r = Rig::new(&["out"], false);
    let changes: [fn(&mut Both); 14] = [
        |b| b.ready = None,
        |b| b.ready.as_mut().unwrap().cutoff = 0,
        |b| b.ready.as_mut().unwrap().cutoff = EXPIRED + 1,
        |b| b.ready.as_mut().unwrap().tree_kill = false,
        |b| b.ready.as_mut().unwrap().empty_proof = false,
        |b| b.ready.as_mut().unwrap().isolated = false,
        |b| b.ready.as_mut().unwrap().generation = 4,
        |b| b.ready.as_mut().unwrap().device = "other".into(),
        |b| b.ready.as_mut().unwrap().asset.account = id("other"),
        |b| b.paused = true,
        |b| b.revoked = true,
        |b| b.now = EXPIRED,
        |b| b.public = false,
        |b| b.assignment = None,
    ];
    let good = {
        let both = r.at();
        (both.ready.clone(), both.assignment.clone())
    };
    for change in changes {
        change(&mut r.at());
        r.refused(&r.launch);
        let mut both = r.at();
        (both.ready, both.assignment) = good.clone();
        (both.paused, both.revoked, both.public, both.now) = (false, false, true, RELEASED);
    }
    for other in [
        WireRequest {
            number: 1,
            ..r.launch.clone()
        },
        WireRequest {
            act: id("other"),
            ..r.launch.clone()
        },
        WireRequest {
            destination: String::new(),
            ..r.launch.clone()
        },
    ] {
        r.refused(&other);
    }
    r.at().assignment.as_mut().unwrap().0.place = id("changed after it was signed");
    r.refused(&r.launch);
    assert!(r.at().record.is_none());
    assert!(r.at().starts.is_empty());
    for r in [
        Rig::issued(&[], false, true, |_| {}),
        Rig::issued(&[], false, false, |a| a.machine = id("other")),
        Rig::issued(&[], false, false, |a| a.asset.key = id("other")),
        Rig::issued(&[], false, false, |a| a.pin = BlobHash::of(b"other")),
        Rig::new(&["../out"], false),
        Rig::new(&["out", "out"], false),
    ] {
        r.refused(&r.launch);
        assert!(r.at().starts.is_empty());
    }
}

/// One launch and one signal, however often they are told and whoever restarts; the end is signed by the paired machine.
#[test]
fn signed_scope() {
    release_fences();
    let mut r = Rig::new(&["out"], false);
    assert_eq!(r.became(&receipt(&r.launch)), None);
    assert_eq!(r.state(&keyed("look_up")), State::NotKnown);
    let signal = post("signal", bytes(&(id("key"), 0u8, 75u8)));
    for _ in 0..2 {
        assert_eq!(r.state(&r.launch), RUNNING);
        assert_eq!(r.state(&signal), RUNNING);
        assert_eq!(
            (r.became(&receipt(&r.launch)), r.became(&receipt(&signal))),
            (Some(RUNNING), Some(RUNNING))
        );
        r.reopen();
    }
    assert_eq!(r.at().starts, [(asset(), EXPIRED)]);
    assert_eq!(r.at().signals, 1);
    r.refused(&WireRequest {
        payload: bytes(&(id("key"), 1u8)),
        ..signal
    });
    r.refused(&WireRequest {
        act: id("new"),
        ..r.launch.clone()
    });
    for (at, wrong) in [
        (0, id("other").to_hex()),
        (1, "stop".into()),
        (2, id("other").to_hex()),
    ] {
        let mut asked = receipt(&r.launch);
        asked.query[at].1 = wrong;
        assert_eq!(r.became(&asked), None);
    }
    // The lease ends: one stop, and the end as the machine observed it.
    r.at().now = EXPIRED - 1;
    r.scope.tick();
    assert_eq!(r.at().stops, 0);
    r.at().now = EXPIRED;
    r.scope.tick();
    r.reopen();
    r.scope.tick();
    assert_eq!(r.at().stops, 1);
    assert_eq!(r.state(&keyed("look_up")), State::Stopping);
    assert!(r.scope.observation().is_none());
    let end = Exit {
        at: EXPIRED + 10,
        cause: Name::new("gpu.time_limit"),
        stream_complete: false,
        ..exit(&["out"])
    };
    r.finish(end.clone());
    let seen = r.evidence();
    assert_eq!(
        (seen.released, &seen.end, seen.loss, seen.success),
        (RELEASED, &end, true, false)
    );
    let ended = State::Ended {
        end: (end.cause, end.at - RELEASED, Some(0), None),
        outputs: vec![("out".into(), BlobHash::of(DATA), 6)],
    };
    assert_eq!(r.state(&keyed("look_up")), ended);
    assert_eq!(r.became(&receipt(&r.launch)), Some(ended));
}

/// An output is acknowledged once all of it was read, was what the end named, and is committed; before every one is,
/// the machine is neither forgotten nor deleted.
#[test]
fn custody_before_delete() {
    let r = Rig::launched(&["out"], false);
    r.finish(exit(&["out"]));
    for ask in [
        output("../out", 0, 6),
        output("unknown", 0, 6),
        output("out", 1, 6),
        output("out", 1, u64::MAX),
    ] {
        r.refused(&ask);
    }
    assert_eq!(r.at().ranges, 0);
    for (data, clean) in [(&DATA[1..], true), (b"forged", true), (DATA, false)] {
        (r.at().data, r.at().clean) = (data.to_vec(), clean);
        r.refused(&output("out", 0, 6));
        assert!(!r.scope.acknowledge("out", id("out")) && !r.scope.down());
    }

    let mut r = Rig::launched(&["out", "log"], false);
    r.finish(exit(&["out", "log"]));
    let forget = keyed("forget");
    assert_eq!(r.send(&output("out", 3, 3)), b"ult");
    r.reopen();
    assert!(
        !r.scope.acknowledge("out", id("out")),
        "half of it was read"
    );
    assert_eq!(r.send(&output("out", 0, 3)), b"res");
    r.reopen();
    assert!(!r.scope.acknowledge("out", id("log")) && !r.scope.acknowledge("log", id("log")));
    assert!(r.scope.acknowledge("out", id("out")));
    assert_eq!(r.send(&output("log", 0, 6)), DATA);
    r.at().now = EXPIRED;
    r.refused(&forget);
    assert_eq!(r.became(&receipt(&forget)), None);
    assert!(!r.scope.down() && r.at().deletes.is_empty() && !r.evidence().success);
    r.reopen();
    assert!(r.scope.acknowledge("log", id("log")));
    let seen = r.evidence();
    assert!(seen.success && !seen.loss && seen.proofs.len() == 2);
    assert!(matches!(r.state(&forget), State::Ended { .. }));
    r.reopen();
    assert_eq!(r.evidence(), seen);
    assert!(!r.scope.down());
    assert_eq!(r.at().deletes.len(), 1);
    r.at().inventory = Inventory {
        complete: true,
        assets: vec![],
        linked: vec![],
        resolved: true,
    };
    assert!(r.scope.down());
}

/// A machine is deleted with what is linked to it, only when nothing else could be meant, and is gone when the
/// provider's whole inventory says so. A pause stops the run; a disposable one goes at its lease's end.
#[test]
fn resume_cleanup() {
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
        let r = Rig::launched(&["out"], true);
        r.finish(end);
        r.at().now = EXPIRED;
        assert!(!r.scope.down() && !r.evidence().success && r.at().deletes.is_empty());
    }
    let r = Rig::launched(&["out"], true);
    r.finish(exit(&["out"]));
    assert!(!r.scope.down() && r.at().deletes.is_empty());
    r.at().now = EXPIRED;
    assert!(!r.scope.down() && r.at().deletes.len() == 1);

    let r = Rig::launched(&[], false);
    r.at().paused = true;
    r.scope.tick();
    assert_eq!(r.at().stops, 1);

    let mut r = Rig::launched(&["out"], false);
    let stop = keyed("stop");
    assert_eq!(r.state(&stop), State::Stopping);
    r.reopen();
    assert_eq!(
        (r.state(&stop), r.became(&receipt(&stop)), r.at().stops),
        (State::Stopping, Some(State::Stopping), 1)
    );
    r.finish(Exit {
        cause: Name::new("gpu.stopped"),
        ..exit(&["out"])
    });
    assert_eq!(r.send(&output("out", 0, 6)), DATA);
    assert!(!r.scope.down() && r.scope.acknowledge("out", id("out")));
    r.reopen();
    let other = Asset {
        account: id("b"),
        key: id("k"),
        label: "other".into(),
        resource: "slot-2".into(),
        box_id: id("c"),
    };
    let (own, unrelated) = (asset(), other.clone());
    for alike in [
        Asset {
            account: own.account,
            ..other.clone()
        },
        Asset {
            key: own.key,
            ..other.clone()
        },
        Asset {
            label: own.label.clone(),
            ..other.clone()
        },
        Asset {
            resource: own.resource.clone(),
            ..other.clone()
        },
        Asset {
            box_id: own.box_id,
            ..other
        },
    ] {
        r.at().inventory.assets = vec![own.clone(), alike];
        assert!(!r.scope.down() && r.at().deletes.is_empty());
    }
    r.at().inventory.assets = vec![own, unrelated];
    assert!(!r.scope.down());
    assert_eq!(r.at().deletes, [["disk", "address"]]);
    r.reopen();
    r.at().inventory.resolved = false;
    assert!(!r.scope.down() && r.at().deletes.len() == 1);
    (r.at().inventory.resolved, r.at().confirmed) = (true, true);
    assert!(!r.scope.down() && r.at().deletes.len() == 2);
    r.at().inventory.assets.clear();
    assert!(!r.scope.down());
    r.at().inventory.linked.clear();
    r.at().inventory.complete = false;
    assert!(!r.scope.down());
    r.at().inventory.complete = true;
    assert!(r.scope.down());
}
