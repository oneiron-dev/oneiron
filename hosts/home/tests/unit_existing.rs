//! Start the linked program with the actual arguments of its launchd job.

use core_gate::commit::read_receipt;
use core_pack_api::rows::store::View;
use host_node::{RECOVERY_KIT_HEAD, door};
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

#[test]
fn only_the_extra_argument_changes_the_bare_job() {
    let m = Machine::new();
    let root = m.folder().display();
    let bare = success(&mut render(&m));
    // The original launchd_limits fixture, with both bounds and on-demand sockets.
    let expected = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN"
    "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key><string>dev.oneiron.engine.vault</string>
    <key>ProgramArguments</key>
    <array>
        <string>{EXE}</string>
        <string>run</string>
        <string>{root}/vault</string>
        <string>{root}/keys</string>
        <string>--seats</string>
        <string>{root}/seats &amp; friends</string>
    </array>
    <key>Sockets</key>
    <dict>
        <key>OwnerDoor</key><dict>
            <key>SockFamily</key><string>Unix</string>
            <key>SockType</key><string>stream</string>
            <key>SockPathName</key><string>{root}/keys/door</string>
            <key>SockPathMode</key><integer>384</integer>
        </dict>
        <key>SeatsDoor</key><dict>
            <key>SockFamily</key><string>Unix</string>
            <key>SockType</key><string>stream</string>
            <key>SockPathName</key><string>{root}/seats &amp; friends</string>
            <key>SockPathMode</key><integer>384</integer>
        </dict>
    </dict>
    <key>RunAtLoad</key><false/>
    <key>LimitLoadToSessionType</key><string>Aqua</string>
    <key>SoftResourceLimits</key>
    <dict>
        <key>NumberOfFiles</key><integer>256</integer>
    </dict>
    <key>HardResourceLimits</key>
    <dict>
        <key>NumberOfFiles</key><integer>512</integer>
    </dict>
</dict>
</plist>
"#
    );
    assert_eq!(bare, expected);
    let to = m.folder().join("out/job.plist");
    assert!(success(render(&m).args(["--unit", "--to"]).arg(&to)).is_empty());
    let run = "        <string>run</string>\n";
    assert_eq!(
        fs::read_to_string(to).unwrap(),
        bare.replace(run, &format!("{run}        <string>--unit</string>\n"))
    );
    let repeated = output_of(render(&m).args(["--unit", "--unit"]));
    assert_eq!(repeated.status.code(), Some(2));
    assert!(repeated.stdout.is_empty());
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

#[test]
fn made_vault_serves_both_doors_and_closes_durably_without_key_changes() {
    let m = Machine::new();
    let made = success(&mut make(&m));
    let sealed = m.keys().join("keystore.sealed");
    let before = fs::read(&sealed).unwrap();
    let mut server = Server::spawn(&mut rendered(&m, true));
    server.ready(&seats(&m));
    let status = client(oneiron(&m).arg("status"));
    assert_eq!(status["rooted"], true);
    assert_eq!(made.split_whitespace().nth(2), status["vault"].as_str());
    let caller = m.folder().join("caller");
    enrol(&m, &status["first_person"], &caller);
    let answer = client(
        oneiron(&m)
            .env(door::DOOR_VAR, seats(&m))
            .arg("--as")
            .arg(&caller)
            .args(["call", "people.read_own", "null"]),
    );
    assert_eq!(answer["answer"], "done", "{answer}");
    assert_eq!(answer["output"], status["first_person"]);
    assert_eq!(answer["receipt"]["actor"]["id"], status["first_person"]);
    no_kit(&server.stop(&m));

    let receipt = serde_json::from_value(answer["receipt"]["id"].clone()).unwrap();
    let stored = read_receipt(&m.closed_store().snapshot(), &receipt).unwrap();
    assert_eq!(json!(stored), answer["receipt"]);

    let mut server = Server::spawn(
        oneiron(&m)
            .args(["run", "--unit"])
            .arg(m.data())
            .arg(m.keys()),
    );
    server.ready(&door::door_in(&m.keys()));
    assert_eq!(client(oneiron(&m).arg("status"))["vault"], status["vault"]);
    no_kit(&server.stop(&m));
    assert!(fs::read(sealed).unwrap() == before, "the keystore changed");
}

#[test]
fn ordinary_run_still_makes_a_vault_with_or_without_seats() {
    for with_seats in [false, true] {
        let m = Machine::new();
        let mut server = if with_seats {
            Server::spawn(&mut rendered(&m, false))
        } else {
            Server::spawn(oneiron(&m).arg("run").arg(m.data()).arg(m.keys()))
        };
        server.ready(&door::door_in(&m.keys()));
        assert_eq!(client(oneiron(&m).arg("status"))["rooted"], true);
        assert!(server.stop(&m).contains(RECOVERY_KIT_HEAD));
    }
}
