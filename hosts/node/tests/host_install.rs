//! Exercise the real CLI in disposable user homes. The row's done command also supplies the
//! freshly linked program as M1_PROGRAM for the install, save and reopen exercise.

use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use tempfile::TempDir;

const BASE: &str = env!("CARGO_BIN_EXE_host-node");
const INSTALLED: &str = "my engine/bin/oneiron";

// A child starting in a parallel test can briefly inherit an open staging writer, making
// the next exec of that file fail with ETXTBSY even after our own writer has closed.
static STAGING: Mutex<()> = Mutex::new(());

fn home() -> TempDir {
    tempfile::Builder::new()
        .prefix("user home ")
        .tempdir()
        .unwrap()
}

fn command(root: &Path, exe: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.current_dir(root)
        .env("HOME", root)
        .env("ONEIRON_DOOR", root.join("my engine/keys/door"));
    cmd
}

fn stdout(cmd: &mut Command) -> String {
    let out = cmd.output().unwrap_or_else(|e| panic!("{cmd:?}: {e}"));
    assert!(
        out.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn install(root: &Path, exe: &Path, from: Option<&Path>) -> PathBuf {
    let mut cmd = command(root, exe);
    cmd.args(["host", "init", "--to"])
        .arg(root.join("my engine"));
    if let Some(source) = from {
        cmd.arg("--from").arg(source);
    }
    let installed = root.join(INSTALLED);
    assert_eq!(stdout(&mut cmd), format!("{}\n", installed.display()));
    let meta = installed.symlink_metadata().unwrap();
    assert!(meta.is_file());
    installed
}

fn script(stage: &Path, text: &str) -> PathBuf {
    let file = stage.join("release file");
    fs::write(&file, format!("#!/bin/sh\necho '{text}'\n")).unwrap();
    fs::set_permissions(&file, Permissions::from_mode(0o700)).unwrap();
    file
}

fn mode(file: &Path) -> u32 {
    file.metadata().unwrap().permissions().mode() & 0o7777
}

fn stage(root: &Path, name: &str, source: &Path) -> PathBuf {
    let dir = root.join(name);
    fs::create_dir(&dir).unwrap();
    let staged = dir.join("oneiron");
    fs::copy(source, &staged).unwrap();
    staged
}

fn snapshot(dir: &Path) -> BTreeMap<PathBuf, (u32, Vec<u8>)> {
    let mut tree = BTreeMap::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let meta = path.symlink_metadata().unwrap();
        let bytes = if meta.is_file() {
            fs::read(&path).unwrap()
        } else {
            Vec::new()
        };
        if meta.is_dir() {
            tree.extend(snapshot(&path));
        }
        tree.insert(path, (meta.permissions().mode(), bytes));
    }
    tree
}

fn rejected(root: &Path, args: &[&str], code: i32) {
    let before = snapshot(root);
    let out = command(root, Path::new(BASE))
        .args(["host", "init"])
        .args(args)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(code), "{args:?}");
    assert!(!out.stderr.is_empty());
    assert!(out.stdout.is_empty());
    assert_eq!(snapshot(root), before);
}

#[test]
fn refusals_and_syntax_errors_leave_the_home_untouched() {
    let _guard = STAGING.lock().unwrap_or_else(PoisonError::into_inner);
    let user = home();
    let root = user.path();
    fs::write(root.join("file"), b"keep me").unwrap();
    fs::write(root.join("empty"), []).unwrap();
    fs::create_dir(root.join("blocked")).unwrap();
    fs::write(root.join("blocked/bin"), b"not a directory").unwrap();
    fs::create_dir(root.join("redirect")).unwrap();
    symlink(root, root.join("redirect/bin")).unwrap();
    fs::create_dir_all(root.join("occupied/bin")).unwrap();
    symlink(root.join("file"), root.join("occupied/bin/oneiron")).unwrap();
    for from in ["missing", "empty", "blocked", "occupied/bin/oneiron"] {
        rejected(root, &["--to", "new", "--from", from], 1);
    }
    for to in ["", "file", "blocked", "redirect", "occupied"] {
        rejected(root, &["--to", to], 1);
    }
    rejected(root, &["--to", "--from"], 2);
    rejected(root, &["--to", "new", "--from"], 2);
    rejected(root, &["--to", "new", "--unknown"], 2);
    rejected(root, &["--from", "file"], 2);
}

// The places nobody named are the linked program's to choose.
#[test]
fn the_base_host_sets_up_no_vault() {
    let _guard = STAGING.lock().unwrap_or_else(PoisonError::into_inner);
    let user = home();
    for args in [
        &[][..],
        &["--no-shell-changes"],
        &["--path", "vault"],
        &["--to", "engine", "--path", "vault"],
    ] {
        rejected(user.path(), args, 2);
    }
}

fn client(root: &Path, args: &[&str]) -> Value {
    let text = stdout(command(root, &root.join(INSTALLED)).args(args));
    let value: Value = serde_json::from_str(&text).unwrap();
    value.get("output").cloned().unwrap_or(value)
}

// Reap the host even if an assertion fails while the door is open.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Running {
    fn start(root: &Path) -> Self {
        let child = command(root, &root.join(INSTALLED))
            .args(["run", "my engine/data", "my engine/keys"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut host = Self(child);
        let start = Instant::now();
        while UnixStream::connect(root.join("my engine/keys/door")).is_err() {
            assert!(host.0.try_wait().unwrap().is_none(), "host exited early");
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "door did not open"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        host
    }

    fn stop(mut self, root: &Path) {
        client(root, &["stop"]);
        assert!(self.0.wait().unwrap().success());
    }
}

fn save(root: &Path, place: &str, text: &str) -> Value {
    client(root, &["install", "notes"]);
    // As in the host guard, allow the next turn to put the pack into force.
    std::thread::sleep(Duration::from_secs(2));
    let args = json!({
        "kind": "observation", "title": "Keepsake", "text": text, "tags": [], "about": [],
        "overrides": {"extraction": null, "level": null, "retention": null,
                      "archive_after_days": null},
        "source": "UserStated", "written_from": [], "origin": null
    });
    let created = client(
        root,
        &["call", "notes.create", "--place", place, &args.to_string()],
    );
    created["note"].clone()
}

fn read(root: &Path, place: &str, note: &Value) -> String {
    let args = json!({"note": note}).to_string();
    let view = client(root, &["call", "notes.brief.view", "--place", place, &args]);
    view["text"].as_str().unwrap().to_owned()
}
