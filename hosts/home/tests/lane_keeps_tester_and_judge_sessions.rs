//! A tester's and a judge's session of a row, kept through the real door as a builder's attempt is.

use host_node::door;
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::os::unix::{fs::symlink, net::UnixStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use tempfile::TempDir;

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const CAPTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tools/lane/day_capture.py"
);
const SEALED: &str = concat!("sealed_", "p", "roof");
const FILES: [&str; 4] = ["transcript", "stdout", "diff", "code"];
/// The roles whose session is not a builder's attempt.
const ROLES: [&str; 3] = ["tester", "judge", "reprove"];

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

fn hold() -> Value {
    json!({"retention_hold": true})
}

fn remove(fields: &mut Value, name: &str) {
    fields.as_object_mut().unwrap().remove(name).unwrap();
}

struct Workspace {
    machine: Machine,
    host: Child,
    place: String,
}

impl Workspace {
    fn start() -> Self {
        let machine = Machine::new();
        let made = output_of(
            Command::new(PROGRAM)
                .arg("make")
                .arg(machine.data())
                .arg(machine.keys())
                .args(["--first-person", "Ann"]),
        );
        assert!(made.status.success(), "{made:?}");
        let host = Command::new(PROGRAM)
            .arg("run")
            .arg(machine.data())
            .arg(machine.keys())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let mut workspace = Self {
            machine,
            host,
            place: door::new_world_place(),
        };
        let start = Instant::now();
        while UnixStream::connect(door::door_in(&workspace.machine.keys())).is_err() {
            assert!(workspace.host.try_wait().unwrap().is_none());
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(20));
        }
        workspace.done(&["install", "code"]);
        workspace.done(&["install", "workspace"]);
        workspace
    }

    fn client(&self, program: &str) -> Command {
        let mut cmd = Command::new(program);
        cmd.env(door::DOOR_VAR, door::door_in(&self.machine.keys()))
            .env_remove("ONEIRON_AS")
            .env_remove("ONEIRON_SESSION");
        cmd
    }

    fn done(&self, args: &[&str]) -> Value {
        let out = output_of(self.client(PROGRAM).args(args));
        assert!(out.status.success(), "{args:?}: {out:?}");
        let mut reply: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(reply["answer"], "done", "{reply}");
        reply["output"].take()
    }

    fn folder(&self, action: &str, args: Value) -> Value {
        let verb = format!("workspace.folder.{action}");
        self.done(&["call", &verb, "--place", &self.place, &args.to_string()])
    }

    fn read(&self, handle: &Value, path: &str) -> String {
        let output = self.folder("read", json!({"area": handle["area"], "path": path}));
        output["file"]["text"].as_str().unwrap().to_owned()
    }

    fn save(&self, handle: &Value, files: &[(String, String)]) {
        let files = files.iter();
        let files: Vec<Value> = files
            .map(|(path, text)| json!({"path": path, "text": text}))
            .collect();
        self.folder("save", json!({"area": handle["area"], "files": files}));
    }

    fn manifest(&self, handle: &Value) -> Value {
        let text = self.read(handle, "manifest.json");
        assert_eq!(handle["sha256"], digest(&text));
        serde_json::from_str(&text).unwrap()
    }

    fn finish(&self, request: &Value) -> Value {
        let out = with_input(
            self.client("python3")
                .args(["-I", "-B", CAPTURE])
                .env("M1_PROGRAM", PROGRAM),
            &serde_json::to_vec(request).unwrap(),
        );
        serde_json::from_str(&out).unwrap()
    }

    fn capture(&self, session: &Session) -> Value {
        self.finish(
            &json!({"attempt": session.attempt, "frontier": session.frontier,
                    "observations": session.observations}),
        )
    }

    fn link(&self, attempt: &Value, link: &Value) -> Value {
        self.finish(&json!({"attempt": attempt, "frontier": null, "observations": link}))
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = self.host.kill();
        let _ = self.host.wait();
    }
}

/// One session of the row `build`: what the lane says of it, and the scratch tree it left.
struct Session {
    attempt: Value,
    observations: Value,
    frontier: PathBuf,
    scratch: TempDir,
}

impl Session {
    /// What a tester's or a judge's session must bring, and nothing else.
    fn of(w: &Workspace, role: &str, number: u64) -> Self {
        let scratch = tempfile::tempdir().unwrap();
        let session = Self {
            attempt: json!({"row": "build", "attempt": number, "role": role,
                            "model": "requested", "effort": "high", "scope": {"place": w.place}}),
            observations: json!({"model": "actual", "effort": "low",
                                 "verdict": format!("{role} refused")}),
            frontier: scratch.path().to_owned(),
            scratch,
        };
        session.write("transcript", format!("{role} {number} λ\r\n"));
        session.write("stdout", format!("{role} {number}\n"));
        session.write("complete", number.to_string());
        session
    }

    /// With the rest: a builder's attempt must bring it, another session may.
    fn whole(mut self) -> Self {
        self.attempt["task"] = json!("compile");
        self.attempt["revision"] = json!(3);
        self.attempt["parent"] = json!("base");
        self.attempt["stack"] = json!(["fix"]);
        self.attempt["inputs"] = json!(["src"]);
        self.attempt["slot"] = json!(4);
        self.observations["reason"] = json!("failed");
        self.observations["receipt"] = json!(9);
        self.observations[SEALED] = json!("a".repeat(64));
        self.write("diff", "");
        self.write("code", "1");
        self
    }

    /// A builder's attempt as its callers hand it in: no role is named and no verdict is given yet.
    fn builders(w: &Workspace, number: u64) -> Self {
        let mut session = Self::of(w, "builder", number).whole();
        remove(&mut session.attempt, "role");
        remove(&mut session.observations, "verdict");
        session
    }

    fn path(&self, name: &str) -> PathBuf {
        self.scratch.path().join(name)
    }

    fn write(&self, name: &str, text: impl AsRef<[u8]>) {
        fs::write(self.path(name), text).unwrap();
    }

    fn delete(&self, name: &str) {
        fs::remove_file(self.path(name)).unwrap();
    }

    /// The name leads to the same bytes as before, but through a link.
    fn put_behind_a_link(&self, name: &str) {
        fs::rename(self.path(name), self.path("moved")).unwrap();
        symlink("moved", self.path(name)).unwrap();
    }

    fn payloads(&self) -> Vec<(&'static str, String)> {
        let present = FILES.into_iter().filter(|name| self.path(name).exists());
        present
            .map(|name| (name, fs::read_to_string(self.path(name)).unwrap()))
            .collect()
    }

    /// Every name in the scratch tree: the link it is, if it is one, and the bytes it leads to.
    fn tree(&self) -> BTreeMap<PathBuf, (Option<PathBuf>, Option<Vec<u8>>)> {
        let names = fs::read_dir(self.scratch.path()).unwrap();
        names
            .map(|entry| entry.unwrap().path())
            .map(|path| (path.clone(), (path.read_link().ok(), fs::read(path).ok())))
            .collect()
    }
}

/// Four sessions of one attempt. The judge's brings all that it may, the tester's what it must.
fn sessions(w: &Workspace, number: u64) -> [Session; 4] {
    [
        Session::builders(w, number),
        Session::of(w, "tester", number),
        Session::of(w, "judge", number).whole(),
        Session::of(w, "reprove", number),
    ]
}

/// The session is held, and its scratch tree stays as it was.
fn check_hold(w: &Workspace, session: &Session) {
    let before = session.tree();
    let said = (&session.attempt, &session.observations, &before);
    assert_eq!(w.capture(session), hold(), "{said:?}");
    assert_eq!(session.tree(), before);
}

#[test]
fn each_session_of_an_attempt_is_kept_in_an_area_of_its_own() {
    let w = Workspace::start();
    let mut kept = Vec::new();
    for session in [1, 2].into_iter().flat_map(|number| sessions(&w, number)) {
        let handle = w.capture(&session)["handle"].take();
        assert_eq!(w.capture(&session)["handle"], handle);
        let payloads = session.payloads();
        session.scratch.close().unwrap();
        kept.push((handle, session.attempt, session.observations, payloads));
    }
    let areas = kept.iter().map(|(handle, ..)| handle["area"].as_str());
    assert_eq!(areas.collect::<BTreeSet<_>>().len(), 8);

    for (handle, attempt, observations, payloads) in &kept {
        let mut hashes = json!({});
        for (name, text) in payloads {
            let hash = digest(text);
            assert_eq!(w.read(handle, &format!("sha256/{hash}")), *text);
            hashes[name] = json!(hash);
        }
        assert_eq!(
            w.manifest(handle),
            json!({"attempt": attempt, "observations": observations, "payloads": hashes})
        );
    }
}

#[test]
fn a_session_with_one_thing_wrong_holds_its_scratch() {
    let w = Workspace::start();
    for role in ROLES {
        let held = |wrong: &dyn Fn(&mut Session)| {
            let mut session = Session::of(&w, role, 1);
            wrong(&mut session);
            check_hold(&w, &session);
        };
        held(&|s| s.delete("complete"));
        held(&|s| s.write("complete", "2"));
        held(&|s| s.write("complete", "1\n"));
        held(&|s| s.put_behind_a_link("complete"));
        held(&|s| {
            s.frontier = s.path("tree");
            symlink(s.scratch.path(), &s.frontier).unwrap();
        });
        held(&|s| s.delete("transcript"));
        held(&|s| s.delete("stdout"));
        for name in FILES {
            // A diff and a code may be missing, but one that is there is read like the others.
            held(&|s| {
                s.write(name, "1");
                s.put_behind_a_link(name);
            });
            for text in [b"\xff".as_slice(), b"a\0b", b"PRIVATE KEY-----"] {
                held(&|s| s.write(name, text));
            }
        }
        for name in ["row", "attempt", "scope", "model", "effort"] {
            held(&|s| remove(&mut s.attempt, name));
        }
        for name in ["model", "effort", "verdict"] {
            held(&|s| remove(&mut s.observations, name));
        }
        for verdict in [Value::Null, json!("")] {
            held(&|s| s.observations["verdict"] = verdict.clone());
        }
        held(&|s| s.observations[SEALED] = json!("not a digest"));
        held(&|s| s.attempt["role"] = json!("reviewer"));
        // With nothing wrong it is kept: every hold above had its one reason, and kept nothing.
        assert!(w.capture(&Session::of(&w, role, 1))["handle"].is_object());
    }
}

#[test]
fn a_builders_attempt_still_brings_all_it_did() {
    let w = Workspace::start();
    let held = |wrong: &dyn Fn(&mut Session)| {
        let mut session = Session::builders(&w, 1);
        wrong(&mut session);
        check_hold(&w, &session);
    };
    for name in FILES {
        held(&|s| s.delete(name));
    }
    for name in ["task", "revision", "parent", "stack", "inputs", "slot"] {
        held(&|s| remove(&mut s.attempt, name));
    }
    for name in ["model", "effort", "reason", "receipt", SEALED] {
        held(&|s| remove(&mut s.observations, name));
    }
    held(&|s| {
        s.attempt["role"] = json!("builder");
        s.delete("diff");
    });
    assert!(w.capture(&Session::builders(&w, 1))["handle"].is_object());
}

#[test]
fn a_session_that_does_not_read_back_as_it_was_holds_its_scratch() {
    let w = Workspace::start();
    for role in ROLES {
        let session = Session::of(&w, role, 1);
        let handle = w.capture(&session)["handle"].take();
        let texts = session.payloads().into_iter().map(|(_, text)| text);
        let mut paths = vec!["manifest.json".to_owned()];
        paths.extend(texts.map(|text| format!("sha256/{}", digest(&text))));
        let kept: Vec<_> = paths
            .into_iter()
            .map(|path| (path.clone(), w.read(&handle, &path)))
            .collect();
        assert_eq!(kept.len(), 3);
        for at in 0..kept.len() {
            let mut changed = kept.clone();
            changed[at].1.push('!');
            w.save(&handle, &changed);
            check_hold(&w, &session);
        }
        w.save(&handle, &kept);
        assert_eq!(w.capture(&session)["handle"], handle);
    }
}

#[test]
fn a_later_verdict_is_linked_to_the_session_of_its_own_role() {
    let w = Workspace::start();
    let sessions = sessions(&w, 1);
    let handles = sessions.each_ref().map(|s| w.capture(s)["handle"].take());
    let mut areas: BTreeSet<_> = handles.iter().map(|h| h["area"].to_string()).collect();
    for (own, handle) in handles.iter().enumerate() {
        let before = w.manifest(handle);
        let link = json!({"handle": handle, "verdict": "overturned"});
        for (other, session) in sessions.iter().enumerate() {
            let receipt = w.link(&session.attempt, &link);
            if other != own {
                assert_eq!(receipt, hold());
                continue;
            }
            assert_eq!(w.link(&session.attempt, &link), receipt);
            assert_eq!(
                w.manifest(&receipt["handle"]),
                json!({"attempt": session.attempt, "handle": handle, "verdict": "overturned"})
            );
            areas.insert(receipt["handle"]["area"].to_string());
        }
        assert_eq!(w.manifest(handle), before);
    }
    assert_eq!(areas.len(), 8);
}
