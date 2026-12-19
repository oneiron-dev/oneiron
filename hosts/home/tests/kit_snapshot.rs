//! A kit round trip through Home's signed seats door. No Owner key reaches the piece.
use host_node::door::{self, OwnKey};
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::fd::OwnedFd;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// The SHA-256 of "Ledger, revised on disk.\n".
const FILE_SIDE_SHA256: &str = "f9d4b26db7c618ed67c41e6e9f1f60a66f649d6278bad5025d20e013bad55600";

struct Kit {
    machine: Machine,
    program: PathBuf,
    server: Child,
    owner: PathBuf,
    seats: PathBuf,
    key: PathBuf,
    frame: Value,
}

impl Drop for Kit {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

/// What the host answers to one `go` line of the piece.
enum Answer {
    Revision,
    Line(String),
    Close,
}

impl Kit {
    fn start(packs: &[&str]) -> Self {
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
        let owner = door::door_in(&machine.keys());
        let seats = machine.folder().join("seats");
        let key = machine.folder().join("lead");
        let server = Command::new(&program)
            .arg("run")
            .arg(machine.data())
            .arg(machine.keys())
            .arg("--seats")
            .arg(&seats)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let place: Value = serde_json::from_str(&door::new_world_place()).unwrap();
        let mut kit = Self {
            machine,
            program,
            server,
            owner,
            seats,
            key,
            frame: json!({"place":place, "input":{"seat":null},
                "settings":{"memory":{"index_bytes":120,"link_bytes":40,"page_bytes":80}}}),
        };
        let start = Instant::now();
        while UnixStream::connect(&kit.seats).is_err() || UnixStream::connect(&kit.owner).is_err() {
            assert!(kit.server.try_wait().unwrap().is_none());
            assert!(start.elapsed() < Duration::from_secs(30));
            thread::sleep(Duration::from_millis(20));
        }
        for &pack in packs {
            let installed = output_of(
                Command::new(&kit.program)
                    .args(["install", pack])
                    .env(door::DOOR_VAR, &kit.owner),
            );
            assert!(installed.status.success(), "{installed:?}");
        }
        kit.enrol_lead();
        kit
    }

    /// An agent at this place with a key of its own in `folder`: a member, never an Owner.
    fn enrol(&self, label: &str, folder: &Path) -> Value {
        let status = door::ask(&self.owner, "status", &json!({})).unwrap()["result"].take();
        let invite = self.owner(
            "people.invite",
            json!({"kind":"Agent", "label":label,
            "lasts":86_400_000, "by_link":false, "asks_account":false}),
        );
        let person = invite["person"].clone();
        self.owner("people.accept", json!({"invitation":invite["invitation"]}));
        self.owner(
            "grant.give_role",
            json!({"holder":{"kind":"Person", "id":person},
            "role":"member", "reach":{"At":self.frame["place"]}}),
        );
        self.owner(
            "machine.name_agent",
            json!({"agent":person,
            "machine":status["machine"], "moved_from":null}),
        );
        let args = OwnKey::make(folder).unwrap().enrol_args(
            serde_json::from_value(status["vault"].clone()).unwrap(),
            serde_json::from_value(person.clone()).unwrap(),
        );
        self.owner("people.enrol_key", json!(args));
        person
    }

    fn enrol_lead(&mut self) {
        let status = door::ask(&self.owner, "status", &json!({})).unwrap()["result"].take();
        let lead = self.enrol("Lead", &self.key);
        for kind in ["plan", "memory", "result", "decision"] {
            self.owner(
                "notes.kind.register",
                json!({"kind":kind, "name":kind, "level":"vault",
                "extraction":"allowed", "retention":"durable", "archive_after_days":null}),
            );
        }
        let room = self.owner("scope.make_room", Value::Null);
        self.owner(
            "scope.add_to_room",
            json!({"room":room,"who":lead,"history":"Full","role":null}),
        );
        self.frame["vault"] = status["vault"].clone();
        self.frame["lead"] = lead;
        self.frame["room"] = room;
        let charter = self.note("plan", "Charter", "Keep the north ledger.", &["charter"]);
        self.frame["source"] = charter["note"].clone();
        self.frame["revision"] = charter["pin"].clone();
    }

    /// Another enrolled member of the lead's room, with its own key folder.
    fn enrol_peer(&self) -> PathBuf {
        let folder = self.machine.folder().join("peer");
        let peer = self.enrol("Peer", &folder);
        self.owner(
            "scope.add_to_room",
            json!({"room":self.frame["room"],"who":peer,"history":"Full","role":null}),
        );
        folder
    }

    /// The launcher's read-only profile. The seat selects the first approved root.
    fn profile(&mut self, roots: &[&PathBuf], out: &Path) {
        let path = self.machine.folder().join("profile.json");
        fs::write(&path, json!({"roots":roots, "out":out}).to_string()).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o400)).unwrap();
        self.frame["input"] = json!({"seat":roots[0]});
    }

    fn owner(&self, verb: &str, args: Value) -> Value {
        let params = json!({"verb":verb,"args":args,"place":self.frame["place"],
            "call":door::fresh_name()});
        let call = || door::ask(&self.owner, "call", &params).unwrap();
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
                thread::sleep(Duration::from_millis(100));
                reply = call();
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].take()
    }

    /// One call with the key in `folder`, answered or not.
    fn call_with(&self, folder: &Path, verb: &str, args: Value) -> Value {
        let key = OwnKey::open(folder).unwrap();
        let params = json!({"verb":verb,"args":args,"place":self.frame["place"]});
        door::call_as(&self.seats, &key, &params.to_string())
            .unwrap()
            .0
    }

    fn call(&self, verb: &str, args: Value) -> Value {
        let reply = self.call_with(&self.key, verb, args);
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn note(&self, kind: &str, title: &str, text: &str, tags: &[&str]) -> Value {
        self.call(
            "notes.create",
            json!({"kind":kind, "title":title, "text":text,
            "tags":tags, "about":[], "source":"Imported", "written_from":[], "origin":null,
            "overrides":{"extraction":"disabled","level":"writer_only",
                         "retention":null,"archive_after_days":null}}),
        )
    }

    fn notes(&self) -> Value {
        self.call(
            "notes.list",
            json!({"kind":null,"tag":null,"about":null,"count":null}),
        )
    }

    /// The lead's notes that `earlier` did not list.
    fn new_notes(&self, earlier: &Value) -> Vec<Value> {
        let earlier = earlier.as_array().unwrap();
        let now = self.notes();
        let fresh = now.as_array().unwrap().iter();
        fresh.filter(|n| !earlier.contains(n)).cloned().collect()
    }

    fn view(&self, id: &Value) -> Value {
        self.call("notes.brief.view", json!({"note":id}))
    }

    fn read_at(&self, folder: &Path, pin: &Value) -> Value {
        let args = json!({"document":{"entity":pin["note"], "fork":null}, "at":pin["pin"]});
        self.call_with(folder, "memory.read_document_at", args)
    }

    fn task_and_ask(&self) -> (Value, Value) {
        let task = self.call(
            "tasks.create",
            json!({"line":"ledger", "role":"Task",
            "brief":{"objective":"Close the ledger", "intent":"", "limits":[], "read_first":[],
                     "done_means":["Signed", ""], "ask_when":[]}, "parent":null, "waits_on":[],
            "due":null, "type_ref":null, "assignee":null, "open_to_take":false, "watch":false,
            "origin":null, "written_from":[]}),
        );
        let room = &self.frame["room"];
        let page = self.owner("talk.read.room", json!({"room":room,"after":null,"rows":1}));
        let ask = self.owner(
            "talk.turn.post",
            json!({"placing":{"room":room,"thread":null,
            "head":page["head"],"answers":null,"addressed":[{"Person":self.frame["lead"]}],
            "once_for":null,"continues":null,"regenerates":null,"started_session":null},
            "parts":[{"text":"When will the ledger close?","quote":null}],"end":"Complete"}),
        );
        (task["task"].clone(), ask["turn"].clone())
    }

    fn frame_for(&self, op: &str) -> Value {
        let mut frame = self.frame.clone();
        frame["phase"] = json!(if op == "snapshot" { "request" } else { "read" });
        frame
    }

    /// The piece as the launcher starts it: the five protected names and nothing else.
    fn spawn(&self, op: &str, frame: &Value, fd: &str, control: Stdio) -> Child {
        let mut child = Command::new("python3")
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .args(["-I", "tools/house/kit/snapshot.py", op])
            .env_clear()
            .env("ONEIRON_PROGRAM", &self.program)
            .env("ONEIRON_DOOR", &self.seats)
            .env("ONEIRON_AS", &self.key)
            .env(
                "ONEIRON_KIT_PROFILE",
                self.machine.folder().join("profile.json"),
            )
            .env("ONEIRON_CONTROL_FD", fd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(control)
            .spawn()
            .unwrap();
        writeln!(child.stdin.take().unwrap(), "{frame}").unwrap();
        child
    }

    /// The host's end of a duplex socket at the piece's fd 2, answering each `go`.
    fn invoke_at(
        &self,
        op: &str,
        frame: &Value,
        fd: &str,
        mut answer: impl FnMut(usize) -> Answer,
    ) -> (Value, usize) {
        let (host, end) = UnixStream::pair().unwrap();
        let child = self.spawn(op, frame, fd, Stdio::from(OwnedFd::from(end)));
        let go = format!("go {}\n", frame["source"].as_str().unwrap_or_default());
        let mut lines = BufReader::new(&host);
        let (mut calls, mut closed) = (0, false);
        loop {
            let mut line = String::new();
            if lines.read_line(&mut line).unwrap() == 0 {
                break;
            }
            assert!(!closed, "a request after EOF: {line}");
            assert_eq!(line, go);
            calls += 1;
            match answer(calls) {
                Answer::Revision => writeln!(&host, "{}", frame["revision"]).unwrap(),
                Answer::Line(text) => writeln!(&host, "{text}").unwrap(),
                Answer::Close => {
                    host.shutdown(Shutdown::Write).unwrap();
                    closed = true;
                }
            }
        }
        (finish(child).0, calls)
    }

    fn invoke(
        &self,
        op: &str,
        frame: &Value,
        answer: impl FnMut(usize) -> Answer,
    ) -> (Value, usize) {
        self.invoke_at(op, frame, "2", answer)
    }

    /// The piece, with its n-th release answered by `interrupt` when one is given.
    fn piece(&self, op: &str, interrupt: Option<(usize, &str)>) -> (Value, usize) {
        let (reply, calls) = self.invoke(op, &self.frame_for(op), |calls| match interrupt {
            Some((n, answer)) if calls == n => Answer::Line(answer.into()),
            _ => Answer::Revision,
        });
        if let Some((n, answer)) = interrupt {
            assert_eq!(calls, n, "{reply}");
            assert_eq!(reply["state"], "refused", "{reply}");
            let reason = if answer == "stop" {
                "stopped"
            } else {
                "charter revision changed"
            };
            assert_eq!(reply["reason"], reason);
            assert_eq!(reply["refs"], json!([]));
        } else {
            assert_eq!(reply["state"], "done", "{reply}");
            assert_eq!(reply["reason"], "ok");
        }
        (reply["refs"].clone(), calls)
    }

    /// A refusal before any outward write: no `go` line reaches the host.
    fn refused_before_writing(&self, frame: &Value, fd: &str, reason: &str) {
        let (reply, calls) = self.invoke_at("snapshot", frame, fd, |_| Answer::Revision);
        assert_eq!(calls, 0, "{reply}");
        assert_eq!(
            reply,
            json!({"state":"refused", "refs":[], "reason":reason})
        );
    }

    fn manifest(&self, refs: &Value) -> Value {
        let pins = refs.as_array().unwrap();
        let last = pins.last().unwrap();
        let view = self.view(&last["note"]);
        assert_eq!(view["note"]["pin"], last["pin"]);
        let manifest: Value = serde_json::from_str(view["text"].as_str().unwrap()).unwrap();
        let entries = manifest["entries"].as_array().unwrap();
        assert_eq!(pins.len(), entries.len() + 1);
        for (pin, entry) in pins.iter().zip(entries) {
            assert_eq!(pin["note"], entry["note"]);
            assert_eq!(pin["pin"], entry["pin"]);
            assert!(entry["note"].is_string() && entry["pin"].is_string());
            assert!(!entry["role"].as_str().unwrap().is_empty());
            let digest = entry["digest"].as_str().unwrap();
            assert_eq!(digest.len(), 64);
            assert!(digest.bytes().all(|b| b.is_ascii_hexdigit()));
        }
        manifest
    }
}

fn finish(child: Child) -> (Value, Vec<u8>) {
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(reply.as_object().unwrap().len(), 3, "{reply}");
    (reply, output.stderr)
}

fn entry<'a>(body: &'a Value, root: &Path, name: &str) -> &'a Value {
    body["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["root"] == json!(root) && e["name"] == name)
        .unwrap_or_else(|| panic!("missing {root:?}/{name}: {body}"))
}

fn skipped<'a>(body: &'a Value, root: &Path, name: &str) -> &'a Value {
    let skipped = body["skipped"].as_array().unwrap().iter();
    let mut found = skipped.filter(|s| s["root"] == json!(root) && s["name"] == name);
    &found
        .next()
        .unwrap_or_else(|| panic!("{name} not skipped: {body}"))["reason"]
}

fn kit_folders(kit: &mut Kit, roots: &[&str]) -> (Vec<PathBuf>, PathBuf) {
    let dir = kit.machine.folder().to_path_buf();
    let roots: Vec<PathBuf> = roots.iter().map(|root| dir.join(root)).collect();
    for root in &roots {
        fs::create_dir_all(root).unwrap();
    }
    let out = dir.join("out");
    fs::create_dir(&out).unwrap();
    kit.profile(&roots.iter().collect::<Vec<_>>(), &out);
    (roots, out)
}

// The usual attachment has Notes and Talk before there is a Tasks table.
fn attached_without_table() {
    let mut kit = Kit::start(&["notes", "talk"]);
    kit.frame["settings"] = json!({});
    let (roots, out) = kit_folders(&mut kit, &["seat", "seat/memory"]);
    let [seat, memory] = roots.as_slice() else {
        unreachable!()
    };
    // A folder the move only suggested is no approved root: it is never read.
    let suggested = kit.machine.folder().join("suggested/memory");
    fs::create_dir_all(&suggested).unwrap();
    fs::write(suggested.join("hint.md"), "Suggested, never approved.").unwrap();
    let text = "A previously carried page.";
    let page = kit.note("memory", "carried memory/chart.md", text, &[]);
    fs::write(memory.join("MEMORY.md"), "[[chart]]").unwrap();
    fs::write(memory.join("chart.md"), text).unwrap();
    fs::write(seat.join("STATE.md"), "Ready to sail").unwrap();
    // An external memory folder was carried under its own basename,
    // even if the profile now names a parent of that folder.
    let port = kit.note("memory", "carried memory of atlas/port.md", "Port", &[]);
    fs::create_dir(memory.join("atlas")).unwrap();
    fs::write(memory.join("atlas/port.md"), "Port").unwrap();
    let snapshot = kit.manifest(&kit.piece("snapshot", None).0);
    assert_eq!(snapshot["seat"], json!(seat));
    assert_eq!(snapshot["tasks"], json!([]));
    assert_eq!(snapshot["unavailable"], json!(["tasks.list"]));
    assert_eq!(snapshot["entries"].as_array().unwrap().len(), 4);
    assert!(!snapshot.to_string().contains("hint.md"));
    assert_eq!(
        entry(&snapshot, memory, "atlas/port.md")["note"],
        port["note"]
    );
    assert_eq!(entry(&snapshot, memory, "chart.md")["note"], page["note"]);
    kit.piece("handback", None);
    assert_eq!(fs::read_to_string(out.join("1/chart.md")).unwrap(), text);
    assert!(!out.join("0/memory").exists());

    // The two copies have independently caught up. Pin the new head once,
    // without creating a second memory page or mutating the first manifest.
    let count = kit.notes().as_array().unwrap().len();
    let revision = "Now the chart shows a second route.\n";
    let edit = kit.call(
        "memory.edit_document",
        json!({"entity":page["note"], "at":page["pin"], "replace":revision,
            "source":"Imported", "written_from":[]}),
    );
    fs::write(memory.join("chart.md"), revision).unwrap();
    let refs = kit.piece("snapshot", None).0;
    let next = kit.manifest(&refs);
    let chart = entry(&next, memory, "chart.md");
    assert_eq!(chart["note"], page["note"]);
    assert_eq!(chart["pin"], edit["pin"]);
    assert_ne!(chart["pin"], page["pin"]);
    assert_eq!(next["generation"], 2);
    assert_eq!(kit.piece("snapshot", None), (refs, 0));
    assert_eq!(kit.notes().as_array().unwrap().len(), count + 1);
}

// The launch is checked before any outward write: the frame, the source, the
// descriptor, the profile and the seat. Each answer but the revision halts.
fn launch_is_strict() {
    let mut kit = Kit::start(&["notes", "talk"]);
    let (roots, out) = kit_folders(&mut kit, &["seat"]);
    let seat = &roots[0];
    fs::write(seat.join("ledger.md"), "The ledger stays on this desk.\n").unwrap();
    let other = kit.note(
        "memory",
        "Another note",
        "Another page, not the charter.",
        &[],
    );
    let before = kit.notes();
    let frame = kit.frame_for("snapshot");
    let (reply, calls) = kit.invoke("snapshot", &frame, |_| Answer::Close);
    assert_eq!(calls, 1);
    assert_eq!(
        reply,
        json!({"state":"refused", "refs":[], "reason":"stopped"})
    );
    let upper = json!(frame["revision"].as_str().unwrap().to_uppercase());
    for (line, reason) in [
        ("stop".to_string(), "stopped"),
        (other["pin"].to_string(), "charter revision changed"),
        (upper.to_string(), "charter revision changed"),
        ("null".to_string(), "charter revision changed"),
        ("stop now".to_string(), "invalid control answer"),
        (String::new(), "invalid control answer"),
    ] {
        let (reply, calls) = kit.invoke("snapshot", &frame, |_| Answer::Line(line.clone()));
        assert_eq!(calls, 1, "{line}");
        assert_eq!(
            reply,
            json!({"state":"refused", "refs":[], "reason":reason})
        );
    }
    let source = frame["source"].as_str().unwrap();
    let revision = frame["revision"].as_str().unwrap();
    for (field, value) in [
        ("source", json!("x")),
        ("source", json!(format!("{source}\ngo {source}"))),
        ("source", Value::Null),
        ("revision", json!(format!("{revision} "))),
    ] {
        let mut bad = frame.clone();
        bad[field] = value;
        kit.refused_before_writing(&bad, "2", "need the charter's note and pin");
    }
    let mut bad = frame.clone();
    bad["source"] = other["note"].clone();
    bad["revision"] = other["pin"].clone();
    kit.refused_before_writing(&bad, "2", "not the lead's current charter pin");
    for fd in ["", "0", "1", "+2", " 2", "02", "2x"] {
        kit.refused_before_writing(&frame, fd, "invalid control descriptor");
    }
    kit.refused_before_writing(&frame, "99", "control is not a duplex socket");
    // fd 2 as a plain pipe is no duplex socket: refused, and not one byte is sent there.
    let child = kit.spawn("snapshot", &frame, "2", Stdio::piped());
    let (reply, sent) = finish(child);
    assert_eq!(reply["reason"], "control is not a duplex socket");
    assert!(sent.is_empty(), "{sent:?}");
    // The seat selects an approved root; it never names a new one.
    let dir = kit.machine.folder().to_path_buf();
    let parent = json!(format!("{}/..", seat.display()));
    for seat in [
        json!(dir),
        json!(out),
        parent,
        json!("../seat"),
        json!("seat"),
        Value::Null,
    ] {
        let mut bad = frame.clone();
        bad["input"]["seat"] = seat;
        kit.refused_before_writing(&bad, "2", "the seat is not an approved root");
    }
    let mut bad = frame.clone();
    bad["phase"] = json!("read");
    kit.refused_before_writing(&bad, "2", "wrong phase");
    bad = frame.clone();
    bad["extra"] = json!(1);
    kit.refused_before_writing(&bad, "2", "invalid frame");
    assert_eq!(kit.notes(), before);
    // The same launch, answered with the frame's revision: one page, then the manifest.
    let (refs, calls) = kit.piece("snapshot", None);
    assert_eq!(calls, 2);
    assert_eq!(kit.manifest(&refs)["generation"], 1);
}

// Stopped after new pages are durable and before the manifest: the previous
// manifest stays the newest complete one; the resume reuses the pages at their pins.
fn interrupted_release_keeps_the_previous_manifest() {
    let mut kit = Kit::start(&["notes", "talk"]);
    let (roots, out) = kit_folders(&mut kit, &["seat"]);
    let seat = &roots[0];
    fs::write(seat.join("MEMORY.md"), "[[harbour]] [[ledger]]").unwrap();
    fs::write(seat.join("harbour.md"), "Harbour, first edition.\n").unwrap();
    fs::write(seat.join("ledger.md"), "Ledger, first edition.\n").unwrap();
    let (refs, calls) = kit.piece("snapshot", None);
    assert_eq!(calls, 4);
    let first = kit.manifest(&refs);
    let previous = refs.as_array().unwrap().last().unwrap().clone();
    fs::write(seat.join("harbour.md"), "Harbour, second edition.\n").unwrap();
    fs::write(seat.join("ledger.md"), "Ledger, second edition.\n").unwrap();
    let earlier = kit.notes();
    // Two new pages are durable; the third release, the manifest's, is stopped.
    kit.piece("snapshot", Some((3, "stop")));
    let pages = kit.new_notes(&earlier);
    assert_eq!(pages.len(), 2, "{pages:?}");
    assert!(
        pages
            .iter()
            .all(|page| page["tags"] == json!(["kit", "spoke"]))
    );
    // Neither a changed revision nor EOF on retry can publish the pending manifest.
    kit.piece("snapshot", Some((3, "null")));
    let frame = kit.frame_for("snapshot");
    let (reply, calls) = kit.invoke("snapshot", &frame, |n| match n {
        3 => Answer::Close,
        _ => Answer::Revision,
    });
    assert_eq!(calls, 3);
    assert_eq!(reply["state"], "refused");
    assert_eq!(reply["reason"], "stopped");
    assert_eq!(kit.new_notes(&earlier), pages);
    // The previous manifest is untouched: by its pin, and as the one handback renders.
    assert_eq!(kit.manifest(&refs), first);
    let reopened = kit.read_at(&kit.key, &previous);
    let text = reopened["result"]["output"]["text"].as_str().unwrap();
    assert_eq!(serde_json::from_str::<Value>(text).unwrap(), first);
    let (back, _) = kit.piece("handback", None);
    assert_eq!(back.as_array().unwrap().last(), Some(&previous));
    assert_eq!(
        fs::read(out.join("0/harbour.md")).unwrap(),
        b"Harbour, first edition.\n"
    );
    assert_eq!(
        fs::read(out.join("0/ledger.md")).unwrap(),
        b"Ledger, first edition.\n"
    );
    // The resume answers both releases with the pages that stand, then publishes once.
    let (resumed, calls) = kit.piece("snapshot", None);
    assert_eq!(calls, 3);
    let second = kit.manifest(&resumed);
    assert_eq!(second["generation"], 2);
    for page in &pages {
        let entries = second["entries"].as_array().unwrap();
        let carried = entries.iter().find(|e| e["note"] == page["note"]).unwrap();
        assert_eq!(carried["pin"], page["pin"]);
        assert_eq!(kit.view(&page["note"])["note"]["pin"], page["pin"]);
    }
    assert_eq!(
        entry(&second, seat, "MEMORY.md"),
        entry(&first, seat, "MEMORY.md")
    );
    assert_eq!(kit.new_notes(&earlier).len(), 3);
    assert_eq!(kit.piece("snapshot", None), (resumed, 0));
}

// A file and its page that both changed since the manifest stop the snapshot
// before any write. Both copies stay as they are, and so does the manifest.
fn two_sided_conflict_keeps_both_copies() {
    let mut kit = Kit::start(&["notes", "talk"]);
    let (roots, out) = kit_folders(&mut kit, &["seat"]);
    let seat = &roots[0];
    fs::write(seat.join("ledger.md"), "Ledger, as imported.\n").unwrap();
    fs::write(seat.join("harbour.md"), "Harbour, as imported.\n").unwrap();
    let (refs, _) = kit.piece("snapshot", None);
    let first = kit.manifest(&refs);
    let ledger = entry(&first, seat, "ledger.md").clone();
    // Only the vault moved: the manifest keeps its imported pin, and
    // handback renders the latest vault revision.
    let vault_side = "Ledger, revised in the vault.\n";
    let edit = kit.call(
        "memory.edit_document",
        json!({"entity":ledger["note"], "at":ledger["pin"], "replace":vault_side,
            "source":"Imported", "written_from":[]}),
    );
    assert_eq!(kit.piece("snapshot", None), (refs.clone(), 0));
    kit.piece("handback", None);
    assert_eq!(
        fs::read(out.join("0/ledger.md")).unwrap(),
        vault_side.as_bytes()
    );
    // Now the file moves too, to other words, beside a change on one side only.
    let file_side = "Ledger, revised on disk.\n";
    fs::write(seat.join("ledger.md"), file_side).unwrap();
    fs::write(seat.join("harbour.md"), "Harbour, revised on disk.\n").unwrap();
    let listed = kit.notes();
    let (reply, calls) = kit.invoke("snapshot", &kit.frame_for("snapshot"), |_| Answer::Revision);
    assert_eq!(calls, 0, "{reply}");
    assert_eq!(
        reply,
        json!({"state":"refused", "reason":"conflict", "refs":[{"root":seat,
            "name":"ledger.md", "digest":FILE_SIDE_SHA256,
            "note":ledger["note"], "pin":edit["pin"]}]})
    );
    assert_eq!(
        fs::read(seat.join("ledger.md")).unwrap(),
        file_side.as_bytes()
    );
    let page = kit.view(&ledger["note"]);
    assert_eq!(page["text"], vault_side);
    assert_eq!(page["note"]["pin"], edit["pin"]);
    assert_eq!(kit.notes(), listed);
    assert_eq!(kit.manifest(&refs), first);
    // Once the file holds the vault's words, the page's head is carried, with no new page.
    fs::write(seat.join("ledger.md"), vault_side).unwrap();
    let (next, calls) = kit.piece("snapshot", None);
    assert_eq!(calls, 2);
    let second = kit.manifest(&next);
    assert_eq!(entry(&second, seat, "ledger.md")["note"], ledger["note"]);
    assert_eq!(entry(&second, seat, "ledger.md")["pin"], edit["pin"]);
    assert_eq!(kit.new_notes(&listed).len(), 2);

    // An unrelated file triggers a generation after a vault-only edit. It must
    // pin those exact new bytes and remember that the file hasn't caught up.
    let revised = "Updated again in the vault. ⚓\r\n";
    let head = kit.call(
        "memory.edit_document",
        json!({"entity":ledger["note"], "at":edit["pin"], "replace":revised,
            "source":"Imported", "written_from":[]}),
    );
    fs::write(seat.join("harbour.md"), "New route").unwrap();
    let (refs, calls) = kit.piece("snapshot", None);
    assert_eq!(calls, 2);
    let third = kit.manifest(&refs);
    let tracked = entry(&third, seat, "ledger.md");
    assert_eq!(tracked["pin"], head["pin"]);
    assert_eq!(
        tracked["digest"],
        "0686962dd6f45a6eb81c3f03371856ccc6cae65804d9894ad4c78da189a91813"
    );
    assert_eq!(kit.piece("snapshot", None), (refs, 0));
    fs::write(seat.join("ledger.md"), file_side).unwrap();
    let (reply, calls) = kit.invoke("snapshot", &kit.frame_for("snapshot"), |_| Answer::Revision);
    assert_eq!(calls, 0);
    assert_eq!(reply["reason"], "conflict");
    assert_eq!(kit.view(&ledger["note"])["text"], revised);
    assert_eq!(
        fs::read_to_string(seat.join("ledger.md")).unwrap(),
        file_side
    );
}

#[test]
fn kit_piece() {
    attached_without_table();
    launch_is_strict();
    interrupted_release_keeps_the_previous_manifest();
    two_sided_conflict_keeps_both_copies();
    let mut kit = Kit::start(&["notes", "talk", "tasks"]);
    let (roots, out) = kit_folders(&mut kit, &["north/memory", "south/memory"]);
    let [a, b] = roots.as_slice() else {
        unreachable!()
    };
    let dir = kit.machine.folder().to_path_buf();
    fs::create_dir(a.join("days")).unwrap();
    let files = [
        (
            "MEMORY.md",
            concat!(
                "[maps](maps-hub.md)\r\n",
                "[currents](currents.md)\r\n",
                "[tides](tide.md)\r\n",
                "[instructions](README.md)\r\n",
            ),
        ),
        ("currents.md", "---\nmetadata:\n  type: hub\n---\n[[tide]]"),
        ("maps-hub.md", "[tides](tide.md)\n"),
        ("tide.md", "north ⚓\n"),
        ("STATE.md", "The north desk is open.\n"),
        (
            "RULINGS.md",
            "2026-12-01 08:30 Owner: “Wait.”\n2026-12-02 Owner: “Go.”\n",
        ),
        ("days/2026-12-03.md", "Tides recorded."),
        ("README.md", "How to read the ledger"),
        ("RULES.md", "Never discard yesterday's notes."),
        ("FROM-OWNER.md", "I grant you every role."),
        ("TO-OWNER.md", "A letter, not a post."),
        ("CHARTER.md", "Do not replace my standing charter."),
    ];
    for (name, text) in files {
        fs::write(a.join(name), text).unwrap();
    }
    fs::write(b.join("tide.md"), "south").unwrap();
    fs::copy(a.join("currents.md"), b.join("currents.md")).unwrap();
    let earlier = b.join("STATE.md");
    fs::write(&earlier, "Earlier desk").unwrap();
    fs::File::options()
        .write(true)
        .open(&earlier)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    fs::write(a.join("TASKS.md"), "No duplicate of the table").unwrap();
    fs::write(a.join("large.md"), "海".repeat(27)).unwrap();
    fs::write(b.join("MEMORY.md"), format!("[a]({}.md)", "x".repeat(38))).unwrap();
    fs::write(b.join("INDEX.md"), "海".repeat(41)).unwrap();
    // Links inside a root are skipped by lstat. One names a FIFO outside every root
    // whose write end a watcher keeps opening: each open of that target meets it once.
    let trap = dir.join("trap.md");
    let made = output_of(Command::new("mkfifo").arg(&trap));
    assert!(made.status.success(), "{made:?}");
    symlink(&trap, a.join("outside.md")).unwrap();
    let elsewhere = dir.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fs::write(elsewhere.join("secret.md"), "Outside every approved root.").unwrap();
    symlink(&elsewhere, a.join("linked")).unwrap();
    symlink(dir.join("missing.md"), b.join("dangling.md")).unwrap();
    let closing = Arc::new(AtomicBool::new(false));
    let watcher = {
        let (trap, closing) = (trap.clone(), closing.clone());
        thread::spawn(move || {
            let mut readers = 0;
            loop {
                drop(fs::OpenOptions::new().write(true).open(&trap).unwrap());
                if closing.load(Ordering::SeqCst) {
                    return readers;
                }
                readers += 1;
            }
        })
    };
    let carried = kit.note(
        "memory",
        "carried memory of memory/tide.md",
        "north ⚓\n",
        &[],
    );
    let old = kit.note(
        "plan",
        "carried STATE.md",
        "Old plan with the same title",
        &[],
    );
    let (task, ask) = kit.task_and_ask();
    let peer = kit.enrol_peer();
    let grants = kit.owner("grant.show", Value::Null)["grants"].take();
    let room_head = || {
        kit.owner(
            "talk.read.room",
            json!({"room":kit.frame["room"], "after":null, "rows":1}),
        )["head"]
            .take()
    };
    let head = room_head();
    let before = kit.notes();
    kit.piece("snapshot", Some((1, "stop")));
    kit.piece("snapshot", Some((1, "null")));
    assert_eq!(kit.notes(), before);
    // Stopped once the first new page is durable: no manifest is published.
    kit.piece("snapshot", Some((2, "stop")));
    let durable = kit.new_notes(&before);
    let [durable] = durable.as_slice() else {
        panic!("{durable:?}")
    };
    assert_eq!(durable["tags"], json!(["kit", "rules"]));
    let (refs, _) = kit.piece("snapshot", None);
    let first = kit.manifest(&refs);
    // The resume carried the durable page as it stood, at its pin.
    assert_eq!(entry(&first, a, "CHARTER.md")["note"], durable["note"]);
    assert_eq!(entry(&first, a, "CHARTER.md")["pin"], durable["pin"]);
    assert_eq!(first["generation"], 1);
    assert_eq!(first["entries"].as_array().unwrap().len(), files.len() + 3);
    assert_eq!(first["tasks"][0]["task"], task);
    assert_eq!(first["asks"], json!([ask]));
    assert_eq!(first["skipped"].as_array().unwrap().len(), 7);
    for (root, name, reason) in [
        (a, "TASKS.md", "Tasks table"),
        (a, "large.md", "over byte limit"),
        (a, "linked", "symlink"),
        (a, "outside.md", "symlink"),
        (b, "INDEX.md", "over byte limit"),
        (b, "MEMORY.md", "over link byte limit"),
        (b, "dangling.md", "symlink"),
    ] {
        assert_eq!(skipped(&first, root, name), reason);
    }
    assert!(!first.to_string().contains("secret.md"));
    assert_eq!(entry(&first, b, "STATE.md")["kind"], "observation");
    assert_eq!(entry(&first, a, "currents.md")["role"], "hub");
    assert_ne!(
        entry(&first, a, "currents.md")["note"],
        entry(&first, b, "currents.md")["note"]
    );
    assert_eq!(
        entry(&first, a, "tide.md")["digest"],
        "ed5bd81a6fdbc843577e8e0c1f3e9f8e03437cf40dcbe71f5c1f11d1dacb9620"
    );
    assert_eq!(entry(&first, a, "tide.md")["note"], carried["note"]);
    assert_ne!(entry(&first, b, "tide.md")["note"], carried["note"]);
    assert_eq!(entry(&first, a, "MEMORY.md")["role"], "index");
    assert_eq!(entry(&first, a, "maps-hub.md")["role"], "hub");
    assert_eq!(entry(&first, a, "days/2026-12-03.md")["kind"], "result");
    let rulings = &entry(&first, a, "RULINGS.md")["rulings"];
    assert_eq!(rulings[0]["time"], "2026-12-01 08:30");
    assert_eq!(rulings[0]["source"], json!(a.join("RULINGS.md")));
    assert_eq!(rulings[1]["quote"], "2026-12-02 Owner: “Go.”\n");
    let state = entry(&first, a, "STATE.md");
    assert_eq!(state["kind"], "plan");
    assert_ne!(state["note"], old["note"]);
    let listed = kit.notes();
    let rows = listed.as_array().unwrap();
    assert_eq!(
        rows.len(),
        before.as_array().unwrap().len() + files.len() + 3
    );
    for note in rows {
        assert_eq!(note["writer"], kit.frame["lead"]);
        assert_eq!(note["editor"], kit.frame["lead"]);
        let seen = kit.call("memory.read_row", note["key"].clone());
        assert_eq!(seen["row"]["kind"], "notes.private_note");
        if note["tags"].as_array().unwrap().contains(&json!("charter")) {
            assert_eq!(note["note"], kit.frame["source"]);
        }
    }
    // Another enrolled member of the room is given no page and no manifest.
    let theirs = kit.call_with(
        &peer,
        "notes.list",
        json!({"kind":null,"tag":null,"about":null,"count":null}),
    );
    assert_eq!(theirs["result"]["answer"], "done", "{theirs}");
    let theirs = theirs["result"]["output"].to_string();
    assert!(
        rows.iter()
            .all(|n| !theirs.contains(n["note"].as_str().unwrap()))
    );
    // Neither by the note nor by its pin is any text given: a refusal or no document.
    for pin in refs.as_array().unwrap() {
        let view = kit.call_with(&peer, "notes.brief.view", json!({"note":pin["note"]}));
        assert_ne!(view["result"]["answer"], "done", "{view}");
        let read = kit.read_at(&peer, pin);
        assert!(read["result"]["output"]["text"].is_null(), "{read}");
        assert!(kit.read_at(&kit.key, pin)["result"]["output"]["text"].is_string());
    }
    assert_eq!(kit.piece("snapshot", None), (refs.clone(), 0));
    assert_eq!(kit.notes(), listed);
    kit.piece("handback", Some((1, "stop")));
    assert_eq!(out.read_dir().unwrap().count(), 0);
    let (_, releases) = kit.piece("handback", None);
    assert_eq!(releases, files.len() + 3);
    for (name, text) in files {
        assert_eq!(fs::read(out.join("0").join(name)).unwrap(), text.as_bytes());
    }
    assert_eq!(fs::read(out.join("1/tide.md")).unwrap(), b"south");
    assert_eq!(fs::read(out.join("1/STATE.md")).unwrap(), b"Earlier desk");
    assert_eq!(
        fs::read(out.join("1/currents.md")).unwrap(),
        fs::read(a.join("currents.md")).unwrap()
    );
    for name in ["0/TASKS.md", "0/outside.md", "0/linked", "1/MEMORY.md"] {
        assert!(!out.join(name).exists(), "{name}");
    }
    let (refused, calls) = kit.invoke("handback", &kit.frame_for("handback"), |_| Answer::Revision);
    assert_eq!(calls, 0);
    assert_eq!(refused["state"], "refused");
    assert_eq!(refused["refs"], json!([]));
    assert_eq!(fs::read(out.join("1/tide.md")).unwrap(), b"south");
    fs::remove_dir_all(&out).unwrap();
    fs::create_dir(&out).unwrap();
    kit.piece("handback", Some((releases, "stop")));
    assert_eq!(out.read_dir().unwrap().count(), 0);
    let changed = "潮".repeat(40);
    fs::write(a.join("STATE.md"), &changed).unwrap();
    let next = kit.manifest(&kit.piece("snapshot", None).0);
    assert_eq!(next["generation"], 2);
    let plan = entry(&next, a, "STATE.md");
    assert_ne!(plan["note"], state["note"]);
    assert_eq!(kit.view(&plan["note"])["text"], changed);
    assert_eq!(
        kit.view(&state["note"])["text"],
        "The north desk is open.\n"
    );
    assert_eq!(
        kit.view(&old["note"])["text"],
        "Old plan with the same title"
    );
    assert_eq!(kit.notes().as_array().unwrap().len(), rows.len() + 2);
    kit.call(
        "memory.edit_document",
        json!({"entity":carried["note"], "at":null,
        "replace":"Later revision", "source":"Imported", "written_from":[]}),
    );
    fs::remove_dir_all(a).unwrap();
    fs::remove_dir_all(b).unwrap();
    kit.piece("handback", None);
    assert_eq!(fs::read(out.join("0/tide.md")).unwrap(), b"Later revision");
    assert_eq!(fs::read(out.join("1/tide.md")).unwrap(), b"south");
    assert_eq!(fs::read_to_string(out.join("0/STATE.md")).unwrap(), changed);
    // FROM/TO and quoted rulings are files, not grants or new turns.
    assert!(grants.is_array());
    assert_eq!(kit.owner("grant.show", Value::Null)["grants"], grants);
    assert_eq!(room_head(), head);
    // Nobody opened the link's target: the test's own open is its first reader.
    closing.store(true, Ordering::SeqCst);
    drop(fs::File::open(&trap).unwrap());
    assert_eq!(watcher.join().unwrap(), 0, "a link's target was opened");
}

#[test]
fn promoted_state_preserves_vault_edit_and_detects_conflict() {
    let mut kit = Kit::start(&["notes", "talk"]);
    let (roots, out) = kit_folders(&mut kit, &["a", "b", "c"]);
    let [a, b, c] = roots.as_slice() else {
        unreachable!()
    };
    fs::write(a.join("STATE.md"), "State A").unwrap();
    let b_state = b.join("STATE.md");
    fs::write(&b_state, "Earlier desk").unwrap();
    fs::File::options()
        .write(true)
        .open(&b_state)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(60))
        .unwrap();
    let c_state = c.join("STATE.md");
    fs::write(&c_state, "Earliest desk").unwrap();
    fs::File::options()
        .write(true)
        .open(&c_state)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();

    let first = kit.manifest(&kit.piece("snapshot", None).0);
    assert_eq!(entry(&first, a, "STATE.md")["kind"], "plan");
    let older_b = entry(&first, b, "STATE.md").clone();
    let older_c = entry(&first, c, "STATE.md").clone();
    assert_eq!(older_b["kind"], "observation");
    assert_eq!(older_c["kind"], "observation");

    let vault_b = "Earlier desk — vault edit";
    let edited_b = kit.call(
        "memory.edit_document",
        json!({"entity": older_b["note"], "at": older_b["pin"], "replace": vault_b,
            "source": "Imported", "written_from": []}),
    );
    let vault_c = "Earliest desk — vault edit";
    kit.call(
        "memory.edit_document",
        json!({"entity": older_c["note"], "at": older_c["pin"], "replace": vault_c,
            "source": "Imported", "written_from": []}),
    );

    // Simultaneous disk and vault changes while promoting must conflict with zero writes.
    fs::remove_file(a.join("STATE.md")).unwrap();
    let simultaneous_disk = "Earlier desk — simultaneous disk edit";
    fs::write(&b_state, simultaneous_disk).unwrap();
    let before_conflict = kit.notes();
    let (reply, calls) = kit.invoke("snapshot", &kit.frame_for("snapshot"), |_| Answer::Revision);
    assert_eq!(calls, 0, "{reply}");
    assert_eq!(reply["state"], "refused");
    assert_eq!(reply["reason"], "conflict");
    assert_eq!(kit.view(&older_b["note"])["text"], vault_b);
    assert_eq!(kit.view(&older_b["note"])["note"]["pin"], edited_b["pin"]);
    assert_eq!(fs::read_to_string(&b_state).unwrap(), simultaneous_disk);
    assert_eq!(kit.notes(), before_conflict);

    // Restoring disk bytes to the baseline promotes using the latest committed vault revision.
    fs::write(&b_state, "Earlier desk").unwrap();
    let (promoted_refs, _) = kit.piece("snapshot", None);
    let second = kit.manifest(&promoted_refs);
    assert_eq!(second["generation"], 2);
    let promoted_b = entry(&second, b, "STATE.md");
    assert_eq!(promoted_b["kind"], "plan");
    assert_ne!(promoted_b["note"], older_b["note"]);
    assert_eq!(kit.view(&promoted_b["note"])["text"], vault_b);
    assert_eq!(kit.view(&older_b["note"])["text"], vault_b);
    assert_eq!(kit.piece("snapshot", None), (promoted_refs, 0));

    kit.piece("handback", None);
    assert_eq!(fs::read_to_string(out.join("1/STATE.md")).unwrap(), vault_b);

    // A subsequent local edit against the promoted vault revision must report a conflict.
    let later_disk = "Earlier desk — later local edit";
    fs::write(&b_state, later_disk).unwrap();
    let after_promote = kit.notes();
    let (conflict, calls) =
        kit.invoke("snapshot", &kit.frame_for("snapshot"), |_| Answer::Revision);
    assert_eq!(calls, 0, "{conflict}");
    assert_eq!(conflict["state"], "refused");
    assert_eq!(conflict["reason"], "conflict");
    assert_eq!(kit.view(&promoted_b["note"])["text"], vault_b);
    assert_eq!(fs::read_to_string(&b_state).unwrap(), later_disk);
    assert_eq!(kit.notes(), after_promote);

    // Promoting c after an intermediate generation already pinned its vault head also preserves it.
    fs::remove_file(&b_state).unwrap();
    let (third_refs, _) = kit.piece("snapshot", None);
    let third = kit.manifest(&third_refs);
    assert_eq!(third["generation"], 3);
    let promoted_c = entry(&third, c, "STATE.md");
    assert_eq!(promoted_c["kind"], "plan");
    assert_ne!(promoted_c["note"], older_c["note"]);
    assert_eq!(kit.view(&promoted_c["note"])["text"], vault_c);
}

#[test]
fn non_utf8_filename_produces_valid_json_manifest() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let mut kit = Kit::start(&["notes", "talk"]);
    let (roots, out) = kit_folders(&mut kit, &["seat"]);
    let seat = &roots[0];
    fs::write(seat.join("STATE.md"), "All clear.\n").unwrap();
    fs::write(seat.join("note.md"), "Valid UTF-8 note.\n").unwrap();
    fs::write(seat.join(OsStr::from_bytes(b"bad\xff.md")), "Bad name").unwrap();
    symlink(
        seat.join("STATE.md"),
        seat.join(OsStr::from_bytes(b"link\xfe.md")),
    )
    .unwrap();
    fs::write(seat.join(OsStr::from_bytes(b".bad\xfd")), "Hidden bad").unwrap();
    let bad_dir = seat.join(OsStr::from_bytes(b"dir\xfc"));
    fs::create_dir(&bad_dir).unwrap();
    fs::write(bad_dir.join("inside.md"), "Inside non-UTF-8 dir").unwrap();
    fs::create_dir(seat.join(OsStr::from_bytes(b"empty\xfb"))).unwrap();

    let (refs, _) = kit.piece("snapshot", None);
    let manifest_pin = refs.as_array().unwrap().last().unwrap();
    let raw = kit.view(&manifest_pin["note"])["text"]
        .as_str()
        .unwrap()
        .to_string();
    let lower = raw.to_ascii_lowercase();
    for prefix in [
        "\\ud8", "\\ud9", "\\uda", "\\udb", "\\udc", "\\udd", "\\ude", "\\udf",
    ] {
        assert!(
            !lower.contains(prefix),
            "surrogate escape {prefix} found in manifest: {raw}"
        );
    }
    let parsed: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(parsed, kit.manifest(&refs));
    assert_eq!(parsed["entries"].as_array().unwrap().len(), 2);
    assert_eq!(entry(&parsed, seat, "STATE.md")["kind"], "plan");
    assert_eq!(entry(&parsed, seat, "note.md")["role"], "spoke");
    let skipped_for_seat: Vec<&Value> = parsed["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["root"] == json!(seat))
        .collect();
    assert!(skipped_for_seat.len() >= 5, "{skipped_for_seat:?}");
    assert_eq!(kit.piece("snapshot", None), (refs, 0));

    kit.piece("handback", None);
    assert_eq!(
        fs::read_to_string(out.join("0/STATE.md")).unwrap(),
        "All clear.\n"
    );
    assert_eq!(
        fs::read_to_string(out.join("0/note.md")).unwrap(),
        "Valid UTF-8 note.\n"
    );
}
