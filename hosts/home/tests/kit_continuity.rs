//! The continuity piece through a real door, room, hooks and host restart. Only the kits' answers
//! and the clocks are stand-ins.
use host_node::{
    door::{self, OwnKey},
    hook,
};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// The workspace root: the piece runs as `python3 -I tools/house/kit/continuity.py OP` from here.
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const WORK: &str = "Read the next 頁 of the proof";
const ANSWERS: [&str; 2] = ["Page read", "Saved STATE.md, HANDOVER.md and memory/"];
const SUMMARY: &str = "A lossy summary that never stands in for a page";
const ASK: &str = "Will the 索引 be ready by Friday?";
const TASK: &str = "Proofread the 索引";
const BOARD: &str = "Typeset the final 目次";
const INDEX: &str = "# Memory\n[暮](hub-books.md)\n";
const HUB: &str = "---\ntype: hub\nname: Books\ndescription: Shelf\n---\n[[proof]]\n";
const SPOKE: &str = "---\ntype: project\nname: Proof\ndescription: Index\n---\n校正\n";
const HANDOVER: &str = "## Done\n表\n## Open\n索引\n## Risks\nβ\n## Next\nRead the proof.\n";
const RULING: &str = "Leave the last 校正 to the editor.\n";
const OLDER_RULING: &str = "An older ruling, which a restart does not read.\n";

struct Home {
    machine: Machine,
    program: PathBuf,
    host: Child,
    seats: PathBuf,
    place: Value,
    status: Value,
    room: Value,
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = self.host.kill();
        let _ = self.host.wait();
    }
}

struct Seat {
    id: Value,
    folder: PathBuf,
}

impl Home {
    fn start() -> Self {
        let program = std::env::var_os("M1_PROGRAM")
            .map(PathBuf::from)
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_oneiron").into());
        let machine = Machine::new();
        let made = output_of(
            Command::new(&program)
                .arg("make")
                .arg(machine.data())
                .arg(machine.keys())
                .args(["--first-person", "Ann"]),
        );
        assert!(made.status.success());
        let seats = machine.folder().join("seats");
        let owner = door::door_in(&machine.keys());
        let host = Self::run(&program, &machine, &seats);
        let mut home = Home {
            machine,
            program,
            host,
            seats,
            place: serde_json::from_str(&door::new_world_place()).unwrap(),
            status: Value::Null,
            room: Value::Null,
        };
        for pack in ["notes", "talk", "tasks"] {
            let installed = output_of(
                Command::new(&home.program)
                    .args(["install", pack])
                    .env(door::DOOR_VAR, &owner),
            );
            assert!(installed.status.success(), "{installed:?}");
        }
        home.status = door::ask(&owner, "status", &json!({})).unwrap()["result"].take();
        home.room = home.owner("scope.make_room", Value::Null);
        home
    }

    fn run(program: &Path, machine: &Machine, seats: &Path) -> Child {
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

    fn restart(&mut self) {
        door::ask(&door::door_in(&self.machine.keys()), "stop", &json!({})).unwrap();
        assert!(self.host.wait().unwrap().success());
        self.host = Self::run(&self.program, &self.machine, &self.seats);
    }

    fn owner(&self, verb: &str, args: Value) -> Value {
        let socket = door::door_in(&self.machine.keys());
        let params = json!({"verb":verb, "args":args, "place":self.place,
            "call":format!("{verb} {:?}", Instant::now())});
        let call = || door::ask(&socket, "call", &params).unwrap();
        let mut reply = call();
        if reply["result"]["answer"] == "held" {
            let asks = self.owner("checkin.open_asks", Value::Null);
            let [ask] = asks.as_array().unwrap().as_slice() else {
                panic!("{asks}")
            };
            self.owner(
                "checkin.answer",
                json!({"ask":ask["ask"], "effect":ask["effect"],
                "reply":"ApproveOnce", "proof":"ConfirmByHand"}),
            );
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(start.elapsed() < Duration::from_secs(30));
                std::thread::sleep(Duration::from_millis(100));
                reply = call();
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].take()
    }

    fn enrol(&self, label: &str) -> Seat {
        let invite = self.owner(
            "people.invite",
            json!({"kind":"Agent", "label":label,
            "lasts":86_400_000, "by_link":false, "asks_account":false}),
        );
        let id = invite["person"].clone();
        self.owner("people.accept", json!({"invitation":invite["invitation"]}));
        self.owner(
            "grant.give_role",
            json!({"holder":{"kind":"Person", "id":id},
            "role":"member", "reach":{"At":self.place}}),
        );
        self.owner(
            "machine.name_agent",
            json!({"agent":id, "machine":self.status["machine"], "moved_from":null}),
        );
        let folder = self.machine.folder().join(label);
        let args = OwnKey::make(&folder).unwrap().enrol_args(
            serde_json::from_value(self.status["vault"].clone()).unwrap(),
            serde_json::from_value(id.clone()).unwrap(),
        );
        self.owner("people.enrol_key", json!(args));
        self.owner(
            "scope.add_to_room",
            json!({"room":self.room, "who":id, "history":"Full", "role":null}),
        );
        Seat { id, folder }
    }

    fn call_as(&self, seat: &Seat, verb: &str, args: Value) -> Value {
        let params = json!({"verb":verb, "place":self.place, "args":args});
        let key = OwnKey::open(&seat.folder).unwrap();
        let (mut reply, _) = door::call_as(&self.seats, &key, &params.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].take()
    }

    fn note(&self, writer: &Seat, title: &str, text: &str) -> Value {
        let args = json!({"kind":"observation", "title":title, "tags":[], "about":[],
            "text":text, "overrides":{"extraction":"disabled"},
            "source":"Generated", "written_from":[], "origin":null});
        self.call_as(writer, "notes.create", args)
    }

    /// The page's note edited in place: its head moves on from the pin a manifest holds.
    fn edit(&self, writer: &Seat, page: &Value, text: &str) {
        let args = json!({"entity":page["note"], "replace":text, "at":page["pin"],
            "source":"Generated", "written_from":[]});
        self.call_as(writer, "memory.edit_document", args);
    }

    /// ONE `python3 -I tools/house/kit/continuity.py OP` process, as the host runs it: the frame
    /// on stdin, the reply alone on stdout, and a two-way control descriptor at fd 2.
    fn piece(&self, seat: &Seat, frame: &Value, answer: &str) -> Value {
        let (peer, child) = UnixStream::pair().unwrap();
        let mut process = Command::new("python3")
            .current_dir(ROOT)
            .args([
                "-I",
                "tools/house/kit/continuity.py",
                frame["phase"].as_str().unwrap(),
            ])
            .env_clear()
            .env("ONEIRON_PROGRAM", &self.program)
            .env("ONEIRON_DOOR", &self.seats)
            .env("ONEIRON_AS", &seat.folder)
            .env("ONEIRON_CONTROL_FD", "2")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(OwnedFd::from(child)))
            .spawn()
            .unwrap();
        serde_json::to_writer(process.stdin.take().unwrap(), frame).unwrap();
        let mut control = BufReader::new(peer);
        let mut line = String::new();
        control.read_line(&mut line).unwrap();
        if !line.is_empty() {
            assert_eq!(line, format!("go {}\n", frame["source"].as_str().unwrap()));
            writeln!(control.get_mut(), "{answer}").unwrap();
        }
        drop(control);
        let output = process.wait_with_output().unwrap();
        assert!(output.status.success(), "{output:?}");
        let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
        // Only a reply the host released at the fence carries anything.
        if reply["state"] == "done" {
            assert!(!line.is_empty(), "{reply}");
        } else {
            assert_eq!(reply["refs"], json!([]), "{reply}");
        }
        reply
    }

    fn check(&self, seat: &Seat, frame: &mut Value, phase: &str, state: &str) -> Value {
        frame["phase"] = json!(phase);
        let reply = self.piece(seat, frame, &frame["revision"].to_string());
        assert_eq!(reply["state"], state, "{phase}: {reply}");
        reply
    }

    fn hook(&self, lead: &Seat, phase: &str, input: Value) -> String {
        let mut command = Command::new(&self.program);
        command
            .args(["hook", phase])
            .env_clear()
            .env(door::DOOR_VAR, &self.seats)
            .env(hook::AS_VAR, &lead.folder)
            .env(hook::PLACE_VAR, self.place.to_string())
            .env(hook::ROOM_VAR, self.room.as_str().unwrap());
        with_input(&mut command, input.to_string().as_bytes())
    }

    fn turns(&self) -> Value {
        let room = json!({"room":self.room, "after":null, "rows":null});
        self.owner("talk.read.room", room)["turns"].take()
    }

    /// The Owner's message to the lead: an open ask until the lead answers it.
    fn ask(&self, lead: &Seat) {
        let head = self.owner(
            "talk.read.room",
            json!({"room":self.room, "after":null, "rows":null}),
        )["head"]
            .take();
        self.owner(
            "talk.turn.post",
            json!({
            "placing":{"room":self.room, "head":head, "thread":null,
                "answers":null, "addressed":[{"Person":lead.id}], "once_for":null,
                "continues":null, "regenerates":null, "started_session":null},
            "parts":[{"text":ASK, "quote":null}], "end":"Complete"}),
        );
    }

    fn task(&self, lead: &Seat) {
        self.owner(
            "tasks.create",
            json!({
                "line":TASK, "role":"Task", "assignee":lead.id,
                "brief":{"objective":TASK,"intent":"publish","limits":[],
                    "read_first":[],"done_means":["proofread"],"ask_when":[]},
                "parent":null,"waits_on":[],"due":null,"type_ref":null,
                "open_to_take":false,"watch":false,"origin":null,"written_from":[]
            }),
        );
    }
}

fn with_input(command: &mut Command, input: &[u8]) -> String {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{command:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap()
}

fn digest(text: &str) -> String {
    let sum = with_input(&mut Command::new("sha256sum"), text.as_bytes());
    sum.split_whitespace().next().unwrap().to_owned()
}

/// The landed validator's own pairs for these memory pages, from its snapshot protocol.
fn shape(pages: Value, limits: &Value) -> Vec<[String; 2]> {
    let mut command = Command::new("python3");
    command
        .current_dir(ROOT)
        .args(["-I", "tools/house/kit/shape.py"]);
    let input = json!({"pages":pages, "limits":limits}).to_string();
    serde_json::from_str(&with_input(&mut command, input.as_bytes())).unwrap()
}

/// A whole STATE.md in exact UTF-8: a CRLF, combining marks, an emoji and edge spaces.
fn state(generation: u64) -> String {
    let body = "頁 e\u{301} \n".repeat(600);
    format!("# State {generation}\r\n{body}\n  fin 🌿  \n")
}

fn entry(home: &Home, lead: &Seat, name: &str, role: &str, text: &str) -> Value {
    let page = home.note(lead, name, text);
    json!({"name":name, "note":page["note"], "pin":page["pin"], "digest":digest(text),
        "role":role})
}

fn pages(home: &Home, lead: &Seat) -> Vec<Value> {
    [
        ("STATE.md", "state", state(1)),
        ("HANDOVER.md", "handover", HANDOVER.into()),
        ("memory/MEMORY.md", "index", INDEX.into()),
        ("RULINGS/2026-06-09.md", "ruling", RULING.into()),
        ("RULINGS/2026-05-10.md", "ruling", OLDER_RULING.into()),
        ("memory/hub-books.md", "hub", HUB.into()),
        ("memory/proof.md", "spoke", SPOKE.into()),
    ]
    .iter()
    .map(|(name, role, text)| entry(home, lead, name, role, text))
    .collect()
}

/// The manifest, written last: the frame's source and revision name it and its pin.
fn publish(home: &Home, lead: &Seat, frame: &mut Value, generation: u64, pages: &[Value]) {
    let manifest = json!({"root":"library", "generation":generation, "entries":pages});
    let source = home.note(lead, "library", &manifest.to_string());
    frame["source"] = source["note"].clone();
    frame["revision"] = source["pin"].clone();
}

fn frame(home: &Home, lead: &Seat) -> Value {
    json!({"vault":home.status["vault"], "place":home.place, "room":home.room, "lead":lead.id,
        "phase":"before", "source":null, "revision":null,
        "settings":{
            "memory":{"index_bytes":512, "page_bytes":512, "link_bytes":100, "board_bytes":512},
            "save":{"save_at_prompt_tokens":1000, "save_on_owner_turn_at":800,
                "save_at_turns_without_store":10, "claude_pct":62.5, "quiet_minutes":2,
                "input_cache_tokens":500, "spacing_minutes":3, "enabled":true}},
        "input":{"kit":"neon", "session":"first", "turn":"one", "work":WORK,
            "context_tokens":800, "turns":10, "owner_turn":true, "started_ms":1000,
            "now_ms":2000, "summary":SUMMARY,
            "board":[{"status":"running", "line":TASK, "who":lead.id, "next":"read page two"}],
            "answers":ANSWERS, "clean_end":true,
            "state_ms":1200, "mark_ms":1300, "end_ms":1400, "confirmed_ms":1500,
            "guard":false, "lease_until_ms":0, "live":false, "pending":false,
            "last_compact_ms":0, "input_cache_tokens":500}})
}

fn strings(reply: &Value) -> Vec<&str> {
    let refs = reply["refs"].as_array().unwrap();
    refs.iter().filter_map(Value::as_str).collect()
}

fn numbers(reply: &Value) -> Vec<u64> {
    let refs = reply["refs"].as_array().unwrap();
    refs.iter().filter_map(Value::as_u64).collect()
}

fn object<'a>(reply: &'a Value, key: &str) -> Option<&'a Value> {
    let refs = reply["refs"].as_array().unwrap();
    refs.iter().find_map(|r| r.as_object()?.get(key))
}

fn at(reply: &Value, line: &str) -> usize {
    let found = strings(reply).iter().position(|l| *l == line);
    found.unwrap_or_else(|| panic!("no {line:?} in {reply}"))
}

fn last(reply: &Value) -> &Value {
    reply["refs"].as_array().unwrap().last().unwrap()
}

/// A stopped control channel releases nothing: no text, nonce, fresh session or compact.
fn stopped(home: &Home, lead: &Seat, frame: &Value, state: &str) {
    let reply = home.piece(lead, frame, "stop");
    assert_eq!(reply["state"], state, "{reply}");
    assert_eq!(reply["reason"], "stopped");
}

/// A real kit turn: the hook's start and end in the room, and a new snapshot between them.
fn work_turn(home: &Home, lead: &Seat, f: &mut Value, pages: &mut [Value], generation: u64) {
    let input = f["input"].clone();
    let before = home.turns().as_array().unwrap().len();
    home.hook(
        lead,
        "start",
        json!({"session_id":input["session"], "prompt":input["work"]}),
    );
    pages[0] = entry(home, lead, "STATE.md", "state", &state(generation));
    publish(home, lead, f, generation, pages);
    let end = json!({"session_id":input["session"], "asked":input["work"],
        "said":input["answers"][0]});
    let kept = home.hook(lead, "end", end);
    assert!(kept.starts_with("kept turn "), "{kept}");
    assert!(home.turns().as_array().unwrap().len() > before);
}

fn neon_saved(home: &Home, lead: &Seat, f: &mut Value, pages: &mut [Value]) {
    // At the owner-turn threshold: the Owner's work first, SAVE NOW after it, one nonce last.
    let start = home.check(lead, f, "before", "done");
    assert_eq!(strings(&start)[0], WORK);
    assert!(at(&start, WORK) < at(&start, "SAVE NOW"));
    assert_eq!(numbers(&start), [800, 10, 800]);
    let nonce = object(&start, "nonce").unwrap().clone();
    assert!(!nonce.as_str().unwrap().is_empty());
    assert_eq!(last(&start), &json!({ "nonce": nonce }));
    // One nonce a turn: the turn's before asked again gives the same one.
    let again = home.check(lead, f, "before", "done");
    assert_eq!(object(&again, "nonce"), Some(&nonce));
    stopped(home, lead, f, "refused");
    work_turn(home, lead, f, pages, 2);
    f["input"]["mark"] = nonce;
    f["phase"] = json!("after");
    stopped(home, lead, f, "refused");
    // The nonce binds its session and its turn.
    for (key, value) in [("session", "parallel"), ("turn", "another")] {
        let mut other = f.clone();
        other["input"][key] = json!(value);
        home.check(lead, &mut other, "after", "refused");
    }
    let saved = home.check(lead, f, "after", "done");
    assert_eq!(numbers(&saved), [800, 10, 800]);
    assert_eq!(last(&saved), &json!({"fresh": true}));
    // Spent: a replay keeps the new session as it is.
    let replay = home.check(lead, f, "after", "refused");
    assert_eq!(replay["reason"], "replay");
}

fn neon_refused(home: &Home, lead: &Seat, f: &mut Value, pages: &mut [Value]) {
    // Below the prompt threshold, its own selection off an owner turn: an ordinary turn.
    f["input"]["turn"] = json!("two");
    f["input"]["owner_turn"] = json!(false);
    f["input"]["context_tokens"] = json!(999);
    f["input"].as_object_mut().unwrap().remove("mark");
    // A frame with no board has no board fault.
    let mut bare = f.clone();
    bare["input"].as_object_mut().unwrap().remove("board");
    let calm = home.check(lead, &mut bare, "before", "done");
    assert!(
        !strings(&calm).iter().any(|l| l.contains("board")),
        "{calm}"
    );
    assert!(!strings(&calm).contains(&"SAVE NOW"));
    assert_eq!(object(&calm, "nonce"), None);
    assert_eq!(numbers(&calm), [999, 10, 1000]);
    assert_eq!(object(&home.check(lead, f, "after", "done"), "fresh"), None);
    // Without the store, the turns decide.
    f["input"]["turn"] = json!("three");
    f["input"]["context_tokens"] = Value::Null;
    // The board fits exactly as compact UTF-8, not as characters or ASCII escapes.
    let budget = f["settings"]["memory"]["board_bytes"].clone();
    let board = f["input"]["board"].to_string();
    assert!(board.chars().count() < board.len());
    f["settings"]["memory"]["board_bytes"] = json!(board.len());
    let start = home.check(lead, f, "before", "done");
    assert!(!strings(&start).iter().any(|line| line.contains("board")));
    assert!(at(&start, WORK) < at(&start, "SAVE NOW"));
    assert_eq!(numbers(&start), [10, 1000, 10]);
    f["input"]["mark"] = object(&start, "nonce").unwrap().clone();
    // No newer snapshot since the turn began.
    let record = lead.folder.join("continuity.sqlite3");
    let issued = std::fs::read(&record).unwrap();
    assert_eq!(
        home.check(lead, f, "after", "refused")["reason"],
        "stale state"
    );
    pages[0] = entry(home, lead, "STATE.md", "state", &state(3));
    publish(home, lead, f, 3, pages);
    let mut over = f.clone();
    over["settings"]["memory"]["board_bytes"] = json!(board.len() - 1);
    let refused = home.check(lead, &mut over, "after", "refused");
    assert!(refused["reason"].as_str().unwrap().contains("board_bytes"));
    // An interrupted or partial save keeps the old session, and the nonce for the real end.
    for (key, value, why) in [
        ("answers", json!([ANSWERS[0]]), "missing second answer"),
        ("clean_end", json!(false), "failed end"),
        (
            "state_ms",
            json!(999),
            "failed end: timestamps out of order",
        ),
        ("mark", json!("not issued"), "wrong nonce"),
    ] {
        let mut broken = f.clone();
        broken["input"][key] = value;
        assert_eq!(
            home.check(lead, &mut broken, "after", "refused")["reason"],
            why
        );
    }
    // Refusals change neither the outstanding nonce nor the last visible status.
    assert_eq!(std::fs::read(&record).unwrap(), issued);
    let saved = home.check(lead, f, "after", "done");
    assert_eq!(numbers(&saved), [10, 1000, 10]);
    assert_eq!(last(&saved), &json!({"fresh": true}));
    let accepted = std::fs::read(&record).unwrap();
    home.check(lead, f, "after", "refused");
    assert_eq!(std::fs::read(&record).unwrap(), accepted);
    let start = home.check(lead, &mut over, "before", "done");
    assert_eq!(strings(&start)[0], WORK);
    assert!(
        strings(&start)
            .iter()
            .any(|line| line.contains("board_bytes"))
    );
    f["settings"]["memory"]["board_bytes"] = budget;
}

fn faults(home: &Home, lead: &Seat, f: &Value, pages: &[Value]) {
    // The hub's spoke is missing, the handover has two headings and a board row has no next.
    let mut broken = f.clone();
    broken["input"]["turn"] = json!("four");
    broken["input"]["owner_turn"] = json!(true);
    broken["input"]["context_tokens"] = json!(800);
    broken["input"]["board"][0]["next"] = json!("");
    let mut thin: Vec<Value> = pages
        .iter()
        .filter(|p| p["name"] != "memory/proof.md")
        .cloned()
        .collect();
    thin[1] = entry(
        home,
        lead,
        "HANDOVER.md",
        "handover",
        "## Done\n表\n## Next\nRead.\n",
    );
    publish(home, lead, &mut broken, 4, &thin);
    let start = home.check(lead, &mut broken, "before", "done");
    // The Owner's message is never held: the faults come with it, one line each.
    assert_eq!(strings(&start)[0], WORK);
    let memory = json!({"MEMORY.md":INDEX, "hub-books.md":HUB});
    let found = shape(memory, &f["settings"]["memory"]);
    assert_eq!(found, [["hub-books.md", "link"]]);
    let lines = strings(&start);
    for [name, kind] in &found {
        assert!(lines.iter().any(|l| l.contains(name) && l.contains(kind)));
    }
    assert!(lines.contains(&"HANDOVER.md: needs four headings"));
    assert!(lines.iter().any(|l| l.starts_with("board row 1: ")));
    // The unsafe snapshot holds the reset.
    broken["input"]["mark"] = object(&start, "nonce").unwrap().clone();
    let held = home.check(lead, &mut broken, "after", "refused");
    assert!(
        held["reason"]
            .as_str()
            .unwrap()
            .starts_with("unsafe snapshot: ")
    );
    // A snapshot that fails its own checks is a fault beside the work, and holds the reset too.
    let mut corrupt = pages.to_vec();
    corrupt[0]["digest"] = pages[1]["digest"].clone();
    publish(home, lead, &mut broken, 4, &corrupt);
    let start = home.check(lead, &mut broken, "before", "done");
    assert_eq!(strings(&start)[0], WORK);
    let fault = "unsafe snapshot: bad digest: STATE.md";
    assert!(strings(&start).contains(&fault), "{start}");
    assert_eq!(object(&start, "nonce"), Some(&broken["input"]["mark"]));
    let held = home.check(lead, &mut broken, "after", "refused");
    assert_eq!(held["reason"], "bad digest: STATE.md");
}

fn claude(home: &Home, lead: &Seat, f: &mut Value, pages: &mut [Value]) {
    for (key, value) in [
        ("kit", "claude"),
        ("session", "third"),
        ("turn", "five"),
        ("mark", "third"),
    ] {
        f["input"][key] = json!(value);
    }
    f["input"]["owner_turn"] = json!(true);
    f["input"]["context_tokens"] = json!(750);
    let start = home.check(lead, f, "before", "done");
    assert_eq!(strings(&start)[0], WORK);
    assert_eq!(numbers(&start), [750, 10, 800]);
    // Claude is never asked for a save turn of its own.
    assert!(!strings(&start).contains(&"SAVE NOW"));
    assert_eq!(object(&start, "nonce"), None);
    work_turn(home, lead, f, pages, 5);
    // An interrupted end saves nothing, and nothing compacts on it.
    let mut cut = f.clone();
    cut["input"]["end_ms"] = json!(1250);
    let cut = home.check(lead, &mut cut, "after", "refused");
    assert_eq!(cut["reason"], "failed end: timestamps out of order");
    let mut clock = f.clone();
    clock["input"]["guard"] = json!(true);
    clock["input"]["now_ms"] = json!(181_000);
    clock["input"]["lease_until_ms"] = json!(200_000);
    for phase in ["tick", "request"] {
        let held = home.check(lead, &mut clock, phase, "waiting");
        assert_eq!(held["reason"], "this snapshot is not saved in this session");
    }
    let saved = home.check(lead, f, "after", "done");
    assert_eq!(numbers(&saved), [750, 10, 800]);
    assert_eq!(object(&saved, "fresh"), None);
    let mut other = clock.clone();
    other["input"]["session"] = json!("not saved");
    home.check(lead, &mut other, "request", "waiting");
    let mut changed = clock.clone();
    publish(home, lead, &mut changed, 6, pages);
    home.check(lead, &mut changed, "tick", "waiting");
    compact(home, lead, &clock);
}

fn compact(home: &Home, lead: &Seat, clock: &Value) {
    let turns = home.turns();
    // A request without the clock's guard is held, and goes once guard and lease hold.
    let mut asked = clock.clone();
    asked["input"]["guard"] = json!(false);
    asked["input"]["input_cache_tokens"] = json!(499);
    home.check(lead, &mut asked, "request", "waiting");
    asked["input"]["guard"] = json!(true);
    for key in ["guard", "lease_until_ms"] {
        let mut missing = asked.clone();
        missing["input"].as_object_mut().unwrap().remove(key);
        home.check(lead, &mut missing, "request", "waiting");
    }
    stopped(home, lead, &asked, "waiting");
    let released = home.check(lead, &mut asked, "tick", "done");
    assert_eq!(released["refs"], json!([{"compact": true}]));
    home.check(lead, &mut asked, "tick", "waiting");
    // The quiet timer releases on its own, at each boundary and not one step before it.
    let mut quiet = clock.clone();
    for (key, value) in [
        ("now_ms", 361_000),
        ("last_compact_ms", 181_000),
        ("started_ms", 241_000),
        ("lease_until_ms", 361_001),
        ("context_tokens", 625),
    ] {
        quiet["input"][key] = json!(value);
    }
    for (key, value) in [
        ("last_compact_ms", json!(181_001)),
        ("started_ms", json!(241_001)),
        ("context_tokens", json!(624)),
        ("input_cache_tokens", json!(499)),
        ("lease_until_ms", json!(361_000)),
        ("guard", json!(false)),
        ("live", json!(true)),
    ] {
        let mut early = quiet.clone();
        early["input"][key] = value;
        home.check(lead, &mut early, "tick", "waiting");
    }
    let mut off = quiet.clone();
    off["settings"]["save"]["enabled"] = json!(false);
    home.check(lead, &mut off, "tick", "waiting");
    let released = home.check(lead, &mut quiet, "tick", "done");
    assert_eq!(released["refs"], json!([{"compact": true}]));
    assert_eq!(home.turns(), turns, "the clock started a model turn");
    // A message queued just before compaction comes first, even over a forced request.
    home.ask(lead);
    quiet["input"]["pending"] = json!(true);
    let queued = home.check(lead, &mut quiet, "request", "waiting");
    assert_eq!(queued["reason"], "queued input comes first");
    home.check(lead, &mut quiet, "tick", "waiting");
    quiet["input"]["pending"] = json!([ASK]);
    home.check(lead, &mut quiet, "tick", "waiting");
    // Asked, guarded and spaced, and still nothing goes on a stop.
    quiet["input"]["pending"] = json!(false);
    stopped(home, lead, &quiet, "waiting");
}

fn restart(home: &mut Home, lead: &Seat, f: &mut Value, pages: &mut [Value]) {
    // A Neon save is asked, and the host restarts before the kit answers it.
    for (key, value) in [("kit", "neon"), ("session", "fourth"), ("turn", "six")] {
        f["input"][key] = json!(value);
    }
    f["input"]["context_tokens"] = json!(800);
    let start = home.check(lead, f, "before", "done");
    let nonce = object(&start, "nonce").unwrap().clone();
    home.restart();
    // The handover moved on since the snapshot: a read still gives the text at its pin.
    home.edit(lead, &pages[1], "## Moved on\n");
    // Swapped from Claude to Neon, the same lead reads its pinned pages whole, with its open
    // task from Tasks, the Owner's ask from Talk and the board's line, each once.
    f["input"]["board"][0]["line"] = json!(BOARD);
    f["phase"] = json!("read");
    stopped(home, lead, f, "refused");
    let read = home.check(lead, f, "read", "done");
    let lines = strings(&read);
    assert_eq!(lines[..4], [state(5).as_str(), HANDOVER, INDEX, RULING]);
    assert!(!read.to_string().contains("Moved on"));
    assert!(lines.contains(&"fourth"));
    assert!(!lines.contains(&OLDER_RULING) && !lines.contains(&SUMMARY));
    let whole = read.to_string();
    assert_eq!(whole.matches(ASK).count(), 1, "{read}");
    assert_eq!(whole.matches(TASK).count(), 1, "{read}");
    assert_eq!(whole.matches(BOARD).count(), 1, "{read}");
    let status = "neon session fourth, turn six: working; a save is due";
    assert_eq!(last(&read), &json!({ "last_status": status }));
    let mut swapped = f.clone();
    swapped["input"] = json!({"kit":"claude", "board":f["input"]["board"]});
    let fresh = home.check(lead, &mut swapped, "read", "done");
    assert_eq!(last(&fresh), last(&read));
    assert_eq!(strings(&fresh)[..4], lines[..4]);
    assert_eq!(fresh.to_string().matches(ASK).count(), 1);
    // The nonce issued before the restart still binds this turn's save.
    work_turn(home, lead, f, pages, 7);
    f["input"]["mark"] = nonce;
    let saved = home.check(lead, f, "after", "done");
    assert_eq!(last(&saved), &json!({"fresh": true}));
}

fn integrity(home: &Home, lead: &Seat, f: &Value, pages: &[Value]) {
    let record = lead.folder.join("continuity.sqlite3");
    let kept = std::fs::read(&record).unwrap();
    let mut read = f.clone();
    read["phase"] = json!("read");
    let revision = read["revision"].to_string();
    let peer = home.enrol("peer");
    // Another seat, a lead that is not the seat, another revision at the fence.
    let seat = "another seat: not the lead's seat";
    assert_eq!(home.piece(&peer, &read, &revision)["reason"], seat);
    let mut posing = read.clone();
    posing["lead"] = peer.id.clone();
    assert_eq!(home.piece(lead, &posing, &revision)["reason"], seat);
    assert_eq!(home.piece(lead, &read, "null")["reason"], "stopped");
    let mut moved = read.clone();
    moved["revision"] = pages[1]["pin"].clone();
    let why = "wrong pin: the snapshot manifest does not stand at the revision";
    assert_eq!(
        home.check(lead, &mut moved, "read", "refused")["reason"],
        why
    );
    // Another writer, another page's digest or pin, a path under the root, and no STATE.
    let foreign = entry(home, &peer, "STATE.md", "state", &state(7));
    let mut digest = pages[0].clone();
    digest["digest"] = pages[1]["digest"].clone();
    let mut pin = pages[0].clone();
    pin["pin"] = pages[1]["pin"].clone();
    let mut rooted = pages[0].clone();
    rooted["name"] = json!("library/STATE.md");
    let cases = [
        (foreign, 8, "wrong writer: STATE.md"),
        (digest, 8, "bad digest: STATE.md"),
        (pin, 8, "wrong pin: STATE.md"),
        (
            rooted,
            8,
            "not a page of the snapshot's form: library/STATE.md",
        ),
    ];
    for (bad, generation, why) in cases {
        let mut changed = pages.to_vec();
        changed[0] = bad;
        let mut copy = read.clone();
        publish(home, lead, &mut copy, generation, &changed);
        assert_eq!(
            home.check(lead, &mut copy, "read", "refused")["reason"],
            why
        );
    }
    let mut missing = read.clone();
    publish(home, lead, &mut missing, 8, &pages[1..]);
    let refused = home.check(lead, &mut missing, "read", "refused");
    assert_eq!(
        refused["reason"],
        "the snapshot lacks a page a restart reads"
    );
    assert_eq!(std::fs::read(&record).unwrap(), kept);
    // A damaged record is never read as an empty seat, and stays as it is.
    std::fs::write(&record, b"interrupted").unwrap();
    let damaged = home.piece(lead, &read, &revision);
    assert_eq!(
        damaged["reason"],
        "the seat's continuity record is unreadable"
    );
    assert_eq!(std::fs::read(&record).unwrap(), b"interrupted");
    std::fs::write(&record, &kept).unwrap();
    assert_eq!(home.piece(lead, &read, &revision)["state"], "done");
}

/// The first answer can cross the limit even when the prompt started below it.
fn crosses_during_work(home: &Home, lead: &Seat, f: &mut Value, pages: &mut [Value]) {
    let data = &mut f["input"];
    data["turn"] = json!(8);
    data["session"] = json!("next");
    data["owner_turn"] = json!(false);
    data["context_tokens"] = json!(999);
    for key in [
        "answers",
        "mark",
        "guard",
        "lease_until_ms",
        "live",
        "pending",
    ] {
        data.as_object_mut().unwrap().remove(key);
    }
    let start = home.check(lead, f, "before", "done");
    assert_eq!(object(&start, "nonce"), None);
    f["input"]["answers"] = json!([ANSWERS[0]]);
    f["input"]["context_tokens"] = json!(1000);
    let more = home.check(lead, f, "after", "done");
    assert!(at(&more, ANSWERS[0]) < at(&more, "SAVE NOW"));
    assert_eq!(object(&more, "fresh"), None);
    f["input"]["mark"] = object(&more, "nonce").unwrap().clone();
    f["input"]["answers"] = json!(ANSWERS);
    pages[1] = entry(
        home,
        lead,
        "HANDOVER.md",
        "handover",
        &format!("# Handover\n{HANDOVER}"),
    );
    work_turn(home, lead, f, pages, 8);
    let saved = home.check(lead, f, "after", "done");
    assert!(at(&saved, ANSWERS[0]) < at(&saved, ANSWERS[1]));
    assert_eq!(object(&saved, "context_tokens"), Some(&json!(1000)));
    assert_eq!(last(&saved), &json!({"fresh":true}));
}

/// Separate clock and turn records. No end fields accompany a clock request,
/// and no old confirmation covers an interrupted new turn at the same pin.
fn same_pin(home: &Home, lead: &Seat, f: &Value) {
    let mut turn = f.clone();
    turn["input"]["kit"] = json!("claude");
    turn["input"]["turn"] = json!(9);
    turn["input"]["mark"] = turn["input"]["session"].clone();
    let mut clock = turn.clone();
    clock["input"] = json!({
        "kit":"claude", "session":turn["input"]["session"], "now_ms":400_000,
        "board":turn["input"]["board"], "pending":[], "live":false, "guard":true,
        "lease_until_ms":400_001, "last_compact_ms":null, "input_cache_tokens":0
    });
    home.check(lead, &mut clock, "request", "waiting");
    home.check(lead, &mut turn, "after", "done");
    stopped(home, lead, &clock, "waiting");
    let ready = home.check(lead, &mut clock, "request", "done");
    assert_eq!(object(&ready, "compact"), Some(&json!(true)));
    turn["input"]["turn"] = json!(10);
    home.check(lead, &mut turn, "before", "done");
    turn["input"]["clean_end"] = json!(false);
    home.check(lead, &mut turn, "after", "refused");
    home.check(lead, &mut clock, "request", "waiting");
}

#[test]
fn kit_piece() {
    let mut home = Home::start();
    let lead = home.enrol("lead");
    home.task(&lead);
    let mut f = frame(&home, &lead);
    let mut pages = pages(&home, &lead);
    publish(&home, &lead, &mut f, 1, &pages);
    neon_saved(&home, &lead, &mut f, &mut pages);
    neon_refused(&home, &lead, &mut f, &mut pages);
    faults(&home, &lead, &f, &pages);
    claude(&home, &lead, &mut f, &mut pages);
    restart(&mut home, &lead, &mut f, &mut pages);
    integrity(&home, &lead, &f, &pages);
    crosses_during_work(&home, &lead, &mut f, &mut pages);
    same_pin(&home, &lead, &f);
}
