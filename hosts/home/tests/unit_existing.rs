//! Start the linked program with the actual arguments of its launchd job.

use core_pack_api::rows::store::View;
use host_node::door;
use proofs_host::{Machine, output_of};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::{fs::MetadataExt, net::UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

const EXE: &str = env!("CARGO_BIN_EXE_oneiron");

fn seats(m: &Machine) -> PathBuf {
    m.folder().join("seats & friends")
}

fn oneiron(m: &Machine) -> Command {
    let mut cmd = Command::new(EXE);
    cmd.env_clear()
        .current_dir(m.folder())
        .env("HOME", m.folder())
        .env("TMPDIR", m.folder())
        .env(door::DOOR_VAR, door::door_in(&m.keys()));
    cmd
}

fn success(cmd: &mut Command) -> String {
    let out = output_of(cmd);
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

fn render(m: &Machine) -> Command {
    let mut cmd = oneiron(m);
    cmd.args(["host", "init", "launchd", "render"])
        .args(["--label", "dev.oneiron.engine.vault", "--executable", EXE])
        .arg("--data")
        .arg(m.data())
        .arg("--keys")
        .arg(m.keys())
        .arg("--seats")
        .arg(seats(m))
        .args(["--soft", "NumberOfFiles=256", "--hard", "NumberOfFiles=512"])
        .arg("--no-run-at-load");
    cmd
}

fn rendered(m: &Machine, unit: bool) -> Command {
    let mut cmd = render(m);
    if unit {
        cmd.arg("--unit");
    }
    let xml = success(&mut cmd);
    let decode = "import json, plistlib, sys
print(json.dumps(plistlib.loads(sys.argv[1].encode())['ProgramArguments']))";
    let text = success(Command::new("python3").args(["-I", "-c", decode, &xml]));
    let args: Vec<String> = serde_json::from_str(&text).unwrap();
    assert_eq!(args[0], EXE);
    let mut run = oneiron(m);
    run.args(&args[1..]);
    run
}

fn until(mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "host did not respond"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Server {
    fn spawn(cmd: &mut Command) -> Self {
        Self(
            cmd.stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        )
    }

    fn ready(&mut self, socket: &Path) {
        until(|| {
            assert!(self.0.try_wait().unwrap().is_none(), "server exited early");
            UnixStream::connect(socket).is_ok()
        });
    }

    fn finish(mut self, code: i32) -> String {
        until(|| self.0.try_wait().unwrap().is_some());
        let stdout = std::io::read_to_string(self.0.stdout.take().unwrap()).unwrap();
        let stderr = std::io::read_to_string(self.0.stderr.take().unwrap()).unwrap();
        assert_eq!(self.0.wait().unwrap().code(), Some(code), "{stderr}");
        format!("{stdout}\n{stderr}")
    }

    fn stop(self, m: &Machine) -> String {
        assert_eq!(client(oneiron(m).arg("stop"))["stopping"], true);
        let output = self.finish(0);
        assert!(output.contains("closed at commit"));
        output
    }
}

fn no_kit(output: &str) {
    assert!(!output.contains("recovery kit"));
    assert!(!output.contains("--recovery-kit"));
    assert!(
        !output
            .lines()
            .any(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
    );
}

// Include directory times and file metadata: even a rewrite with identical bytes matters.
#[derive(PartialEq)]
struct Entry {
    inode: u64,
    changed: (i64, i64),
    modified: SystemTime,
    bytes: Option<Vec<u8>>,
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Entry> {
    let mut found = BTreeMap::new();
    let mut pending = vec![root.to_owned()];
    while let Some(path) = pending.pop() {
        let meta = path.symlink_metadata().unwrap();
        if meta.is_dir() {
            pending.extend(fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
        }
        let entry = Entry {
            inode: meta.ino(),
            changed: (meta.ctime(), meta.ctime_nsec()),
            modified: meta.modified().unwrap(),
            bytes: meta.is_file().then(|| fs::read(&path).unwrap()),
        };
        found.insert(path, entry);
    }
    found
}

fn refused(m: &Machine, cmd: &mut Command) {
    let before = snapshot(m.folder());
    let output = Server::spawn(cmd).finish(1);
    no_kit(&output);
    assert!(
        before == snapshot(m.folder()),
        "refusal changed the filesystem"
    );
}

fn make(m: &Machine) -> Command {
    let mut cmd = oneiron(m);
    cmd.arg("make").arg(m.data()).arg(m.keys());
    cmd
}

#[test]
fn missing_empty_and_incomplete_folders_stay_that_way() {
    let m = Machine::new();
    let cmd = &mut rendered(&m, true);
    refused(&m, cmd);
    fs::create_dir(m.data()).unwrap();
    fs::create_dir(m.keys()).unwrap();
    refused(&m, cmd);
    success(&mut make(&m));
    for path in [
        m.data(),
        m.keys(),
        m.keys().join("machine.key"),
        m.keys().join("keystore.sealed"),
        m.data().join("secret.file_key_name"),
    ] {
        let saved = m.folder().join("saved");
        fs::rename(&path, &saved).unwrap();
        refused(&m, cmd);
        if saved.is_dir() {
            fs::create_dir(&path).unwrap();
            refused(&m, cmd);
            fs::remove_dir(&path).unwrap();
        }
        fs::rename(saved, path).unwrap();
    }
}

#[test]
fn no_writer_no_commit_or_no_root_means_no_writes() {
    let m = Machine::new();
    let cmd = &mut rendered(&m, true);
    let store = m.closed_store();
    assert_eq!(store.snapshot().seq(), 0);
    refused(&m, cmd);
    drop(store);
    refused(&m, cmd);

    let joining = Machine::new();
    let made = success(make(&joining).arg("--joining"));
    assert!(made.contains("commit 1;"));
    refused(&joining, &mut rendered(&joining, true));

    let rooted = Machine::new();
    success(&mut make(&rooted));
    let _writer = rooted.closed_store();
    refused(&rooted, &mut rendered(&rooted, true));
}

fn client(cmd: &mut Command) -> Value {
    serde_json::from_str(&success(cmd)).unwrap()
}

// Enrol a caller for the Owner, confirming the held act through the Owner door.
fn enrol(m: &Machine, person: &Value, caller: &Path) {
    let key = client(
        oneiron(m)
            .args(["key", "new"])
            .arg(caller)
            .args(["--person", person.as_str().unwrap()]),
    );
    let issue = || {
        client(oneiron(m).args([
            "call",
            "people.enrol_key",
            "--args-raw",
            key["args_raw"].as_str().unwrap(),
            "--call",
            "unit caller",
        ]))
    };
    let mut reply = issue();
    if reply["answer"] == "held" {
        let asks = client(oneiron(m).args(["call", "checkin.open_asks", "null"]));
        let ask = &asks["output"][0];
        let approval = json!({"ask":ask["ask"], "effect":ask["effect"],
            "reply":"ApproveOnce", "proof":"ConfirmByHand"});
        let confirmed = client(oneiron(m).args(["call", "checkin.answer", &approval.to_string()]));
        assert_eq!(confirmed["answer"], "done", "{confirmed}");
        until(|| {
            reply = issue();
            reply["answer"] != "held"
        });
    }
    assert_eq!(reply["answer"], "done", "{reply}");
}
