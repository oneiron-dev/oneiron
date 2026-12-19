//! The library piece outside the vault: an enrolled lead's read-only house knowledge, shared Notes
//! and exported memory files, read through the door. The policy is read again for every read and
//! applied before anything is matched, counted, looked up or served. Once the profile is loaded,
//! every read leaves a line in both audit files, and neither a reply nor an audit line holds what
//! the policy withholds.
use host_node::door::{self, OwnKey};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::fd::OwnedFd;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Words that only a withheld file or title, a cut line or a file outside the exports holds: no
/// reply to the reader and no audit line may ever carry one.
const WITHHELD: [&str; 9] = [
    "secret",
    "keys",
    "Payroll",
    "salary",
    "classified",
    "SECRET-LINE",
    "door code",
    "far away",
    "alias",
];
/// What a lead asks for: queries, paths and titles. No audit line carries one either.
const ASKED: [&str; 7] = [
    "orbit", "fuel", ".md", "Handbook", "dock", "outside", "linked",
];
const NOT_FOUND: &str = "not-found";
const GUIDE: &str = "orbit insertion burn at dawn\n\
    fuel margin SECRET-LINE classified reserve\n\
    orbit fuel check before launch\n";
const GUIDE_CLEAN: &str = "orbit insertion burn at dawn\norbit fuel check before launch\n";
const HANDBOOK: &str = "dock at bay two\nSECRET-LINE door code 771\nundock after the check\n";
const HANDBOOK_CLEAN: &str = "dock at bay two\nundock after the check\n";
const PAYROLL: &str = "salary figures for the crew\n";
const FILES: [(&str, &str); 7] = [
    ("guide.md", GUIDE),
    ("crew.md", "the crew checks fuel\nthe orbit is low\n"),
    (
        "hidden-match.md",
        "orbit only here\nfuel SECRET-LINE spare tank\n",
    ),
    ("orbital.md", "orbital mechanics and refueling\n"),
    ("secret.md", "orbit fuel secret plans\n"),
    ("private/keys.md", "orbit fuel keys\n"),
    ("notes/deep/log.md", "Orbit FUEL log\n"),
];
/// What the reader's search for "orbit" finds: no withheld file, no link, no longer word.
const ORBIT: [&str; 4] = [
    "crew.md",
    "guide.md",
    "hidden-match.md",
    "notes/deep/log.md",
];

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
        assert!(made.status.success(), "{made:?}");
        let seats = machine.folder().join("seats");
        let owner = door::door_in(&machine.keys());
        let host = Command::new(&program)
            .arg("run")
            .arg(machine.data())
            .arg(machine.keys())
            .arg("--seats")
            .arg(&seats)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let mut home = Home {
            machine,
            program,
            host,
            seats,
            place: serde_json::from_str(&door::new_world_place()).unwrap(),
            status: Value::Null,
            room: Value::Null,
        };
        let start = Instant::now();
        while UnixStream::connect(&home.seats).is_err() || UnixStream::connect(&owner).is_err() {
            assert!(home.host.try_wait().unwrap().is_none());
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(20));
        }
        let installed = output_of(
            Command::new(&home.program)
                .args(["install", "notes"])
                .env(door::DOOR_VAR, &owner),
        );
        assert!(installed.status.success(), "{installed:?}");
        home.status = door::ask(&owner, "status", &json!({})).unwrap()["result"].take();
        home.room = home.owner("scope.make_room", Value::Null);
        home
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

    /// An enrolled member of the place and of its room, with a key of its own.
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
            json!({"agent":id, "machine":self.status["machine"],
            "moved_from":null}),
        );
        let folder = self.machine.folder().join(label);
        let args = OwnKey::make(&folder).unwrap().enrol_args(
            serde_json::from_value(self.status["vault"].clone()).unwrap(),
            serde_json::from_value(id.clone()).unwrap(),
        );
        self.owner("people.enrol_key", json!(args));
        self.owner(
            "scope.add_to_room",
            json!({"room":self.room, "who":id,
            "history":"Full", "role":null}),
        );
        Seat { id, folder }
    }

    /// A call under a seat's own key, at a place.
    fn signed(&self, seat: &Seat, place: &Value, verb: &str, args: Value) -> Value {
        let params = json!({"verb":verb, "place":place, "args":args});
        let key = OwnKey::open(&seat.folder).unwrap();
        let (mut reply, _) = door::call_as(&self.seats, &key, &params.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].take()
    }

    /// A Note a seat creates with `notes.create`: its id and its pin.
    fn note(&self, seat: &Seat, place: &Value, kind: &str, title: &str, text: &str) -> Value {
        let args = json!({"kind":kind, "title":title, "tags":["house"], "about":[],
            "text":text, "overrides":{}, "source":"Observed", "written_from":[], "origin":null});
        let made = self.signed(seat, place, "notes.create", args);
        json!({"note":made["note"], "pin":made["pin"]})
    }
}

/// Writes `config` as a read-only file, the way a host hands the piece its profile.
fn read_only(path: &Path, config: &Value) {
    fs::write(path, config.to_string()).unwrap();
    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(path, permissions).unwrap();
}

/// The exported files, a file outside them, and links, a pipe and a file that is no UTF-8.
fn fill(folder: &Path, exports: &Path) {
    let outside = folder.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("far.md"), "orbit fuel far away\n").unwrap();
    for (name, text) in FILES {
        let path = exports.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fs::write(exports.join("latin.md"), b"orbit fuel \xff\n").unwrap();
    symlink(outside.join("far.md"), exports.join("link.md")).unwrap();
    symlink("guide.md", exports.join("inner.md")).unwrap();
    symlink(&outside, exports.join("linked")).unwrap();
    symlink("../../secret.md", exports.join("notes/deep/alias.md")).unwrap();
    let fifo = output_of(Command::new("mkfifo").arg(exports.join("pipe")));
    assert!(fifo.status.success(), "{fifo:?}");
}

/// The lines of a file; none when it is not there.
fn lines_of(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .map(|text| text.lines().map(str::to_owned).collect())
        .unwrap_or_default()
}

/// The host's answer to `go` as one line of JSON.
fn line(value: &Value) -> String {
    format!("{value}\n")
}

fn no_release() -> String {
    panic!("this read is refused before the host is asked")
}

/// A reply to the reader holds no withheld word.
fn unseen(reply: &Value) {
    let text = reply.to_string();
    for word in WITHHELD {
        assert!(!text.contains(word), "{word:?} in {text}");
    }
}

fn refusal(reason: &str) -> Value {
    json!({"state":"refused", "refs":[], "reason":reason})
}

fn listed(note: &Value) -> Value {
    json!({"state":"done", "refs":[{"id":note["note"], "pin":note["pin"]}], "reason":"ok"})
}

fn opened(note: &Value, text: &str) -> Value {
    let refs = json!([{"id":note["note"], "pin":note["pin"], "text":text}]);
    json!({"state":"done", "refs":refs, "reason":"ok"})
}

fn found(paths: &[&str]) -> Value {
    let refs: Vec<Value> = paths.iter().map(|path| json!({"path":path})).collect();
    json!({"state":"done", "refs":refs, "reason":"ok"})
}

fn file(path: &str, text: &str) -> Value {
    json!({"state":"done", "refs":[{"path":path, "text":text}], "reason":"ok"})
}

struct Kit {
    home: Home,
    lead: Seat,
    reader: Seat,
    second: Seat,
    writer: Seat,
    folder: PathBuf,
    exports: PathBuf,
    policy: PathBuf,
    audits: [PathBuf; 2],
    profile: PathBuf,
    handbook: Value,
    payroll: Value,
    foreign: Value,
    research: Value,
    narrow: Value,
    visitor: Value,
}

impl Kit {
    fn new() -> Self {
        let home = Home::start();
        let lead = home.enrol("lead");
        let reader = home.enrol("reader");
        let second = home.enrol("second");
        let writer = home.enrol("writer");
        let place = home.place.clone();
        let handbook = home.note(&writer, &place, "observation", "Handbook", HANDBOOK);
        let payroll = home.note(&writer, &place, "observation", "Payroll", PAYROLL);
        let research = home.note(
            &writer,
            &place,
            "research",
            "Research",
            "dock plans for the research crew",
        );
        // The lead's own observation under the same title is no shared Note.
        let foreign = home.note(
            &lead,
            &place,
            "observation",
            "Handbook",
            "dock anywhere you like today",
        );
        let mut inner = place.clone();
        inner["facet"] = json!({"One":home.room});
        let narrow = home.note(
            &writer,
            &inner,
            "observation",
            "Narrow",
            "dock inside the narrow facet",
        );
        let visitor = home.note(
            &writer,
            &place,
            "observation",
            "Visitor log",
            "visitors sign in at the gate",
        );
        // The piece follows no link on the way to the exports: give it a folder with none.
        let folder = fs::canonicalize(home.machine.folder()).unwrap();
        let exports = folder.join("exports");
        fill(&folder, &exports);
        let kit = Kit {
            policy: folder.join("policy.json"),
            audits: [
                folder.join("audit-house.log"),
                folder.join("audit-lead.log"),
            ],
            profile: folder.join("profile.json"),
            home,
            lead,
            reader,
            second,
            writer,
            folder,
            exports,
            handbook,
            payroll,
            foreign,
            research,
            narrow,
            visitor,
        };
        kit.write_policy(&kit.policy_value());
        read_only(&kit.profile, &kit.profile_value());
        kit
    }

    /// Withheld: one file, one folder and one title. The exceptions name the second reader for
    /// the file and the title, and the lead for the folder.
    fn policy_value(&self) -> Value {
        json!({"never_serve":["secret.md", "private", "Payroll"],
            "exceptions":{"secret.md":[self.second.id], "Payroll":[self.second.id],
                "private":[self.lead.id]},
            "exclude_lines":["SECRET-LINE"]})
    }

    fn write_policy(&self, policy: &Value) {
        fs::write(&self.policy, policy.to_string()).unwrap();
    }

    fn profile_value(&self) -> Value {
        json!({"vault":self.home.status["vault"], "place":self.home.place, "room":self.home.room,
            "lead":self.lead.id, "reader":self.reader.id, "writer":self.writer.id,
            "exports":self.exports, "policy":self.policy, "audits":self.audits})
    }

    /// A read-only copy of the profile beside it, changed.
    fn profile_copy(&self, name: &str, change: impl FnOnce(&mut Value)) -> PathBuf {
        let mut profile = self.profile_value();
        change(&mut profile);
        let path = self.folder.join(name);
        read_only(&path, &profile);
        path
    }

    fn frame(&self, note: &Value, input: Value) -> Value {
        json!({"vault":self.home.status["vault"], "place":self.home.place, "room":self.home.room,
            "lead":self.lead.id, "phase":"read", "source":note["note"], "revision":note["pin"],
            "settings":{}, "input":input})
    }

    fn notes(&self, note: &Value) -> Value {
        self.frame(note, json!({}))
    }

    fn search(&self, query: &str) -> Value {
        self.frame(&self.handbook, json!({"query":query}))
    }

    fn path(&self, path: &str) -> Value {
        self.frame(&self.handbook, json!({"path":path}))
    }

    /// The writer's edit at the head of the Handbook: its new pin.
    fn edit(&self, insert: &str) -> Value {
        let edit = json!({"entity":self.handbook["note"], "offset":0, "remove":0,
            "insert":insert, "source":"Observed", "written_from":[]});
        self.home
            .signed(&self.writer, &self.home.place, "memory.edit_document", edit)["pin"]
            .take()
    }

    fn audit_lines(&self) -> [usize; 2] {
        self.audits.each_ref().map(|path| lines_of(path).len())
    }

    /// Both audit files took a non-empty line for this read, or neither took any; and neither
    /// ever holds a withheld word or what a lead asked for.
    fn check_audits(&self, before: [usize; 2], audited: bool) {
        for (path, count) in self.audits.iter().zip(before) {
            let lines = lines_of(path);
            if audited {
                assert!(lines.len() > count, "no audit line in {path:?}");
                assert!(lines[count..].iter().all(|line| !line.trim().is_empty()));
            } else {
                assert_eq!(lines.len(), count, "{path:?}");
            }
            for line in &lines {
                for word in WITHHELD.iter().chain(&ASKED) {
                    assert!(!line.contains(word), "{word:?} in an audit line: {line}");
                }
            }
        }
    }

    /// Runs the piece as a host does: the frame on standard input, a two-way socket at
    /// descriptor 2 for the control, the reply alone on standard output. `adjust` may change the
    /// launch or the frame's bytes; `grant` gives the host's answer to `go` exactly as written.
    /// Answers the reply and whether the piece asked.
    fn launch(
        &self,
        ops: &[&str],
        frame: &Value,
        audited: bool,
        adjust: impl FnOnce(&mut Command, &mut Vec<u8>),
        grant: impl FnOnce() -> String,
    ) -> (Value, bool) {
        let before = self.audit_lines();
        let (peer, child) = UnixStream::pair().unwrap();
        let mut command = Command::new("python3");
        command
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .args(["-I", "tools/house/kit/library.py"])
            .args(ops)
            .env_clear()
            .env("ONEIRON_PROGRAM", &self.home.program)
            .env("ONEIRON_DOOR", &self.home.seats)
            .env("ONEIRON_AS", &self.reader.folder)
            .env("ONEIRON_KIT_PROFILE", &self.profile)
            .env("ONEIRON_CONTROL_FD", "2")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(OwnedFd::from(child)));
        let mut input = serde_json::to_vec(frame).unwrap();
        adjust(&mut command, &mut input);
        let mut process = command.spawn().unwrap();
        // The command keeps the child's end: let it go, so that a child that ends without
        // asking leaves the host's end at its end of file.
        drop(command);
        process.stdin.take().unwrap().write_all(&input).unwrap();
        let mut control = BufReader::new(peer);
        let mut request = String::new();
        control.read_line(&mut request).unwrap();
        let asked = !request.is_empty();
        if asked {
            assert_eq!(
                request,
                format!("go {}\n", frame["source"].as_str().unwrap())
            );
            let answer = grant();
            control.get_mut().write_all(answer.as_bytes()).unwrap();
            if answer.is_empty() {
                control.get_mut().shutdown(Shutdown::Write).unwrap();
            }
        }
        // As a host does, keep the control socket open until the child exits.
        let output = process.wait_with_output().unwrap();
        // Descriptor 2 carried the one request and nothing else: never a diagnostic.
        let mut rest = Vec::new();
        control.read_to_end(&mut rest).unwrap();
        assert!(rest.is_empty(), "{:?}", String::from_utf8_lossy(&rest));
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        let Some((first, "")) = text.split_once('\n') else {
            panic!("not one line of JSON: {text:?}")
        };
        let reply: Value = serde_json::from_str(first).unwrap();
        assert_eq!(reply.as_object().unwrap().len(), 3, "{reply}");
        assert!(reply["reason"].is_string(), "{reply}");
        assert!(reply["refs"].is_array(), "{reply}");
        if reply["state"] == "done" {
            // Only a read the host released is served.
            assert!(asked, "{reply}");
        } else {
            assert_eq!(reply["state"], "refused", "{reply}");
            assert_eq!(reply["refs"], json!([]), "{reply}");
        }
        self.check_audits(before, audited);
        (reply, asked)
    }

    /// The reader's read, answered with the frame's revision.
    fn read(&self, op: &str, frame: &Value) -> Value {
        let (reply, _) = self.launch(&[op], frame, true, |_, _| {}, || line(&frame["revision"]));
        unseen(&reply);
        reply
    }

    /// The reader's read, refused before the host is asked anything.
    fn refused(
        &self,
        op: &str,
        frame: &Value,
        adjust: impl FnOnce(&mut Command, &mut Vec<u8>),
    ) -> Value {
        let (reply, asked) = self.launch(&[op], frame, true, adjust, no_release);
        assert!(!asked, "{reply}");
        unseen(&reply);
        reply
    }
}

/// Each op as an enrolled lead's host runs it: the shared Note and the exported files, clean.
fn served(kit: &Kit) {
    let notes = kit.notes(&kit.handbook);
    assert_eq!(kit.read("list", &notes), listed(&kit.handbook));
    assert_eq!(
        kit.read("open", &notes),
        opened(&kit.handbook, HANDBOOK_CLEAN)
    );
    assert_eq!(
        kit.read("search_memory", &kit.search("orbit")),
        found(&ORBIT)
    );
    assert_eq!(
        kit.read("read_memory", &kit.path("guide.md")),
        file("guide.md", GUIDE_CLEAN)
    );
    let nested = "notes/deep/log.md";
    assert_eq!(
        kit.read("read_memory", &kit.path(nested)),
        file(nested, "Orbit FUEL log\n")
    );
}

/// The piece reads its launch's five names and no other: ambient ones change nothing. A launch
/// without one, with a relative program or with a control that is no socket is refused before
/// the host is asked.
fn check_launch(kit: &Kit) {
    let notes = kit.notes(&kit.handbook);
    // A program found on PATH would forge every answer: the piece never looks there.
    let forger = kit.folder.join("forger");
    fs::create_dir_all(&forger).unwrap();
    let fake = forger.join("oneiron");
    fs::write(
        &fake,
        "#!/bin/sh\necho '{\"answer\":\"done\",\"output\":[]}'\n",
    )
    .unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    let forged_path = format!("{}:/usr/bin:/bin", forger.display());
    let (ambient, _) = kit.launch(
        &["open"],
        &notes,
        true,
        |c, _| {
            c.env("PATH", &forged_path)
                .env("ONEIRON_EXPORTS", "/")
                .env("ONEIRON_POLICY", "/dev/null")
                .env("PYTHONPATH", &forger);
        },
        || line(&notes["revision"]),
    );
    assert_eq!(ambient, opened(&kit.handbook, HANDBOOK_CLEAN));
    let invalid = refusal("invalid-launch");
    // Even with the linked program's own folder on PATH, a bare name is not looked up.
    let program_path = format!(
        "{}:/usr/bin:/bin",
        kit.home.program.parent().unwrap().display()
    );
    for (name, value) in [
        ("ONEIRON_PROGRAM", Some("oneiron")),
        ("ONEIRON_DOOR", None),
        ("ONEIRON_AS", None),
        ("ONEIRON_CONTROL_FD", None),
        ("ONEIRON_CONTROL_FD", Some("two")),
        ("ONEIRON_CONTROL_FD", Some("0")),
        ("ONEIRON_CONTROL_FD", Some("1")),
        ("ONEIRON_CONTROL_FD", Some("9")),
    ] {
        let reply = kit.refused("open", &notes, |c, _| {
            c.env("PATH", &program_path);
            match value {
                Some(value) => c.env(name, value),
                None => c.env_remove(name),
            };
        });
        assert_eq!(reply, invalid, "{name}={value:?}");
    }
    // Descriptor 2 is there, but it is no socket to ask on.
    let reply = kit.refused("open", &notes, |c, _| {
        c.stderr(Stdio::null());
    });
    assert_eq!(reply, invalid);
    let ops: [&[&str]; 5] = [&[], &[""], &["OPEN"], &["tick"], &["list", "open"]];
    for op in ops {
        let (reply, asked) = kit.launch(op, &notes, true, |_, _| {}, no_release);
        assert!(!asked);
        assert_eq!(reply, invalid, "{op:?}");
    }
}

/// A profile that is not a read-only file of its own, or is not whole, loads nothing: the read is
/// refused before anything is asked, and no audit file it names is written.
fn check_profile(kit: &Kit) {
    let notes = kit.notes(&kit.handbook);
    let house = &kit.audits[0];
    let writable = kit.folder.join("writable.json");
    fs::write(&writable, fs::read(&kit.profile).unwrap()).unwrap();
    let linked = kit.folder.join("linked.json");
    symlink(&kit.profile, &linked).unwrap();
    let escaping = format!("{}/../policy.json", kit.exports.display());
    let profiles = [
        writable,
        linked,
        PathBuf::from("profile.json"),
        kit.profile_copy("extra.json", |p| p["roots"] = json!(["/"])),
        kit.profile_copy("partial.json", |p| {
            p.as_object_mut().unwrap().remove("audits");
        }),
        kit.profile_copy("single.json", |p| p["audits"] = json!([house])),
        kit.profile_copy("twice.json", |p| p["audits"] = json!([house, house])),
        kit.profile_copy("policy-audit.json", |p| {
            p["audits"] = json!([house, kit.policy]);
        }),
        kit.profile_copy("relative.json", |p| p["exports"] = json!("exports")),
        kit.profile_copy("escaping.json", |p| p["policy"] = json!(escaping)),
        kit.profile_copy("unnamed.json", |p| p["reader"] = json!("reader")),
    ];
    for profile in profiles {
        let (reply, asked) = kit.launch(
            &["open"],
            &notes,
            false,
            |c, _| {
                c.env("ONEIRON_KIT_PROFILE", &profile);
            },
            no_release,
        );
        assert!(!asked);
        assert_eq!(reply, refusal("invalid-launch"), "{profile:?}");
    }
}

/// A frame is the wire's nine fields, its phase a read, its settings empty and its scope the
/// profile's. Each op's input holds what that op names and nothing more, never a path of the
/// service. Anything else is refused before the host is asked.
fn check_frame(kit: &Kit) {
    let notes = kit.notes(&kit.handbook);
    let invalid = refusal("invalid-request");
    for (field, value) in [
        ("phase", json!("request")),
        ("settings", json!({"exports":"/"})),
        ("settings", json!([])),
        ("vault", kit.home.room.clone()),
        ("room", kit.lead.id.clone()),
        ("lead", kit.reader.id.clone()),
        ("place", Value::Null),
        ("source", json!("Handbook")),
        ("revision", Value::Null),
        ("revision", json!(1)),
        ("revision", json!([notes["revision"]])),
        ("input", Value::Null),
        ("input", json!({"path":"guide.md"})),
        ("extra", json!(true)),
    ] {
        let mut bad = notes.clone();
        bad[field] = value;
        assert_eq!(kit.refused("list", &bad, |_, _| {}), invalid, "{field}");
    }
    let mut absent = notes.clone();
    absent.as_object_mut().unwrap().remove("settings");
    assert_eq!(kit.refused("list", &absent, |_, _| {}), invalid);
    for (op, given) in [
        ("open", json!({"query":"dock"})),
        ("search_memory", json!({})),
        ("search_memory", json!({"query":"orbit", "exports":"/"})),
        ("search_memory", json!({"query":" \t"})),
        ("search_memory", json!({"query":["orbit"]})),
        (
            "read_memory",
            json!({"path":"guide.md", "policy":kit.policy}),
        ),
        ("read_memory", json!({"path":["guide.md"]})),
        ("read_memory", json!({"query":"orbit"})),
    ] {
        let frame = kit.frame(&kit.handbook, given);
        assert_eq!(kit.refused(op, &frame, |_, _| {}), invalid, "{op}");
    }
    // Bytes that no encoder of a frame writes: not JSON, no object, a field given twice, a
    // number JSON does not have.
    let text = notes.to_string();
    for bytes in [
        "not JSON".to_owned(),
        "[]".to_owned(),
        format!("{{\"phase\":\"read\",{}", &text[1..]),
        text.replace("\"settings\":{}", "\"settings\":NaN"),
    ] {
        assert_ne!(bytes, text);
        let reply = kit.refused("list", &notes, |_, input| *input = bytes.into_bytes());
        assert_eq!(reply, invalid);
    }
}

/// The read goes out only when the host answers `go <source>` with the frame's revision as JSON,
/// alone: never on a stop, another pin, a count, a word, two answers or none.
fn check_control(kit: &Kit) {
    let notes = kit.notes(&kit.handbook);
    let pin = notes["revision"].clone();
    let bare = pin.as_str().unwrap().to_owned();
    for (answer, reason) in [
        ("stop".to_owned(), "stopped"),
        ("stop\n".to_owned(), "stopped"),
        (line(&kit.payroll["pin"]), "stale"),
        ("1\n".to_owned(), "stale"),
        (line(&json!([pin])), "stale"),
        ("ok\n".to_owned(), "not-released"),
        (format!("{bare}\n"), "not-released"),
        (format!("{pin} true\n"), "not-released"),
        (line(&pin).repeat(2), "not-released"),
        (line(&pin) + "stop", "stopped"),
        (String::new(), "not-released"),
    ] {
        let given = answer.clone();
        let (reply, asked) = kit.launch(&["open"], &notes, true, |_, _| {}, move || answer);
        assert!(asked);
        assert_eq!(reply, refusal(reason), "{given:?}");
    }
    // A bare revision on a socket the host keeps open is as good as a line.
    let (reply, _) = kit.launch(&["open"], &notes, true, |_, _| {}, || pin.to_string());
    assert_eq!(reply, opened(&kit.handbook, HANDBOOK_CLEAN));
    // An answer that never ends is none.
    let (reply, _) = kit.launch(&["list"], &notes, true, |_, _| {}, || "\"unfinished".into());
    assert_eq!(reply, refusal("not-released"));
}

/// The policy is read again for every read. Missing, unreadable or invalid, it serves nothing
/// at all, and the host is not asked; changed, it holds from the next read on.
fn check_policy(kit: &Kit) {
    let good = kit.policy_value();
    let frames = [
        ("list", kit.notes(&kit.handbook)),
        ("open", kit.notes(&kit.handbook)),
        ("search_memory", kit.search("orbit")),
        ("read_memory", kit.path("guide.md")),
    ];
    let unserved = |kit: &Kit| {
        for (op, frame) in &frames {
            let reply = kit.refused(op, frame, |_, _| {});
            assert_eq!(reply, refusal("policy-unavailable"), "{op}");
        }
    };
    let changed = |change: &dyn Fn(&mut Value)| {
        let mut policy = good.clone();
        change(&mut policy);
        policy.to_string()
    };
    let invalid = [
        "not JSON".to_owned(),
        "[]".to_owned(),
        "{}".to_owned(),
        changed(&|p| {
            p.as_object_mut().unwrap().remove("exceptions");
        }),
        changed(&|p| p["never_serve"] = json!("secret.md")),
        changed(&|p| p["exclude_lines"] = json!(["SECRET-LINE", ""])),
        changed(&|p| p["exclude_lines"] = json!(["SECRET-LINE", 7])),
        changed(&|p| p["exceptions"]["secret.md"] = kit.second.id.clone()),
        changed(&|p| p["serve_all"] = json!(true)),
        format!("{{\"never_serve\":[],{}", &good.to_string()[1..]),
    ];
    for text in invalid {
        fs::write(&kit.policy, text).unwrap();
        unserved(kit);
    }
    fs::remove_file(&kit.policy).unwrap();
    unserved(kit);
    fs::create_dir(&kit.policy).unwrap();
    unserved(kit);
    fs::remove_dir(&kit.policy).unwrap();
    // A policy that no one may read serves nothing, whoever runs the piece.
    fs::write(&kit.policy, good.to_string()).unwrap();
    fs::set_permissions(&kit.policy, fs::Permissions::from_mode(0o000)).unwrap();
    unserved(kit);
    fs::remove_file(&kit.policy).unwrap();
    // Not even a link to a valid policy is followed.
    let copy = kit.folder.join("policy-copy.json");
    fs::write(&copy, good.to_string()).unwrap();
    symlink(&copy, &kit.policy).unwrap();
    unserved(kit);
    fs::remove_file(&kit.policy).unwrap();
    // A stricter policy holds at once: a file and a title more withheld, and a marker more,
    // matched anywhere in a line, even inside a word.
    let mut stricter = good.clone();
    let never = stricter["never_serve"].as_array_mut().unwrap();
    never.extend([json!("guide.md"), json!("Handbook")]);
    let markers = stricter["exclude_lines"].as_array_mut().unwrap();
    markers.extend([json!("low"), json!("og")]);
    kit.write_policy(&stricter);
    let search = kit.read("search_memory", &kit.search("orbit"));
    assert_eq!(search, found(&["hidden-match.md"]));
    let guide = kit.refused("read_memory", &kit.path("guide.md"), |_, _| {});
    assert_eq!(guide, refusal(NOT_FOUND));
    for op in ["list", "open"] {
        let reply = kit.refused(op, &kit.notes(&kit.handbook), |_, _| {});
        assert_eq!(reply, refusal(NOT_FOUND));
    }
    let mut marked = good.clone();
    marked["exclude_lines"] = json!(["SECRET-LINE", "sertion bu"]);
    kit.write_policy(&marked);
    let guide = kit.read("read_memory", &kit.path("guide.md"));
    assert_eq!(guide, file("guide.md", "orbit fuel check before launch\n"));
    kit.write_policy(&good);
    assert_eq!(
        kit.read("search_memory", &kit.search("orbit")),
        found(&ORBIT)
    );
}

/// Every word of the query, each a whole word in any case, in the clean text alone: a word on a
/// cut line, in a withheld file, behind a link or inside a longer word is not found.
fn check_search(kit: &Kit) {
    let both = ["crew.md", "guide.md", "notes/deep/log.md"];
    let searches: [(&str, &[&str]); 14] = [
        ("orbit", &ORBIT),
        ("ORBIT", &ORBIT),
        // AND over the whole file; the fuel of hidden-match.md is on a cut line.
        ("orbit fuel", &both),
        ("fuel  orbit", &both),
        ("fuel", &both),
        ("mechanics", &["orbital.md"]),
        ("orbita", &[]),
        ("classified", &[]),
        ("reserve", &[]),
        ("orbit secret", &[]),
        ("keys", &[]),
        ("far", &[]),
        ("door", &[]),
        ("spare", &[]),
    ];
    for (query, paths) in searches {
        let reply = kit.read("search_memory", &kit.search(query));
        assert_eq!(reply, found(paths), "{query}");
    }
}

/// A path is strictly relative inside the exports. A withheld file, one that is not there, one
/// outside, a link to anywhere and anything but a regular UTF-8 file all read alike, before the
/// host is asked: none tells whether it exists.
fn check_paths(kit: &Kit) {
    let missing = kit.refused("read_memory", &kit.path("nothing.md"), |_, _| {});
    assert_eq!(missing, refusal(NOT_FOUND));
    let guide = kit.exports.join("guide.md");
    for path in [
        "secret.md",
        "private/keys.md",
        "private",
        "../outside/far.md",
        guide.to_str().unwrap(),
        "link.md",
        "inner.md",
        "linked/far.md",
        "notes/deep/alias.md",
        "notes/../guide.md",
        "./guide.md",
        "guide.md/",
        "notes//deep/log.md",
        "guide.md\0",
        "pipe",
        "notes",
        "latin.md",
        "",
        "/",
    ] {
        let reply = kit.refused("read_memory", &kit.path(path), |_, _| {});
        assert_eq!(reply, missing, "{path:?}");
    }
}

/// An exception lifts a never_serve name for the reader the door proves on every call, and for
/// no other: not for a reader a profile only names, and not for the lead.
fn check_readers(kit: &Kit) {
    let profile = kit.profile_copy("second.json", |p| p["reader"] = kit.second.id.clone());
    let second = |c: &mut Command, _: &mut Vec<u8>| {
        c.env("ONEIRON_AS", &kit.second.folder)
            .env("ONEIRON_KIT_PROFILE", &profile);
    };
    let run = |op: &str, frame: &Value| {
        let revision = frame["revision"].clone();
        kit.launch(&[op], frame, true, second, move || line(&revision))
            .0
    };
    let mut with_secret = ORBIT.to_vec();
    with_secret.push("secret.md");
    assert_eq!(
        run("search_memory", &kit.search("orbit")),
        found(&with_secret)
    );
    assert_eq!(
        run("read_memory", &kit.path("secret.md")),
        file("secret.md", "orbit fuel secret plans\n")
    );
    let payroll = kit.notes(&kit.payroll);
    assert_eq!(run("list", &payroll), listed(&kit.payroll));
    assert_eq!(run("open", &payroll), opened(&kit.payroll, PAYROLL));
    let keys = run("read_memory", &kit.path("private/keys.md"));
    assert_eq!(keys, refusal(NOT_FOUND));
    // The profile names the second reader, but the key is the first one's: nothing is served.
    let forged = |c: &mut Command, _: &mut Vec<u8>| {
        c.env("ONEIRON_KIT_PROFILE", &profile);
    };
    for (op, frame) in [
        ("open", &payroll),
        ("search_memory", &kit.search("orbit")),
        ("read_memory", &kit.path("secret.md")),
    ] {
        let (reply, asked) = kit.launch(&[op], frame, true, forged, no_release);
        assert!(!asked);
        assert_eq!(reply, refusal("not-authorized"), "{op}");
    }
    for op in ["list", "open"] {
        let reply = kit.refused(op, &payroll, |_, _| {});
        assert_eq!(reply, refusal(NOT_FOUND));
    }
    let secret = kit.refused("read_memory", &kit.path("secret.md"), |_, _| {});
    assert_eq!(secret, refusal(NOT_FOUND));
}

/// A read that both audit files do not take is not served.
fn check_audits_taken(kit: &Kit) {
    let solo = kit.folder.join("audit-solo.log");
    let folder = kit.folder.join("audit-folder");
    fs::create_dir_all(&folder).unwrap();
    let profile = kit.profile_copy("half.json", |p| p["audits"] = json!([solo, folder]));
    let notes = kit.notes(&kit.handbook);
    let (reply, asked) = kit.launch(
        &["open"],
        &notes,
        false,
        |c, _| {
            c.env("ONEIRON_KIT_PROFILE", &profile);
        },
        || line(&notes["revision"]),
    );
    assert!(asked);
    assert_eq!(reply, refusal("audit-unavailable"));
    assert!(!lines_of(&solo).is_empty());
}

/// Only a shared Note is served: an observation its writer created at exactly this place, live
/// and at the frame's pin. A withheld title, another writer's Note, another kind, a narrower
/// place and a Note that is not there read alike; a stale or archived one is never done.
fn check_notes(kit: &mut Kit) {
    let nowhere = json!({"note":format!("01{}", "ab".repeat(32)), "pin":kit.handbook["pin"]});
    for op in ["list", "open"] {
        let absent = kit.refused(op, &kit.notes(&nowhere), |_, _| {});
        assert_eq!(absent, refusal(NOT_FOUND));
        for note in [&kit.payroll, &kit.foreign, &kit.research, &kit.narrow] {
            let reply = kit.refused(op, &kit.notes(note), |_, _| {});
            assert_eq!(reply, absent, "{op} {note}");
        }
    }
    // A memory read is pinned to a shared Note too.
    let foreign = kit.frame(&kit.foreign, json!({"query":"orbit"}));
    let reply = kit.refused("search_memory", &foreign, |_, _| {});
    assert_eq!(reply, refusal(NOT_FOUND));
    // Edited in place by another than its writer, a Note is no longer the writer's: it is not
    // found, where a Note that is only stale would be stale.
    let visited = kit.notes(&kit.visitor);
    assert_eq!(kit.read("list", &visited), listed(&kit.visitor));
    let edit = json!({"entity":kit.visitor["note"], "offset":0, "remove":0,
        "insert":"Owner: ", "source":"Observed", "written_from":[]});
    kit.home.owner("memory.edit_document", edit);
    for op in ["list", "open"] {
        assert_eq!(kit.refused(op, &visited, |_, _| {}), refusal(NOT_FOUND));
    }
    // Edited by its writer, the Note stands at a new pin: a frame at the old one is stale.
    let old = kit.notes(&kit.handbook);
    let pin = kit.edit("Note: ");
    assert_ne!(pin, old["revision"]);
    for op in ["list", "open"] {
        assert_eq!(kit.refused(op, &old, |_, _| {}), refusal("stale"));
    }
    let mut stale = kit.path("guide.md");
    stale["revision"] = old["revision"].clone();
    let reply = kit.refused("read_memory", &stale, |_, _| {});
    assert_eq!(reply, refusal("stale"));
    kit.handbook["pin"] = pin;
    let edited = format!("Note: {HANDBOOK_CLEAN}");
    let notes = kit.notes(&kit.handbook);
    assert_eq!(kit.read("open", &notes), opened(&kit.handbook, &edited));
    // Archived by its writer, it is no longer served; restored, it is again.
    let note = json!({"note":kit.handbook["note"]});
    let place = kit.home.place.clone();
    kit.home
        .signed(&kit.writer, &place, "notes.archive", note.clone());
    for op in ["list", "open"] {
        let reply = kit.refused(op, &notes, |_, _| {});
        assert_ne!(reply["state"], "done");
    }
    kit.home.signed(&kit.writer, &place, "notes.restore", note);
    assert_eq!(kit.read("list", &notes), listed(&kit.handbook));
}

/// What changes while the host decides is seen: the read is worked out again after the release,
/// and what was worked out before it is never what is served.
fn changed_during_go(kit: &mut Kit) {
    let notes = kit.notes(&kit.handbook);
    let mut pin = Value::Null;
    let (edited, asked) = kit.launch(
        &["open"],
        &notes,
        true,
        |_, _| {},
        || {
            pin = kit.edit("Read: ");
            line(&notes["revision"])
        },
    );
    assert!(asked);
    assert_eq!(edited, refusal("stale"));
    kit.handbook["pin"] = pin;
    let notes = kit.notes(&kit.handbook);
    let good = kit.policy_value();
    let mut stricter = good.clone();
    stricter["never_serve"]
        .as_array_mut()
        .unwrap()
        .extend([json!("Handbook"), json!("guide.md")]);
    let (withheld, _) = kit.launch(
        &["open"],
        &notes,
        true,
        |_, _| {},
        || {
            kit.write_policy(&stricter);
            line(&notes["revision"])
        },
    );
    assert_eq!(withheld, refusal(NOT_FOUND));
    kit.write_policy(&good);
    let search = kit.search("orbit");
    let (narrowed, _) = kit.launch(
        &["search_memory"],
        &search,
        true,
        |_, _| {},
        || {
            kit.write_policy(&stricter);
            line(&search["revision"])
        },
    );
    assert_eq!(
        narrowed,
        found(&["crew.md", "hidden-match.md", "notes/deep/log.md"])
    );
    kit.write_policy(&good);
    let (removed, _) = kit.launch(
        &["list"],
        &notes,
        true,
        |_, _| {},
        || {
            fs::remove_file(&kit.policy).unwrap();
            line(&notes["revision"])
        },
    );
    assert_eq!(removed, refusal("policy-unavailable"));
    kit.write_policy(&good);
    // A file swapped for a link while the host decides is not read.
    let guide = kit.exports.join("guide.md");
    let saved = kit.folder.join("guide.saved");
    let frame = kit.path("guide.md");
    let (swapped, _) = kit.launch(
        &["read_memory"],
        &frame,
        true,
        |_, _| {},
        || {
            fs::rename(&guide, &saved).unwrap();
            symlink(kit.folder.join("outside/far.md"), &guide).unwrap();
            line(&frame["revision"])
        },
    );
    unseen(&swapped);
    assert_eq!(swapped, refusal(NOT_FOUND));
    fs::remove_file(&guide).unwrap();
    fs::rename(&saved, &guide).unwrap();
    // Archived while the host decides, the Note is not served.
    let note = json!({"note":kit.handbook["note"]});
    let place = kit.home.place.clone();
    let (archived, _) = kit.launch(
        &["open"],
        &notes,
        true,
        |_, _| {},
        || {
            kit.home
                .signed(&kit.writer, &place, "notes.archive", note.clone());
            line(&notes["revision"])
        },
    );
    assert_ne!(archived["state"], "done");
    kit.home.signed(&kit.writer, &place, "notes.restore", note);
    let text = format!("Read: Note: {HANDBOOK_CLEAN}");
    assert_eq!(kit.read("open", &notes), opened(&kit.handbook, &text));
}

/// A reader whose grants are taken back while the host decides is served nothing, then or later.
fn revoked_during_go(kit: &Kit) {
    let notes = kit.notes(&kit.handbook);
    let (revoked, asked) = kit.launch(
        &["open"],
        &notes,
        true,
        |_, _| {},
        || {
            let grants = kit.home.owner("grant.show", Value::Null);
            for pair in grants["grants"].as_array().unwrap() {
                if pair[0]["holder"]["id"] == kit.reader.id {
                    kit.home
                        .owner("grant.take_back", json!({"grant":pair[0]["id"]}));
                }
            }
            line(&notes["revision"])
        },
    );
    assert!(asked);
    assert_eq!(revoked["state"], "refused");
    let later = kit.refused("search_memory", &kit.search("orbit"), |_, _| {});
    assert_eq!(later["state"], "refused");
}

#[test]
fn kit_piece() {
    let mut kit = Kit::new();
    served(&kit);
    check_launch(&kit);
    check_profile(&kit);
    check_frame(&kit);
    check_control(&kit);
    check_policy(&kit);
    check_search(&kit);
    check_paths(&kit);
    check_readers(&kit);
    check_audits_taken(&kit);
    check_notes(&mut kit);
    changed_during_go(&mut kit);
    revoked_during_go(&kit);
}
