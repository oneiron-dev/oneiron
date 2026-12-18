//! Capture through the real door, then read the evidence without the scratch tree.

use host_node::door;
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::os::unix::{fs::symlink, net::UnixStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const CAPTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tools/lane/day_capture.py"
);
const SEALED: &str = concat!("sealed_", "p", "roof");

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

    fn finish(&self, attempt: &Value, frontier: Option<&Path>, observations: &Value) -> Value {
        let request =
            json!({"attempt": attempt, "frontier": frontier, "observations": observations});
        let out = with_input(
            self.client("python3")
                .args(["-I", "-B", CAPTURE])
                .env("M1_PROGRAM", PROGRAM),
            &serde_json::to_vec(&request).unwrap(),
        );
        serde_json::from_str(&out).unwrap()
    }

    fn read(&self, handle: &Value, path: &str) -> String {
        let args = json!({"area": handle["area"], "path": path}).to_string();
        let output = self.done(&[
            "call",
            "workspace.folder.read",
            "--place",
            &self.place,
            &args,
        ]);
        output["file"]["text"].as_str().unwrap().to_owned()
    }

    fn manifest(&self, handle: &Value) -> Value {
        let text = self.read(handle, "manifest.json");
        assert_eq!(handle["sha256"], digest(&text));
        serde_json::from_str(&text).unwrap()
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = self.host.kill();
        let _ = self.host.wait();
    }
}

fn files(transcript: &str) -> [(&str, &str); 4] {
    [
        ("transcript", transcript),
        ("stdout", "λ\r\n"),
        ("diff", ""),
        ("code", "1"),
    ]
}

fn check_holds(w: &Workspace, tree: &Path, attempt: &Value, observations: &Value) {
    let hold = |obs| {
        assert_eq!(
            w.finish(attempt, Some(tree), obs),
            json!({"retention_hold": true})
        );
        assert_eq!(
            fs::read_to_string(tree.join("transcript")).unwrap(),
            "first"
        );
    };
    hold(observations); // No completion marker yet.
    let marker = tree.join("complete");
    fs::write(&marker, "1\n").unwrap();
    hold(observations);
    fs::write(&marker, "1").unwrap();
    let code = tree.join("code");
    fs::remove_file(&code).unwrap();
    symlink("transcript", &code).unwrap();
    hold(observations);
    assert!(code.is_symlink());
    fs::remove_file(&code).unwrap();
    for unsafe_text in [b"\xff".as_slice(), b"a\0b", b"PRIVATE KEY-----"] {
        fs::write(&code, unsafe_text).unwrap();
        hold(observations);
        assert_eq!(fs::read(&code).unwrap(), unsafe_text);
    }
    fs::write(&code, "1").unwrap();
    let mut unsealed = observations.clone();
    unsealed[SEALED] = json!("not a digest");
    hold(&unsealed);
}

#[test]
fn lane_piece() {
    let w = Workspace::start();
    let scratch = tempfile::tempdir().unwrap();
    let tree = scratch.path();
    let public = json!({"row": "build", "task": "compile", "revision": 3, "parent": "base",
                        "stack": ["fix"], "inputs": ["src"]});
    let mut first = public.clone();
    first["attempt"] = json!(1);
    first["scope"] = json!({"place": w.place});
    first["model"] = json!("requested");
    first["effort"] = json!("high");
    first["slot"] = json!(4);
    let mut obs = json!({"model": "actual", "effort": "high", "reason": "failed", "receipt": 9});
    obs[SEALED] = json!("a".repeat(64));
    for (name, text) in files("first") {
        fs::write(tree.join(name), text).unwrap();
    }
    check_holds(&w, tree, &first, &obs);

    let one = w.finish(&first, Some(tree), &obs);
    assert_eq!(one["replay"], public);
    assert_eq!(one, w.finish(&first, Some(tree), &obs));
    let mut second = first.clone();
    second["attempt"] = json!(2);
    fs::write(tree.join("complete"), "2").unwrap();
    fs::write(tree.join("transcript"), "second").unwrap();
    let two = w.finish(&second, Some(tree), &obs);
    assert_eq!(two["replay"], public);
    assert_ne!(one["handle"]["area"], two["handle"]["area"]);
    scratch.close().unwrap();

    for (attempt, result, text) in [(&first, &one, "first"), (&second, &two, "second")] {
        let handle = &result["handle"];
        let manifest = w.manifest(handle);
        assert_eq!(manifest["attempt"], *attempt);
        assert_eq!(manifest["observations"], obs);
        for (name, expected) in files(text) {
            let hash = digest(expected);
            assert_eq!(manifest["payloads"][name], hash);
            assert_eq!(w.read(handle, &format!("sha256/{hash}")), expected);
        }
    }

    let link = json!({"handle": one["handle"], "verdict": "refused"});
    assert_eq!(
        w.finish(&second, None, &link),
        json!({"retention_hold": true})
    );
    let mut tampered = link.clone();
    tampered["handle"]["sha256"] = two["handle"]["sha256"].clone();
    assert_eq!(
        w.finish(&first, None, &tampered),
        json!({"retention_hold": true})
    );
    let before = w.read(&one["handle"], "manifest.json");
    let receipt = w.finish(&first, None, &link);
    assert_eq!(receipt, w.finish(&first, None, &link));
    assert_eq!(
        w.manifest(&receipt["handle"]),
        json!({"attempt": first, "handle": one["handle"], "verdict": "refused"})
    );
    assert_eq!(w.read(&one["handle"], "manifest.json"), before);
}
