//! A linked GPU pack is inert. An enrolled seat can recover a durable order without executing it.

use core_pack_api::FormNames;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::forms::Walked;
use host_home as _;
use host_node::{door, forms::Forms};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{keys, kinds, verbs, words};
use proofs_host::{Machine, output_of};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");

fn make() -> Machine {
    let copy = Machine::new();
    let made = output_of(
        Command::new(PROGRAM)
            .arg("make")
            .arg(copy.data())
            .arg(copy.keys())
            .args(["--first-person", "Ann"]),
    );
    assert!(made.status.success(), "make: {made:?}");
    copy
}

struct Home {
    child: Child,
    owner: PathBuf,
    seats: PathBuf,
}

impl Home {
    fn run(copy: &Machine) -> Self {
        let owner = door::door_in(&copy.keys());
        let seats = copy.folder().join("seats");
        let child = Command::new(PROGRAM)
            .arg("run")
            .arg(copy.data())
            .arg(copy.keys())
            .arg("--seats")
            .arg(&seats)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let mut home = Home {
            child,
            owner,
            seats,
        };
        let start = Instant::now();
        while UnixStream::connect(&home.seats).is_err() || UnixStream::connect(&home.owner).is_err()
        {
            assert_eq!(home.child.try_wait().unwrap(), None, "oneiron exited early");
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "waiting for the door"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        home
    }

    fn ask(&self, method: &str, params: Value) -> Value {
        door::ask(&self.owner, method, &params).unwrap()
    }

    fn owner(&self, verb: &str, args: Value) -> Value {
        let reply = self.ask("call", json!({"verb": verb, "args": args}));
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn stop(mut self) {
        assert_eq!(self.ask("stop", json!({}))["result"]["stopping"], true);
        assert!(self.child.wait().unwrap().success());
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn place_args(workload: Id) -> PlaceArgs {
    PlaceArgs {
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
    }
}

fn keyed(args: &PlaceArgs, key: &CallerKey) -> Value {
    let mut input = json!(args);
    input["key"] = json!(key);
    input
}

fn check_forms() {
    let declaration = pack_gpu_jobs::declaration();
    let mut walked = FormNames::default();
    pack_gpu_jobs::forms(&mut walked);
    walked.against(&declaration).unwrap();
    for (name, kind) in walked.0 {
        assert_eq!(
            kind == Walked::Bytes,
            name == names::SCOPE_OUTPUT_BYTES,
            "{name}"
        );
    }
    let forms = Forms::of(
        &core_gate::tables::core_decl().unwrap(),
        &[declaration],
        &[pack_gpu_jobs::forms],
    );
    let workload = Id::of(pack_gpu_jobs::purposes::WORKLOAD, &[b"cpu"]);
    let mut args = place_args(workload);
    args.request = Some(Request {
        threads: 1,
        ..Request::default()
    });
    args.cutoff_ms = Some(5000);
    args.wishes.machine = Some(workload);
    args.retry_on.push(words::LOST);
    args.output_to = Some(workload);
    let key = b"caller-key".to_vec();
    let expected = postcard::to_allocvec(&args).unwrap();
    for verb in [verbs::ORDER_PLACE, verbs::ORDER_PLACE_OPEN] {
        let encode = |input: Value| {
            forms
                .args(&verb, &input.to_string(), None)
                .unwrap()
                .unwrap()
        };
        assert_eq!(encode(json!(&args)), expected);
        assert_eq!(
            encode(keyed(&args, &key)),
            postcard::to_allocvec(&(&args, &key)).unwrap()
        );
    }
}

#[test]
fn inert_link_and_forms() {
    let copy = make();
    let home = Home::run(&copy);
    let linked = home.ask("linked", json!({}));
    let packs = linked["result"]["packs"].as_array().unwrap();
    let gpu = packs.last().unwrap();
    assert_eq!(gpu["name"], "gpu");
    assert_eq!(
        gpu["declaration_raw"],
        hex::encode(&pack_gpu_jobs::declaration().encode())
    );
    check_forms();
    let refused = home.ask("call", json!({"verb": verbs::ORDER_LIST, "args": null}));
    assert_eq!(
        refused["error"]["data"]["word"], "gate.no_such_verb",
        "{refused}"
    );
    home.stop();
    let rows = copy.stored_rows();
    assert!(!rows.is_empty());
    assert!(
        rows.iter()
            .all(|(key, row)| !key.table.as_str().starts_with("gpu.")
                && !row.kind.as_str().starts_with("gpu."))
    );
}

struct Seat {
    key: door::OwnKey,
    holder: Value,
    place: Value,
}

impl Seat {
    fn enrol(home: &Home, copy: &Machine) -> Self {
        let invited = home.owner(
            "people.invite",
            json!({
                "kind": "Agent", "label": "cpu-seat", "lasts": 86_400_000,
                "by_link": false, "asks_account": false
            }),
        );
        let person = &invited["person"];
        home.owner(
            "people.accept",
            json!({"invitation": invited["invitation"]}),
        );
        let holder = json!({"kind": "Person", "id": person});
        home.owner(
            "grant.give_role",
            json!({"holder": holder, "role": "member", "reach": "Vault"}),
        );
        let status = home.ask("status", json!({}));
        home.owner(
            "machine.name_agent",
            json!({"agent": person, "machine": status["result"]["machine"], "moved_from": null}),
        );
        let key = door::OwnKey::make(&copy.folder().join("seat-key")).unwrap();
        let args = key.enrol_args(
            serde_json::from_value(status["result"]["vault"].clone()).unwrap(),
            serde_json::from_value(person.clone()).unwrap(),
        );
        enrol_key(home, json!(args));
        Self {
            key,
            holder,
            place: serde_json::from_str(&door::new_world_place()).unwrap(),
        }
    }

    fn call(&self, home: &Home, verb: Name, args: &impl Serialize) -> Value {
        let request = json!({"verb": verb, "place": self.place, "args": args});
        let (mut reply, _) = door::call_as(&home.seats, &self.key, &request.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        assert_eq!(
            reply["result"]["receipt"]["actor"], self.holder,
            "{verb}: {reply}"
        );
        reply["result"]["output"].take()
    }

    fn typed<T: DeserializeOwned>(&self, home: &Home, verb: Name, args: &impl Serialize) -> T {
        serde_json::from_value(self.call(home, verb, args)).expect("typed seat output")
    }
}

fn enrol_key(home: &Home, args: Value) {
    let enrol = || {
        home.ask(
            "call",
            json!({"verb": "people.enrol_key", "args": args, "call": "enrol cpu-seat"}),
        )
    };
    let mut reply = enrol();
    if reply["result"]["answer"] == "held" {
        let open = home.owner("checkin.open_asks", Value::Null);
        let [one] = open.as_array().unwrap().as_slice() else {
            panic!("expected only enrolment: {open}")
        };
        home.owner("checkin.answer", json!({
            "ask": one["ask"], "effect": one["effect"], "reply": "ApproveOnce", "proof": "ConfirmByHand"
        }));
        let start = Instant::now();
        while reply["result"]["answer"] == "held" {
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "enrolment: {reply}"
            );
            std::thread::sleep(Duration::from_millis(100));
            reply = enrol();
        }
    }
    assert_eq!(reply["result"]["answer"], "done", "{reply}");
}

fn install(home: &Home) {
    let install = output_of(
        Command::new(PROGRAM)
            .args(["install", "gpu"])
            .env(door::DOOR_VAR, &home.owner),
    );
    assert!(install.status.success(), "install: {install:?}");
    let installed: Value = serde_json::from_slice(&install.stdout).unwrap();
    assert_eq!(installed["answer"], "done", "{installed}");
}

fn assert_disabled(home: &Home) {
    let execution = home.owner("setting.read", json!(keys::MACHINE_EXECUTION));
    assert_eq!(execution["value"], json!({"Name": "off"}));
    let scope = home.owner("setting.read", json!(keys::SCOPE_FILLED_BY));
    assert_eq!(scope["value"], json!({"Text": ""}));
}

fn cpu_pin() -> WorkloadPin {
    WorkloadPin {
        spec: b"fixture".to_vec(),
        scope_form: Name::new("cpu"),
        args: vec![],
        request: Request {
            threads: 1,
            memory_mib: 16,
            ..Request::default()
        },
        network: NETWORK_NONE,
        require: vec![],
        outputs: vec![],
        retry_safe: false,
        resumable: false,
    }
}

#[test]
fn keyed_seat_round_trip() {
    let copy = make();
    let home = Home::run(&copy);
    install(&home);
    assert_disabled(&home);
    let seat = Seat::enrol(&home, &copy);
    let pin = cpu_pin();
    let pinned: WorkloadRef = seat.typed(&home, verbs::WORKLOAD_PIN, &pin);
    let key = b"cpu-order-1".to_vec();
    let input = keyed(&place_args(pinned.workload), &key);
    // Discard the reply without decoding an order id. Only the caller key survives the restart.
    drop(seat.call(&home, verbs::ORDER_PLACE, &input));
    home.stop();

    let home = Home::run(&copy);
    let found: OrderFound = seat.typed(&home, verbs::ORDER_BY_KEY, &key);
    let found = found.expect("the caller's order survived");
    let order = found.order;
    let read: OrderSeen = seat.typed(&home, verbs::ORDER_READ, &OrderRef { order });
    assert_eq!(read, found);
    assert_eq!(read.row.workload, pinned.workload);
    assert_eq!(read.row.request, pin.request);
    assert!(matches!(read.state.state, OrderState::Open { .. }));
    assert!(read.cancelled.is_none());

    let replay: OrderOutcome = seat.typed(&home, verbs::ORDER_PLACE, &input);
    assert_eq!(replay.order, order);
    assert_eq!(replay.state, read.state.state);
    let listed: Vec<OrderListed> = seat.typed(&home, verbs::ORDER_LIST, &());
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].order, order);

    let cancel = CancelArgs {
        order,
        why: words::STOPPED,
        key: None,
    };
    let cancelled: OrderOutcome = seat.typed(&home, verbs::ORDER_CANCEL, &cancel);
    assert_eq!(
        cancelled,
        OrderOutcome {
            order,
            state: OrderState::Cancelled
        }
    );
    let closed: OrderSeen = seat.typed(&home, verbs::ORDER_READ, &OrderRef { order });
    assert_eq!(closed.order, order);
    assert_eq!(closed.state.state, OrderState::Cancelled);
    assert_eq!(closed.cancelled.unwrap().why, words::STOPPED);
    assert!(closed.placements.is_empty() && closed.attempts.is_empty());
    assert_disabled(&home);
    home.stop();
    let rows = copy.stored_rows();
    assert_eq!(
        rows.iter()
            .filter(|(_, row)| row.kind == kinds::ORDER)
            .count(),
        1
    );
}
