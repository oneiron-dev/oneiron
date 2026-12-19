//! One `Restarting` client against a disposable real vault and door, and against scripted raw
//! Unix-socket peers: kept across a real stop and start, a read cut short proved afresh and answered
//! once, a write whose reply was lost not reached and never told again, a refusal answered once,
//! and every reply line handed back as the host wrote it.

use core_base::{Id, Purpose};
use core_checkin::{Author, Mode, ModeRow, ProofKind, Reply, Subject, Whom, classes, mode_row_id};
use core_gate::core_body::part_a::memory::PutRecordInput;
use core_gate::core_body::part_b::checkin::{
    ANSWER, AnswerArgs, ModeChange, OPEN_ASKS, OpenAskSeen, WRITE_MODE_ROW,
};
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::core_body::part_b::people::{
    ACCEPT, ENROL_KEY, INVITE, InvitationArgs, InviteArgs, Invited,
};
use core_grant::fold::Give;
use core_grant::{GrantKind, Reach};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::rows::memory::Source;
use core_people::{PersonId, PersonKind};
use host_door_client::answers::RawAnswer;
use host_door_client::answers::restart::Restarting;
use host_door_client::keys::{Caller, OWN_KEY_FILE, OwnKey};
use host_door_client::{SILENT_AFTER, ask, door_in};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, ErrorKind, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_host-node");

/// How long a host, a relay or a script waits for what it waits on before the test fails.
const WAIT: Duration = Duration::from_secs(30);

fn wait_for<T>(mut ready: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = ready() {
            return value;
        }
        assert!(start.elapsed() < WAIT, "timed out");
        thread::sleep(Duration::from_millis(10));
    }
}

fn hex<T: Serialize>(args: &T) -> String {
    core_base::hex::encode(&postcard::to_allocvec(args).expect("plain data"))
}

fn done<T: DeserializeOwned>(answer: &Value) -> T {
    assert_eq!(answer["result"]["answer"], "done", "{answer}");
    let raw = answer["result"]["output_raw"].as_str().expect("output_raw");
    let raw = core_base::hex::decode_vec_any_case(raw).expect("hex");
    postcard::from_bytes(&raw).expect("output decodes")
}

fn parsed(line: &[u8]) -> Value {
    serde_json::from_slice(line).expect("a JSON line")
}

fn acted_as(reply: &Value, person: PersonId) -> bool {
    let person = serde_json::to_value(person).expect("person id json");
    reply["result"]["receipt"]["actor"]
        .to_string()
        .contains(person.as_str().expect("person id string"))
}

/// A disposable vault served by a real host: the Owner's door, and the seats' door that a key of
/// its own calls through.
struct Host {
    dir: tempfile::TempDir,
    child: Option<Child>,
}

impl Host {
    fn make() -> Host {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let made = Command::new(PROGRAM)
            .arg("make")
            .arg(dir.path().join("vault"))
            .arg(dir.path().join("keys"))
            .args(["--first-person", "Ann"])
            .output()
            .expect("host-node make");
        let stderr = String::from_utf8_lossy(&made.stderr);
        assert!(made.status.success(), "make: {stderr}");
        let mut host = Host { dir, child: None };
        host.start();
        host
    }

    /// The same vault, keys and doors each time.
    fn start(&mut self) {
        let child = Command::new(PROGRAM)
            .arg("run")
            .arg(self.dir.path().join("vault"))
            .arg(self.dir.path().join("keys"))
            .arg("--seats")
            .arg(self.seats())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("host-node run");
        self.child = Some(child);
        for door in [self.door(), self.seats()] {
            wait_for(|| UnixStream::connect(&door).ok());
        }
    }

    fn stop(&mut self) {
        let stopped = ask(&self.door(), "stop", &json!({})).expect("stop answers");
        assert_eq!(stopped["result"]["stopping"], true, "{stopped}");
        let mut child = self.child.take().expect("a running host");
        assert!(wait_for(|| child.try_wait().expect("host wait state")).success());
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn door(&self) -> PathBuf {
        door_in(&self.dir.path().join("keys"))
    }

    fn seats(&self) -> PathBuf {
        self.dir.path().join("seats")
    }

    fn status(&self) -> Value {
        ask(&self.door(), "status", &json!({})).expect("status answers")["result"].clone()
    }

    fn owner<T: Serialize>(&self, verb: Name, args: &T) -> Value {
        let params = json!({"verb": verb.as_str(), "args_raw": hex(args)});
        ask(&self.door(), "call", &params).expect("owner call answers")
    }

    /// An act of the Owner's, done, or held for a yes the Owner gives here by hand.
    fn done_or_confirmed(&self, answer: Value) {
        match answer["result"]["answer"].as_str() {
            Some("done") => {}
            Some("held") => {
                let before = self.status()["commit"].as_u64().expect("commit number");
                let asks: Vec<OpenAskSeen> = done(&self.owner(OPEN_ASKS, &()));
                assert!(!asks.is_empty(), "held act opened an ask: {answer}");
                for seen in asks {
                    let confirm = AnswerArgs {
                        ask: seen.ask,
                        reply: Reply::ApproveOnce,
                        proof: ProofKind::ConfirmByHand,
                        effect: seen.effect,
                    };
                    let _: () = done(&self.owner(ANSWER, &confirm));
                }
                wait_for(|| {
                    let commit = self.status()["commit"].as_u64().expect("commit number");
                    (commit >= before + 2).then_some(())
                });
            }
            _ => panic!("expected owner act done or held: {answer}"),
        }
    }

    /// A person invited and in, with a key of their own in the folder `label`, bound to them.
    fn seat(&self, label: &str) -> (PersonId, PathBuf) {
        let invite = InviteArgs {
            kind: PersonKind::Human,
            label: label.into(),
            lasts: 86_400_000,
            by_link: false,
            asks_account: false,
        };
        let invited: Invited = done(&self.owner(INVITE, &invite));
        let invitation = InvitationArgs {
            invitation: invited.invitation,
        };
        let _: () = done(&self.owner(ACCEPT, &invitation));
        let folder = self.path().join(label);
        let key = OwnKey::make(&folder).expect("key folder made");
        let vault = serde_json::from_value(self.status()["vault"].clone()).expect("vault id");
        let enrol = key.enrol_args(vault, invited.person);
        self.done_or_confirmed(self.owner(ENROL_KEY, &enrol));
        (invited.person, folder)
    }

    /// `person` a member of the whole vault, whose reversible work asks nobody.
    fn member(&self, person: PersonId) {
        let give = Give::new(
            Holder::person(person),
            Some(roles::MEMBER),
            Default::default(),
            Reach::Vault,
            GrantKind::Ordinary,
        );
        self.done_or_confirmed(self.owner(GIVE, &give));
        let owner = serde_json::from_value(self.status()["first_person"].clone()).expect("owner");
        let about = Subject::Class(classes::REVERSIBLE_WORK);
        let author = Author::PolicyHolder(owner);
        let row = ModeRow {
            id: mode_row_id(&about, &Reach::Vault, &Whom::Everyone, &author),
            about,
            at: Reach::Vault,
            whom: Whom::Everyone,
            mode: Mode::NeverAsk,
            author,
        };
        self.done_or_confirmed(self.owner(WRITE_MODE_ROW, &ModeChange::Put(row)));
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// What the relay hands the client of the host's reply to one request.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pass {
    Whole,
    /// The first half of the line, short of its LF, and the connection closes.
    Cut,
    /// Nothing, and the connection closes.
    Dropped,
}

/// One request the relay carried to the host: the client's connection it came on (counted from 0),
/// the request as the client wrote it, and the host's reply line, empty when the host was gone.
#[derive(Clone)]
struct Carried {
    connection: usize,
    request: Value,
    reply: Vec<u8>,
}

/// A scripted raw Unix-socket peer in front of the real door: each connection the client opens
/// is carried to the host on a connection of its own, one line at a time, and each reply is handed
/// back as the script says. A host that went closes the client's connection without a reply.
struct Relay {
    _dir: tempfile::TempDir,
    door: PathBuf,
    carried: Arc<Mutex<Vec<Carried>>>,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Relay {
    fn start(host: PathBuf, mut pass: impl FnMut(&Value) -> Pass + Send + 'static) -> Relay {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let door = door_in(dir.path());
        let listener = UnixListener::bind(&door).expect("bind the relay");
        listener.set_nonblocking(true).expect("nonblocking accept");
        let carried = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (kept, stopped) = (Arc::clone(&carried), Arc::clone(&stop));
        let thread = thread::spawn(move || {
            let mut connection = 0;
            while !stopped.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((client, _)) => {
                        carry(connection, &client, &host, &mut pass, &kept);
                        connection += 1;
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(e) => panic!("relay accept: {e}"),
                }
            }
        });
        Relay {
            _dir: dir,
            door,
            carried,
            stop,
            thread: Some(thread),
        }
    }

    fn carried(&self) -> Vec<Carried> {
        self.carried.lock().expect("relay record").clone()
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn carry(
    connection: usize,
    client: &UnixStream,
    host: &Path,
    pass: &mut impl FnMut(&Value) -> Pass,
    carried: &Mutex<Vec<Carried>>,
) {
    client.set_nonblocking(false).expect("blocking client");
    client.set_read_timeout(Some(WAIT)).expect("client timeout");
    let Ok(upstream) = UnixStream::connect(host) else {
        return;
    };
    upstream.set_read_timeout(Some(WAIT)).expect("host timeout");
    let (mut requests, mut replies) = (BufReader::new(client), BufReader::new(&upstream));
    loop {
        let mut request = Vec::new();
        if !matches!(requests.read_until(b'\n', &mut request), Ok(n) if n > 0) {
            return;
        }
        let mut reply = Vec::new();
        if (&upstream).write_all(&request).is_ok() {
            let _ = replies.read_until(b'\n', &mut reply);
        }
        let request = parsed(&request);
        let handed = if reply.ends_with(b"\n") {
            pass(&request)
        } else {
            Pass::Dropped
        };
        let kept = Carried {
            connection,
            request,
            reply: reply.clone(),
        };
        carried.lock().expect("relay record").push(kept);
        match handed {
            Pass::Whole if (&*client).write_all(&reply).is_ok() => {}
            Pass::Whole | Pass::Dropped => return,
            Pass::Cut => {
                let _ = (&*client).write_all(&reply[..reply.len() / 2]);
                return;
            }
        }
    }
}

/// What the relay carried: the connection, the method and the call's name of each request.
fn told(carried: &[Carried]) -> Vec<(usize, &str, &str)> {
    fn text(value: &Value) -> &str {
        value.as_str().expect("a method and a call's name")
    }
    carried
        .iter()
        .map(|c| {
            let method = text(&c.request["method"]);
            (c.connection, method, text(&c.request["params"]["call"]))
        })
        .collect()
}

/// Whether the proof in the call request `call` verifies over `challenge`, as a door hands it.
fn proved_over(call: &Value, challenge: &Value) -> bool {
    let caller: Caller = serde_json::from_value(call["params"]["as"].clone()).expect("a proof");
    let challenge: core_people::Challenge =
        serde_json::from_value(challenge.clone()).expect("a challenge");
    core_secret::verify(
        &caller.key,
        core_people::proof::PURPOSE_CALLER_PROOF,
        &challenge.message(),
        &caller.signature,
    )
}

/// Whether the call carried at `call` is proved over the challenge the host gave at `challenge`.
fn proved_there(carried: &[Carried], challenge: usize, call: usize) -> bool {
    let given = parsed(&carried[challenge].reply);
    carried[challenge].connection == carried[call].connection
        && proved_over(&carried[call].request, &given["result"]["challenge"])
}

fn reached(answer: io::Result<RawAnswer>) -> (Vec<u8>, Option<Vec<u8>>) {
    match answer.expect("the call answers") {
        RawAnswer::Reached { line, output } => (line, output),
        RawAnswer::NotReached { call } => panic!("{call} was not reached"),
    }
}

fn read(call: &str) -> String {
    json!({"verb": "people.read", "call": call, "args": null}).to_string()
}

fn put(call: &str, text: &str, place: &Value) -> String {
    let record = PutRecordInput {
        kind: Name::new("memory.record"),
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: 0,
        written_from: Vec::new(),
        origin: Vec::new(),
    };
    let args_raw = hex(&record);
    json!({"verb": "memory.put_record", "call": call, "args_raw": args_raw, "place": place})
        .to_string()
}

fn world_place() -> Value {
    serde_json::from_str(&host_node::door::new_world_place()).expect("a place")
}

#[test]
fn one_client_is_kept_across_a_real_stop_and_start() {
    let mut host = Host::make();
    let (mia, folder) = host.seat("mia");
    host.member(mia);
    let relay = Relay::start(host.seats(), |_| Pass::Whole);
    let mut client = Restarting::connect(&relay.door, &folder).expect("connect");

    let (before, people_before) = reached(client.call(&read("before the restart")));
    host.stop();
    host.start();
    let (after, people_after) = reached(client.call(&read("after the restart")));
    let planting = put("planted after the restart", "figs", &world_place());
    let (wrote, _) = reached(client.call(&planting));
    drop(client);

    assert!(people_before.is_some());
    assert_eq!(people_after, people_before);
    for line in [&before, &after, &wrote] {
        let reply = parsed(line);
        assert_eq!(reply["result"]["answer"], "done", "{reply}");
        assert!(acted_as(&reply, mia), "{reply}");
    }
    // The first request after the restart found the old host gone: the call went on a new
    // connection only, proved over the challenge the restarted host gave there.
    let carried = relay.carried();
    assert_eq!(
        told(&carried),
        [
            (0, "challenge", "before the restart"),
            (0, "call", "before the restart"),
            (0, "challenge", "after the restart"),
            (1, "challenge", "after the restart"),
            (1, "call", "after the restart"),
            (1, "challenge", "planted after the restart"),
            (1, "call", "planted after the restart"),
        ]
    );
    assert!(carried[2].reply.is_empty());
    for (challenge, call, line) in [(0, 1, &before), (3, 4, &after), (5, 6, &wrote)] {
        assert!(proved_there(&carried, challenge, call), "call {call}");
        assert_eq!(&carried[call].reply, line);
    }
}

#[test]
fn a_read_cut_short_is_proved_afresh_and_answered_once() {
    let host = Host::make();
    let (mia, folder) = host.seat("mia");
    host.member(mia);
    let mut cut = false;
    let relay = Relay::start(host.seats(), move |request| {
        if request["method"] == "call" && !cut {
            cut = true;
            return Pass::Cut;
        }
        Pass::Whole
    });
    let mut client = Restarting::connect(&relay.door, &folder).expect("connect");

    let (line, output) = reached(client.call(&read("a read cut short")));
    let (next, _) = reached(client.call(&read("the next read")));
    drop(client);

    let carried = relay.carried();
    assert_eq!(
        told(&carried),
        [
            (0, "challenge", "a read cut short"),
            (0, "call", "a read cut short"),
            (1, "challenge", "a read cut short"),
            (1, "call", "a read cut short"),
            (1, "challenge", "the next read"),
            (1, "call", "the next read"),
        ]
    );
    // The host answered the first telling whole; the client was handed half of it, asked a new
    // challenge on a new connection, and told the read again proved over it.
    assert!(carried[1].reply.ends_with(b"\n"));
    assert!(proved_there(&carried, 0, 1) && proved_there(&carried, 2, 3));
    assert_eq!(line, carried[3].reply);
    assert_eq!(next, carried[5].reply);
    let reply = parsed(&line);
    assert_eq!(reply["result"]["answer"], "done", "{reply}");
    assert!(acted_as(&reply, mia), "{reply}");
    let expected = reply["result"]["output_raw"].as_str().expect("output_raw");
    assert_eq!(output, core_base::hex::decode_vec_any_case(expected));
}

#[test]
fn a_read_lost_to_a_real_restart_is_answered_by_the_restarted_host() {
    let mut host = Host::make();
    let (mia, folder) = host.seat("mia");
    host.member(mia);
    let (answered, answered_here) = mpsc::channel();
    let (restarted, restarted_here) = mpsc::channel();
    let mut first = true;
    // The host answers the first telling; it stops and starts again before that answer reaches
    // the client, which then finds its connection gone.
    let relay = Relay::start(host.seats(), move |request| {
        if request["method"] == "call" && std::mem::take(&mut first) {
            answered.send(()).expect("the test waits");
            let _ = restarted_here.recv_timeout(WAIT);
            return Pass::Dropped;
        }
        Pass::Whole
    });
    let mut client = Restarting::connect(&relay.door, &folder).expect("connect");
    let (line, output) = thread::scope(|scope| {
        let asked = scope.spawn(|| client.call(&read("across a restart")));
        answered_here.recv_timeout(WAIT).expect("the first telling");
        host.stop();
        host.start();
        restarted.send(()).expect("the relay waits");
        reached(asked.join().expect("the client"))
    });
    drop(client);

    let carried = relay.carried();
    assert_eq!(
        told(&carried),
        [
            (0, "challenge", "across a restart"),
            (0, "call", "across a restart"),
            (1, "challenge", "across a restart"),
            (1, "call", "across a restart"),
        ]
    );
    assert_eq!(parsed(&carried[1].reply)["result"]["answer"], "done");
    // Told again under its name, proved over the restarted host's challenge: its answer, not a
    // refusal.
    assert!(proved_there(&carried, 2, 3));
    assert_eq!(line, carried[3].reply);
    let reply = parsed(&line);
    assert_eq!(reply["result"]["answer"], "done", "{reply}");
    assert!(acted_as(&reply, mia), "{reply}");
    assert!(output.is_some());
}

#[test]
fn a_lost_write_is_not_reached_and_a_refusal_is_answered_once() {
    let host = Host::make();
    let (mia, folder) = host.seat("mia");
    host.member(mia);
    let (_noa, powerless) = host.seat("noa");
    let stranger = host.path().join("stranger");
    OwnKey::make(&stranger).expect("a key bound to nobody");
    let mut lost = false;
    let relay = Relay::start(host.seats(), move |request| {
        if request["method"] == "call" && request["params"]["call"] == "planting" && !lost {
            lost = true;
            return Pass::Dropped;
        }
        Pass::Whole
    });
    let planting = put("planting", "rhubarb in April", &world_place());

    let mut client = Restarting::connect(&relay.door, &folder).expect("connect");
    let answer = client.call(&planting).expect("the call ends");
    assert!(matches!(&answer, RawAnswer::NotReached { call } if call == "planting"));
    // Told once, and committed by the host: the client did not tell it again.
    let carried = relay.carried();
    assert_eq!(
        told(&carried),
        [(0, "challenge", "planting"), (0, "call", "planting")]
    );
    let first = parsed(&carried[1].reply);
    assert_eq!(first["result"]["answer"], "done", "{first}");
    // The client stays usable: told again by its caller under its name, the call is answered
    // its first answer.
    let (again, _) = reached(client.call(&planting));
    assert_eq!(
        parsed(&again)["result"]["receipt"],
        first["result"]["receipt"]
    );
    drop(client);

    let refusals = [
        (&stranger, read("a stranger reads"), "people.key_not_bound"),
        (
            &powerless,
            put("noa plants", "mint", &world_place()),
            "grant.missing_power",
        ),
    ];
    for (folder, params, word) in &refusals {
        let mut client = Restarting::connect(&relay.door, folder).expect("connect");
        let (line, output) = reached(client.call(params));
        drop(client);
        assert_eq!(output, None);
        let refused = parsed(&line);
        assert_eq!(refused["error"]["data"]["word"], *word, "{refused}");
        assert_eq!(relay.carried().last().expect("carried").reply, line);
    }
    let carried = relay.carried();
    let calls: Vec<_> = told(&carried)
        .into_iter()
        .filter(|(_, method, _)| *method == "call")
        .map(|(_, _, name)| name)
        .collect();
    assert_eq!(
        calls,
        ["planting", "planting", "a stranger reads", "noa plants"]
    );
    assert_eq!(carried[3].reply, again);
}

/// A door with nothing behind it but the test's own script.
struct Script {
    door: PathBuf,
    listener: UnixListener,
}

impl Script {
    fn bind(dir: &Path) -> Script {
        let door = door_in(dir);
        let listener = UnixListener::bind(&door).expect("bind the script's door");
        listener.set_nonblocking(true).expect("nonblocking accept");
        Script { door, listener }
    }

    /// The next connection the client opened, and its lines.
    fn accept(&self) -> (UnixStream, BufReader<UnixStream>) {
        let (stream, _) = wait_for(|| self.listener.accept().ok());
        stream.set_nonblocking(false).expect("blocking stream");
        stream.set_read_timeout(Some(WAIT)).expect("read timeout");
        let lines = BufReader::new(stream.try_clone().expect("clone stream"));
        (stream, lines)
    }

    fn opened_no_other(&self) {
        let more = self.listener.accept().map(|_| ()).unwrap_err();
        assert_eq!(more.kind(), ErrorKind::WouldBlock, "a connection more");
    }
}

/// The next request line as the client wrote it, and read.
fn request(lines: &mut BufReader<UnixStream>) -> (String, Value) {
    let mut line = String::new();
    lines.read_line(&mut line).expect("a request");
    assert!(line.ends_with('\n'), "{line:?}");
    let value = serde_json::from_str(&line).expect("a JSON request");
    (line, value)
}

/// The challenge for the call `name` asked next, answered as a door answers it.
fn give_challenge(peer: &mut UnixStream, lines: &mut BufReader<UnixStream>, name: &str) -> Value {
    let (_, asked) = request(lines);
    assert_eq!(asked["method"], "challenge");
    assert_eq!(asked["params"], json!({"call": name}));
    let machine = Id::of(Purpose::new("test.door.machine"), &[b"door"]).to_hex();
    let nonce = [7u8; 32];
    let challenge = json!({"vault": null, "machine": machine, "nonce": nonce, "at": 0});
    let reply = json!({"jsonrpc": "2.0", "id": asked["id"], "result": {"challenge": challenge}});
    writeln!(peer, "{reply}").expect("challenge written");
    challenge
}

#[test]
fn a_reached_line_is_every_byte_the_host_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let folder = dir.path().join("seat");
    OwnKey::make(&folder).expect("a key folder");
    let script = Script::bind(dir.path());
    let mut client = Restarting::connect(&script.door, &folder).expect("connect");
    let (mut peer, mut lines) = script.accept();
    // Spacing, an escape, a CR and keys written twice: a parse and reprint changes every one.
    let done_line = |id: u64| {
        format!(
            " {{ \"jsonrpc\" : \"2.0\",\"id\":{id} , \"result\":{{\"answer\":\"done\",\
             \"output\":{{\"n\":1,\"n\":2}}, \"output_raw\":\"0aFF\",\
             \"receipt\":{{\"call\":\"one\",\"call\":\"two\"}}}},\"more\":\"\\u0041\" }}\r\n"
        )
    };
    let refused_line = |id: u64| {
        format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"error\":{{\"code\":1,\"message\":\"no\",\
             \"data\":{{\"word\":\"grant.missing_power\",\"word\":\"grant.missing_power\"}}}}}}\n"
        )
    };
    let params = r#"{"verb":"people.read",  "call":"exact","args":{"z":1,"a":2}}"#;
    let refused = r#"{"verb":"memory.put_record","call":"refused","args_raw":"00"}"#;
    thread::scope(|scope| {
        let asked = scope.spawn(|| {
            let first = client.call(params);
            (first, client.call(refused))
        });
        let challenge = give_challenge(&mut peer, &mut lines, "exact");
        let (raw, call) = request(&mut lines);
        let id = call["id"].as_u64().expect("an id");
        // The proof goes first, then the caller's params as written.
        let proof = call["params"]["as"].to_string();
        let sent = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"call\",\"params\":{{\"as\":{proof},\
             \"verb\":\"people.read\",  \"call\":\"exact\",\"args\":{{\"z\":1,\"a\":2}}}}}}\n"
        );
        assert_eq!(raw, sent);
        assert!(proved_over(&call, &challenge));
        peer.write_all(done_line(id).as_bytes()).expect("reply");
        give_challenge(&mut peer, &mut lines, "refused");
        let (_, call) = request(&mut lines);
        let refused_id = call["id"].as_u64().expect("an id");
        peer.write_all(refused_line(refused_id).as_bytes())
            .expect("reply");

        let (first, second) = asked.join().expect("the client");
        let (line, output) = reached(first);
        assert_eq!(line, done_line(id).as_bytes());
        assert_eq!(output, Some(vec![0x0a, 0xff]));
        // The id in the line is the held connection's own: its second request.
        assert_eq!(id, 2);
        let reprinted = parsed(&line).to_string() + "\n";
        assert_ne!(reprinted.as_bytes(), line.as_slice());
        let (line, output) = reached(second);
        assert_eq!(line, refused_line(refused_id).as_bytes());
        assert_eq!(output, None);
    });
    // The refusal was answered once: nothing more was told, on this connection or another.
    drop(client);
    let mut rest = Vec::new();
    assert_eq!(lines.read_until(b'\n', &mut rest).expect("end"), 0);
    script.opened_no_other();
}

#[test]
fn a_connection_known_closed_is_opened_again_before_a_write_is_sent() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let folder = dir.path().join("seat");
    OwnKey::make(&folder).expect("a key folder");
    let script = Script::bind(dir.path());
    let mut client = Restarting::connect(&script.door, &folder).expect("connect");
    // The host closes the held connection while the client is idle.
    let (first, lines) = script.accept();
    drop((first, lines));
    let write = r#"{"verb":"memory.put_record","call":"after the close","args_raw":"00"}"#;
    let (peer, mut lines) = thread::scope(|scope| {
        let asked = scope.spawn(|| client.call(write));
        let (mut peer, mut lines) = script.accept();
        give_challenge(&mut peer, &mut lines, "after the close");
        let (_, call) = request(&mut lines);
        assert_eq!(call["method"], "call");
        let id = call["id"].as_u64().expect("an id");
        let line = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{{\"answer\":\"done\",\
             \"output_raw\":\"\",\"receipt\":{{}}}}}}\n"
        );
        peer.write_all(line.as_bytes()).expect("reply");
        let (got, output) = reached(asked.join().expect("the client"));
        assert_eq!(got, line.as_bytes());
        assert_eq!(output, Some(Vec::new()));
        (peer, lines)
    });
    // The write was told once, on the connection opened again, and nothing followed it.
    drop(client);
    let mut rest = Vec::new();
    assert_eq!(lines.read_until(b'\n', &mut rest).expect("end"), 0);
    drop(peer);
    script.opened_no_other();
}

#[test]
fn a_read_whose_host_stays_away_is_not_reached_within_the_door_budget() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let folder = dir.path().join("seat");
    OwnKey::make(&folder).expect("a key folder");
    let script = Script::bind(dir.path());
    let mut client = Restarting::connect(&script.door, &folder).expect("connect");
    let (mut peer, mut lines) = script.accept();
    let began = Instant::now();
    let answer = thread::scope(|scope| {
        let asked = scope.spawn(|| client.call(&read("waiting")));
        give_challenge(&mut peer, &mut lines, "waiting");
        request(&mut lines);
        peer.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"res")
            .expect("half a reply");
        drop((peer, lines));
        // The host is away: its door takes no connection while the budget lasts.
        drop(script);
        asked.join().expect("the client")
    });
    let waited = began.elapsed();
    assert!(
        matches!(answer.expect("the call ends"), RawAnswer::NotReached { call } if call == "waiting")
    );
    assert!(waited >= SILENT_AFTER, "{waited:?}");
    assert!(waited < SILENT_AFTER + Duration::from_secs(5), "{waited:?}");
}

#[test]
fn what_does_not_read_fails_before_anything_is_sent() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let folder = dir.path().join("seat");
    OwnKey::make(&folder).expect("a key folder");
    let script = Script::bind(dir.path());
    let none = Restarting::connect(&script.door, dir.path().join("no folder"));
    assert_eq!(
        none.map(|_| ()).unwrap_err().kind(),
        ErrorKind::InvalidInput
    );
    script.opened_no_other();

    let mut client = Restarting::connect(&script.door, &folder).expect("connect");
    let (peer, _lines) = script.accept();
    for params in [
        r#"["people.read"]"#,
        r#"{"verb":"people.read","as":{}}"#,
        r#"{"verb":"people.read","as":null}"#,
        r#"{"verb":"people.read","call":""}"#,
        r#"{"verb":"people.read","call":null}"#,
        r#"{"verb":"people.read","call":"x","c\u0061ll":"y"}"#,
        r#"{"verb":"people.read","verb":"memory.put_record"}"#,
        r#"{"verb":"people.read"} more"#,
    ] {
        let refused = client.call(params).map(|_| ()).unwrap_err();
        assert_eq!(refused.kind(), ErrorKind::InvalidInput, "{params}");
    }
    // The key is read for each call, never kept: a folder that went bad fails the next one.
    std::fs::write(folder.join(OWN_KEY_FILE), "\"not a key\"\n").expect("spoil the folder");
    let spoiled = client.call(&read("spoiled")).map(|_| ()).unwrap_err();
    assert_eq!(spoiled.kind(), ErrorKind::InvalidInput);
    peer.set_read_timeout(Some(Duration::from_millis(200)))
        .expect("short timeout");
    let mut nothing = [0u8; 1];
    let silent = io::Read::read(&mut &peer, &mut nothing)
        .map(|_| ())
        .unwrap_err();
    assert!(matches!(
        silent.kind(),
        ErrorKind::WouldBlock | ErrorKind::TimedOut
    ));
    script.opened_no_other();
}
