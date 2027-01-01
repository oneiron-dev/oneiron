//! Pairing through the same machine command and outside door used by a new host.

use crate::door_support::{Serving, open, signed};
use core_gate::core_body::part_b::machine::SHOW_LINK;
use core_gate::open::Start;
use core_gate::tick::TickBudget;
use core_machine::{DeviceClass, MachineId};
use core_rows::scope::Moment;
use core_rows::store::View;
use core_secret::{KeyHandle, Keystore};
use host_node::Opening;
use host_node::door::{
    self, DOOR_VAR, MACHINE_ADDRESS_MISSING, MACHINE_JOIN_WAITING, MACHINE_LINE_PREFIX,
    MACHINE_LINE_UNREADABLE, MACHINE_WRONG_DOOR, MachineLine, OWN_KEY_FILE, OwnKey,
    WS_DOOR_MACHINE_MISMATCH, connect_machine_join, read_ws_door, resolve_machine_door_target,
};
use host_node::outside::DoorPath;
use host_node::program::{MachineJoinOutcome, join_machine_with_opening};
use proofs_host::{
    Machine,
    program::{
        Home, Staying, note, output, program, read, said, text, wait_for, with, word, world,
    },
};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use tungstenite::{WebSocket, protocol::Role};

fn showing() -> Home {
    let home = Home::with(&["notes", "talk"]);
    home.set_machine("machine.ws_address", json!({"Text": home.ws_door()}));
    home
}

fn link() -> Value {
    json!({"reach": "Vault", "answer": null, "temporary": null})
}

fn line(home: &Home) -> String {
    let shown = home.owner_act(&Value::Null, SHOW_LINK.as_str(), link());
    assert!(shown.get("machine_address_missing").is_none(), "{shown}");
    text(&shown["machine_line"]).into()
}

fn command(folder: &Machine, line: &str) -> Command {
    let mut cmd = Command::new(program());
    cmd.args(["machine", "join"])
        .arg(folder.data())
        .arg(folder.keys())
        .arg(line);
    cmd
}

struct Joined {
    process: Staying,
    folder: Machine,
    door: PathBuf,
    id: Value,
}

impl Joined {
    fn start(home: &Home, folder: Machine, line: &str, args: &[&str]) -> Self {
        let process = Staying::started(command(&folder, line).args(args));
        let door = door::door_in(&folder.keys());
        let id = wait_for("joined the expected vault", || {
            let status = door::ask(&door, "status", &json!({})).ok()?;
            let status = &status["result"];
            (status["joined"] == true && status["vault"] == home.status["vault"])
                .then(|| status["machine"].clone())
        });
        let _: MachineId = read(&id);
        Self {
            process,
            folder,
            door,
            id,
        }
    }

    fn stop(self) {
        door::ask(&self.door, "stop", &json!({})).unwrap();
        said(self.process.ended());
    }
}

fn no_join(folder: &Machine, line: &str, extra: &[&str], why: &str) {
    let paths = [folder.data(), folder.keys()];
    let existed = paths.each_ref().map(|p| p.exists());
    let out = command(folder, line).args(extra).output().unwrap();
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains(why),
        "{why}: {out:?}"
    );
    for (path, present) in paths.into_iter().zip(existed) {
        assert_eq!(path.exists(), present);
        if present {
            assert_eq!(std::fs::read_dir(path).unwrap().count(), 0);
        }
    }
}

fn only_peer(home: &Home, peer: &Value) {
    let machines = home.owner("machine.read", Value::Null);
    let rows = machines.as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for id in [&home.status["machine"], peer] {
        assert_eq!(rows.iter().filter(|row| row["machine"] == *id).count(), 1);
    }
}

fn pairing_grant(grants: Value, id: &Value) -> Value {
    let mut paired = grants["grants"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|grant| grant[0]["holder"]["id"] == *id);
    let grant = paired.next().unwrap().clone();
    assert!(paired.next().is_none(), "duplicate grant for {id}");
    assert_eq!(grant[0]["powers"], json!(["machine.hold"]));
    grant
}

fn expect_replica(door: &Path, key: &OwnKey, place: &Value, verb: &str, args: Value, marker: &str) {
    wait_for(verb, || {
        let params = json!({"verb":verb, "place":place, "args":args});
        let (answer, _) = door::call_as(door, key, &params.to_string()).ok()?;
        let result = &answer["result"];
        (result["answer"] == "done" && result["output"].to_string().contains(marker)).then_some(())
    });
}

#[test]
fn a_fresh_folder_becomes_a_machine_of_the_vault_by_the_line_and_one_command() {
    let a = showing();
    a.notes_of("memo", "Memo");
    let mia = a.person("mia");
    a.member(&mia);
    let room = a.room(&[&mia]);
    let turn = "turn written on A before B joined";
    let memo = "note written on A before B joined";
    a.owner("talk.turn.post", a.post(&room, turn, json!([])));
    let original = a.note("memo", "From A", memo, &["a"]);
    assert!(original["note"].is_string());
    let login = a.keeps_login(
        a.first_person(),
        "api.example",
        "test-login",
        false,
        "owner-only-login-token-never-on-b",
    );

    let join = line(&a);
    assert!(join.starts_with(MACHINE_LINE_PREFIX));
    assert!(
        join.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    );
    let folder = Machine::new();
    assert!(!folder.data().exists() && !folder.keys().exists());
    let b = Joined::start(&a, folder, &join, &[]);
    assert_ne!(b.id, a.status["machine"]);
    only_peer(&a, &b.id);
    let key = mia.key();
    expect_replica(
        &b.door,
        &key,
        &a.place,
        "talk.read.room",
        json!({"room":room,"after":null,"rows":20}),
        turn,
    );
    expect_replica(
        &b.door,
        &key,
        &a.place,
        "notes.brief.view",
        json!({"note":original["note"]}),
        memo,
    );
    let body = "written by mia on B";
    let args = with(
        &note("memo", "From B", body, &["b"]),
        json!({"source":"Observed"}),
    );
    let created = output(signed(
        &b.door,
        &key,
        json!({"verb":"notes.create","place":a.place,"args":args}),
    ));
    assert!(created["note"].is_string());
    wait_for("B's note at A", || {
        let answer = a.ask(
            "call",
            json!({
                "verb":"notes.brief.view", "place":a.place,
                "args":{"note":created["note"]}, "call":door::fresh_name()
            }),
        );
        let result = &answer["result"];
        (result["answer"] == "done" && result["output"].to_string().contains(body)).then_some(())
    });

    let keys = b.folder.keys();
    let own = OwnKey::open(&keys).unwrap();
    assert_eq!(MachineId::of_key(&own.public()), read::<MachineId>(&b.id));
    let store = Keystore::read(&keys).unwrap();
    assert!(store.holds(&KeyHandle(own.public().id())));
    assert!(!store.holds(&KeyHandle(key.public().id())));
    assert_eq!(store.known_value_count(&read(&login)), 0);
    assert!(store.pending_deposits().is_empty());
    assert!(keys.join(OWN_KEY_FILE).is_file());
    for entry in std::fs::read_dir(&keys).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        assert!(
            !["recovery", "login", "owner"]
                .iter()
                .any(|part| name.contains(part)),
            "{name}"
        );
    }
    for (verb, args) in [
        ("people.read_own", Value::Null),
        ("machine.show_link", link()),
    ] {
        let answer = door::ask(&b.door, "call", &json!({"verb":verb,"args":args})).unwrap();
        assert_ne!(answer["result"]["answer"], "done", "{answer}");
    }
    pairing_grant(a.owner("grant.show", Value::Null), &b.id);
    let denied = signed(
        &b.door,
        &own,
        json!({
            "verb":"notes.create", "place":a.place,
            "args":note("memo","Should Refuse","machines do not create notes",&[])
        }),
    );
    assert_ne!(denied["result"]["answer"], "done", "{denied}");
    b.stop();
}

#[test]
fn the_same_line_on_a_second_fresh_folder_is_refused_as_a_used_link_and_nothing_is_written() {
    let a = showing();
    let link = line(&a);
    let b = Joined::start(&a, Machine::new(), &link, &[]);
    only_peer(&a, &b.id);
    for existing in [false, true] {
        let folder = Machine::new();
        if existing {
            std::fs::create_dir(folder.data()).unwrap();
            std::fs::create_dir(folder.keys()).unwrap();
        }
        no_join(&folder, &link, &[], "machine.link_used");
    }
    only_peer(&a, &b.id);
    b.stop();
}

// Preserve the original challenge and HTTP upgrade. Once both sides have switched
// protocols, forward hello and the redeem request, then consume the reply at the proxy.
fn lose_redeem_answer(upstream: String) -> (String, thread::JoinHandle<()>) {
    fn forward(from: &mut BufReader<TcpStream>, to: &mut BufReader<TcpStream>, end: &[u8]) {
        let mut bytes = Vec::new();
        while !bytes.ends_with(end) {
            assert_ne!(from.read_until(b'\n', &mut bytes).unwrap(), 0);
        }
        to.get_mut().write_all(&bytes).unwrap();
    }

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("ws://{}", listener.local_addr().unwrap());
    let worker = thread::spawn(move || {
        let mut client = BufReader::new(listener.accept().unwrap().0);
        let mut server = BufReader::new(TcpStream::connect(upstream).unwrap());
        for stream in [&client, &server] {
            stream
                .get_ref()
                .set_read_timeout(Some(Duration::from_secs(30)))
                .unwrap();
        }
        forward(&mut server, &mut client, b"\n");
        forward(&mut client, &mut server, b"\r\n\r\n");
        forward(&mut server, &mut client, b"\r\n\r\n");
        assert!(client.buffer().is_empty() && server.buffer().is_empty());
        let mut client = WebSocket::from_raw_socket(client.into_inner(), Role::Server, None);
        let mut server = WebSocket::from_raw_socket(server.into_inner(), Role::Client, None);
        server.send(client.read().unwrap()).unwrap();
        client.send(server.read().unwrap()).unwrap();
        server.send(client.read().unwrap()).unwrap();
        let reply = server.read().unwrap();
        assert!((reply.is_binary() || reply.is_text()) && !reply.is_empty());
    });
    (address, worker)
}

#[test]
fn the_same_folder_told_again_after_a_lost_answer_ends_as_that_machine_and_a_holds_one() {
    let a = showing();
    a.notes_of("memo", "Memo");
    let mia = a.person("mia");
    a.member(&mia);
    let marker = "arrives after retry";
    let note = a.note("memo", "Retry Note", marker, &[]);
    let link = line(&a);
    let folder = Machine::new();
    let (proxy, worker) = lose_redeem_answer(a.ws_door());
    let first = command(&folder, &link)
        .args(["--address", &proxy])
        .output()
        .unwrap();
    assert!(!first.status.success());
    worker.join().unwrap();
    let key = OwnKey::open(&folder.keys()).unwrap();
    let machine = json!(MachineId::of_key(&key.public()));
    only_peer(&a, &machine);

    let b = Joined::start(&a, folder, &link, &[]);
    assert_eq!(b.id, machine);
    only_peer(&a, &machine);
    expect_replica(
        &b.door,
        &mia.key(),
        &a.place,
        "notes.brief.view",
        json!({"note":note["note"]}),
        marker,
    );
    b.stop();
}

fn talk_on(machine: &Machine) -> Opening {
    let mut opening = machine.opening();
    opening.compiled = vec![pack_talk::declaration()];
    opening.bodies = vec![Arc::new(pack_talk::body())];
    opening.forms = vec![pack_talk::forms];
    opening
}

#[test]
fn a_temporary_link_with_no_job_ends_the_machines_grant_and_it_is_sent_nothing_after() {
    const BEFORE: &str = "turn before temporary cutoff";
    const AFTER: &str = "secret turn after temporary cutoff";
    let first = Machine::new();
    first.at(10_000);
    let second = Machine::beside(&first);
    let opening = talk_on(&first);
    let clock = opening.clock.clone();
    let host = open(opening, DoorPath::new()).unwrap();
    let a = Serving::new(host, door::door_in(&first.keys()), None);
    let status = a.status();
    let address = wait_for("A's WebSocket door", || read_ws_door(&first.keys()).ok());
    a.install("talk");
    a.send(json!({"verb":"setting.set", "args":{
        "key":"machine.ws_address", "place":{"Machine":status["machine"]}, "value":{"Text":address}
    }}));
    let place = world();
    let room =
        a.send(json!({"verb":"scope.make_room", "place":place, "args":null}))["output"].take();
    let post = |text: &str, head: Value| {
        a.send(json!({"verb":"talk.turn.post","place":place,"args":{
            "placing":{
                "room":room, "thread":null, "head":head, "answers":null, "addressed":[],
                "once_for":null, "continues":null, "regenerates":null, "started_session":null
            },
            "parts":[{"text":text,"quote":null}], "end":"Complete"
        }}));
    };
    post(BEFORE, Value::Null);

    let temporary = |cutoff| {
        json!({
            "verb":"machine.show_link","args":{"reach":"Vault","answer":null,"temporary":{"job":null,"cutoff":cutoff}}
        })
    };
    let past = door::ask(&a.door, "call", &temporary(9_000)).unwrap();
    assert_eq!(word(&past), "grant.end_not_allowed");
    let shown = a.send(temporary(20_000));
    let link = text(&shown["machine_line"]);
    let joined = join_machine_with_opening(
        &second.data(),
        &second.keys(),
        link,
        None,
        DeviceClass::Computer,
        |data, keys, path| {
            open(
                Opening {
                    data,
                    keys,
                    start: Start::Joining,
                    ..talk_on(&second)
                },
                path,
            )
        },
    )
    .unwrap();
    let MachineJoinOutcome::Joined {
        host,
        owner_door,
        listener,
        joined,
    } = joined
    else {
        panic!("unexpected wait for approval")
    };
    let b = Serving::new(*host, owner_door, Some(listener));
    let machine = json!(joined.machine);
    let owner = a.enrol(&first.folder().join("owner-key"), &status);
    let read_room = json!({"room":room,"after":null,"rows":20});
    expect_replica(
        &b.door,
        &owner,
        &place,
        "talk.read.room",
        read_room.clone(),
        BEFORE,
    );

    let grant = || {
        let grants = a.send(json!({"verb":"grant.show","args":null}));
        pairing_grant(grants["output"].clone(), &machine)
    };
    let standing = || {
        let rows = output(signed(
            &b.door,
            &owner,
            json!({"verb":"machine.read","args":null}),
        ));
        rows.as_array()
            .unwrap()
            .iter()
            .any(|m| m["machine"] == machine)
    };
    assert_eq!(grant()[1], "Standing");
    assert!(standing());
    first.at(20_001);
    wait_for("pairing grant ended", || {
        // Status wakes each serving loop after the shared clock jumps.
        a.status();
        b.status();
        (grant()[1] == "Ended").then_some(())
    });
    wait_for("B gives up its own standing", || {
        b.status();
        (!standing()).then_some(())
    });

    first.at(20_005);
    let current = a.send(json!({"verb":"talk.read.room","place":place,"args":read_room}));
    post(AFTER, current["output"]["head"].clone());
    let line = MachineLine::parse(link).unwrap();
    let target = resolve_machine_door_target(&line, None).unwrap();
    let key = OwnKey::open(&second.keys()).unwrap();
    let rejected = connect_machine_join(&target, &key, &line, DeviceClass::Computer)
        .err()
        .expect("expired line was accepted");
    assert!(
        matches!(rejected.word(), "grant.end_not_allowed" | "machine.removed"),
        "{rejected}"
    );

    let (mut a, mut b) = (a.stop(), b.stop());
    a.turn(TickBudget::default());
    assert!(a.gate().units_for(joined.machine, clock.now()).is_empty());
    assert!(!b.gate().machine_join_record(&joined.machine).unwrap().2);
    b.turn(TickBudget::default());
    let snapshot = b.gate().store_snapshot();
    let contains = |marker: &str| {
        [pack_talk::kinds::MESSAGE, pack_talk::kinds::TURN]
            .iter()
            .any(|kind| {
                snapshot.scan(kind, b"").iter().any(|(_, row)| {
                    row.body
                        .windows(marker.len())
                        .any(|w| w == marker.as_bytes())
                })
            })
    };
    assert!(contains(BEFORE));
    assert!(!contains(AFTER));
}

#[test]
fn on_the_joining_connection_any_verb_but_the_redeem_is_refused() {
    let a = showing();
    let first = MachineLine::parse(&line(&a)).unwrap();
    let other = MachineLine::parse(&line(&a)).unwrap();
    let key = OwnKey::in_memory();
    let target = resolve_machine_door_target(&first, None).unwrap();
    let (mut wire, _) = connect_machine_join(&target, &key, &first, DeviceClass::Computer).unwrap();
    let check = |bytes: &[u8], why: &str| {
        let response = serde_json::from_slice(bytes).unwrap();
        assert_eq!(word(&response), why);
    };

    let read = json!({"verb":"machine.read","args":null});
    for (id, request) in [
        (1, json!({"verb":"machine.show_link","args":link()})),
        (2, read.clone()),
        (3, json!({"method":"status","params":{}})),
    ] {
        let response = wire
            .call_reply(&key, id, request.to_string().as_bytes())
            .unwrap();
        check(&response, "people.key_not_bound");
    }
    wire.open_sub(&key, 1, read.to_string().as_bytes()).unwrap();
    let door::ws_client::sub::Event::Sub(update) = wire.next().unwrap() else {
        panic!("expected subscription refusal")
    };
    check(&update.line, "people.key_not_bound");

    let challenge = core_people::Challenge {
        vault: Some(other.vault()),
        machine: other.shown_on().0,
        nonce: [0; 32],
        at: Moment(1),
    };
    let (_, answer) = key
        .prove_machine_join(&challenge, other.offer(), DeviceClass::Computer)
        .unwrap();
    let raw = core_base::hex::encode(&postcard::to_allocvec(&answer).unwrap());
    let request = json!({"verb":"machine.redeem","answer_raw":raw}).to_string();
    check(
        &wire.call_reply(&key, 4, request.as_bytes()).unwrap(),
        "machine.link_not_here",
    );
    let _ = wire.close();
    assert_eq!(
        a.owner("machine.read", Value::Null)
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_showing_machine_without_an_owner_key_waits_for_one_press_of_the_owner() {
    let a = showing();
    let owner = a.owner_key("owner-device");
    let m = Joined::start(&a, Machine::new(), &line(&a), &[]);
    let address = wait_for("M's WebSocket door", || read_ws_door(&m.folder.keys()).ok());
    let key = owner.key();
    let list = json!({"verb":"machine.read","args":null});
    wait_for("M recognises owner", || {
        let (reply, _) = door::call_as(&m.door, &key, &list.to_string()).ok()?;
        (reply["result"]["answer"] == "done").then_some(())
    });
    output(signed(
        &m.door,
        &key,
        json!({"verb":"setting.set","args":{
            "key":"machine.ws_address","place":{"Machine":m.id},"value":{"Text":address}
        }}),
    ));
    let shown = signed(
        &m.door,
        &key,
        json!({"verb":SHOW_LINK.as_str(),"args":link()}),
    );
    assert_eq!(shown["result"]["answer"], "done");
    let line = text(&shown["result"]["machine_line"]);
    let folder = Machine::new();
    let waiting: Value =
        serde_json::from_str(&said(command(&folder, line).output().unwrap())).unwrap();
    assert_eq!(waiting["answer"], "waiting");
    assert_eq!(waiting["word"], MACHINE_JOIN_WAITING);
    let count = || {
        output(signed(&m.door, &key, list.clone()))
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(count(), 2);
    let approved = Command::new(program())
        .env(DOOR_VAR, &m.door)
        .arg("--as")
        .arg(&owner.folder)
        .args(["machine", "approve"])
        .output()
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&said(approved)).unwrap()["answer"],
        "done"
    );
    assert_eq!(count(), 3);
    let b = Joined::start(&a, folder, line, &[]);
    assert_eq!(b.id, waiting["machine"]);
    b.stop();
    m.stop();
}

#[test]
fn missing_address_unreadable_line_wrong_door_and_past_end_refuse_and_write_nothing() {
    let a = Home::with(&["notes", "talk"]);
    let shown = a.owner_act(&Value::Null, SHOW_LINK.as_str(), link());
    assert_eq!(shown["machine_address_missing"], MACHINE_ADDRESS_MISSING);
    let line = text(&shown["machine_line"]);
    no_join(&Machine::new(), line, &[], MACHINE_ADDRESS_MISSING);
    no_join(
        &Machine::new(),
        "oneiron-machine-1-deadbeef",
        &[],
        MACHINE_LINE_UNREADABLE,
    );
    let other = Home::with(&[]);
    let wrong = other.ws_door();
    let folder = Machine::new();
    no_join(
        &folder,
        line,
        &["--address", &wrong],
        WS_DOOR_MACHINE_MISMATCH,
    );
    no_join(
        &folder,
        line,
        &["--address", &format!("ws://{wrong}")],
        MACHINE_WRONG_DOOR,
    );
    for home in [&a, &other] {
        assert_eq!(
            home.owner("machine.read", Value::Null)
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }
    let b = Joined::start(&a, Machine::new(), line, &["--address", &a.ws_door()]);
    only_peer(&a, &b.id);
    b.stop();
}
