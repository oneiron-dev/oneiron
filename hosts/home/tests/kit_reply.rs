//! The relay seat's client through the linked program: a lead's turns out to a phone, the Owner's
//! presses and words back in. The vault, its seats and the relay verbs are real. The phone's end is
//! a local socket that writes down every line it is given and cannot tell a repeat from a first
//! send, so anything sent twice would show here.
use host_node::door::{self, OwnKey};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const ROUTE: &str = "phone-1";
/// The tree, where the piece and preflight stand.
const TREE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
/// The policy revision preflight's scan answered with.
const POLICY: u64 = 3;
const PANEL_PX: u64 = 100;
/// When the phone says an event of his happened, by its own clock.
const SAID_AT: u64 = 1_797_900_000_000;
/// How the vault marks words another seat carried in for him.
const CARRIED: &str = "Words carried from the Owner (not signed by the Owner):\n";
/// Photo, then the panels preflight cuts it into, as preflight itself cuts them.
const TALL_PHOTO: &str = r#"
import importlib.util, json, struct, sys, zlib
spec = importlib.util.spec_from_file_location("outbox", "tools/house/kit/outbox.py")
outbox = importlib.util.module_from_spec(spec)
spec.loader.exec_module(outbox)
def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
rows = b"".join(b"\0" + bytes((x * 7 + y * 3) % 256 for x in range(15)) for y in range(250))
head = struct.pack(">IIBBBBB", 5, 250, 8, 2, 0, 0, 0)
photo = outbox.PNG + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")
cut = outbox.png_panels(outbox.png_chunks(photo), int(sys.argv[1]))
print(json.dumps([list(photo), [[top, height, list(png)] for top, height, png in cut]]))
"#;

/// What the phone's end does with a part when it does not simply take it.
#[derive(Clone, Copy)]
enum Fault {
    /// Takes the part and hangs up before it answers.
    Lose,
    Busy,
    Refuse,
}

type Hook = Box<dyn FnMut() + Send>;

#[derive(Default)]
struct Wire {
    lines: Vec<Value>,
    /// What became of each part, by its key, over the whole test.
    fates: BTreeMap<String, Vec<&'static str>>,
    sent: usize,
    /// What becomes of the next parts, one each; then every part is taken.
    next: VecDeque<Option<Fault>>,
    /// The answer to every lookup.
    lookup: Value,
    /// Run once, when the next part is in hand and not yet answered.
    hook: Option<Hook>,
}

impl Wire {
    fn answer(&mut self, line: Value) -> Option<Value> {
        let (key, fate, answer) = if let Some(key) = line.get("lookup") {
            let fate = if self.lookup["unsent"] == true {
                "unsent"
            } else {
                "settled"
            };
            (key, fate, Some(self.lookup.clone()))
        } else {
            if let Some(mut hook) = self.hook.take() {
                hook();
            }
            let (fate, answer) = match self.next.pop_front().flatten() {
                Some(Fault::Lose) => ("lost", None),
                Some(Fault::Busy) => ("busy", Some(json!({"busy":true}))),
                Some(Fault::Refuse) => ("refused", Some(json!({"refused":"too long"}))),
                // An edit or a pin is about a message the phone already has.
                None if line.get("sent").is_some() => ("taken", Some(json!({"sent":line["sent"]}))),
                None => {
                    self.sent += 1;
                    ("taken", Some(json!({"sent":format!("m-{}", self.sent)})))
                }
            };
            (&line["key"], fate, answer)
        };
        self.fates
            .entry(text(key).to_owned())
            .or_default()
            .push(fate);
        self.lines.push(line);
        answer
    }
}

/// The relay host's private socket with a recording sink behind it.
struct Phone {
    socket: PathBuf,
    wire: Arc<Mutex<Wire>>,
}

impl Phone {
    fn listen(socket: PathBuf) -> Self {
        let listener = UnixListener::bind(&socket).unwrap();
        let wire = Arc::new(Mutex::new(Wire::default()));
        let own = wire.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut line = String::new();
                BufReader::new(&stream).read_line(&mut line).unwrap();
                let line = serde_json::from_str(&line).unwrap();
                if let Some(answer) = own.lock().unwrap().answer(line) {
                    writeln!(stream, "{answer}").unwrap();
                }
            }
        });
        Self { socket, wire }
    }

    /// Every line since the last look, in the order it came.
    fn seen(&self) -> Vec<Value> {
        std::mem::take(&mut self.wire.lock().unwrap().lines)
    }

    fn next(&self, faults: &[Option<Fault>]) {
        self.wire.lock().unwrap().next = faults.iter().copied().collect();
    }

    fn lookup(&self, answer: Value) {
        self.wire.lock().unwrap().lookup = answer;
    }

    /// `act` happens while the next part is on its way, before the phone's end answers.
    fn during_next(&self, act: impl FnMut() + Send + 'static) {
        self.wire.lock().unwrap().hook = Some(Box::new(act));
    }
}

/// The Owner at the vault's own door. A copy acts from another thread.
#[derive(Clone)]
struct Owner {
    door: PathBuf,
    place: Value,
}

impl Owner {
    /// One call at a place, approved by hand when it is held: its whole result.
    fn act(&self, place: &Value, verb: &str, args: Value) -> Value {
        let params = json!({"verb":verb, "args":args, "place":place,
            "call":format!("{verb} {:?}", Instant::now())});
        let call = || door::ask(&self.door, "call", &params).unwrap()["result"].take();
        let mut done = call();
        if done["answer"] == "held" {
            let asks = self.call("checkin.open_asks", Value::Null);
            let [ask] = asks.as_array().unwrap().as_slice() else {
                panic!("{asks}")
            };
            self.call(
                "checkin.answer",
                json!({"ask":ask["ask"], "effect":ask["effect"],
                "reply":"ApproveOnce", "proof":"ConfirmByHand"}),
            );
            let start = Instant::now();
            while done["answer"] == "held" {
                assert!(start.elapsed() < Duration::from_secs(30));
                std::thread::sleep(Duration::from_millis(50));
                done = call();
            }
        }
        assert_eq!(done["answer"], "done", "{verb}: {done}");
        done
    }

    fn call(&self, verb: &str, args: Value) -> Value {
        self.act(&self.place, verb, args)["output"].take()
    }

    /// Stops the room's carrying until the note it returns is archived.
    fn pause(&self) -> Value {
        self.call(
            "notes.create",
            json!({"kind":"observation", "title":"paused",
            "tags":["wake-pause"], "about":[], "text":"", "overrides":{}, "source":"UserStated",
            "written_from":[], "origin":null}),
        )["note"]
            .take()
    }
}

struct Seat {
    id: Value,
    folder: PathBuf,
}

/// A request note and its pin: what `send` is given.
type Request = (Value, Value);

struct Kit {
    machine: Machine,
    real: PathBuf,
    host: Option<Child>,
    seats: PathBuf,
    owner: Owner,
    status: Value,
    transfer: Value,
    room: Value,
    lead: Seat,
    peer: Seat,
    relay: Seat,
    reader: Seat,
    grant: String,
    binding: Value,
    settings: Value,
    phone: Phone,
    outbox: PathBuf,
    /// The most turns a page.
    rows: Cell<u64>,
}

impl Drop for Kit {
    fn drop(&mut self) {
        if let Some(mut host) = self.host.take() {
            let _ = host.kill();
            let _ = host.wait();
        }
    }
}

impl Kit {
    fn start() -> Self {
        let real = std::env::var_os("M1_PROGRAM")
            .map(PathBuf::from)
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_oneiron").into());
        let machine = Machine::new();
        let made = output_of(
            Command::new(&real)
                .arg("make")
                .arg(machine.data())
                .arg(machine.keys())
                .args(["--first-person", "Ann"]),
        );
        assert!(made.status.success(), "{made:?}");
        let folder = machine.folder().to_path_buf();
        let place = || serde_json::from_str::<Value>(&door::new_world_place()).unwrap();
        let owner = Owner {
            door: door::door_in(&machine.keys()),
            place: place(),
        };
        let seats = folder.join("seats");
        let host = Some(launch(&real, &machine, &seats));
        for pack in ["notes", "talk", "artifacts"] {
            let installed = output_of(
                Command::new(&real)
                    .args(["install", pack])
                    .env(door::DOOR_VAR, &owner.door),
            );
            assert!(installed.status.success(), "{installed:?}");
        }
        let status = door::ask(&owner.door, "status", &json!({})).unwrap()["result"].take();
        let [lead, peer, relay, reader] =
            ["lead", "peer", "relay", "reader"].map(|label| enrol(&owner, &status, &folder, label));
        let transfer = place();
        for (seat, at) in [
            (&lead, &owner.place),
            (&lead, &transfer),
            (&peer, &owner.place),
            (&peer, &transfer),
        ] {
            owner.call(
                "grant.give_role",
                json!({"holder":{"kind":"Person", "id":seat.id},
                "role":"member", "reach":{"At":at}}),
            );
        }
        let room = owner.call("scope.make_room", Value::Null);
        for seat in [&lead, &relay] {
            owner.call(
                "scope.add_to_room",
                json!({"room":room, "who":seat.id, "history":"Full",
                "role":null}),
            );
        }
        // The relay's one power ends by itself; the reader's reach nothing but what proves a request.
        let ends =
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap() + Duration::from_secs(3600);
        let kind = json!({"Delegate":{"ends":ends.as_millis() as u64}});
        let powers = ["talk.relay.read", "talk.relay.say", "talk.relay.press"];
        let grant = give(&owner, &relay, &owner.place, &powers, kind);
        let bind = json!({"grant":grant, "room":room, "lead":lead.id, "route":ROUTE});
        let binding = owner.call("talk.relay.bind", bind)["binding"].take();
        let notes = ["notes.brief.view", "memory.read"];
        give(&owner, &reader, &owner.place, &notes, json!("Ordinary"));
        let files = ["memory.read", "artifacts.versions", "artifacts.read"];
        give(&owner, &reader, &transfer, &files, json!("Ordinary"));
        let mut settings = plain(&owner.call("setting.read", json!("talk.lead.defaults"))["value"]);
        assert_eq!(settings["phone"]["short_reply_chars"], 1500);
        settings["phone"]["policy_revision"] = json!(POLICY);
        settings["phone"]["panel_px"] = json!(PANEL_PX);
        let outbox = folder.join("outbox");
        std::fs::create_dir(&outbox).unwrap();
        for file in ["lose", "raise", "calls"] {
            std::fs::write(folder.join(file), "").unwrap();
        }
        write_program(&folder, &real);
        Self {
            phone: Phone::listen(folder.join("relay.sock")),
            machine,
            real,
            host,
            seats,
            owner,
            status,
            transfer,
            room,
            lead,
            peer,
            relay,
            reader,
            grant,
            binding,
            settings,
            outbox,
            rows: Cell::new(20),
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.machine.folder().join(name)
    }

    fn stop(&mut self) {
        let stopped = output_of(
            Command::new(&self.real)
                .arg("stop")
                .env(door::DOOR_VAR, &self.owner.door),
        );
        assert!(stopped.status.success(), "{stopped:?}");
        assert!(self.host.take().unwrap().wait().unwrap().success());
    }

    fn open(&mut self) {
        self.host = Some(launch(&self.real, &self.machine, &self.seats));
    }

    /// One call under a seat's own key through the seats door, and its whole answer.
    fn call_as(&self, seat: &Seat, place: &Value, verb: &str, args: Value) -> Value {
        let params = json!({"verb":verb, "place":place, "args":args});
        let key = OwnKey::open(&seat.folder).unwrap();
        door::call_as(&self.seats, &key, &params.to_string())
            .unwrap()
            .0
    }

    fn by(&self, seat: &Seat, place: &Value, verb: &str, args: Value) -> Value {
        let mut reply = self.call_as(seat, place, verb, args);
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].take()
    }

    /// A Complete turn of the lead's in the room, addressed to the Owner.
    fn post(&self, words: &str, answers: &Value, level: Value) -> String {
        let room = json!({"room":self.room, "after":null, "rows":1});
        let head = self.owner.call("talk.read.room", room)["head"].take();
        let placing = json!({"room":self.room, "thread":null, "head":head, "answers":answers,
            "addressed":[{"Person":self.status["first_person"]}], "once_for":null, "continues":null,
            "regenerates":null, "started_session":null});
        let args = json!({"placing":placing, "parts":[{"text":words, "quote":null}],
            "end":"Complete", "level":level});
        let turn = self.by(&self.lead, &self.owner.place, "talk.turn.post", args);
        text(&turn["turn"]).to_owned()
    }

    fn turn(&self, words: &str) -> String {
        self.post(words, &Value::Null, Value::Null)
    }

    fn card(&self, what: &str) -> String {
        let args = json!({"room":self.room, "owner":self.status["first_person"], "what":what,
            "options":[{"id":"blue", "then":"Fix the blue pump"}, {"id":"red", "then":"Fix the red one"}],
            "rec":{"option":"blue", "why":"It leaks <most>"}});
        let turn = self.by(&self.lead, &self.owner.place, "talk.turn.choice", args);
        text(&turn["turn"]).to_owned()
    }

    /// What the vault keeps of one turn the relay carried in: its words, and the source they came by.
    fn carried(&self, turn: &Value) -> (String, Value) {
        let args = json!({"room":self.room, "turn":turn});
        let seen = self.owner.call("talk.read.turn", args)["turn"].take();
        assert_eq!(seen["relay"]["binding"], self.binding);
        assert_eq!(seen["row"]["author"], self.relay.id, "never as the Owner");
        let messages = seen["messages"].as_array().unwrap();
        let words = messages.iter().map(|each| text(&each["text"])).collect();
        (words, seen["relay"].clone())
    }

    /// A request body that matches its turn, with what its op adds.
    fn body(&self, op: &str, turn: &str, words: &str, more: Value) -> Value {
        let body = json!({"op":op, "turn":turn, "binding":self.binding, "target":ROUTE,
            "digest":sha256(words.as_bytes())});
        with(&body, more)
    }

    fn note(&self, writer: &Seat, body: &Value) -> Request {
        let place = &self.owner.place;
        let args = json!({"kind":"observation", "title":"send request", "tags":[], "about":[],
            "text":body.to_string(), "overrides":{}, "source":"Generated", "written_from":[],
            "origin":null});
        let note = self.by(writer, place, "notes.create", args)["note"].take();
        let mut view = self.by(writer, place, "notes.brief.view", json!({"note":note}));
        (note, view["note"]["pin"].take())
    }

    fn request(&self, op: &str, turn: &str, words: &str, more: Value) -> Request {
        self.note(&self.lead, &self.body(op, turn, words, more))
    }

    fn upload(&self, writer: &Seat, name: &str, media: &str, bytes: &[u8]) -> Value {
        let args = json!({"file":null, "name":name, "media_type":media, "bytes":bytes,
            "fork_from":null, "made_from":null});
        let made = self.by(writer, &self.transfer, "artifacts.upload", args);
        json!({"artifact":made["file"], "version":made["version"], "hash":made["hash"],
            "bytes":bytes.len()})
    }

    /// A manifest as preflight stores it, signed by the seat that uploads it: its pin.
    fn manifest(&self, writer: &Seat, request: &Request, body: &Value, files: &Value) -> Value {
        let manifest = json!({"binding":body["binding"], "room":self.room, "lead":self.lead.id,
            "turn":body["turn"], "request":request.0, "digest":body["digest"], "files":files});
        let bytes = manifest.to_string();
        self.upload(
            writer,
            "outbox-delivery.json",
            "application/json",
            bytes.as_bytes(),
        )
    }

    /// One document by its name and bytes, as preflight's manifest lists it.
    fn document(&self, name: &str, bytes: &[u8]) -> Value {
        entry(
            &self.upload(&self.lead, name, "text/plain", bytes),
            "document",
            "",
            Value::Null,
        )
    }

    /// A reply with documents, asked for by one request: the turn, the request and the manifest.
    fn with_documents(&self, op: &str, words: &str, files: Value) -> (String, Request, Value) {
        let turn = self.turn(words);
        let body = self.body(op, &turn, words, json!({}));
        let request = self.note(&self.lead, &body);
        let delivery = self.manifest(&self.lead, &request, &body, &files);
        (turn, request, delivery)
    }

    /// One run of the piece: its whole answer.
    fn run(&self, op: &str, source: &Value, revision: &Value, input: Value) -> Value {
        let scope = json!({"vault":self.status["vault"], "place":self.owner.place, "room":self.room,
            "lead":self.lead.id});
        let phase = if ["send", "press", "say"].contains(&op) {
            "request"
        } else {
            op
        };
        let frame = with(
            &scope,
            json!({"phase":phase, "source":source, "revision":revision, "settings":self.settings,
                "input":input}),
        );
        let profile = json!({"source":scope, "binding":self.binding, "route":ROUTE,
            "reader":self.reader.folder, "transfer_place":self.transfer,
            "relay_host":self.phone.socket, "journal":self.file("journal"),
            "outbox_root":self.outbox, "rows":self.rows.get()});
        let file = tempfile::NamedTempFile::new_in(self.machine.folder()).unwrap();
        serde_json::to_writer(&file, &profile).unwrap();
        std::fs::set_permissions(file.path(), std::fs::Permissions::from_mode(0o400)).unwrap();
        // The last two are no launch variables of this piece, and `oneiron` is on its PATH: it must
        // use none of them.
        let decoys = format!("{}:/usr/bin:/bin", self.file("decoys").display());
        let mut child = Command::new("/usr/bin/python3")
            .current_dir(TREE)
            .args(["-I", "tools/house/kit/reply.py", op])
            .env_clear()
            .env("ONEIRON_PROGRAM", self.file("program.sh"))
            .env("ONEIRON_DOOR", &self.seats)
            .env("ONEIRON_AS", &self.relay.folder)
            .env("ONEIRON_KIT_PROFILE", file.path())
            .env("ONEIRON_BIN", self.file("decoys/oneiron"))
            .env("ONEIRON_CONTROL_FD", "9")
            .env("PATH", decoys)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        serde_json::to_writer(child.stdin.take().unwrap(), &frame).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success() && output.stderr.is_empty(),
            "{output:?}"
        );
        let words = String::from_utf8(output.stdout).unwrap();
        assert!(
            words.ends_with('\n') && words.lines().count() == 1,
            "{words}"
        );
        let reply: Value = serde_json::from_str(&words).unwrap();
        let fields: Vec<_> = reply.as_object().unwrap().keys().collect();
        assert_eq!(fields, ["reason", "refs", "state"]);
        reply
    }

    fn send(&self, request: &Request, delivery: Value) -> Value {
        self.run("send", &request.0, &request.1, json!({"delivery":delivery}))
    }

    fn clock(&self, op: &str, opening: Option<&str>, now: u64) -> Value {
        let input = json!({"opening":opening, "now":now});
        self.run(op, &self.binding, &Value::Null, input)
    }

    /// The clock's tick with no turn open.
    fn tick(&self) -> Value {
        self.clock("tick", None, 0)
    }

    fn press(&self, event: &str, card: &Value, option: &str, comment: Option<&str>) -> Value {
        let input = json!({"reply_to":card, "option":option, "comment":comment});
        self.run("press", &json!(event), &json!(SAID_AT), input)
    }

    fn say(&self, event: &str, words: &str, reply_to: Option<&str>) -> Value {
        let input = json!({"text":words, "reply_to":reply_to});
        self.run("say", &json!(event), &json!(SAID_AT + 1), input)
    }
}

fn launch(program: &Path, machine: &Machine, seats: &Path) -> Child {
    let owner = door::door_in(&machine.keys());
    let mut host = Command::new(program)
        .arg("run")
        .arg(machine.data())
        .arg(machine.keys())
        .arg("--seats")
        .arg(seats)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while UnixStream::connect(seats).is_err() || UnixStream::connect(&owner).is_err() {
        assert!(host.try_wait().unwrap().is_none());
        assert!(start.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(20));
    }
    host
}

fn enrol(owner: &Owner, status: &Value, folder: &Path, label: &str) -> Seat {
    let invite = owner.call(
        "people.invite",
        json!({"kind":"Agent", "label":label, "lasts":86_400_000, "by_link":false,
            "asks_account":false}),
    );
    let id = invite["person"].clone();
    owner.call("people.accept", json!({"invitation":invite["invitation"]}));
    owner.call(
        "machine.name_agent",
        json!({"agent":id, "machine":status["machine"], "moved_from":null}),
    );
    let folder = folder.join(label);
    let args = OwnKey::make(&folder).unwrap().enrol_args(
        serde_json::from_value(status["vault"].clone()).unwrap(),
        serde_json::from_value(id.clone()).unwrap(),
    );
    owner.call("people.enrol_key", json!(args));
    Seat { id, folder }
}

/// A grant of exactly these powers at one place: its id.
fn give(owner: &Owner, seat: &Seat, place: &Value, powers: &[&str], kind: Value) -> String {
    let args = json!({"holder":{"kind":"Person", "id":seat.id}, "role":null, "powers":powers,
        "reach":{"At":place}, "kind":kind, "line_maxima":{}, "widens":null});
    let done = owner.act(place, "grant.give", args);
    let changed = done["receipt"]["changed"].as_array().unwrap();
    let grant = changed
        .iter()
        .find(|row| row["table"] == "grant.grant")
        .unwrap();
    let key: Vec<u8> = serde_json::from_value(grant["key"].clone()).unwrap();
    key.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The linked program behind a script that logs the names in its environment and its arguments. A
/// call that matches the pattern in `lose` lands and its answer is lost; while `raise` holds a
/// word, every stored row reads as restricted. Beside it, a decoy that must never run.
fn write_program(folder: &Path, real: &Path) {
    let at = |name: &str| folder.join(name).display().to_string();
    let (real, calls, lose, raise) = (real.display(), at("calls"), at("lose"), at("raise"));
    let script = [
        "#!/bin/sh".to_string(),
        format!("printf '%s| %s\\n' \"$(env | cut -d= -f1 | tr '\\n' ' ')\" \"$*\" >> '{calls}'"),
        format!("read -r lose < '{lose}'"),
        "case \"$*\" in".to_string(),
        format!("  $lose) '{real}' \"$@\" > /dev/null 2>&1; exit 1 ;;"),
        format!("  *' call memory.read_row '*) if [ -s '{raise}' ]; then"),
        format!("    '{real}' \"$@\" | sed 's/\"level\":1/\"level\":3/'; exit; fi ;;"),
        "esac".to_string(),
        format!("exec '{real}' \"$@\""),
    ];
    std::fs::create_dir(folder.join("decoys")).unwrap();
    let decoy = format!("#!/bin/sh\necho used > '{}'\n", at("decoys/used"));
    for (name, words) in [
        ("program.sh", script.join("\n") + "\n"),
        ("decoys/oneiron", decoy),
    ] {
        std::fs::write(folder.join(name), words).unwrap();
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(folder.join(name), mode).unwrap();
    }
}

/// A setting's value as plain JSON: maps as objects, and each number, text or switch as itself.
fn plain(value: &Value) -> Value {
    match value.as_object() {
        Some(tagged) if tagged.len() == 1 => {
            let (kind, inner) = tagged.iter().next().unwrap();
            match (kind.as_str(), inner.as_object()) {
                ("Map", Some(fields)) => fields
                    .iter()
                    .map(|(key, field)| (key.clone(), plain(field)))
                    .collect(),
                _ => inner.clone(),
            }
        }
        _ => value.clone(),
    }
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

/// An object with other fields put over its own.
fn with(base: &Value, more: Value) -> Value {
    let mut fields = base.as_object().unwrap().clone();
    fields.extend(more.as_object().unwrap().clone());
    Value::Object(fields)
}

fn entry(pin: &Value, kind: &str, caption: &str, panel: Value) -> Value {
    let more = json!({"kind":kind, "caption":caption, "panel":panel, "policy_revision":POLICY});
    with(pin, more)
}

fn sha256(bytes: &[u8]) -> String {
    let mut child = Command::new("sha256sum")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(bytes).unwrap();
    let output = child.wait_with_output().unwrap();
    String::from_utf8(output.stdout).unwrap()[..64].to_owned()
}

fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let four = |three: &[u8]| {
        let bits = three
            .iter()
            .fold(0, |bits, byte| bits << 8 | u32::from(*byte));
        let bits = bits << (8 * (3 - three.len()));
        let sign = |at: usize| char::from(SIGNS[(bits >> (18 - 6 * at)) as usize & 63]);
        (0..4)
            .map(|at| if at <= three.len() { sign(at) } else { '=' })
            .collect::<String>()
    };
    bytes.chunks(3).map(four).collect()
}

/// One field of each line, in order; a lookup shows as such.
fn each<'a>(lines: &'a [Value], field: &str) -> Vec<&'a str> {
    let word = |line: &'a Value| match line.get("lookup") {
        Some(_) => "lookup",
        None => line[field].as_str().unwrap_or("-"),
    };
    lines.iter().map(word).collect()
}

/// The answer to a refusal before anything went out.
fn refused(reason: &str) -> Value {
    json!({"state":"refused", "reason":reason, "refs":[]})
}

fn state(answer: &Value) -> (&str, &str) {
    (text(&answer["state"]), text(&answer["reason"]))
}

/// The ids of the messages one reply left on the phone.
fn sent(answer: &Value) -> &Value {
    &answer["refs"][0]["sent"]
}

#[test]
fn kit_piece() {
    let mut kit = Kit::start();
    let card = replies_and_a_card(&kit);
    one_reply_with_its_files(&kit);
    forged_pins_send_nothing(&kit);
    named_messages(&kit);
    a_press_then_later_words(&mut kit, &card);
    words_wait_while_the_lead_is_on_a_turn(&kit);
    a_lost_outcome_is_never_sent_again(&mut kit);
    a_walk_over_every_fault(&mut kit);
    a_pause_and_a_revocation_stop_the_next_part(&kit);
    the_seats_stay_apart(&kit);
    no_part_went_twice(&kit);
}

/// A plain reply in the phone's own form and a card with its real choices, each once: the card and
/// the message that shows it.
fn replies_and_a_card(kit: &Kit) -> (String, Value) {
    let reply =
        kit.turn("# Done\nThe **gate** is `shut` & <b>locked</b>.\n- /pin all\n- two_words_here");
    let card = kit.card("Which pump first?");
    let seen = kit.run("read", &kit.binding, &Value::Null, json!({}));
    let new = |turn: &str| json!({"item":turn, "state":"new"});
    assert_eq!(seen["refs"], json!([new(&reply), new(&card)]));
    assert!(kit.phone.seen().is_empty());

    let answer = kit.tick();
    assert_eq!(state(&answer), ("done", "ok"));
    let lines = kit.phone.seen();
    assert_eq!(each(&lines, "part"), ["text", "card"]);
    assert_eq!(lines[0]["route"], ROUTE);
    assert_eq!(lines[0]["format"], "html");
    // Markdown becomes the phone's; whatever else looks like markup or a command stays words.
    assert_eq!(
        lines[0]["text"],
        "<b>Done</b>\nThe <b>gate</b> is <code>shut</code> &amp; &lt;b&gt;locked&lt;/b&gt;.\n\
         \u{2022} /pin all\n\u{2022} two_words_here"
    );
    assert_eq!(lines[1]["what"], "Which pump first?");
    assert_eq!(
        lines[1]["options"][1],
        json!({"id":"red", "then":"Fix the red one"})
    );
    assert_eq!(
        lines[1]["rec"],
        json!({"option":"blue", "why":"It leaks <most>"})
    );
    for words in [
        "Which pump first?",
        "Fix the red one",
        "It leaks &lt;most&gt;",
    ] {
        assert!(text(&lines[1]["text"]).contains(words), "{}", lines[1]);
    }
    let shown = answer["refs"][1]["sent"][0].clone();
    assert_eq!(answer["refs"][1]["item"], card.as_str());

    // Both still ask, so the read shows them again; they are not sent again.
    assert_eq!(kit.tick()["refs"], json!([]));
    assert!(kit.phone.seen().is_empty());
    (card, shown)
}

/// The answer, a tall photo's panels top-down, a document, then the turn's own last line: one reply.
/// Its files, and nothing else, leave the outbox.
fn one_reply_with_its_files(kit: &Kit) {
    let cut = output_of(Command::new("python3").current_dir(TREE).args([
        "-I",
        "-c",
        TALL_PHOTO,
        &PANEL_PX.to_string(),
    ]));
    let (photo, panels): (Vec<u8>, Vec<(u64, u64, Vec<u8>)>) =
        serde_json::from_slice(&cut.stdout).unwrap();
    assert_eq!(panels.len(), 3);
    let mut files = Vec::new();
    for (at, (top, height, png)) in panels.iter().enumerate() {
        let name = format!("beds.panel-{}.png", at + 1);
        let pin = kit.upload(&kit.lead, &name, "image/png", png);
        let caption = if at == 0 { "Beds & rows" } else { "" };
        let panel = json!({"index":at + 1, "count":panels.len(), "top":top, "height":height});
        files.push(entry(&pin, "photo", caption, panel));
    }
    files.push(kit.document("plan.txt", b"the plan"));
    for (name, bytes) in [
        ("beds.png", photo.as_slice()),
        ("beds.png.caption", b"Beds & rows"),
        ("plan.txt", b"the plan"),
        ("later.txt", b"not sent"),
    ] {
        std::fs::write(kit.outbox.join(name), bytes).unwrap();
    }

    let words = "The **beds** are done.\nThat is all for today.";
    let turn = kit.turn(words);
    let body = kit.body(
        "answer",
        &turn,
        words,
        json!({"closing":"That is all for today."}),
    );
    let request = kit.note(&kit.lead, &body);
    let delivery = kit.manifest(&kit.lead, &request, &body, &json!(files));
    let answer = kit.send(&request, delivery.clone());
    assert_eq!(state(&answer), ("done", "ok"));
    let lines = kit.phone.seen();
    assert_eq!(
        each(&lines, "part"),
        ["text", "photo", "photo", "photo", "document", "text"]
    );
    for (at, line) in lines.iter().enumerate() {
        assert_eq!(line["key"], format!("{turn}#{at}"));
        assert_eq!((&line["at"], &line["of"]), (&json!(at), &json!(6)));
    }
    assert_eq!(lines[0]["text"], "The <b>beds</b> are done.");
    assert_eq!(lines[5]["text"], "That is all for today.");
    for (line, (_, _, png)) in lines[1..].iter().zip(&panels) {
        assert_eq!(line["data"], base64(png));
    }
    assert_eq!(lines[1]["caption"], "Beds & rows");
    assert_eq!(
        (&lines[4]["name"], &lines[4]["data"]),
        (&json!("plan.txt"), &json!(base64(b"the plan")))
    );
    assert_eq!(
        answer["refs"].as_array().unwrap().len(),
        1,
        "one turn, one reply"
    );
    assert_eq!(sent(&answer).as_array().unwrap().len(), 6);
    assert_eq!(
        answer["refs"][0]["moved"],
        json!([".sent/beds.png", ".sent/plan.txt"])
    );
    assert_eq!(names_in(&kit.outbox), [".sent", "later.txt"]);
    let away = ["beds.png", "beds.png.caption", "plan.txt"];
    assert_eq!(names_in(&kit.outbox.join(".sent")), away);

    // The same request again, another request for the same turn and the ordinary round send nothing.
    let again = kit.send(&request, delivery);
    assert_eq!(
        (state(&again), &again["refs"]),
        (("done", "ok"), &answer["refs"])
    );
    let paste = kit.request("paste", &turn, words, json!({}));
    assert_eq!(kit.send(&paste, Value::Null), refused("already-answered"));
    assert_eq!(kit.tick()["refs"], json!([]));
    assert!(kit.phone.seen().is_empty());
}

fn names_in(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).unwrap();
    let mut names: Vec<_> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// A signed manifest is believed only where every pin in it, and the request it serves, prove true.
/// Each forgery is refused before the first part of the reply, and leaves the turn unanswered.
fn forged_pins_send_nothing(kit: &Kit) {
    let words = "Two files.";
    let turn = kit.turn(words);
    let body = kit.body("answer", &turn, words, json!({}));
    let request = kit.note(&kit.lead, &body);
    let (one, two) = (kit.document("a.txt", b"one"), kit.document("b.txt", b"two"));
    let theirs = kit.upload(&kit.peer, "a.txt", "text/plain", b"one");
    let panel =
        |index: u64| json!({"index":index, "count":2, "top":100 * (index - 1), "height":100});
    let photo = |index| with(&one, json!({"kind":"photo", "panel":panel(index)}));
    let good = kit.manifest(&kit.lead, &request, &body, &json!([one, two]));
    let listing = |files: Value| kit.manifest(&kit.lead, &request, &body, &files);
    let saying =
        |more: Value| kit.manifest(&kit.lead, &request, &with(&body, more), &json!([one, two]));
    let other = (request.1.clone(), request.1.clone());
    let forgeries = [
        (
            "pin-forged",
            listing(json!([one, with(&two, json!({"hash":one["hash"]}))])),
        ),
        (
            "pin-forged",
            listing(json!([one, with(&two, json!({"bytes":4}))])),
        ),
        (
            "pin-forged",
            listing(json!([one, with(&two, json!({"version":2}))])),
        ),
        (
            "pin-forged",
            listing(json!([one, with(&two, json!({"artifact":turn}))])),
        ),
        ("pin-forged", listing(json!([with(&one, theirs), two]))),
        (
            "pin-forged",
            kit.manifest(&kit.peer, &request, &body, &json!([one, two])),
        ),
        ("pin-forged", with(&good, json!({"hash":one["hash"]}))),
        ("manifest-unmatched", saying(json!({"turn":request.0}))),
        ("manifest-unmatched", saying(json!({"binding":turn}))),
        (
            "manifest-unmatched",
            saying(json!({"digest":sha256(b"other")})),
        ),
        (
            "manifest-unmatched",
            kit.manifest(&kit.lead, &other, &body, &json!([one, two])),
        ),
        (
            "policy-moved",
            listing(json!([one, with(&two, json!({"policy_revision":2}))])),
        ),
        ("panels-unordered", listing(json!([photo(2), photo(1)]))),
        ("panels-unordered", listing(json!([photo(1), two]))),
    ];
    for (reason, delivery) in forgeries {
        assert_eq!(kit.send(&request, delivery), refused(reason));
    }
    // A stored file over the relay's band stays in, whatever its pin says.
    std::fs::write(kit.file("raise"), "yes").unwrap();
    assert_eq!(kit.send(&request, good.clone()), refused("band-over"));
    std::fs::write(kit.file("raise"), "").unwrap();

    // The request itself: another seat's note, a pin that is not the note's, and each field that
    // must match the turn, this binding and this route.
    let asks = |writer: &Seat, more: Value| kit.note(writer, &with(&body, more));
    for (reason, asked) in [
        ("request-unproved", asks(&kit.peer, json!({}))),
        ("request-moved", (request.0.clone(), request.0.clone())),
        (
            "request-unmatched",
            asks(&kit.lead, json!({"digest":sha256(b"other")})),
        ),
        (
            "request-unmatched",
            asks(&kit.lead, json!({"binding":turn})),
        ),
        (
            "request-unmatched",
            asks(&kit.lead, json!({"target":"phone-2"})),
        ),
        (
            "turn-not-eligible",
            asks(&kit.lead, json!({"turn":request.0})),
        ),
        ("request-invalid", asks(&kit.lead, json!({"op":"run"}))),
        (
            "closing-unmatched",
            asks(&kit.lead, json!({"closing":"Not its last line."})),
        ),
    ] {
        assert_eq!(kit.send(&asked, Value::Null), refused(reason));
    }
    // An explicit photo takes photos alone.
    let photos = with(&body, json!({"op":"photo"}));
    let asked = kit.note(&kit.lead, &photos);
    let delivery = kit.manifest(&kit.lead, &asked, &photos, &json!([one]));
    assert_eq!(kit.send(&asked, delivery), refused("not-a-photo"));
    assert!(kit.phone.seen().is_empty());

    // The turn is still the lead's to answer, and the true manifest does it.
    assert_eq!(state(&kit.send(&request, good)), ("done", "ok"));
    assert_eq!(
        each(&kit.phone.seen(), "part"),
        ["text", "document", "document"]
    );
}

/// An exact paste kept by name, edited and pinned by its original id, and only while the name still
/// means the turn the request names. A digest is one message a day.
fn named_messages(kit: &Kit) {
    let name = || json!({"name":"command"});
    let words = "  rm -r ./x && echo '<b>**hi**</b>'\n\t/pin `y` ";
    let first = kit.turn(words);
    let pasted = kit.send(&kit.request("paste", &first, words, name()), Value::Null);
    let id = sent(&pasted)[0].clone();
    let lines = kit.phone.seen();
    assert_eq!(
        (&lines[0]["format"], &lines[0]["text"]),
        (&json!("plain"), &json!(words))
    );

    // Longer than one message, a paste still joins to the exact words.
    let long = "one line \u{1F331} <b>\n".repeat(600);
    let turn = kit.turn(&long);
    kit.send(&kit.request("paste", &turn, &long, json!({})), Value::Null);
    let lines = kit.phone.seen();
    assert!(lines.len() > 1);
    assert_eq!(each(&lines, "text").concat(), long);
    for line in &lines {
        assert!(text(&line["text"]).encode_utf16().count() <= 4096);
    }

    let words = "echo two";
    let second = kit.turn(words);
    let edited = kit.send(&kit.request("edit", &second, words, name()), Value::Null);
    assert_eq!(sent(&edited), &json!([id]));
    let stale = kit.request(
        "pin",
        &first,
        "  rm -r ./x && echo '<b>**hi**</b>'\n\t/pin `y` ",
        name(),
    );
    assert_eq!(kit.send(&stale, Value::Null), refused("name-unmatched"));
    kit.send(&kit.request("pin", &second, words, name()), Value::Null);
    let list =
        json!({"op":"list", "turn":null, "binding":kit.binding, "target":ROUTE, "digest":null});
    let list = kit.note(&kit.lead, &list);
    let listed = json!([{"name":"command", "sent":id, "turn":second, "pinned":true}]);
    assert_eq!(kit.send(&list, Value::Null)["refs"], listed);
    kit.send(&kit.request("unpin", &second, words, name()), Value::Null);
    let lines = kit.phone.seen();
    assert_eq!(each(&lines, "part"), ["edit", "pin", "unpin"]);
    assert_eq!(lines[0]["text"], words);
    assert!(
        lines
            .iter()
            .all(|line| line["sent"] == id && line["route"] == ROUTE)
    );
    let turn = kit.turn("Water is on.");
    let unknown = kit.request("edit", &turn, "Water is on.", json!({"name":"nothing"}));
    assert_eq!(kit.send(&unknown, Value::Null), refused("name-unknown"));
    let named = kit.request("text", &turn, "Water is on.", json!({"name":"water"}));
    assert_eq!(state(&kit.send(&named, Value::Null)), ("done", "ok"));
    kit.phone.seen();

    // At most a line for each exception the lead chose; the day's second digest edits the first.
    let day = |chosen: &[&str]| json!({"day":"2026-12-22", "exceptions":chosen});
    let words = "The gate sticks.\nThe pump leaks.";
    let turn = kit.turn(words);
    let log = kit.request("digest", &turn, words, day(&[&first]));
    assert_eq!(kit.send(&log, Value::Null), refused("not-a-digest"));
    let digest = kit.request("digest", &turn, words, day(&[&first, &second]));
    let daily = kit.send(&digest, Value::Null);
    let revised = kit.turn("The gate sticks.");
    let revised = kit.request("digest", &revised, "The gate sticks.", day(&[&first]));
    assert_eq!(sent(&kit.send(&revised, Value::Null)), sent(&daily));
    assert_eq!(each(&kit.phone.seen(), "part"), ["text", "edit"]);
}

/// One press settles the card. Its comment and his later words are kept as his words, dated by the
/// phone and tied to the card, and settle nothing. A press that could not be filed always shows.
fn a_press_then_later_words(kit: &mut Kit, card: &(String, Value)) {
    let (card, shown) = card;
    let recovery = |kit: &Kit| assert_eq!(each(&kit.phone.seen(), "notice"), ["recovery"]);
    let none = kit.press("c-0", shown, "green", None);
    assert_eq!(state(&none), ("refused", "relay.bad_option"));
    recovery(kit);

    // The vault files the press and its answer is lost, twice: the same press again is no second one.
    std::fs::write(kit.file("lose"), "* call talk.relay.press *\n").unwrap();
    let comment = "but keep the valve **shut**";
    let lost = kit.press("c-1", shown, "red", Some(comment));
    assert_eq!(state(&lost), ("waiting", "door-unanswered"));
    recovery(kit);
    std::fs::write(kit.file("lose"), "").unwrap();
    // The vault gone altogether: the press waits here, and he hears of it all the same.
    kit.stop();
    let silent = kit.press("c-2", shown, "blue", None);
    assert_eq!(state(&silent), ("waiting", "door-unanswered"));
    recovery(kit);
    kit.open();
    let filed = kit.tick();
    let (red, late) = (&filed["refs"][0], &filed["refs"][1]);
    assert_eq!(
        (&red["item"], &red["state"]),
        (&json!("c-1"), &json!("done"))
    );
    assert_eq!(
        (&late["item"], &late["state"]),
        (&json!("c-2"), &json!("refused"))
    );
    assert_eq!(each(&kit.phone.seen(), "notice"), ["closed"]);

    let later = kit.say("w-1", " and /stop\nthe red one ", Some(text(shown)));
    let tied = |kit: &Kit| {
        let (words, press) = kit.carried(&red["turns"][0]);
        assert!(words.contains("red: Fix the red one"), "{words}");
        assert_eq!(
            (&press["kind"], &press["ask"]),
            (&json!("Press"), &json!(card))
        );
        assert_eq!(press["option"], "red");
        for (turn, said, id, at) in [
            (
                &red["turns"][1],
                comment,
                format!("c-1+comment>{card}"),
                SAID_AT,
            ),
            (
                &later["refs"][0]["turns"][0],
                " and /stop\nthe red one ",
                format!("w-1>{card}"),
                SAID_AT + 1,
            ),
        ] {
            let (words, source) = kit.carried(turn);
            assert_eq!(words, format!("{CARRIED}{said}"));
            assert_eq!(source["kind"], "Words", "no second settlement");
            assert_eq!(source["source"], json!({"route":ROUTE, "id":id, "at":at}));
        }
    };
    tied(kit);
    kit.stop();
    kit.open();
    tied(kit);

    // The same event again is the same event; with other words it is refused.
    let turns = later["refs"][0]["turns"].clone();
    let again = kit.say("w-1", " and /stop\nthe red one ", Some(text(shown)));
    assert_eq!(again["refs"][0]["turns"], turns);
    assert_eq!(kit.say("w-1", "other", None), refused("event-conflict"));
    assert!(kit.phone.seen().is_empty());
}

/// While the lead is on a turn his words wait in the order they came, he hears so once, a press is
/// filed at once and a send the lead asks for still goes. The turn's end lets the reply out first,
/// then the words in.
fn words_wait_while_the_lead_is_on_a_turn(kit: &Kit) {
    let card = kit.card("Lock the shed?");
    let shown = sent(&kit.tick())[0].clone();
    let asked = kit.say("w-2", "Is the shed locked?", None);
    let asked = asked["refs"][0]["turns"][0].clone();
    kit.phone.seen();
    kit.clock("before", Some(text(&asked)), 1_000);
    for (event, words) in [("w-3", "and the gate?"), ("w-4", "and the pump?")] {
        let queued = kit.say(event, words, None);
        assert_eq!(state(&queued), ("waiting", "queued"));
        assert_eq!(
            queued["refs"],
            json!([{"item":event, "state":"open", "turns":[]}])
        );
    }
    let pressed = kit.press("c-3", &shown, "blue", None);
    assert_eq!(state(&pressed), ("done", "ok"));
    let (_, press) = kit.carried(&pressed["refs"][0]["turns"][0]);
    assert_eq!(press["ask"], card.as_str());

    // His answered words make this one a reply; it waits for the turn's end too.
    let args = json!({"room":kit.room, "turn":asked});
    let seen = kit.owner.call("talk.read.turn", args);
    let message = &seen["turn"]["messages"][0]["message"];
    kit.post("Yes, since *noon*.", message, Value::Null);
    for now in [120_999, 121_000, 200_000] {
        kit.clock("tick", Some(text(&asked)), now);
    }
    let urgent = kit.turn("Mind the wet floor.");
    let urgent = kit.request("answer", &urgent, "Mind the wet floor.", json!({}));
    kit.send(&urgent, Value::Null);
    let lines = kit.phone.seen();
    assert_eq!(each(&lines, "notice"), ["wait", "working", "-"]);
    assert_eq!(lines[2]["text"], "Mind the wet floor.");

    // The end of another turn lets nothing go.
    let other = kit.clock("after", Some(card.as_str()), 205_000);
    assert_eq!(state(&other), ("waiting", "another-turn"));
    assert!(kit.phone.seen().is_empty());
    let ended = kit.clock("after", Some(text(&asked)), 210_000);
    assert_eq!(state(&ended), ("done", "ok"));
    assert_eq!(each(&kit.phone.seen(), "text"), ["Yes, since <i>noon</i>."]);
    let refs = ended["refs"].as_array().unwrap();
    assert_eq!(refs.len(), 3);
    for (filed, words) in refs[1..].iter().zip(["and the gate?", "and the pump?"]) {
        assert_eq!(
            kit.carried(&filed["turns"][0]).0,
            format!("{CARRIED}{words}")
        );
    }
    assert_eq!(kit.tick()["refs"], json!([]));
    assert!(kit.phone.seen().is_empty());
}

/// A part the phone may have is never sent again, over a restart of everything. Only the relay
/// host's own answer moves it on, and a file nobody can vouch for stays where it is.
fn a_lost_outcome_is_never_sent_again(kit: &mut Kit) {
    for name in ["c.txt", "d.txt"] {
        std::fs::write(kit.outbox.join(name), name).unwrap();
    }
    let files = [
        kit.document("c.txt", b"c.txt"),
        kit.document("d.txt", b"d.txt"),
    ];
    let batch = |kit: &Kit, op, words| kit.with_documents(op, words, json!(files));
    let (turn, request, delivery) = batch(kit, "answer", "Both files.");
    kit.phone.next(&[None, Some(Fault::Lose)]);
    let lost = kit.send(&request, delivery.clone());
    assert_eq!(state(&lost), ("unknown", "outcome-lost"));
    assert_eq!(sent(&lost).as_array().unwrap().len(), 1);
    assert_eq!(each(&kit.phone.seen(), "part"), ["text", "document"]);
    kit.stop();
    kit.open();
    // The host cannot say. The reply stays unresolved, and the part never tried is not tried either.
    kit.phone.lookup(json!({"unknown":true}));
    let open = kit.tick();
    assert_eq!(state(&open), ("unknown", "unresolved"));
    let lines = kit.phone.seen();
    assert_eq!(each(&lines, "part"), ["lookup"]);
    assert_eq!(lines[0]["lookup"], format!("{turn}#1"));
    assert_eq!(
        state(&kit.send(&request, delivery)),
        ("unknown", "unresolved")
    );
    assert_eq!(state(&kit.tick()), ("done", "ok"));
    let left = [".sent", "c.txt", "d.txt", "later.txt"];
    assert_eq!(names_in(&kit.outbox), left);
    // The outbox still holds the file, so the next batch sweeps it up again: it is not sent, and the
    // words go out alone.
    let (_, request, delivery) = batch(kit, "answer", "The files again.");
    assert_eq!(kit.send(&request, delivery), refused("file-unresolved"));
    assert!(kit.phone.seen().is_empty());
    kit.tick();
    assert_eq!(each(&kit.phone.seen(), "text"), ["The files again."]);

    // The host has it: the rest goes. The host never took it: it goes once, then the rest.
    for (answer, rest) in [
        (json!({"sent":"m-900"}), vec!["lookup", "document"]),
        (
            json!({"unsent":true}),
            vec!["lookup", "document", "document"],
        ),
    ] {
        let (turn, request, delivery) = batch(kit, "document", "Asked for by name.");
        kit.phone.next(&[None, Some(Fault::Lose)]);
        assert_eq!(
            state(&kit.send(&request, delivery)),
            ("unknown", "outcome-lost")
        );
        kit.phone.seen();
        kit.phone.lookup(answer);
        let done = kit.tick();
        assert_eq!(
            (state(&done), &done["refs"][0]["item"]),
            (("done", "ok"), &json!(turn))
        );
        assert_eq!(sent(&done).as_array().unwrap().len(), 3);
        assert_eq!(each(&kit.phone.seen(), "part"), rest);
    }
    assert_eq!(names_in(&kit.outbox), [".sent", "later.txt"]);

    // A host that is away or busy took nothing: the reply waits, and goes once. One it will not take
    // ends, and he hears of it.
    kit.turn("Once is enough.");
    let away = kit.file("away.sock");
    std::fs::rename(&kit.phone.socket, &away).unwrap();
    assert_eq!(state(&kit.tick()), ("waiting", "relay-away"));
    std::fs::rename(&away, &kit.phone.socket).unwrap();
    kit.phone.next(&[Some(Fault::Busy)]);
    assert_eq!(state(&kit.tick()), ("waiting", "relay-busy"));
    kit.phone.seen();
    assert_eq!(state(&kit.tick()), ("done", "ok"));
    assert_eq!(each(&kit.phone.seen(), "text"), ["Once is enough."]);
    kit.turn("Not for this phone.");
    kit.phone.next(&[Some(Fault::Refuse)]);
    assert_eq!(state(&kit.tick()), ("refused", "relay-refused"));
    assert_eq!(each(&kit.phone.seen(), "notice"), ["-", "unshown"]);
}

/// A pause between two pages, or between two parts, holds the very next one; his words go on being
/// kept. When it ends the rest goes, nothing twice. A grant taken back ends it all.
fn a_pause_and_a_revocation_stop_the_next_part(kit: &Kit) {
    let (told, note) = std::sync::mpsc::channel();
    let pause = |kit: &Kit| {
        let (owner, told) = (kit.owner.clone(), told.clone());
        kit.phone
            .during_next(move || told.send(owner.pause()).unwrap());
    };
    let resume = |kit: &Kit| {
        kit.owner
            .call("notes.archive", json!({"note":note.recv().unwrap()}));
    };
    kit.rows.set(1);
    kit.turn("Page one.");
    kit.turn("Page two.");
    pause(kit);
    let stopped = kit.tick();
    assert_eq!(state(&stopped), ("waiting", "paused"));
    let lines = kit.phone.seen();
    assert_eq!(each(&lines, "part"), ["text", "notice"]);
    assert_eq!(
        (&lines[0]["text"], &lines[1]["notice"]),
        (&json!("Page one."), &json!("stopped"))
    );
    assert_eq!(state(&kit.tick()), ("waiting", "paused"));
    let kept = kit.say("w-5", "said in the pause", None);
    assert_eq!(state(&kept), ("done", "ok"));
    assert!(kit.phone.seen().is_empty(), "one notice for one pause");
    resume(kit);
    assert_eq!(state(&kit.tick()), ("done", "ok"));
    assert_eq!(each(&kit.phone.seen(), "text"), ["Page two."]);

    let files = json!([
        kit.document("e.txt", b"five"),
        kit.document("f.txt", b"six")
    ]);
    let (_, request, delivery) = kit.with_documents("answer", "Two more.", files.clone());
    pause(kit);
    assert_eq!(state(&kit.send(&request, delivery)), ("waiting", "paused"));
    assert_eq!(each(&kit.phone.seen(), "part"), ["text", "notice"]);
    resume(kit);
    let rest = kit.tick();
    assert_eq!(
        (state(&rest), sent(&rest).as_array().unwrap().len()),
        (("done", "ok"), 3)
    );
    assert_eq!(each(&kit.phone.seen(), "name"), ["e.txt", "f.txt"]);

    // The lead's request moved on while the first part was out: the second never goes.
    let (_, request, delivery) = kit.with_documents("answer", "Two others.", files);
    let edit = json!({"entity":request.0, "replace":"This request is withdrawn.", "at":request.1, "source":"Generated",
        "written_from":[]});
    let (seats, folder) = (kit.seats.clone(), kit.lead.folder.clone());
    let params =
        json!({"verb":"memory.edit_document", "place":kit.owner.place, "args":edit}).to_string();
    kit.phone.during_next(move || {
        let key = OwnKey::open(&folder).unwrap();
        let edited = door::call_as(&seats, &key, &params).unwrap().0;
        assert_eq!(edited["result"]["answer"], "done", "{edited}");
    });
    let moved = kit.send(&request, delivery);
    assert_eq!(state(&moved), ("refused", "request-moved"));
    assert_eq!(each(&kit.phone.seen(), "part"), ["text"]);

    // Over the band the relay may show, a turn does not reach it at all.
    kit.post("Only in the app.", &Value::Null, json!(3));
    assert_eq!(kit.tick()["refs"], json!([]));

    let taken = json!({"grant":kit.grant});
    kit.owner.call("grant.take_back", taken);
    assert_eq!(state(&kit.tick()), ("refused", "revoked"));
    let kept = kit.say("w-6", "after the end", None);
    assert_eq!(
        (state(&kept), &kept["refs"][0]["state"]),
        (("refused", "revoked"), &json!("open"))
    );
    assert!(kit.phone.seen().is_empty());
}

/// The same walk every time, over turns that end in every way a run can: a part taken, lost, busy or
/// refused, a lookup that says sent, unsent or neither, the lead on a turn, the vault stopped and
/// started. Whatever came of each step, every turn reaches the phone's end.
fn a_walk_over_every_fault(kit: &mut Kit) {
    let mut seed: u64 = 20_261_222;
    let mut roll = |sides: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % sides
    };
    let mut turns = vec![kit.turn("Walk.")];
    for step in 0..40 {
        if roll(3) > 0 {
            turns.push(kit.turn(&format!("Walk, step {step}.")));
        }
        if roll(12) == 0 {
            kit.stop();
            kit.open();
        }
        let faults = [roll(6), roll(6), roll(6)].map(|fault| match fault {
            0 | 1 => Some(Fault::Lose),
            2 => Some(Fault::Busy),
            3 => Some(Fault::Refuse),
            _ => None,
        });
        kit.phone.next(&faults);
        kit.phone.lookup(match roll(3) {
            0 => json!({"unsent":true}),
            1 => json!({"sent":format!("walk-{step}")}),
            _ => json!({"unknown":true}),
        });
        let on = (roll(4) == 0).then(|| turns[0].clone());
        kit.clock("tick", on.as_deref(), 0);
    }
    kit.phone.next(&[]);
    kit.phone.lookup(json!({"unsent":true}));
    kit.tick();
    kit.tick();
    assert_eq!(state(&kit.tick()), ("done", "ok"));
    let wire = kit.phone.wire.lock().unwrap();
    for turn in &turns {
        assert!(wire.fates.contains_key(&format!("{turn}#0")), "{turn}");
    }
    drop(wire);
    kit.phone.seen();
}

/// The one law, over every scenario above: once the phone's end may have a part, the part is given to
/// it again only when that end has said it never took it, and it is asked after each loss once.
fn no_part_went_twice(kit: &Kit) {
    let wire = kit.phone.wire.lock().unwrap();
    let mut seen = BTreeSet::new();
    for (key, fates) in &wire.fates {
        let (mut may_go, mut may_ask) = (true, false);
        for fate in fates {
            seen.insert(*fate);
            let asks = ["unsent", "settled"].contains(fate);
            assert!(if asks { may_ask } else { may_go }, "{key}: {fates:?}");
            may_go = ["busy", "unsent"].contains(fate);
            may_ask = *fate == "lost";
        }
    }
    let every = ["busy", "lost", "refused", "settled", "taken", "unsent"];
    assert_eq!(seen.into_iter().collect::<Vec<_>>(), every);
}

/// Every call of every run: the program by its path with nothing but its door, and each seat on its
/// own few verbs.
fn the_seats_stay_apart(kit: &Kit) {
    assert!(!kit.file("decoys/used").exists());
    let calls = std::fs::read_to_string(kit.file("calls")).unwrap();
    let mut verbs = [BTreeSet::new(), BTreeSet::new()];
    for call in calls.lines() {
        let (env, args) = call.split_once("| ").unwrap();
        // The shell's own names aside, the program is given its door and no key folder or profile.
        let given: Vec<_> = env
            .split(' ')
            .filter(|name| name.contains("ONEIRON"))
            .collect();
        assert_eq!(given, ["ONEIRON_DOOR"], "{call}");
        assert!(!env.contains("PATH"), "{call}");
        let words: Vec<_> = args.split(' ').collect();
        match words.as_slice() {
            ["status"] => {}
            ["--as", folder, "call", verb, ..] => {
                let seat = [&kit.relay, &kit.reader]
                    .iter()
                    .position(|seat| seat.folder == Path::new(folder))
                    .unwrap();
                verbs[seat].insert(*verb);
            }
            _ => panic!("{call}"),
        }
    }
    let [relay, reader] = verbs.map(|verbs| verbs.into_iter().collect::<Vec<_>>());
    assert_eq!(
        relay,
        ["talk.relay.press", "talk.relay.read", "talk.relay.say"]
    );
    let proofs = [
        "artifacts.read",
        "artifacts.versions",
        "memory.read_row",
        "notes.brief.view",
    ];
    assert_eq!(reader, proofs);
}
