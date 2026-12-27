//! `host-node import <harness> <folder>`: the Owner's history with a harness, sent log by log through the door's
//! `import.session`. A recording door stands in for the import that lands the sessions; the upgrade that comes before it
//! is proved at a real host's door.

use core_base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::forms::FormWalker;
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome,
    HookPoint, Pin, Undo, VerbDecl, Version,
};
use core_rows::store::View;
use host_node::door::ask;
use host_node::forms::Forms;
use host_node::{Host, Opening};
use proofs_host::output_of;
use proofs_host::program::wait_for;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::net::Shutdown;
use std::os::unix::fs::symlink;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tempfile::{TempDir, tempdir};

/// Words of the logs that no output of the program may hold.
const SAID: &str = "quince-jam-by-the-harbour";

/// The arguments of one `import.session`.
#[derive(Clone, Debug, Serialize, Deserialize)]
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

/// What the recording door heard and holds; it goes away with its answer number `last_answer`.
#[derive(Default)]
struct Service {
    sent: Vec<Sent>,
    lines: BTreeSet<Vec<u8>>,
    last_answer: Option<usize>,
}

struct RecordingDoor {
    dir: TempDir,
    service: Arc<Mutex<Service>>,
    listener: Option<(Arc<AtomicBool>, JoinHandle<()>)>,
}

impl Drop for RecordingDoor {
    fn drop(&mut self) {
        self.stop();
    }
}

impl RecordingDoor {
    fn open(last_answer: Option<usize>) -> RecordingDoor {
        let service = Service {
            last_answer,
            ..Service::default()
        };
        let mut door = RecordingDoor {
            dir: tempdir().unwrap(),
            service: Arc::new(Mutex::new(service)),
            listener: None,
        };
        door.listen();
        door
    }

    fn at(&self) -> PathBuf {
        self.dir.path().join("door")
    }

    fn stop(&mut self) {
        if let Some((stop, listener)) = self.listener.take() {
            stop.store(true, Ordering::Release);
            listener.join().unwrap();
        }
    }

    fn listen(&mut self) {
        self.stop();
        let (at, service) = (self.at(), self.service.clone());
        if at.exists() {
            fs::remove_file(&at).unwrap();
        }
        let listener = UnixListener::bind(&at).unwrap();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let worker = thread::spawn(move || record(listener, &at, &service, &stopped));
        self.listener = Some((stop, worker));
    }
}

fn record(listener: UnixListener, at: &Path, service: &Mutex<Service>, stop: &AtomicBool) {
    thread::scope(|scope| {
        let mut peers = Vec::new();
        while !stop.load(Ordering::Acquire) {
            let stream = match listener.accept() {
                Ok((stream, _)) => stream,
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                    continue;
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => panic!("recording door: {e}"),
            };
            stream.set_nonblocking(false).unwrap();
            let stream = Arc::new(stream);
            peers.push(Arc::downgrade(&stream));
            scope.spawn(move || converse(&stream, at, service));
        }
        // Wake any readers before the scope joins them, without keeping finished sockets open.
        for stream in peers.into_iter().filter_map(|peer| peer.upgrade()) {
            let _ = stream.shutdown(Shutdown::Both);
        }
    });
}

fn converse(mut stream: &UnixStream, at: &Path, service: &Mutex<Service>) {
    let lines = BufReader::new(stream).lines();
    for line in lines.map_while(Result::ok) {
        let request: Value = serde_json::from_str(&line).unwrap();
        let verb = &request["params"]["verb"];
        let mut answer = if request["method"] == "beat" {
            json!({"result": {"beat": true}})
        } else if verb == "import.session" {
            let sent: Sent = serde_json::from_value(request["params"]["args"].clone()).unwrap();
            let mut service = service.lock().unwrap();
            let before = service.lines.len();
            let lines = sent.bytes.split(|byte| *byte == b'\n');
            service
                .lines
                .extend(lines.filter(|line| !line.is_empty()).map(<[u8]>::to_vec));
            let output = json!({"session": sent.native, "added": service.lines.len() - before});
            service.sent.push(sent);
            if service.last_answer == Some(service.sent.len()) {
                fs::remove_file(at).unwrap();
            }
            json!({"result": {"answer": "done", "output": output}})
        } else {
            json!({"error": {"code": 1, "message": "no", "data": {"word": "gate.no_such_verb"}}})
        };
        (answer["jsonrpc"], answer["id"]) = (json!("2.0"), json!(1));
        if writeln!(stream, "{answer}").is_err() {
            return;
        }
    }
}

/// The program at `door` with these words: its exit code, its output and what it said beside it.
fn run(door: &Path, words: &[&str]) -> (i32, String, String) {
    let mut program = Command::new(env!("CARGO_BIN_EXE_host-node"));
    let program = program
        .args(words)
        .env("ONEIRON_DOOR", door)
        .env_remove("ONEIRON_AS");
    let out = output_of(program);
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (
        out.status.code().unwrap(),
        text(out.stdout),
        text(out.stderr),
    )
}

/// An import of the folder `dir`: its one line of JSON and what it said; no word of a log is in either.
fn import(door: &Path, harness: &str, dir: &Path, code: i32) -> (Value, String) {
    let (ended, out, err) = run(door, &["import", harness, dir.to_str().unwrap()]);
    assert_eq!((ended, out.lines().count()), (code, 1), "{out}{err}");
    assert!(!out.contains(SAID) && !err.contains(SAID), "{out}{err}");
    (serde_json::from_str(&out).unwrap(), err)
}

fn write(dir: &Path, path: &str, text: &str) {
    let at = dir.join(path);
    fs::create_dir_all(at.parent().unwrap()).unwrap();
    fs::write(&at, text).unwrap();
}

/// A log of `n` lines, each a record of its own.
fn log(name: &str, n: usize) -> String {
    let line = |i| format!("{{\"type\":\"user\",\"uuid\":\"{name}-{i}\",\"text\":\"{SAID}\"}}\n");
    (0..n).map(line).collect()
}

/// A first line of a Codex rollout: its thread, and where it came from.
fn codex(id: &str, more: &str) -> String {
    format!(
        "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{id}\",\"cwd\":\"/work\"{more}}}}}\n"
    )
}

/// Each harness's sessions are found by its own layout, wherever in it the named folder lies, named by its own ids, and
/// sent by path with every main before its helpers and forks.
#[test]
fn each_harness_is_read_by_its_own_layout() {
    // The files that begin with something else than a line of a log.
    let begins = |path: &str| match path.rsplit('/').next().unwrap() {
        "agent-old.jsonl" => "{\"sessionId\":\"s2\"}\n".into(),
        "rollout-1-t-1.jsonl" => codex("t-1", ",\"forked_from_id\":\"t-2\"") + &codex("t-2", ""),
        "rollout-1-t-2.jsonl" => codex("t-2", ""),
        "rollout-1-t-3.jsonl" => codex(
            "t-3",
            ",\"source\":{\"subagent\":{\"thread_spawn\":{\"parent_thread_id\":\"t-2\"}}}",
        ),
        "rollout-1-t-4.jsonl" => "{\"type\":\"sess".into(),
        "rollout-old.jsonl" => "{\"id\":\"t-5\"}\n".into(),
        _ => log(path, 1),
    };
    // The harness, the folder that is named, the files, and the sessions in their order with their parents.
    let cases = [
        (
            "claude-code",
            "",
            ".claude/history.jsonl
            .claude/plugins/p/projects/sample.jsonl
            .claude/projects/-w/agent-old.jsonl
            .claude/projects/-w/s1.jsonl
            .claude/projects/-w/s1/subagents/agent-x.jsonl
            .claude/projects/-w/s1/subagents/flows/f/agent-y.jsonl
            .claude/projects/-w/s1/subagents/flows/f/journal.jsonl
            .claude/projects/-w/s2.jsonl",
            "s1, agent-x of s1, agent-y of s1, s2, agent-old of s2",
        ),
        (
            "claude-code",
            "s1/subagents",
            "s1/subagents/agent-x.jsonl",
            "agent-x of s1",
        ),
        (
            "codex",
            "",
            "history.jsonl
            archived_sessions/rollout-1-t-1.jsonl
            sessions/2026/01/01/rollout-1-t-2.jsonl
            sessions/2026/01/02/rollout-1-t-3.jsonl
            sessions/2026/01/03/rollout-1-t-4.jsonl
            sessions/2026/01/04/rollout-old.jsonl",
            "t-2, t-1 of t-2, t-3 of t-2, rollout-1-t-4, t-5",
        ),
        (
            "antigravity",
            "",
            "brain/b1/.system_generated/logs/transcript_full.jsonl
            brain/b1/.system_generated/logs/transcript.jsonl",
            "b1",
        ),
        (
            "antigravity",
            "brain/b1/.system_generated/logs",
            "brain/b1/.system_generated/logs/transcript_full.jsonl",
            "b1",
        ),
        (
            "cursor",
            "",
            "projects/w/agent-transcripts/c1/c1.jsonl
            projects/w/agent-transcripts/c1/subagents/c2.jsonl
            extensions/e/sample.jsonl",
            "c1, c2 of c1",
        ),
        (
            "copilot",
            "",
            ".copilot/session-state/cli-1/events.jsonl
            .copilot/session-state/cli-1/files/made.jsonl
            Code/w/GitHub.copilot-chat/transcripts/vs-1.jsonl
            Code/w/chatSessions/vs-1.jsonl",
            "cli-1, vs-1",
        ),
    ];
    for (harness, named, files, expected) in cases {
        let (door, home) = (RecordingDoor::open(None), tempdir().unwrap());
        for path in files.split_whitespace() {
            write(home.path(), path, &begins(path));
        }
        let (summary, _) = import(&door.at(), harness, &home.path().join(named), 0);
        let sent = std::mem::take(&mut door.service.lock().unwrap().sent);
        let of = |sent: &Sent| match &sent.parent {
            Some(parent) => format!("{} of {parent}", sent.native),
            None => sent.native.clone(),
        };
        assert_eq!(sent.iter().map(of).collect::<Vec<_>>().join(", "), expected);
        let natives: Vec<_> = sent.iter().map(|sent| &sent.native).collect();
        assert_eq!(summary["sessions"], json!(natives));
        assert!(sent.iter().all(|sent| sent.harness == harness));
    }
}

/// No link under the named folder is followed, whether it leads out, around or to a log the walk meets anyway. A door
/// that goes away ends the walk: what did not land is named, and the next run adds just the rest.
#[test]
fn a_walk_the_door_cuts_short_is_finished_by_the_next_run() {
    let (mut door, home) = (RecordingDoor::open(Some(2)), tempdir().unwrap());
    let (home, logs) = (home.path(), home.path().join("logs"));
    for name in ["a", "b", "c", "d"] {
        write(&logs, &format!("{name}.jsonl"), &log(name, 2));
    }
    write(home, "outside/stranger.jsonl", &log("stranger", 1));
    for (to, link) in [
        ("outside", "logs/out"),
        ("", "logs/around"),
        ("logs/a.jsonl", "logs/twice.jsonl"),
        ("logs", "named"),
    ] {
        symlink(home.join(to), home.join(link)).unwrap();
    }
    let (summary, err) = import(&door.at(), "claude-code", &home.join("named"), 1);
    assert_eq!(summary["added"], 4);
    assert_eq!(err.matches("is a link, not followed").count(), 3, "{err}");
    let left = ["a", "b", "c", "d"].map(|name| err.contains(&format!("{name}.jsonl\": not ")));
    assert_eq!(left, [false, false, true, true], "{err}");
    door.service.lock().unwrap().last_answer = None;
    door.listen();
    let (summary, _) = import(&door.at(), "claude-code", &logs, 0);
    assert_eq!(
        (
            &summary["added"],
            summary["sessions"].as_array().unwrap().len()
        ),
        (&json!(4), 4)
    );
    let service = Arc::downgrade(&door.service);
    drop(door);
    assert!(
        service.upgrade().is_none(),
        "neither listener outlives the door"
    );
}

const IMPORT: Name = Name::new("import");
const SESSION: Name = Name::new("import.session");
const ASKED: Name = Name::new("import.asked");
const ROWS: Name = Name::new("import.rows");
const GIVEN: Name = Name::new("import.given");

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Given {
    session: String,
    added: u64,
}

/// A stand-in for the import pack, before (`false`) and since it answers `import.session`.
struct Importing(Declaration);

fn importing(sessions: bool) -> Declaration {
    let mut d = Declaration::new(IMPORT, Version::new(1, u32::from(sessions), 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: ROWS,
        guarded: false,
    }];
    let write =
        |verb| VerbDecl::write(verb, ASKED, GIVEN, REVERSIBLE_WORK, Undo::Unstated, &[ROWS]);
    d.verbs = vec![write(Name::new("import.run"))];
    d.verbs.extend(sessions.then(|| write(SESSION)));
    d
}

impl CompiledBody for Importing {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let given = Given {
            session: "s1".into(),
            added: 1,
        };
        Ok(Answer {
            output: postcard::to_allocvec(&given).unwrap(),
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

/// Runs `then` at the door of a real host over the vault in `at`, which links `pack` and the Talk an import lands in, and
/// stops the host.
fn at_a_host(at: &Path, pack: Declaration, then: impl FnOnce(&Path)) {
    let keys = at.join("keys");
    let door = keys.join("door");
    let mut opening = Opening {
        first_person: "Ann".into(),
        ..Opening::on_this_machine(at.join("vault"), keys)
    };
    let talk = Declaration::new(Name::new("talk"), Version::new(1, 0, 0));
    opening.compiled.extend([talk, pack.clone()]);
    opening.bodies.push(Arc::new(Importing(pack)));
    opening.forms.push(|forms: &mut Forms| {
        forms.form::<Sent>(ASKED);
        forms.form::<Given>(GIVEN);
    });
    let mut host = Host::open(opening).unwrap();
    std::thread::scope(|scope| {
        let serving = scope.spawn(|| host.serve(&door).unwrap());
        wait_for("the door", || UnixStream::connect(&door).ok());
        let end = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| then(&door)));
        ask(&door, "stop", &json!({})).unwrap();
        serving.join().unwrap();
        end.unwrap_or_else(|why| std::panic::resume_unwind(why));
    });
    host.close();
}

/// An import pack in force in an older version is left to the Owner's own `accept-upgrade`, which the command names;
/// after it the import lands. `--as` sends it as the holder of that key: a key nobody enrolled is refused.
#[test]
fn a_changed_import_pack_waits_for_the_owners_accept_upgrade() {
    let (at, home) = (tempdir().unwrap(), tempdir().unwrap());
    write(home.path(), "s1.jsonl", &log("s1", 1));
    let done = |door: &Path, words: &[&str]| assert_eq!(run(door, words).0, 0, "{words:?}");
    at_a_host(at.path(), importing(false), |door| {
        done(door, &["install", "import"])
    });
    at_a_host(at.path(), importing(true), |door| {
        let (_, err) = import(door, "claude-code", home.path(), 1);
        assert!(
            err.contains("`accept-upgrade import` takes the one this host links"),
            "{err}"
        );
        done(door, &["accept-upgrade", "import"]);
        assert_eq!(import(door, "claude-code", home.path(), 0).0["added"], 1);
        let key = at.path().join("a key of nobody's");
        let key = key.to_str().unwrap();
        done(door, &["key", "new", key]);
        let (code, _, err) = run(
            door,
            &[
                "--as",
                key,
                "import",
                "claude-code",
                home.path().to_str().unwrap(),
            ],
        );
        assert!(
            code == 1 && err.contains("refused: people.key_not_bound"),
            "{err}"
        );
    });
}
