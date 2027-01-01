//! The CLI wire fixture accepts historical arguments. Upgrade approval uses both shipped packs.

use core_base::register::Name;
use core_pack_api::{Declaration, Version};
use proofs_host::native::StandInDoor;
use proofs_host::output_of;
use proofs_host::seats::Served;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tempfile::tempdir;

const SAID: &str = "quince-jam-by-the-harbour";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sent {
    harness: String,
    native: String,
    parent: Option<String>,
    bytes: Vec<u8>,
}

#[derive(Default)]
struct Service {
    sent: Vec<Sent>,
    lines: BTreeSet<Vec<u8>>,
    socket: PathBuf,
}

fn recording(service: &Arc<Mutex<Service>>, last_answer: Option<usize>) -> StandInDoor {
    let state = Arc::clone(service);
    let door = StandInDoor::new(move |method, params| {
        if method == "beat" {
            return json!({"result": {"beat": true}});
        }
        if params["verb"] != "import.session" {
            return json!({"error": {"code": 1, "message": "no", "data": {"word": "gate.no_such_verb"}}});
        }
        let sent: Sent = serde_json::from_value(params["args"].clone()).unwrap();
        let mut state = state.lock().unwrap();
        let before = state.lines.len();
        let lines = sent.bytes.split(|byte| *byte == b'\n');
        state
            .lines
            .extend(lines.filter(|line| !line.is_empty()).map(<[u8]>::to_vec));
        let output = json!({"session": sent.native, "added": state.lines.len() - before});
        state.sent.push(sent);
        if last_answer == Some(state.sent.len()) {
            fs::remove_file(&state.socket).unwrap();
        }
        json!({"result": {"answer": "done", "output": output}})
    });
    service.lock().unwrap().socket = door.door.clone();
    door
}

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

fn log(name: &str, n: usize) -> String {
    let line = |i| format!("{{\"type\":\"user\",\"uuid\":\"{name}-{i}\",\"text\":\"{SAID}\"}}\n");
    (0..n).map(line).collect()
}

fn codex(id: &str, more: &str) -> String {
    format!(
        "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{id}\",\"cwd\":\"/work\"{more}}}}}\n"
    )
}

/// Each harness's sessions are found by its own layout, wherever in it the named folder lies, named by its own ids, and
/// sent by path with every main before its helpers and forks.
#[test]
fn each_harness_is_read_by_its_own_layout() {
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
        let home = tempdir().unwrap();
        let service = Arc::new(Mutex::new(Service::default()));
        let door = recording(&service, None);
        for path in files.split_whitespace() {
            write(home.path(), path, &begins(path));
        }
        let (summary, _) = import(&door.door, harness, &home.path().join(named), 0);
        let sent = std::mem::take(&mut service.lock().unwrap().sent);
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
    let service = Arc::new(Mutex::new(Service::default()));
    let home = tempdir().unwrap();
    let door = recording(&service, Some(2));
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
    let (summary, err) = import(&door.door, "claude-code", &home.join("named"), 1);
    assert_eq!(summary["added"], 4);
    assert_eq!(err.matches("is a link, not followed").count(), 3, "{err}");
    let left = ["a", "b", "c", "d"].map(|name| err.contains(&format!("{name}.jsonl\": not ")));
    assert_eq!(left, [false, false, true, true], "{err}");
    drop(door);
    let door = recording(&service, None);
    let (summary, _) = import(&door.door, "claude-code", &logs, 0);
    assert_eq!(
        (
            &summary["added"],
            summary["sessions"].as_array().unwrap().len()
        ),
        (&json!(4), 4)
    );
    let retired = Arc::downgrade(&service);
    drop(service);
    drop(door);
    assert!(retired.upgrade().is_none(), "a listener outlived its door");
}

#[test]
fn a_changed_import_pack_waits_for_the_owners_accept_upgrade() {
    let home = tempdir().unwrap();
    let line = json!({
        "type":"user","uuid":"t-0","sessionId":"s1","timestamp":"2026-09-20T10:00:00Z",
        "parentUuid":null,"message":{"role":"user","content": SAID},
    });
    write(home.path(), "s1.jsonl", &format!("{line}\n"));

    let upgrade = Arc::new(AtomicBool::new(false));
    let ready = Arc::clone(&upgrade);
    let mut server = Served::opening_bare(move |opening| {
        opening.compiled.push(pack_talk::declaration());
        opening.bodies.push(Arc::new(pack_talk::body()));
        opening.forms.push(pack_talk::forms);
        if ready.load(Ordering::Acquire) {
            opening.compiled.push(pack_source_import::declaration());
            opening.bodies.push(Arc::new(pack_source_import::body()));
            opening.forms.push(pack_source_import::forms);
        } else {
            let mut old = Declaration::new(Name::new("import"), Version::new(0, 8, 0));
            old.kinds = pack_source_import::declaration().kinds;
            opening.compiled.push(old);
        }
    });
    let done = |door: &Path, words: &[&str]| assert_eq!(run(door, words).0, 0, "{words:?}");
    done(&server.door, &["install", "import"]);
    upgrade.store(true, Ordering::Release);
    server.reopen();
    let door = &server.door;
    let (_, err) = import(door, "claude-code", home.path(), 1);
    assert!(
        err.contains("`accept-upgrade import` takes the one this host links"),
        "{err}"
    );
    done(door, &["accept-upgrade", "import"]);
    for added in [1, 0] {
        assert_eq!(
            import(door, "claude-code", home.path(), 0).0["added"],
            added
        );
    }
    let key = home.path().join("a key of nobody's");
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
}
