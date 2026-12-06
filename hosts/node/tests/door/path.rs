//! The path door to door (run 3, piece 3a): two hosts of one vault, each the real program serving its own door, the
//! path between them nothing but the two sockets (`--peer <machine>=<door>`): no driver in memory. The Owner pairs
//! them at the doors (`machine.show_link` on the first, `pair answer` on the joining one, `machine.redeem`), and the
//! two loops carry the rows. On two machines the sockets are the Owner's ssh forward of each door; here they are the
//! doors themselves.

use super::PROGRAM;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_checkin::{AskId, Author, Mode, ModeRow, ProofKind, Reply, Subject, Whom, classes, mode_row_id};
use core_gate::core_body::part_a::memory::PutRecordInput;
use core_gate::core_body::part_b::checkin::{AnswerArgs, ModeChange, OpenAskSeen};
use core_gate::core_body::part_b::machine::{ResidenceArgs, ShowLinkArgs};
use core_gate::types::HeldId;
use core_grant::fold::Give;
use core_grant::{GrantKind, Reach};
use core_machine::pairing::LinkAnswer;
use core_machine::{MachineClass, MachineId, ResidenceLevel};
use core_pack_api::decls::grant::{Holder, powers};
use core_people::{PersonId, PersonKind};
use core_replica::path::Port;
use core_rows::scope::Place;
use host_node::door::ask;
use host_node::outside::DoorPath;
use proofs_host::{Machine, output_of};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// One machine: its folders, its id, and its host while it runs (killed if a test ends early).
struct Side {
    m: Machine,
    id: MachineId,
    host: Option<Child>,
}

impl Drop for Side {
    fn drop(&mut self) {
        if let Some(mut host) = self.host.take() {
            let _ = host.kill();
            let _ = host.wait();
        }
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

impl Side {
    /// `make`, with the words given after the two folders; the machine's id is read from what it prints.
    fn made(words: &[&str]) -> Side {
        let m = Machine::new();
        let out = output_of(Command::new(PROGRAM).arg("make").arg(m.data()).arg(m.keys()).args(words));
        assert!(out.status.success(), "make {words:?}: {}", text(&out.stderr));
        let line = text(&out.stdout);
        let id = line.split_whitespace().skip_while(|w| *w != "machine").nth(1).map(|w| w.trim_end_matches(','));
        // A joining copy is named by its pairing: until then, a stand-in.
        let id = id.and_then(core_base::hex::decode_vec_any_case).and_then(|b| Id::from_stored(&b)).unwrap_or_else(|| Id::of(Purpose::new("test.host.door.path"), &[b"not paired yet"]));
        Side { m, id: MachineId(id), host: None }
    }
    fn door(&self) -> PathBuf {
        self.m.keys().join("door")
    }
    fn log(&self) -> PathBuf {
        self.m.folder().join("run.log")
    }
    /// `run` with `peer` as the one other machine (none: no other machine is named), once its door answers.
    fn run(&mut self, peer: Option<&Side>) {
        let log = std::fs::OpenOptions::new().create(true).append(true).open(self.log()).expect("the log");
        let host = Command::new(PROGRAM)
            .arg("run")
            .arg(self.m.data())
            .arg(self.m.keys())
            .args(peer.map(|peer| ["--peer".to_string(), format!("{}={}", peer.id.0.to_hex(), peer.door().display())]).into_iter().flatten())
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .expect("the host starts");
        self.host = Some(host);
        let start = Instant::now();
        while UnixStream::connect(self.door()).is_err() {
            assert!(start.elapsed() < Duration::from_secs(30), "the door answers within 30 s");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    /// `stop` at the door, and the host's end.
    fn stop(&mut self) {
        let stopped = ask(&self.door(), "stop", &json!({})).expect("the door answers stop");
        assert!(stopped["result"]["stopping"] == true, "{stopped}");
        let mut host = self.host.take().expect("a running host");
        let start = Instant::now();
        while host.try_wait().expect("the host's state").is_none() {
            assert!(start.elapsed() < Duration::from_secs(30), "the host ends within 30 s of the stop");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    /// One call at the door, its arguments in their plain bytes: the result, or the error.
    fn call<T: Serialize>(&self, name: &str, verb: &str, args: &T, place: Option<Place>) -> Result<Value, Value> {
        self.call_bytes(name, verb, &postcard::to_allocvec(args).expect("plain data"), place)
    }
    /// The same, with the arguments' bytes as they stand (a row key or an answer as a call gave it).
    fn call_bytes(&self, name: &str, verb: &str, args: &[u8], place: Option<Place>) -> Result<Value, Value> {
        let mut params = json!({"call": name, "verb": verb, "args_raw": core_base::hex::encode(args)});
        if let Some(place) = place {
            params["place"] = serde_json::to_value(place).expect("a place is plain data");
        }
        let answer = ask(&self.door(), "call", &params).expect("the door answers");
        match answer.get("result") {
            Some(result) => Ok(result.clone()),
            None => Err(answer["error"].clone()),
        }
    }
    /// The output of a call that is done, in its bytes.
    fn done<T: Serialize>(&self, name: &str, verb: &str, args: &T, place: Option<Place>) -> Vec<u8> {
        let result = self.call(name, verb, args, place).unwrap_or_else(|error| panic!("{verb} is done: {error}"));
        assert_eq!(result["answer"], "done", "{verb}: {result}");
        raw(&result)
    }
    /// An act of the Owner's that is done, or held for his own confirm and then confirmed at the door.
    fn owners_act<T: Serialize>(&self, name: &str, verb: &str, args: &T) {
        let result = self.call(name, verb, args, None).unwrap_or_else(|error| panic!("{verb} is done or held: {error}"));
        if result["answer"] == "done" {
            return;
        }
        assert_eq!(result["answer"], "held", "{verb}: {result}");
        let held: HeldId = serde_json::from_value(result["held"].clone()).expect("the held act's id");
        let asks: Vec<OpenAskSeen> = postcard::from_bytes(&self.done(&format!("{name}: asks"), "checkin.open_asks", &(), None)).expect("the open asks");
        let ask = asks.iter().find(|ask| ask.ask == AskId::of(&[&held.0.to_stored(), &ask.effect.to_stored()])).unwrap_or_else(|| panic!("an ask of the held {verb}: {asks:?}"));
        let confirm = AnswerArgs { ask: ask.ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: ask.effect };
        self.done(&format!("{name}: confirm"), "checkin.answer", &confirm, None);
    }
    /// The Owner (or, on a paired machine, the machine) writes a record of `words` in [`home`]: the row's key in its
    /// bytes. The call is told again until it is done (a power given on the other machine arrives with the path).
    fn write(&self, words: &str) -> Vec<u8> {
        let record = PutRecordInput {
            kind: Name::new("memory.record"),
            text: words.into(),
            fields: BTreeMap::new(),
            // The label follows the writer, and a machine brings a tool's output (`core_memory::belief`).
            source: core_rows::memory::Source::ToolOutput,
            level: 0,
            written_from: Vec::new(),
            origin: words.bytes().map(|b| b.wrapping_add(1)).collect(),
        };
        let start = Instant::now();
        loop {
            match self.call(&format!("write {words} {}", start.elapsed().as_millis()), "memory.put_record", &record, Some(home())) {
                Ok(result) if result["answer"] == "done" => return raw(&result),
                said => assert!(start.elapsed() < Duration::from_secs(60), "the record is written within 60 s: {}", said.map_or_else(|error| error["message"].to_string(), |result| result["answer"].to_string())),
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    /// Ok once this machine reads the row `key` and it holds `words`, within `secs`; else the last answer.
    fn reads(&self, key: &[u8], words: &str, secs: u64) -> Result<(), String> {
        let start = Instant::now();
        let looked_for = core_base::hex::encode(words.as_bytes());
        loop {
            let read = self.call_bytes(&format!("read {words} {}", start.elapsed().as_millis()), "memory.read_row", key, Some(home()));
            if read.as_ref().is_ok_and(|result| result["output_raw"].as_str().is_some_and(|out| out.contains(&looked_for))) {
                return Ok(());
            }
            if start.elapsed() > Duration::from_secs(secs) {
                return Err(read.map_or_else(|error| error["message"].to_string(), |result| format!("{} {}", result["answer"], result["output_raw"])));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

fn raw(result: &Value) -> Vec<u8> {
    core_base::hex::decode_vec_any_case(result["output_raw"].as_str().expect("the output in hex")).expect("hex")
}

/// The world the records are written in.
fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.host.door.path"), &[b"home"]))
}

/// The Owner's machine `a` and a joining machine `b`, each serving its door with the other as its peer, paired at
/// the doors; `b` holds a full copy, and may write and read records itself.
fn paired() -> (Side, Side) {
    let mut a = Side::made(&["--first-person", "Ann"]);
    let mut b = Side::made(&["--joining"]);
    a.run(None);
    b.run(Some(&a));
    let people: Vec<(PersonId, PersonKind)> = postcard::from_bytes(&a.done("who", "people.read", &(), None)).expect("the people");
    let owner = people[0].0;
    let link = ShowLinkArgs { reach: Reach::Vault, answer: Some(LinkAnswer { owner, class: MachineClass::Yours }), temporary: None };
    let shown = a.call("show link", "machine.show_link", &link, None).expect("the link is shown");

    // The joining host answers the offer through its door, by the program: `pair answer < offer`.
    let mut pair = Command::new(PROGRAM).args(["pair", "answer"]).env("ONEIRON_DOOR", b.door()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("pair answer");
    pair.stdin.take().expect("its input").write_all(shown.to_string().as_bytes()).expect("the offer");
    let answered = pair.wait_with_output().expect("pair answer ends");
    assert!(answered.status.success(), "pair answer: {} {}", text(&answered.stdout), text(&answered.stderr));
    let answer: Value = serde_json::from_str(text(&answered.stdout).trim()).expect("the answer as JSON");
    let redeemed = a.call_bytes("redeem", "machine.redeem", &raw(&answer), None).expect("the answer is redeemed");
    // The joining machine's key, and so its id, is made when it answers the offer: the redeem names it.
    let joined = postcard::from_bytes::<MachineId>(&raw(&redeemed)).expect("the redeem names the machine paired");
    assert_eq!(answer["machine"].as_str(), Some(joined.0.to_hex().as_str()), "the machine `pair answer` names is the one paired: {answer}");
    b.id = joined;
    a.stop();
    a.run(Some(&b));

    let start = Instant::now();
    loop {
        let (here, there) = (ask(&a.door(), "status", &json!({})).expect("a's status"), ask(&b.door(), "status", &json!({})).expect("b's status"));
        if there["result"]["joined"] == true && there["result"]["vault"] == here["result"]["vault"] {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "b holds the vault within 60 s, by the path alone: {there}");
        std::thread::sleep(Duration::from_millis(100));
    }
    a.owners_act("a full copy for b", "machine.set_residence", &ResidenceArgs { machine: b.id, level: ResidenceLevel::FullCopy });
    let (about, whom, author) = (Subject::Class(classes::REVERSIBLE_WORK), Whom::Everyone, Author::PolicyHolder(owner));
    let row = ModeRow { id: mode_row_id(&about, &Reach::Vault, &whom, &author), about, at: Reach::Vault, whom, mode: Mode::NeverAsk, author };
    a.owners_act("never ask", "checkin.write_mode_row", &ModeChange::Put(row));
    let give = Give::new(Holder::machine(b.id.0), None, [powers::WORK, powers::READ].into_iter().collect(), Reach::Vault, GrantKind::Ordinary);
    a.owners_act("b writes and reads", "grant.give", &give);
    (a, b)
}

/// The promise of the path: two hosts, two sockets, nothing in memory between them; a row written on each machine is
/// read on the other.
#[test]
fn two_hosts_on_two_sockets_pair_and_a_row_written_on_each_is_read_on_the_other() {
    let (mut a, mut b) = paired();
    let on_a = a.write("the quince by the gate fruits late");
    let on_b = b.write("the plum on the north wall flowers first");
    b.reads(&on_a, "the quince by the gate fruits late", 60).unwrap_or_else(|last| panic!("b reads the row written on a: {last}"));
    a.reads(&on_b, "the plum on the north wall flowers first", 60).unwrap_or_else(|last| panic!("a reads the row written on b: {last}"));
    b.stop();
    a.stop();
}

/// The promise of a door that is gone: the path says so with Replica's word, nothing is lost, and the rows written
/// meanwhile arrive when the peer's host is back on the same door.
#[test]
fn a_peer_whose_door_is_gone_is_told_with_replicas_word_and_its_rows_arrive_when_it_is_back() {
    let (mut a, mut b) = paired();
    b.stop();
    let mut path = DoorPath::new();
    path.peer(b.id, b.door());
    let refusal = path.send(a.id, b.id, vec![b"a unit".to_vec()]).expect_err("a door that is gone takes nothing");
    assert_eq!(refusal.word, core_replica::words::PEER_UNREACHABLE, "{refusal}");
    let unknown = path.send(a.id, a.id, vec![]).expect_err("a machine with no door named is not reached");
    assert_eq!(unknown.word, core_replica::words::PEER_UNREACHABLE, "{unknown}");
    // F06: a stale mapping names b's id at a door another machine serves (here a's own): that door does not prove it
    // is b, and nothing is handed to it.
    let mut stale = DoorPath::new();
    stale.peer(b.id, a.door());
    let refusal = stale.send(a.id, b.id, vec![b"a unit for b".to_vec()]).expect_err("a door that does not prove it is b takes nothing");
    assert_eq!(refusal.word, core_replica::words::PEER_UNREACHABLE, "{refusal}");
    assert!(refusal.why.contains("does not prove it is that machine"), "{refusal}");

    let meanwhile = a.write("the medlar was picked while b was away");
    let start = Instant::now();
    let word = core_replica::words::PEER_UNREACHABLE.as_str().to_string();
    while !std::fs::read_to_string(a.log()).unwrap_or_default().contains(&word) {
        assert!(start.elapsed() < Duration::from_secs(30), "a's host says b is not reached: {}", std::fs::read_to_string(a.log()).unwrap_or_default());
        std::thread::sleep(Duration::from_millis(100));
    }
    b.run(Some(&a));
    b.reads(&meanwhile, "the medlar was picked while b was away", 90).unwrap_or_else(|last| panic!("the row written while b was gone arrives when it is back: {last}\n{}", std::fs::read_to_string(b.log()).unwrap_or_default()));
    b.stop();
    a.stop();
}

/// Row joined-key-speaks (2), the door's half, as tools/m1 runs step 2 with two hosts on one machine: make, make
/// --joining, pair, redeem, set_residence, `key new <folder> --person <owner>` on the joined machine, the Owner's
/// `people.enrol_key` with the arguments it printed on the first, and then a write on the joined machine proved by
/// that key alone (`--as <folder>`) answers exit 0 within 30 s.
#[test]
fn a_key_made_on_the_joined_machine_and_enrolled_on_the_first_speaks_on_the_joined_machine() {
    let mut a = Side::made(&["--first-person", "Ann"]);
    let mut b = Side::made(&["--joining"]);
    a.run(None);
    b.run(Some(&a));
    let owner = ask(&a.door(), "status", &json!({})).expect("a's status")["result"]["first_person"].clone();
    let owner_id: PersonId = serde_json::from_value(owner.clone()).expect("the Owner");
    let link = ShowLinkArgs { reach: Reach::Vault, answer: Some(LinkAnswer { owner: owner_id, class: MachineClass::Yours }), temporary: None };
    let shown = a.call("show link", "machine.show_link", &link, None).expect("the link is shown");
    let mut pair = Command::new(PROGRAM).args(["pair", "answer"]).env("ONEIRON_DOOR", b.door()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("pair answer");
    pair.stdin.take().expect("its input").write_all(shown.to_string().as_bytes()).expect("the offer");
    let answered = pair.wait_with_output().expect("pair answer ends");
    assert!(answered.status.success(), "pair answer: {} {}", text(&answered.stdout), text(&answered.stderr));
    let answer: Value = serde_json::from_str(text(&answered.stdout).trim()).expect("the answer as JSON");
    let redeemed = a.call_bytes("redeem", "machine.redeem", &raw(&answer), None).expect("the answer is redeemed");
    b.id = postcard::from_bytes::<MachineId>(&raw(&redeemed)).expect("the redeem names the machine paired");
    a.stop();
    a.run(Some(&b));
    let residence = a.call("a full copy for b", "machine.set_residence", &ResidenceArgs { machine: b.id, level: ResidenceLevel::FullCopy }, None).expect("set_residence answers");
    let start = Instant::now();
    loop {
        let (here, there) = (ask(&a.door(), "status", &json!({})).expect("a's status"), ask(&b.door(), "status", &json!({})).expect("b's status"));
        if there["result"]["joined"] == true && there["result"]["vault"] == here["result"]["vault"] {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "b holds the vault within 60 s: {there}");
        std::thread::sleep(Duration::from_millis(100));
    }

    // The Owner's key on b, made there and enrolled on a with the arguments `key new --person` printed.
    let folder = b.m.folder().join("ann");
    let made = output_of(Command::new(PROGRAM).args(["key", "new", folder.to_str().expect("a path"), "--person", owner.as_str().expect("an id in text")]).env("ONEIRON_DOOR", b.door()));
    assert!(made.status.success(), "key new on b: {}", text(&made.stderr));
    let made: Value = serde_json::from_str(text(&made.stdout).trim()).expect("key new prints JSON");
    let enrolled = ask(&a.door(), "call", &json!({"verb": "people.enrol_key", "args_raw": made["args_raw"]})).expect("a's door answers");
    assert!(enrolled.get("result").is_some(), "people.enrol_key on a: {enrolled}");
    // A change of keys is a guarded act (card T10): the Owner's own is held for his one confirm, which he gives at his
    // side of a's door; the program's `call` prints that hold with exit 0, so a caller that reads only the exit code
    // goes on with a key that is not enrolled (row joined-key-speaks: the first red line of this test).
    if enrolled["result"]["answer"] == "held" {
        let held: HeldId = serde_json::from_value(enrolled["result"]["held"].clone()).expect("the held act's id");
        let asks: Vec<OpenAskSeen> = postcard::from_bytes(&a.done("enrol: asks", "checkin.open_asks", &(), None)).expect("the open asks");
        let ask = asks.iter().find(|ask| ask.ask == AskId::of(&[&held.0.to_stored(), &ask.effect.to_stored()])).unwrap_or_else(|| panic!("an ask of the held enrolment: {asks:?}"));
        let confirm = AnswerArgs { ask: ask.ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: ask.effect };
        a.done("enrol: confirm", "checkin.answer", &confirm, None);
    }

    // A write on b, proved by that key alone.
    let record = PutRecordInput {
        kind: Name::new("memory.record"),
        text: "the owner's own key writes on the joined machine".into(),
        fields: BTreeMap::new(),
        source: core_rows::memory::Source::UserStated,
        level: 0,
        written_from: Vec::new(),
        origin: b"joined key speaks".to_vec(),
    };
    let args = core_base::hex::encode(&postcard::to_allocvec(&record).expect("plain data"));
    let place = serde_json::to_string(&home()).expect("a place");
    let start = Instant::now();
    loop {
        let written = output_of(Command::new(PROGRAM).args(["--as", folder.to_str().expect("a path"), "call", "memory.put_record", "--args-raw", &args, "--place", &place]).env("ONEIRON_DOOR", b.door()));
        if written.status.success() {
            break;
        }
        if start.elapsed() > Duration::from_secs(30) {
            let commits = |s: &Side| ask(&s.door(), "status", &json!({})).map(|v| v["result"]["commit"].clone()).unwrap_or(Value::Null);
            panic!(
                "the write on b with the key enrolled on a answers exit 0 within 30 s: {} {}\n  set_residence on a: {residence}\n  enrol_key on a: {enrolled}\n  commits: a {} b {}\n  b's log: {}",
                text(&written.stdout),
                text(&written.stderr),
                commits(&a),
                commits(&b),
                std::fs::read_to_string(b.log()).unwrap_or_default().lines().rev().take(20).collect::<Vec<_>>().join(" | ")
            );
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    b.stop();
    a.stop();
}
