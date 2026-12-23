//! One piece of the house's kit (a Python program of `tools/house/kit`) on a vault served by the program: [`Kit`]
//! runs it as its launcher does, one JSON frame in and one `{state, refs, reason}` out, and answers its asks for a
//! release. What the piece calls goes through a wrapper of the program that logs each call and can lose or change an
//! answer. [`Phone`] stands in for the process that holds the Owner's phone.
//!
//! ```text
//! let kit = Kit::new("meters", &["notes", "talk"]);
//! let lead = kit.member_seat("lead");
//! kit.run(&lead, "read", &Value::Null, &frame).is("done");
//! kit.answered(&lead, "read", &Value::Null, &frame, &["stop"]).is("refused");
//! ```

use crate::program::{
    Home, Seat, counters, fed, note, now_ms, output, program, read, said, script, text, with, world,
};
use host_node::door;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Seek, Write};
use std::os::fd::OwnedFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

/// The tree, where the pieces stand.
pub const TREE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// The answer to an ask that kills the piece there, as a crash would.
pub const KILL: &str = "<kill>";

/// The verbs that write what a piece delivers.
const WRITES: [&str; 3] = [
    " call notes.create ",
    " call talk.turn.post ",
    " call memory.edit_document ",
];

/// A vault and one piece of the kit beside it.
pub struct Kit {
    pub home: Home,
    piece: &'static str,
    wrapper: PathBuf,
    files: Cell<usize>,
}

impl std::ops::Deref for Kit {
    type Target = Home;
    fn deref(&self) -> &Home {
        &self.home
    }
}

/// What one run of a piece left.
#[derive(Clone, Debug)]
pub struct Reply {
    pub state: String,
    pub reason: String,
    pub refs: Value,
    /// How often it asked for a release.
    pub gos: usize,
    /// Its calls of the program (`call <arguments>`) and its asks (`go`), in the order they came.
    pub calls: Vec<String>,
}

impl Reply {
    #[track_caller]
    pub fn is(self, state: &str) -> Reply {
        assert_eq!(self.state, state, "{} {}", self.reason, self.refs);
        self
    }

    #[track_caller]
    pub fn because(self, state: &str, reason: &str) -> Reply {
        assert_eq!(
            (&*self.state, &*self.reason),
            (state, reason),
            "{}",
            self.refs
        );
        self
    }

    /// The writes the run made, each asked for just before it and named by a key of its own.
    #[track_caller]
    pub fn writes(&self) -> Vec<&str> {
        let mut writes = vec![];
        for (at, call) in self.calls.iter().enumerate() {
            if WRITES.iter().any(|verb| call.contains(verb)) {
                assert!(at > 0 && self.calls[at - 1] == "go", "{:?}", self.calls);
                assert!(call.contains(" --call "), "{call}");
                writes.push(call.as_str());
            }
        }
        writes
    }

    /// Refused before anything was written.
    #[track_caller]
    pub fn refused(self) -> Reply {
        assert!(self.writes().is_empty(), "{:?}", self.calls);
        self.is("refused")
    }

    /// The calls of one verb.
    pub fn of(&self, verb: &str) -> Vec<&str> {
        let verb = format!(" call {verb} ");
        let calls = self.calls.iter().map(String::as_str);
        calls.filter(|call| call.contains(&verb)).collect()
    }
}

impl Kit {
    pub fn new(piece: &'static str, packs: &[&str]) -> Kit {
        Kit::over(Home::with(packs), piece, &program())
    }

    /// The same over a stand-in for the program, which answers what a test's own vault cannot hold.
    pub fn over(home: Home, piece: &'static str, program: &Path) -> Kit {
        let at = |name: &str| home.file(name).display().to_string();
        let (real, log, when, filter) = (program, at("calls"), at("when"), at("filter"));
        let instead = at("instead");
        let wrapper = script(
            home.machine.folder(),
            "program.sh",
            &format!(
                "#!/bin/sh\nprintf 'call %s\\n' \"$*\" >> '{log}'\n\
                 case \"$(env)\" in *ONEIRON_AS=*|*ONEIRON_KIT_PROFILE=*) echo leaked >> '{log}';; esac\n\
                 read -r when < '{when}'\nread -r instead < '{instead}'\ncase \"$*\" in\n\
                 $instead) exec /bin/sh '{filter}';;\n\
                 $when) '{real}' \"$@\" 2> /dev/null | /bin/sh '{filter}'; exit;;\nesac\nexec '{real}' \"$@\"\n",
                real = real.display()
            ),
        );
        let kit = Kit {
            home,
            piece,
            wrapper,
            files: Cell::new(0),
        };
        kit.plainly();
        kit
    }

    /// The answers of the calls that match the shell pattern go through this shell line; the call itself lands.
    pub fn when(&self, calls: &str, filter: &str) {
        std::fs::write(self.file("filter"), filter).unwrap();
        std::fs::write(self.file("when"), format!("{calls}\n")).unwrap();
    }

    /// Calls that match the pattern are not made: this shell line, given what the call was given, answers them.
    pub fn instead(&self, calls: &str, answer: &str) {
        self.when("", answer);
        std::fs::write(self.file("instead"), format!("{calls}\n")).unwrap();
    }

    /// Calls that match the pattern land and their answer is lost.
    pub fn lose(&self, calls: &str) {
        self.when(calls, "cat > /dev/null; exit 1");
    }

    /// Every answer comes as the program gave it again.
    pub fn plainly(&self) {
        for calls in ["when", "instead"] {
            std::fs::write(self.file(calls), "\n").unwrap();
        }
    }

    /// A seat that is a member of the home's world.
    pub fn member_seat(&self, label: &str) -> Seat {
        let seat = self.seat(label);
        self.member(&seat);
        seat
    }

    /// A world of its own and a room in it, these seats members of both: `{place, room}`.
    pub fn scope(&self, members: &[&Seat]) -> Value {
        let place = world();
        let room = self.owner_at(&place, "scope.make_room", Value::Null);
        for seat in members {
            self.member_at(seat, &place);
            self.owner_at(
                &place,
                "scope.add_to_room",
                json!({"room": room, "who": seat.id, "history": "Full", "role": null}),
            );
        }
        json!({"place": place, "room": room})
    }

    /// The frame of a request of the lead's in a scope: what it asks stands in this note.
    pub fn request(
        &self,
        lead: &Seat,
        scope: &Value,
        note: &Value,
        settings: &Value,
        input: &Value,
    ) -> Value {
        let frame = self.frame(
            lead,
            &scope["room"],
            "request",
            note,
            settings.clone(),
            input.clone(),
        );
        with(&frame, json!({"place": scope["place"]}))
    }

    /// The notes and the turns at a scope, as the Owner reads them.
    pub fn standing(&self, scope: &Value) -> (Vec<Value>, Vec<Value>) {
        let owner = |verb, args| self.owner_at(&scope["place"], verb, args);
        let notes = owner("notes.list", json!({"kind": "observation"}));
        let page = json!({"room": scope["room"], "after": null, "rows": null});
        let turns = owner("talk.read.room", page);
        (list(&notes).into(), list(&turns["turns"]).into())
    }

    /// A call of a seat's at a place that is done: its output.
    #[track_caller]
    pub fn by_at(&self, seat: &Seat, place: &Value, verb: &str, args: Value) -> Value {
        output(self.call_as(seat, place, verb, args))
    }

    /// A note the seat writes at a place: `{note, pin}`.
    pub fn written(
        &self,
        seat: &Seat,
        place: &Value,
        kind: &str,
        title: &str,
        words: &str,
        tags: &[&str],
    ) -> Value {
        let written = note(kind, title, words, tags);
        let written = with(&written, json!({"source": "Generated"}));
        self.by_at(seat, place, "notes.create", written)
    }

    /// An observation the seat writes at a place, its text this JSON, its title its tag: `{note, pin}`.
    pub fn filed(&self, seat: &Seat, place: &Value, tag: &str, body: &Value) -> Value {
        self.written(seat, place, "observation", tag, &body.to_string(), &[tag])
    }

    /// A call of the Owner's in the home's world that another thread makes: what happens while a piece waits.
    pub fn owner_call(&self, verb: &str, args: Value) -> impl Fn() + Send + 'static {
        let door = self.door.clone();
        let params = json!({"verb": verb, "args": args, "place": self.place});
        move || {
            let call = with(&params, json!({"call": door::fresh_name()}));
            let answer = door::ask(&door, "call", &call).unwrap();
            assert_eq!(answer["result"]["answer"], "done", "{answer}");
        }
    }

    /// The relay's one Grant of these powers for an hour, bound to a route, a room and its lead: both ids.
    pub fn relay(
        &self,
        relay: &Seat,
        lead: &Seat,
        room: &Value,
        route: &str,
        powers: &str,
    ) -> (String, Value) {
        let kind = json!({"Delegate": {"ends": now_ms() + 3_600_000}});
        let powers: Vec<_> = powers.split_whitespace().collect();
        let grant = self.give_at(&self.place, relay.holder(), &powers, kind);
        let bind = json!({"grant": grant, "room": room, "lead": lead.id, "route": route});
        let binding = self.owner("talk.relay.bind", bind)["binding"].take();
        (grant, binding)
    }

    /// An ordinary Grant of the seat's at a place, its powers in one text with spaces between: its id.
    pub fn grant(&self, place: &Value, seat: &Seat, powers: &str) -> String {
        let powers: Vec<_> = powers.split_whitespace().collect();
        self.give_at(place, seat.holder(), &powers, json!("Ordinary"))
    }

    /// Every Grant of the seat's taken back.
    pub fn revoke(&self, seat: &Seat) {
        let grants = self.owner("grant.show", Value::Null);
        for pair in list(&grants["grants"])
            .iter()
            .filter(|pair| pair[0]["holder"]["id"] == seat.id)
        {
            self.take_back(text(&pair[0]["id"]));
        }
    }

    /// The turns of a room as the Owner reads them.
    pub fn said_in(&self, room: &Value) -> Vec<Value> {
        list(&self.turns(room, 64)["turns"]).into()
    }

    /// These kinds of note are in force beside the pack's own.
    pub fn kinds(&self, kinds: &[&str]) {
        for kind in kinds {
            self.owner("notes.kind.register", json!({"kind": kind, "name": kind, "extraction": "allowed", "level": "vault", "retention": "durable", "archive_after_days": null}));
        }
    }

    /// A note only its writer may read: `{note, pin}`.
    pub fn private_note(
        &self,
        seat: &Seat,
        kind: &str,
        title: &str,
        words: &str,
        tags: &[&str],
    ) -> Value {
        let overrides = json!({"extraction": "disabled", "level": "writer_only", "retention": null, "archive_after_days": null});
        let own = json!({"overrides": overrides, "source": "Imported"});
        let written = with(&note(kind, title, words, tags), own);
        self.by(seat, "notes.create", written)
    }

    /// A task of the seat's that anybody may take: its id.
    pub fn task(&self, seat: &Seat, line: &str) -> Value {
        self.task_at(seat, &self.place, line)
    }

    pub fn task_at(&self, seat: &Seat, place: &Value, line: &str) -> Value {
        let brief = json!({"objective": line, "intent": "", "limits": [], "read_first": [], "done_means": ["done", ""], "ask_when": []});
        let args = json!({"line": line, "role": "Task", "brief": brief, "parent": null, "waits_on": [], "due": null, "type_ref": null, "assignee": null, "open_to_take": true, "watch": false, "origin": null, "written_from": []});
        self.by_at(seat, place, "tasks.create", args)["task"].take()
    }

    /// The document of a note replaced by the seat: `{pin, ..}`.
    pub fn replace(&self, seat: &Seat, note: &Value, words: &str) -> Value {
        self.by(seat, "memory.edit_document", json!({"entity": note, "at": null, "replace": words, "source": "Imported", "written_from": []}))
    }

    /// The frame of a run for the lead in a room of the home's world, about one filed note.
    pub fn frame(
        &self,
        lead: &Seat,
        room: &Value,
        phase: &str,
        note: &Value,
        settings: Value,
        input: Value,
    ) -> Value {
        json!({"vault": self.status["vault"], "place": self.place, "room": room, "lead": lead.id, "phase": phase,
            "source": note["note"], "revision": note["pin"], "settings": settings, "input": input})
    }

    /// A JSON file nobody may write, as a profile stands on a host.
    pub fn read_only(&self, value: &Value) -> PathBuf {
        self.files.set(self.files.get() + 1);
        let path = self.file(&format!("read-only-{}.json", self.files.get()));
        std::fs::write(&path, value.to_string()).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o400)).unwrap();
        path
    }

    /// The piece as its launcher starts it for a seat, its control on descriptor 2; `Null` for no profile.
    pub fn command(&self, seat: &Seat, op: &str, profile: &Value) -> Command {
        let mut command = Command::new("/usr/bin/python3");
        command
            .current_dir(TREE)
            .args(["-I", &format!("tools/house/kit/{}.py", self.piece), op])
            .env_clear()
            .env("ONEIRON_PROGRAM", &self.wrapper)
            .env("ONEIRON_DOOR", &self.seats)
            .env("ONEIRON_AS", &seat.folder)
            .env("ONEIRON_CONTROL_FD", "2")
            .envs(counters());
        if !profile.is_null() {
            command.env("ONEIRON_KIT_PROFILE", self.read_only(profile));
        }
        command
    }

    /// One run, every release given.
    #[track_caller]
    pub fn run(&self, seat: &Seat, op: &str, profile: &Value, frame: &Value) -> Reply {
        self.answered(seat, op, profile, frame, &[])
    }

    /// One run, its asks answered with these lines in turn, then with the frame's revision.
    #[track_caller]
    pub fn answered(
        &self,
        seat: &Seat,
        op: &str,
        profile: &Value,
        frame: &Value,
        answers: &[&str],
    ) -> Reply {
        let release = frame["revision"].to_string();
        let command = self.command(seat, op, profile);
        self.heard(command, frame, |ask| match answers.get(ask) {
            Some(&KILL) => KILL.into(),
            answer => format!("{}\n", answer.unwrap_or(&release.as_str())),
        })
    }

    /// The calls and the asks of the last run.
    fn logged(&self) -> Vec<String> {
        let log = std::fs::read_to_string(self.file("calls")).unwrap();
        log.lines().map(str::to_owned).collect()
    }

    /// One run of this command; `hear` answers its asks by their number (from 0) with exactly these bytes: none is
    /// an end of file.
    #[track_caller]
    pub fn heard(
        &self,
        mut command: Command,
        frame: &Value,
        mut hear: impl FnMut(usize) -> String,
    ) -> Reply {
        let log = self.file("calls");
        std::fs::write(&log, "").unwrap();
        let (peer, child) = UnixStream::pair().unwrap();
        let mut said = tempfile::tempfile().unwrap();
        let mut process = command
            .stdin(Stdio::piped())
            .stdout(said.try_clone().unwrap())
            .stderr(OwnedFd::from(child))
            .spawn()
            .unwrap();
        drop(command);
        let mut input = process.stdin.take().unwrap();
        let _ = input.write_all(frame.to_string().as_bytes());
        drop(input);
        let mut peer = BufReader::new(peer);
        let mut gos = 0;
        let mut line = String::new();
        while peer.read_line(&mut line).unwrap_or(0) > 0 {
            if line.trim_end() != format!("go {}", frame["source"].as_str().unwrap_or_default()) {
                peer.read_to_string(&mut line).unwrap();
                panic!("not an ask: {line}");
            }
            let mut calls = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
            calls.write_all(b"go\n").unwrap();
            line.clear();
            let answer = hear(gos);
            if answer == KILL {
                process.kill().unwrap();
                process.wait().unwrap();
                return Reply {
                    state: KILL.into(),
                    reason: String::new(),
                    refs: Value::Null,
                    gos: gos + 1,
                    calls: self.logged(),
                };
            }
            if answer.is_empty() {
                peer.get_ref().shutdown(std::net::Shutdown::Write).unwrap();
            }
            let _ = peer.get_mut().write_all(answer.as_bytes());
            gos += 1;
        }
        // As a launcher does, the control stays open until the piece has ended.
        let ended = process.wait().unwrap();
        let mut words = String::new();
        said.rewind().unwrap();
        said.read_to_string(&mut words).unwrap();
        assert!(
            words.ends_with('\n') && words.lines().count() == 1,
            "one line: {words}"
        );
        let reply: Value = serde_json::from_str(&words).unwrap();
        let fields: Vec<_> = reply.as_object().unwrap().keys().collect();
        assert_eq!(fields, ["reason", "refs", "state"]);
        let calls = self.logged();
        // It ends well whatever it answers, but where it cannot say what became of its work.
        assert!(
            ended.success() || reply["state"] == "unknown",
            "{ended}: {reply}"
        );
        // The program is given its door, and neither the seat's key folder nor the profile.
        assert!(!calls.iter().any(|call| call == "leaked"));
        Reply {
            state: text(&reply["state"]).into(),
            reason: text(&reply["reason"]).into(),
            refs: reply["refs"].clone(),
            gos,
            calls,
        }
    }
}

/// The shipped printer of a lead's kit, told where the lead's record lies and which program and door it uses.
const PRINTER: &str = r#". tools/m2/attach.sh
FA=$1 TB=$1 PA=$2 SEAT_A=$3 OWNER=$4 A_VAULT=$5 HARNESS=antigravity
attached P && kit P || { echo "$WHY" >&2; exit 1; }"#;

/// A company as its attachment leaves it: a lead and the carrier of its clock in one room, each with a key folder
/// and a record beside it, and the lead's folder `new` with the vault's server in its `.mcp.json`.
pub struct Company {
    pub kit: Kit,
    pub lead: Seat,
    pub carrier: Seat,
    pub room: Value,
    pub new: PathBuf,
    /// The linked program.
    pub program: PathBuf,
}

impl std::ops::Deref for Company {
    type Target = Kit;
    fn deref(&self) -> &Kit {
        &self.kit
    }
}

impl Company {
    pub fn new() -> Company {
        let kit = Kit::new("company", &["notes", "talk"]);
        kit.never_ask();
        let lead = kit.member_seat("lead-P");
        let carrier = kit.seat("carrier-P");
        let powers = "talk.wake.read talk.wake.take talk.read.place_asks talk.turn.job_end";
        kit.grant(
            &kit.place,
            &carrier,
            &format!("{powers} talk.turn.carry_answer"),
        );
        let room = kit.room(&[&lead, &carrier]);
        let new = kit.file("new");
        std::fs::create_dir(&new).unwrap();
        for private in [&new, &lead.folder, &carrier.folder] {
            std::fs::set_permissions(private, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let company = Company {
            kit,
            lead,
            carrier,
            room,
            new,
            program: program().canonicalize().unwrap(),
        };
        let public = json!(company.carrier.key().public());
        for (seat, last) in [
            (&company.lead, format!("new_seat={}", company.new.display())),
            (&company.carrier, format!("key={public}")),
        ] {
            let made = format!(
                "company=P\nperson={}\nplace={}\nroom={}\n{last}\n",
                text(&seat.id),
                company.place,
                text(&company.room)
            );
            company.private(&format!("{}.made", seat.folder.display()), &made);
        }
        company.servers(&json!({"oneiron": company.server()}));
        company
    }

    /// A file its owner alone may read.
    pub fn private(&self, name: &str, words: &str) -> PathBuf {
        let path = script(self.machine.folder(), name, words);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        path
    }

    /// The vault's server as the lead's own configuration names it.
    pub fn server(&self) -> Value {
        json!({"command": self.program, "args": ["--as", self.lead.folder, "mcp"], "env": {"ONEIRON_DOOR": self.seats, "ONEIRON_PLACE": self.place.to_string(),
            "ONEIRON_ROOM": self.room, "ONEIRON_HARNESS": "claude-code", "ONEIRON_MODEL": "unknown"}})
    }

    pub fn servers(&self, servers: &Value) {
        self.private(
            "new/.mcp.json",
            &json!({ "mcpServers": servers }).to_string(),
        );
    }

    /// The lead's kit for a harness in a box, as the shipped printer writes it, in the place the clock looks for it.
    pub fn boxed_kit(&self, model: &str) -> PathBuf {
        let mut printer = Command::new("/bin/bash");
        printer
            .current_dir(TREE)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.file("home"))
            .env("ONEIRON_MODEL", model);
        printer
            .args(["-c", PRINTER, "kit"])
            .arg(self.machine.folder())
            .arg(&self.program)
            .arg(&self.seats);
        printer.args([text(self.first_person()), text(&self.status["vault"])]);
        self.private("attach-P.antigravity.txt", &said(printer.output().unwrap()))
    }

    /// The lead's turns of one session: each its id, its end and its words.
    pub fn session(&self, session: &str) -> Vec<(String, String, String)> {
        let named = format!("\nsession: {session}\n");
        let mut turns = self.said_in(&self.room);
        turns.retain(|turn| turn["row"]["author"] == self.lead.id && words(turn).contains(&named));
        let seen = |turn: &Value| {
            (
                text(&turn["turn"]).into(),
                text(&turn["end"]).into(),
                words(turn),
            )
        };
        turns.iter().map(seen).collect()
    }
}

impl Default for Company {
    fn default() -> Company {
        Company::new()
    }
}

/// Listens on a socket for one JSON line a connection and gives back what `answer` says; `None` hangs up.
pub fn line_service(
    socket: &Path,
    mut answer: impl FnMut(Value) -> Option<Value> + Send + 'static,
) {
    let listener = UnixListener::bind(socket).unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            if let Some(answer) = answer(serde_json::from_str(&line).unwrap()) {
                let _ = writeln!(stream, "{answer}");
            }
        }
    });
}

/// What the phone's end does with a part when it does not simply take it.
#[derive(Clone, Copy)]
pub enum Fault {
    /// Takes the part and hangs up before it answers.
    Lose,
    Busy,
    Refuse,
}

type Hook = Box<dyn FnMut() + Send>;

#[derive(Default)]
struct Wire {
    lines: Vec<Value>,
    fates: BTreeMap<String, Vec<&'static str>>,
    sent: usize,
    next: VecDeque<Option<Fault>>,
    lookup: Value,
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
                Some(Fault::Busy) => ("busy", Some(json!({"busy": true}))),
                Some(Fault::Refuse) => ("refused", Some(json!({"refused": "too long"}))),
                // An edit or a pin is about a message the phone already has.
                None if line.get("sent").is_some() => {
                    ("taken", Some(json!({"sent": line["sent"]})))
                }
                None => {
                    self.sent += 1;
                    ("taken", Some(json!({"sent": format!("m-{}", self.sent)})))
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

/// The phone's end of a relay: it writes down every line and cannot tell a repeat from a first send.
pub struct Phone {
    pub socket: PathBuf,
    wire: Arc<Mutex<Wire>>,
}

impl Phone {
    pub fn listen(socket: PathBuf) -> Phone {
        let wire = Arc::new(Mutex::new(Wire::default()));
        let own = wire.clone();
        line_service(&socket, move |line| own.lock().unwrap().answer(line));
        Phone { socket, wire }
    }

    /// Every line since the last look, in the order it came.
    pub fn seen(&self) -> Vec<Value> {
        std::mem::take(&mut self.wire.lock().unwrap().lines)
    }

    /// What becomes of the next parts, one each; then every part is taken.
    pub fn next(&self, faults: &[Option<Fault>]) {
        self.wire.lock().unwrap().next = faults.iter().copied().collect();
    }

    /// The answer to every later lookup.
    pub fn lookup(&self, answer: Value) {
        self.wire.lock().unwrap().lookup = answer;
    }

    /// `act` happens once, while the next part is on its way and not yet answered.
    pub fn during_next(&self, act: impl FnMut() + Send + 'static) {
        self.wire.lock().unwrap().hook = Some(Box::new(act));
    }

    /// What became of each part by its key: `taken`, `lost`, `busy`, `refused`, and of a lookup `unsent` or `settled`.
    pub fn fates(&self) -> BTreeMap<String, Vec<&'static str>> {
        self.wire.lock().unwrap().fates.clone()
    }
}

/// The rows of a table of cases: `for [change, reason] in cases(json!([[{"phase": "read"}, "wrong phase"], ..]))`.
#[track_caller]
pub fn cases<const N: usize>(table: Value) -> Vec<[Value; N]> {
    let rows: Vec<Vec<Value>> = read(&table);
    rows.into_iter()
        .map(|row| row.try_into().unwrap())
        .collect()
}

/// All the words of a turn.
pub fn words(turn: &Value) -> String {
    let messages = list(&turn["messages"]).iter();
    messages.filter_map(|each| each["text"].as_str()).collect()
}

/// The items of a list.
#[track_caller]
pub fn list(value: &Value) -> &[Value] {
    value
        .as_array()
        .unwrap_or_else(|| panic!("a list: {value}"))
}

/// The value with another one at a pointer that stands in it.
#[track_caller]
pub fn put(value: &Value, pointer: &str, other: Value) -> Value {
    let mut value = value.clone();
    *value.pointer_mut(pointer).unwrap() = other;
    value
}

/// A few lines of Python run to their end: what they wrote.
pub fn python(code: &str, args: &[&str], input: &[u8]) -> Vec<u8> {
    let mut command = Command::new("/usr/bin/python3");
    command
        .current_dir(TREE)
        .args(["-I", "-c", code])
        .args(args);
    let output = fed(&mut command, input);
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{error}");
    output.stdout
}

/// The row of a stored file by its id, as the verbs of the artifacts take it.
pub fn artifact(file: &Value) -> Value {
    let hex = text(file);
    let byte = |at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap();
    json!({"table": "memory.entity", "key": (0..hex.len()).step_by(2).map(byte).collect::<Vec<_>>()})
}

/// These bytes in hex.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The SHA-256 of these bytes in hex.
pub fn sha256(bytes: &[u8]) -> String {
    String::from_utf8(fed(&mut Command::new("sha256sum"), bytes).stdout).unwrap()[..64].to_owned()
}

/// These bytes in base64.
pub fn base64(bytes: &[u8]) -> String {
    String::from_utf8(fed(Command::new("base64").arg("-w0"), bytes).stdout).unwrap()
}

/// The names in a folder, in order.
pub fn names_in(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).unwrap();
    let name = |entry: std::io::Result<std::fs::DirEntry>| entry.unwrap().file_name();
    let mut names: Vec<_> = entries
        .map(|entry| name(entry).into_string().unwrap())
        .collect();
    names.sort();
    names
}
