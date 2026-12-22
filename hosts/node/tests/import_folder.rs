//! `host-node import <harness> <folder>` (row owner-imports-a-folder-of-sessions): the Owner's history with a harness,
//! sent log by log through the door's `import.session`. Each test runs the real program. A recording door stands in
//! for the import that lands the sessions; the install that comes before it is proved at a real host's door.

use core_base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::forms::FormWalker;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    GrantAsked, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version,
};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use host_node::door::ask;
use host_node::forms::Forms;
use host_node::{Host, Opening};
use proofs_host::output_of;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_host-node");

/// Words of the logs that no output of the program may hold.
const SAID: &str = "quince-jam-by-the-harbour";

/// The arguments of one `import.session`: the contract's fields and no other.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sent {
    harness: String,
    native: String,
    parent: Option<String>,
    bytes: Vec<u8>,
    snapshot: Option<String>,
    offset: Option<u64>,
    total: Option<u64>,
}

impl Sent {
    fn whole(harness: &str, native: &str, parent: Option<&str>, bytes: &[u8]) -> Sent {
        Sent {
            harness: harness.into(),
            native: native.into(),
            parent: parent.map(str::to_owned),
            bytes: bytes.to_vec(),
            snapshot: None,
            offset: None,
            total: None,
        }
    }
    /// The stable id the recording door gives the session.
    fn session(&self) -> String {
        let parent = self.parent.as_deref().unwrap_or_default();
        let named = [&self.harness, parent, &self.native].join("\0");
        core_base::hex::encode(&core_base::fingerprint::file_hash(named.as_bytes())[..8])
    }
}

/// What the neighbouring service remembers from one run of the program to the next, and how a test has it answer.
#[derive(Default)]
struct Service {
    /// Every `import.session`, in the order they came.
    sent: Vec<Sent>,
    /// Every other request but the client's heartbeat.
    other: Vec<String>,
    /// The lines each session holds.
    lines: BTreeMap<String, BTreeSet<Vec<u8>>>,
    /// The pieces taken of each version of a log.
    taken: BTreeMap<String, Vec<u8>>,
    /// The sessions it refuses, in words that quote them, and those it ends the connection on.
    refuses: BTreeSet<String>,
    silent_on: BTreeSet<String>,
    /// The door goes away with this answer.
    last_answer: Option<usize>,
}

#[derive(Deserialize)]
struct Request<'a> {
    method: String,
    #[serde(borrow)]
    params: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct Call<'a> {
    verb: String,
    #[serde(borrow)]
    args: Option<&'a RawValue>,
}

impl Service {
    /// The answer to one request, `None` to end the connection without one.
    fn answer(&mut self, request: Request) -> Option<Value> {
        let params = request.params.map_or("{}", RawValue::get);
        let call: Option<Call> = serde_json::from_str(params).ok();
        let Some(call) = call.filter(|_| request.method == "call") else {
            self.other.push(request.method);
            return Some(json!({"error": {"code": -32601, "message": "no such method"}}));
        };
        if call.verb != "import.session" {
            self.other.push(call.verb);
            return Some(
                json!({"error": {"code": 1, "message": "no", "data": {"word": "gate.no_such_verb"}}}),
            );
        }
        let sent: Sent = match serde_json::from_str(call.args.map_or("null", RawValue::get)) {
            Ok(sent) => sent,
            Err(e) => {
                let data = json!({"word": "host.door_frame"});
                return Some(
                    json!({"error": {"code": -32602, "message": e.to_string(), "data": data}}),
                );
            }
        };
        self.sent.push(sent.clone());
        if self.silent_on.contains(&sent.native) {
            return None;
        }
        if self.refuses.contains(&sent.native) {
            let why = String::from_utf8_lossy(&sent.bytes).into_owned();
            let data = json!({"word": "import.input_unreadable", "why": why});
            return Some(json!({"error": {"code": 1, "message": why, "data": data}}));
        }
        Some(json!({"result": {"answer": "done", "output": self.land(&sent)}}))
    }

    /// Lands what is new, or acknowledges a piece.
    fn land(&mut self, sent: &Sent) -> Value {
        let bytes = match (&sent.snapshot, sent.offset, sent.total) {
            (None, None, None) => sent.bytes.clone(),
            (Some(snapshot), Some(offset), Some(total)) => {
                let taken = self.taken.entry(snapshot.clone()).or_default();
                if offset == taken.len() as u64 {
                    taken.extend(&sent.bytes);
                }
                if (taken.len() as u64) < total {
                    return json!({"next": taken.len()});
                }
                taken.clone()
            }
            mixed => panic!("a piece names its version, its place and the whole: {mixed:?}"),
        };
        let held = self.lines.entry(sent.session()).or_default();
        let before = held.len();
        let lines = bytes.split(|b| *b == b'\n').filter(|line| !line.is_empty());
        held.extend(lines.map(<[u8]>::to_vec));
        json!({"session": sent.session(), "added": held.len() - before})
    }
}

/// The recording door: a scratch Unix socket, and a service that outlives each run of the program and each opening.
struct RecordingDoor {
    dir: tempfile::TempDir,
    service: Arc<Mutex<Service>>,
}

impl RecordingDoor {
    fn open() -> RecordingDoor {
        let door = RecordingDoor {
            dir: tempfile::tempdir().expect("a temporary folder"),
            service: Arc::default(),
        };
        door.listen();
        door
    }

    fn at(&self) -> PathBuf {
        self.dir.path().join("door")
    }

    fn listen(&self) {
        let (at, service) = (self.at(), self.service.clone());
        let listener = UnixListener::bind(&at).expect("the scratch socket");
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (at, service) = (at.clone(), service.clone());
                std::thread::spawn(move || converse(stream, &at, &service));
            }
        });
    }

    fn service(&self) -> MutexGuard<'_, Service> {
        self.service.lock().expect("the service")
    }

    /// Every `import.session` since the last look.
    fn sent(&self) -> Vec<Sent> {
        std::mem::take(&mut self.service().sent)
    }

    fn import(&self, harness: &str, dir: &Path) -> Output {
        import(&self.at(), &[], harness, dir)
    }
}

fn converse(mut stream: UnixStream, at: &Path, service: &Mutex<Service>) {
    let lines = BufReader::new(stream.try_clone().expect("the stream")).lines();
    for line in lines.map_while(Result::ok) {
        let request: Request = serde_json::from_str(&line).expect("one JSON request a line");
        // A beat says the path is open, whatever the service is busy with.
        let answer = if request.method == "beat" {
            Some(json!({"result": {"beat": true}}))
        } else {
            let mut service = service.lock().expect("the service");
            let answer = service.answer(request);
            if service.last_answer == Some(service.sent.len()) {
                let _ = fs::remove_file(at);
            }
            answer
        };
        let Some(mut answer) = answer else {
            return;
        };
        answer["jsonrpc"] = json!("2.0");
        answer["id"] = json!(1);
        if writeln!(stream, "{answer}").is_err() {
            return;
        }
    }
}

/// The program run to its end with its door at `door`, no key of the environment lent to it.
fn import(door: &Path, by: &[&str], harness: &str, dir: &Path) -> Output {
    let mut program = Command::new(PROGRAM);
    let program = program.args(by).args(["import", harness]).arg(dir);
    output_of(program.env("ONEIRON_DOOR", door).env_remove("ONEIRON_AS"))
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// What a run said on its standard error, and its one line of JSON; no word of a log is in either.
fn said(run: &Output, code: i32) -> (Value, String) {
    let (out, err) = (text(&run.stdout), text(&run.stderr));
    assert_eq!(run.status.code(), Some(code), "{out}{err}");
    assert_eq!(out.lines().count(), 1, "one summary: {out}");
    assert!(!out.contains(SAID) && !err.contains(SAID), "{out}{err}");
    (
        serde_json::from_str(&out).expect("the summary is JSON"),
        err,
    )
}

/// Writes `bytes` at `path` under `dir`, with the folders it lies in.
fn write(dir: &Path, path: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
    let at = dir.join(path);
    fs::create_dir_all(at.parent().expect("a folder")).expect("the folders");
    fs::write(&at, bytes).expect("the file");
    at
}

/// A log of `n` lines, each a record of its own.
fn log(name: &str, n: usize) -> Vec<u8> {
    let line = |i| format!("{{\"type\":\"user\",\"uuid\":\"{name}-{i}\",\"text\":\"{SAID}\"}}\n");
    (0..n).map(line).collect::<String>().into_bytes()
}

fn folder() -> tempfile::TempDir {
    tempfile::tempdir().expect("a temporary folder")
}

/// THE CASE. A nested Claude Code folder with a main log and its helper, imported twice: the door sees each file's
/// exact bytes, its harness and its own stem, and the helper's parent session. The first run reports what the door
/// added, the second, a new process, zero for the same sessions. A line written later is the third run's one addition.
#[test]
fn a_nested_claude_code_history_is_imported_whole_and_a_second_run_adds_nothing() {
    let (door, home) = (RecordingDoor::open(), folder());
    let main = "4f1c7a52-9d0e-4b1f-8a57-2f6f0c1f7b10";
    let project = "my history/projects/-home-ann-the site";
    // Bytes no text carries: every value of a byte, a carriage return, and a last line with no end.
    let mut main_log = log("main", 2);
    main_log.extend((0..=u8::MAX).filter(|b| *b != b'\n'));
    main_log.extend(b"\r\n{\"type\":\"summary\"}");
    let helper_log = log("helper", 3);
    let main_at = write(home.path(), &format!("{project}/{main}.jsonl"), &main_log);
    let helper = format!("{project}/{main}/subagents/agent-a7c1.jsonl");
    let helper_at = write(home.path(), &helper, &helper_log);
    // The harness's other files are no session of his.
    for other in [
        "my history/history.jsonl",
        &format!("{project}/{main}/tool-results/toolu_1.jsonl"),
        &format!("{project}/{main}/subagents/agent-a7c1.meta.json"),
        &format!("{project}/memory/MEMORY.md"),
    ] {
        write(home.path(), other, log("other", 1));
    }

    let both = [
        Sent::whole("claude-code", main, None, &main_log),
        Sent::whole("claude-code", "agent-a7c1", Some(main), &helper_log),
    ];
    let sessions = both.each_ref().map(Sent::session);
    let (first, _) = said(&door.import("claude-code", home.path()), 0);
    assert_eq!(first, json!({"added": 7, "sessions": sessions}));
    assert_eq!(
        door.sent(),
        both,
        "each file's own bytes, the main log first"
    );

    let (second, _) = said(&door.import("claude-code", home.path()), 0);
    assert_eq!(second, json!({"added": 0, "sessions": sessions}));
    assert_eq!(
        door.sent(),
        both,
        "the door decides what is new, not the client"
    );

    main_log.extend(b"\n{\"type\":\"user\"}\n");
    fs::write(&main_at, &main_log).expect("the session goes on");
    let (third, _) = said(&door.import("claude-code", home.path()), 0);
    assert_eq!(third, json!({"added": 1, "sessions": sessions}));

    assert_eq!(fs::read(main_at).expect("the source stays"), main_log);
    assert_eq!(fs::read(helper_at).expect("the source stays"), helper_log);
    let other = &door.service().other;
    assert!(
        other.is_empty(),
        "an import in force needs nothing else: {other:?}"
    );
}

/// A first line of a Codex rollout: its thread, and what it came from.
fn codex(id: &str, more: Value) -> Vec<u8> {
    let mut meta = json!({"type": "session_meta", "payload": {"id": id, "cwd": "/work"}});
    let more = more.as_object().expect("fields").clone();
    meta["payload"]
        .as_object_mut()
        .expect("fields")
        .extend(more);
    format!("{meta}\n").into_bytes()
}

/// Each harness's sessions are found by its own layout, wherever in it the named folder lies, named by its own ids,
/// and sent by path with every main before its helpers and forks.
#[test]
fn each_harness_is_read_by_its_own_layout() {
    type Files = Vec<(&'static str, Vec<u8>)>;
    type Named = &'static [(&'static str, Option<&'static str>)];
    let session = || log("s", 1);
    let brain = "brain/b 1/.system_generated/logs/transcript_full.jsonl";
    let spawned = json!({"source": {"subagent": {"thread_spawn": {"parent_thread_id": "t-2"}}}});
    // A fork goes on with its parent's own first line.
    let fork = [
        codex("t-1", json!({"forked_from_id": "t-2"})),
        codex("t-2", json!({})),
    ]
    .concat();
    let cases: Vec<(&str, &str, Files, Named)> = vec![
        (
            // An older release kept a helper beside its session, whose name is in its lines.
            "claude-code",
            "",
            vec![
                (".claude/history.jsonl", session()),
                (".claude/plugins/p/projects/sample.jsonl", session()),
                (
                    ".claude/projects/-w/agent-old.jsonl",
                    b"{\"sessionId\":\"s2\"}\n".to_vec(),
                ),
                (".claude/projects/-w/s1.jsonl", session()),
                (".claude/projects/-w/s1/subagents/agent-x.jsonl", session()),
                (
                    ".claude/projects/-w/s1/subagents/flows/f/agent-y.jsonl",
                    session(),
                ),
                (
                    ".claude/projects/-w/s1/subagents/flows/f/journal.jsonl",
                    session(),
                ),
                (".claude/projects/-w/s2.jsonl", session()),
            ],
            &[
                ("s1", None),
                ("agent-x", Some("s1")),
                ("agent-y", Some("s1")),
                ("s2", None),
                ("agent-old", Some("s2")),
            ],
        ),
        (
            "claude-code",
            "s1/subagents",
            vec![("s1/subagents/agent-x.jsonl", session())],
            &[("agent-x", Some("s1"))],
        ),
        (
            "codex",
            "",
            vec![
                ("history.jsonl", session()),
                ("archived_sessions/rollout-2026-02-01-t-1.jsonl", fork),
                (
                    "sessions/2026/01/01/rollout-2026-01-01-t-2.jsonl",
                    codex("t-2", json!({})),
                ),
                (
                    "sessions/2026/01/02/rollout-2026-01-02-t-3.jsonl",
                    codex("t-3", spawned),
                ),
                (
                    "sessions/2026/01/03/rollout-2026-01-03-t-4.jsonl",
                    b"{\"type\":\"sess".to_vec(),
                ),
                (
                    "sessions/2026/01/04/rollout-old.jsonl",
                    b"{\"id\":\"t-5\"}\n".to_vec(),
                ),
            ],
            &[
                ("t-2", None),
                ("t-1", Some("t-2")),
                ("t-3", Some("t-2")),
                ("rollout-2026-01-03-t-4", None),
                ("t-5", None),
            ],
        ),
        (
            "antigravity",
            "",
            vec![
                (brain, session()),
                (
                    "brain/b 1/.system_generated/logs/transcript.jsonl",
                    session(),
                ),
                (
                    "brain/b2/.system_generated/logs/transcript_full.jsonl",
                    session(),
                ),
            ],
            &[("b 1", None), ("b2", None)],
        ),
        (
            "antigravity",
            "brain/b 1/.system_generated/logs",
            vec![(brain, session())],
            &[("b 1", None)],
        ),
        (
            "cursor",
            "",
            vec![
                ("projects/w/agent-transcripts/c1/c1.jsonl", session()),
                (
                    "projects/w/agent-transcripts/c1/subagents/c2.jsonl",
                    session(),
                ),
                ("extensions/e/sample.jsonl", session()),
            ],
            &[("c1", None), ("c2", Some("c1"))],
        ),
        (
            "copilot",
            "",
            vec![
                (".copilot/session-state/cli-1/events.jsonl", session()),
                (".copilot/session-state/cli-1/files/made.jsonl", session()),
                (".copilot/session-state/cli-2/events.jsonl", session()),
                (
                    "Code/w/GitHub.copilot-chat/transcripts/vs-1.jsonl",
                    session(),
                ),
                ("Code/w/chatSessions/vs-1.jsonl", session()),
            ],
            &[("cli-1", None), ("cli-2", None), ("vs-1", None)],
        ),
    ];
    for (harness, named, files, expected) in cases {
        let (door, home) = (RecordingDoor::open(), folder());
        for (path, bytes) in &files {
            write(home.path(), path, bytes);
        }
        let run = door.import(harness, &home.path().join(named));
        let (summary, _) = said(&run, 0);
        let sent = door.sent();
        let natives: Vec<_> = sent
            .iter()
            .map(|sent| (sent.native.as_str(), sent.parent.as_deref()))
            .collect();
        assert_eq!(natives, expected, "{harness} {named}");
        assert!(sent.iter().all(|sent| sent.harness == harness));
        let sessions: Vec<_> = sent.iter().map(Sent::session).collect();
        assert_eq!(
            summary["sessions"],
            json!(sessions),
            "the ids in the order of the input"
        );
        let distinct: BTreeSet<_> = sessions.iter().collect();
        assert_eq!(
            distinct.len(),
            sessions.len(),
            "each log is a session of its own"
        );
    }
}

/// What the door did not confirm is named by its path and why, with no word of it, and the rest lands; the next run
/// takes up what was left. A log met half-written lands as far as it goes and is named too.
#[test]
fn what_is_not_confirmed_is_named_and_the_next_run_takes_it_up() {
    let (door, home) = (RecordingDoor::open(), folder());
    let unread = write(home.path(), "a b/unread.jsonl", log("unread", 1));
    write(home.path(), "a b/refused.jsonl", log("refused", 1));
    write(home.path(), "a b/silent.jsonl", log("silent", 1));
    write(home.path(), "a b/empty.jsonl", "");
    write(home.path(), "a b/good.jsonl", log("good", 2));
    let live = write(
        home.path(),
        "a b/live.jsonl",
        [log("live", 1), b"{\"type\":".to_vec()].concat(),
    );
    fs::set_permissions(&unread, fs::Permissions::from_mode(0)).expect("the mode");
    // A user no mode holds back reads it all the same, and it lands.
    let read_anyway = usize::from(fs::read(&unread).is_ok());
    door.service().refuses.insert("refused".into());
    door.service().silent_on.insert("silent".into());

    let (summary, err) = said(&door.import("claude-code", home.path()), 1);
    assert_eq!(summary["added"], 4 + read_anyway);
    assert_eq!(
        summary["sessions"].as_array().map(Vec::len),
        Some(2 + read_anyway)
    );
    let told = |name: &str| {
        let at = home.path().join("a b").join(name);
        let head = format!("host.import_retry: {at:?}: ");
        err.lines().find_map(|line| line.strip_prefix(&head))
    };
    assert_eq!(
        told("refused.jsonl"),
        Some("refused: import.input_unreadable")
    );
    assert!(
        told("silent.jsonl").is_some_and(|why| why.starts_with("no answer came")),
        "{err}"
    );
    assert_eq!(told("empty.jsonl"), Some("it holds nothing yet"));
    assert_eq!(told("live.jsonl"), Some("its last line is not whole yet"));
    assert_eq!(told("unread.jsonl").is_some(), read_anyway == 0, "{err}");
    assert_eq!(told("good.jsonl"), None);

    fs::set_permissions(&unread, fs::Permissions::from_mode(0o600)).expect("the mode");
    fs::write(&live, log("live", 2)).expect("the session goes on");
    let mut service = door.service();
    (service.refuses, service.silent_on) = Default::default();
    drop(service);
    let (summary, _) = said(&door.import("claude-code", home.path()), 0);
    assert_eq!(
        summary["added"],
        4 - read_anyway,
        "what was left, and the live session's next line"
    );
}

/// The walk stays in the named folder: no link under it is followed, whether it leads out, around or to a log the walk
/// meets anyway. The folder itself may be named by a link.
#[test]
fn no_link_leads_the_walk_out_of_the_named_folder() {
    let (door, home, elsewhere) = (RecordingDoor::open(), folder(), folder());
    write(elsewhere.path(), "stranger.jsonl", log("stranger", 1));
    let own = write(home.path(), "logs/own.jsonl", log("own", 1));
    symlink(elsewhere.path(), home.path().join("logs/out")).expect("a link");
    symlink(home.path(), home.path().join("logs/around")).expect("a link");
    symlink(own, home.path().join("logs/twice.jsonl")).expect("a link");
    symlink(home.path().join("logs"), home.path().join("named")).expect("a link");
    let (summary, err) = said(&door.import("claude-code", &home.path().join("named")), 0);
    assert_eq!(summary["added"], 1);
    assert_eq!(
        door.sent(),
        [Sent::whole("claude-code", "own", None, &log("own", 1))]
    );
    assert_eq!(err.matches("is a link, not followed").count(), 3, "{err}");
}

/// A door that goes away ends the walk: what landed is reported, what did not is named, and a run at the door's next
/// opening adds just the rest.
#[test]
fn a_walk_the_door_cuts_short_is_finished_by_the_next_run() {
    let (door, home) = (RecordingDoor::open(), folder());
    for name in ["a", "b", "c", "d"] {
        write(home.path(), &format!("{name}.jsonl"), log(name, 2));
    }
    door.service().last_answer = Some(2);
    let (summary, err) = said(&door.import("claude-code", home.path()), 1);
    assert_eq!(summary["added"], 4);
    let left = ["a", "b", "c", "d"].map(|name| err.contains(&format!("{name}.jsonl\": not ")));
    assert_eq!(left, [false, false, true, true], "{err}");
    assert!(err.contains("host.door: "), "{err}");

    door.service().last_answer = None;
    door.listen();
    let (summary, _) = said(&door.import("claude-code", home.path()), 0);
    assert_eq!(summary["added"], 4);
    assert_eq!(summary["sessions"].as_array().map(Vec::len), Some(4));
}

/// A log too long for one line of the door goes in pieces the door puts together byte for byte. A run after a cut goes
/// on from what the door holds of the same version, and the whole again adds nothing.
#[test]
fn a_long_log_goes_in_pieces_and_goes_on_where_it_was_cut() {
    let (door, home) = (RecordingDoor::open(), folder());
    let mut long = log("long", 60);
    long.extend(
        (0..5_500_000_u32)
            .map(|i| (i % 251) as u8)
            .filter(|b| *b != b'\n'),
    );
    write(home.path(), "long.jsonl", &long);
    let snapshot = core_base::hex::encode(&core_base::fingerprint::file_hash(&long));
    // An earlier run was cut after this much.
    let had = 1_000_001;
    door.service()
        .taken
        .insert(snapshot.clone(), long[..had].to_vec());

    let (summary, _) = said(&door.import("claude-code", home.path()), 0);
    assert_eq!(summary["added"], 61);
    assert!(
        door.service().taken[&snapshot] == long,
        "the identical stream"
    );
    let sent = door.sent();
    let offsets: Vec<_> = sent.iter().filter_map(|piece| piece.offset).collect();
    assert_eq!(
        offsets[..2],
        [0, had as u64],
        "it goes on where the door says"
    );
    assert_eq!(offsets.len(), 3);
    for piece in &sent {
        assert_eq!(piece.snapshot.as_ref(), Some(&snapshot));
        assert_eq!(piece.total, Some(long.len() as u64));
    }
    let (summary, _) = said(&door.import("claude-code", home.path()), 0);
    assert_eq!(summary["added"], 0);
}

/// A command line that names no known harness, or no folder, sends nothing.
#[test]
fn an_unknown_harness_or_a_folder_that_is_none_sends_nothing() {
    let (door, home) = (RecordingDoor::open(), folder());
    let file = write(home.path(), "a.jsonl", log("a", 1));
    for (harness, dir) in [
        ("chatgpt", home.path()),
        ("codex", file.as_path()),
        ("codex", Path::new("/no/such/folder")),
    ] {
        let run = door.import(harness, dir);
        assert_eq!(run.status.code(), Some(2), "{}", text(&run.stderr));
        assert!(run.stdout.is_empty());
    }
    assert!(door.sent().is_empty());
}

const TALK: Name = Name::new("talk");
const KEEP: Name = Name::new("talk.keep");
const IMPORT: Name = Name::new("import");
const SESSION: Name = Name::new("import.session");
const LANDED: Name = Name::new("import.landed");
const ROWS: Name = Name::new("import.rows");
const ASKED: Name = Name::new("import.asked");
const GIVEN: Name = Name::new("import.given");

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Given {
    session: String,
    added: u64,
}

/// A stand-in for Talk: a pack the import calls.
fn talk() -> Declaration {
    let mut d = Declaration::new(TALK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let form = Name::new("talk.kept");
    d.verbs = vec![VerbDecl::read(KEEP, form.clone(), form)];
    d
}

/// A stand-in for the import pack, before (`false`) and since it answers `import.session`. It asks, as a pack that
/// calls another does, for the power it calls Talk with.
fn importing(sessions: bool) -> Declaration {
    let mut d = Declaration::new(IMPORT, Version::new(1, u32::from(sessions), 0));
    d.body = BodyForm::Compiled;
    d.grant_asked = GrantAsked {
        powers: [KEEP].into(),
    };
    d.kinds = vec![KindDecl::new(LANDED, LANDED, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: ROWS,
        guarded: false,
    }];
    let write =
        |verb| VerbDecl::write(verb, ASKED, GIVEN, REVERSIBLE_WORK, Undo::Unstated, &[ROWS]);
    d.verbs = vec![write(Name::new("import.run"))];
    if sessions {
        d.verbs.push(write(SESSION));
    }
    d
}

fn forms(forms: &mut Forms) {
    forms.form::<Sent>(ASKED);
    forms.form::<Given>(GIVEN);
}

/// The body of both: an `import.session` calls Talk and keeps one row a session.
struct Body(Declaration);

impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if *verb != SESSION {
            return Ok(Answer::default());
        }
        if let InnerCall::Refused(refusal) = core.call_verb(&KEEP, &ActInput::default().encode()) {
            return Err(refusal);
        }
        let frame: ActInput = postcard::from_bytes(input).expect("a frame");
        let sent: Sent = postcard::from_bytes(&frame.args).expect("the form");
        let key = RowKey::new(LANDED, sent.session().into_bytes());
        let given = Given {
            session: sent.session(),
            added: u64::from(view.get(&key).is_none()),
        };
        Ok(Answer {
            output: postcard::to_allocvec(&given).expect("plain data"),
            batch: Batch::new().put(Draft::of(key, LANDED, cx.place, &sent.native)),
            ..Answer::default()
        })
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// Runs `then` at the door of a real host over the vault in `at`, which links `packs`, and stops the host.
fn at_a_host<T>(at: &Path, packs: Vec<Declaration>, then: impl FnOnce(&Path) -> T) -> T {
    let (data, keys) = (at.join("vault"), at.join("keys"));
    let door = keys.join("door");
    let host = std::thread::spawn({
        let door = door.clone();
        move || {
            let mut opening = Opening {
                first_person: "Ann".into(),
                ..Opening::on_this_machine(data, keys)
            };
            for pack in packs {
                opening.compiled.push(pack.clone());
                opening.bodies.push(Arc::new(Body(pack)));
            }
            opening.forms.push(forms);
            let mut host = Host::open(opening).unwrap_or_else(|refusal| panic!("{refusal}"));
            host.serve(&door).expect("the door is served");
            host.close();
        }
    });
    let start = Instant::now();
    while UnixStream::connect(&door).is_err() {
        assert!(start.elapsed() < Duration::from_secs(60) && !host.is_finished());
        std::thread::sleep(Duration::from_millis(10));
    }
    let given = then(&door);
    ask(&door, "stop", &json!({})).expect("the host stops");
    host.join().expect("the host ends");
    given
}

/// How a call of `verb` at `door` ended: `done`, or the word it was refused with.
fn ended(door: &Path, verb: &Name, args: &Value) -> String {
    let answer =
        ask(door, "call", &json!({"verb": verb.as_str(), "args": args})).expect("an answer");
    let ended = answer
        .pointer("/result/answer")
        .or(answer.pointer("/error/data/word"));
    let ended = ended.and_then(Value::as_str);
    ended.unwrap_or_else(|| panic!("{answer}")).to_owned()
}

/// At a real host's door. Linked is not installed, and starting the vault installs nothing; the import does, by the
/// Owner's own installs, and then lands. A host that links no import that answers is told so and nothing is installed.
#[test]
fn the_command_installs_talk_and_the_import_that_the_host_links() {
    let (at, home) = (folder(), folder());
    write(home.path(), "s1.jsonl", log("s1", 1));
    let sent = Sent::whole("claude-code", "s1", None, &log("s1", 1));
    let args = serde_json::to_value(&sent).expect("plain data");
    let absent = "gate.no_such_verb";

    let (summary, err) = at_a_host(at.path(), vec![], |door| {
        said(&import(door, &[], "claude-code", home.path()), 1)
    });
    assert_eq!(summary, json!({"added": 0, "sessions": []}));
    assert!(
        err.contains("host.not_linked: this host links no pack talk"),
        "{err}"
    );

    at_a_host(at.path(), vec![talk(), importing(false)], |door| {
        let (_, err) = said(&import(door, &[], "claude-code", home.path()), 1);
        assert!(
            err.contains("host.not_linked: the pack import this host links has no"),
            "{err}"
        );
        assert_eq!(
            ended(door, &KEEP, &Value::Null),
            absent,
            "nothing is installed in vain"
        );
    });

    at_a_host(at.path(), vec![talk(), importing(true)], |door| {
        assert_eq!(
            ended(door, &SESSION, &args),
            absent,
            "a start installs nothing"
        );
        let landed = json!({"added": 1, "sessions": [sent.session()]});
        assert_eq!(
            said(&import(door, &[], "claude-code", home.path()), 0).0,
            landed
        );
        let again = json!({"added": 0, "sessions": [sent.session()]});
        assert_eq!(
            said(&import(door, &[], "claude-code", home.path()), 0).0,
            again
        );
    });
}

/// An import pack in force in an older version is left to the Owner's own `accept-upgrade`, which the command names;
/// the missing Talk is put in place, and after the upgrade the import lands. `--as` sends it as the holder of that key,
/// never as this machine's: a key nobody enrolled is refused.
#[test]
fn a_changed_import_pack_waits_for_the_owners_accept_upgrade() {
    let (at, home) = (folder(), folder());
    write(home.path(), "s1.jsonl", log("s1", 1));
    let program = |door: &Path, args: &[&str]| {
        let run = output_of(
            Command::new(PROGRAM)
                .args(args)
                .env("ONEIRON_DOOR", door)
                .env_remove("ONEIRON_AS"),
        );
        assert!(
            run.status.success(),
            "{args:?}: {}{}",
            text(&run.stdout),
            text(&run.stderr)
        );
        text(&run.stdout)
    };
    at_a_host(at.path(), vec![talk(), importing(false)], |door| {
        program(door, &["install", "import"]);
    });
    at_a_host(at.path(), vec![talk(), importing(true)], |door| {
        let (_, err) = said(&import(door, &[], "claude-code", home.path()), 1);
        assert!(
            err.contains("`accept-upgrade import` takes the one this host links"),
            "{err}"
        );
        assert_eq!(ended(door, &KEEP, &Value::Null), "done", "Talk is in force");
        program(door, &["accept-upgrade", "import"]);
        let (summary, _) = said(&import(door, &[], "claude-code", home.path()), 0);
        assert_eq!(summary["added"], 1);

        let key = at.path().join("a key of nobody's");
        let key = key.to_str().expect("a path");
        program(door, &["key", "new", key]);
        let (_, err) = said(&import(door, &["--as", key], "claude-code", home.path()), 1);
        assert!(err.contains("refused: people.key_not_bound"), "{err}");
    });
}
