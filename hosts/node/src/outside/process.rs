//! The port that runs one program on this machine for the pack `program` (its port `program.process`): one
//! `sh -c` line, in the worktree the request names, with this host's own environment and the pairs the request
//! adds. It waits until the program ends, so the host program hands it in wrapped (`super::Beside`): its send runs
//! on a thread beside the host's loop, and the door answers while the program runs. It has no deadline and no cap.
//! A program that is not the Owner's own (a seat's: `"owners"` false, as the pack `program` asks it) runs CONFINED
//! ([`super::Confine`], row seat-sandbox): the vault's data and key folders can be neither read nor written, and no
//! process or unit of the host can be signalled; its worktree, the network and the seats' side of the door stay. The
//! Owner's own program runs as the host's user, as he runs his programs. The program leads its own process group, and
//! a host that goes while it runs takes that group with it.
//!
//! The request's body is JSON: `{"worktree","command","env","keep","tree","owners"}`. The answer's body is JSON too:
//! `{"exit","millis","out","err","tree"}`, where `out` and `err` are the last `keep` lines of the two outputs and
//! `exit` is null when the program was ended by a signal. With `"tree": true` the port reads, BEFORE the program
//! starts, the commit the worktree stands at and whether its tracked files differ from it (`git`), and answers it as
//! `{"commit","changed"}`: the tree the run is a receipt of. Null: the worktree is no git tree.

use super::confine::{BWRAP, Confine};
use core_base::fingerprint::Id;
use core_gate::effect::{LookUp, OutsidePort, SendOutcome, WireRequest};
use core_pack_api::FarAnswer;
use serde::Deserialize;
use std::fs::File;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

/// Runs a program on this machine, as this file says; a program that is not the Owner's own runs confined so.
#[derive(Clone, Debug, Default)]
pub struct ProcessPort {
    pub confine: Confine,
}

impl ProcessPort {
    /// The port of a vault in these folders: a seat's program reaches neither of them (nor those `hidden` adds);
    /// each path of `kept` (the seats' side of the door) stays reachable.
    pub fn of_vault(data: &str, keys: &str, hidden: &[String], kept: &[&str]) -> ProcessPort {
        let mut folders = vec![data.to_string(), keys.to_string()];
        folders.extend(hidden.iter().cloned());
        ProcessPort { confine: Confine::new(&folders, kept) }
    }
}

/// The watcher's line: it waits for the end of its input, then ends the process group `$1` (TERM, and KILL after).
const WATCH: &str = r#"read line; kill -TERM -- "-$1" 2>/dev/null; sleep 5; kill -KILL -- "-$1" 2>/dev/null"#;

/// What one request asks for, in its body's JSON.
#[derive(Deserialize)]
struct Asked {
    worktree: String,
    command: String,
    env: Vec<(String, String)>,
    keep: usize,
    #[serde(default)]
    tree: bool,
    /// The Owner's own program, by his own hand: it runs as the host's user, unconfined.
    #[serde(default)]
    owners: bool,
}

/// The commit the worktree stands at and whether its tracked files differ from it; none when it is no git tree.
fn tree_of(worktree: &str) -> Option<serde_json::Value> {
    let git = |args: &[&str]| Command::new("git").args(args).current_dir(worktree).stdin(Stdio::null()).stderr(Stdio::null()).output().ok().filter(|o| o.status.success());
    let commit = String::from_utf8(git(&["rev-parse", "--verify", "HEAD^{commit}"])?.stdout).ok()?.trim().to_string();
    let status = git(&["status", "--porcelain", "--untracked-files=no"])?;
    Some(serde_json::json!({ "commit": commit, "changed": !status.stdout.is_empty() }))
}

/// The last `keep` lines of the file at `path`; bytes that are no text are read as if they were text, with a
/// mark where they are not.
fn last_lines(path: &Path, keep: usize) -> Vec<String> {
    let bytes = std::fs::read(path).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    lines[lines.len().saturating_sub(keep)..].to_vec()
}

impl OutsidePort for ProcessPort {
    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        let Some(wire) = WireRequest::read(request) else {
            return SendOutcome::Failed { why: "the port was handed no wire request".to_string() };
        };
        if wire.destination.is_empty() {
            return SendOutcome::Failed { why: "the request names no destination".to_string() };
        }
        let asked: Asked = match serde_json::from_slice(&wire.payload) {
            Ok(asked) => asked,
            Err(e) => return SendOutcome::Failed { why: format!("the request's body is no run: {e}") },
        };
        if !Path::new(&asked.worktree).is_dir() {
            return SendOutcome::Failed { why: format!("the worktree {} is no folder", asked.worktree) };
        }
        let tree = if asked.tree { tree_of(&asked.worktree) } else { None };
        let stamp = act.to_hex();
        let out_path = std::env::temp_dir().join(format!("host-node-program-{stamp}.out"));
        let err_path = std::env::temp_dir().join(format!("host-node-program-{stamp}.err"));
        let (out_file, err_file) = match (File::create(&out_path), File::create(&err_path)) {
            (Ok(out), Ok(err)) => (out, err),
            (out, err) => {
                let _ = std::fs::remove_file(&out_path);
                let _ = std::fs::remove_file(&err_path);
                let e = out.err().or_else(|| err.err()).expect("one of the two files was not made");
                return SendOutcome::Failed { why: format!("a file for the program's output was not made: {e}") };
            }
        };
        let mut command = Command::new(if asked.owners { "sh" } else { BWRAP });
        if asked.owners {
            command.args(["-c", &asked.command]);
        } else {
            // a seat's program: started by bwrap, confined as `Confine` says, in its worktree
            command.args(self.confine.args("sh", &["-c", &asked.command], Some(Path::new(&asked.worktree))));
        }
        command.current_dir(&asked.worktree).stdin(Stdio::null()).stdout(out_file).stderr(err_file);
        for (name, value) in &asked.env {
            command.env(name, value);
        }
        // The program leads a process group of its own, so that the whole of it can be ended at once.
        command.process_group(0);
        let started = Instant::now();
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(e) => {
                let _ = std::fs::remove_file(&out_path);
                let _ = std::fs::remove_file(&err_path);
                let how = if asked.owners { String::new() } else { format!(" (a seat's program is started confined by {}; is it on this machine?)", BWRAP) };
                return SendOutcome::Failed { why: format!("the program was not started: {e}{how}") };
            }
        };
        // A program does not outlive its host: a watcher reads a pipe only this host holds the other end of. When the
        // host is gone, however it went, the read ends and the watcher ends the program's whole group.
        let watcher = Command::new("sh")
            .arg("-c")
            .arg(WATCH)
            .arg("sh")
            .arg(child.id().to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn();
        let status = child.wait();
        let millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        if let Ok(mut watcher) = watcher {
            let _ = watcher.kill();
            let _ = watcher.wait();
        }
        let status = match status {
            Ok(status) => status,
            Err(_) => {
                let _ = std::fs::remove_file(&out_path);
                let _ = std::fs::remove_file(&err_path);
                return SendOutcome::Unknown;
            }
        };
        let body = serde_json::json!({
            "exit": status.code(),
            "millis": millis,
            "out": last_lines(&out_path, asked.keep),
            "err": last_lines(&err_path, asked.keep),
            "tree": tree,
        });
        let _ = std::fs::remove_file(&out_path);
        let _ = std::fs::remove_file(&err_path);
        let answer = FarAnswer { status: 200, body: body.to_string().into_bytes(), headers: Vec::new() };
        SendOutcome::Sent { answer: answer.encode() }
    }

    fn look_up(&self, _act: Id, _request: &[u8]) -> LookUp {
        // A program started by a host that has since stopped is gone with it, and nobody saw its end.
        LookUp::CannotTell
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;
    use serde_json::{Value, json};

    fn act() -> Id {
        Id::of(Purpose::new("test.program.act"), &[b"one act".as_slice()])
    }

    fn wire(payload: Value) -> Vec<u8> {
        let wire = WireRequest {
            act: act(),
            number: 0,
            destination: "@this-machine".into(),
            method: "POST".into(),
            path: "/program/run".into(),
            query: Vec::new(),
            headers: Vec::new(),
            header: None,
            payload: payload.to_string().into_bytes(),
            is_look_up: false,
            within_ms: None,
        };
        postcard::to_allocvec(&wire).expect("a wire request encodes: plain data")
    }

    #[test]
    fn a_run_answers_with_its_exit_and_its_last_lines_and_a_missing_worktree_fails() {
        let dir = tempfile::tempdir().expect("a folder for the run");
        let worktree = dir.path().to_string_lossy().into_owned();
        let request = wire(json!({
            "worktree": worktree,
            "command": r#"printf 'a\nb\n'; echo "$M2_RUN_WORD" 1>&2; exit 3"#,
            "env": [["M2_RUN_WORD", "walnut"]],
            "keep": 20,
        }));
        let SendOutcome::Sent { answer } = ProcessPort::default().send(act(), &request) else { panic!("the run is sent") };
        let answer = FarAnswer::read(&answer).expect("the answer reads");
        assert_eq!(answer.status, 200);
        let body: Value = serde_json::from_slice(&answer.body).expect("the answer's body is JSON");
        assert_eq!(body["exit"], json!(3));
        assert!(body["millis"].is_u64(), "{body}");
        assert_eq!(body["out"], json!(["a", "b"]));
        assert_eq!(body["err"], json!(["walnut"]));

        let missing = dir.path().join("missing").to_string_lossy().into_owned();
        let request = wire(json!({ "worktree": missing, "command": "true", "env": [], "keep": 20 }));
        assert!(matches!(ProcessPort::default().send(act(), &request), SendOutcome::Failed { .. }), "no folder, no run");
        assert!(matches!(ProcessPort::default().look_up(act(), &request), LookUp::CannotTell));
        assert_eq!(body["tree"], Value::Null, "no tree was asked for");
    }

    #[test]
    fn a_run_asked_for_its_tree_answers_the_commit_it_started_on_and_whether_it_was_changed() {
        let dir = tempfile::tempdir().expect("a folder for the run");
        let git = |args: &[&str]| assert!(Command::new("git").args(args).current_dir(dir.path()).output().expect("git runs").status.success(), "git {args:?}");
        git(&["init", "-q"]);
        std::fs::write(dir.path().join("a"), "one\n").expect("a file");
        git(&["add", "a"]);
        git(&["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", "commit", "-q", "-m", "one"]);
        let head = String::from_utf8(Command::new("git").args(["rev-parse", "HEAD"]).current_dir(dir.path()).output().expect("git runs").stdout).expect("text");
        let worktree = dir.path().to_string_lossy().into_owned();
        let body = |command: &str| {
            let request = wire(json!({ "worktree": worktree, "command": command, "env": [], "keep": 20, "tree": true }));
            let SendOutcome::Sent { answer } = ProcessPort::default().send(act(), &request) else { panic!("the run is sent") };
            serde_json::from_slice::<Value>(&FarAnswer::read(&answer).expect("the answer reads").body).expect("JSON")
        };
        // the tree is read before the program starts: a program that changes a tracked file does not change it
        assert_eq!(body("echo two > a")["tree"], json!({ "commit": head.trim(), "changed": false }));
        assert_eq!(body("true")["tree"], json!({ "commit": head.trim(), "changed": true }));
    }
}
