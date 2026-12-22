//! Integration tests for `update::offer_release` atomic release identity + change metadata
//! pairing, replacement safety, automatic waiting retirement, and legacy safety invariants.
//!
//! All `offer_release` / `offer_verified` calls run in isolated child processes with disposable
//! `HOME` and closed stdin (`Stdio::null()`), and all CLI checks run fresh `host-node` processes
//! with closed stdin.

use host_node::update::{OfferOutcome, VerifiedRelease, offer_release, offer_verified};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const NODE: &str = env!("CARGO_BIN_EXE_host-node");
const VERSION: &str = env!("CARGO_PKG_VERSION");

const CHILD_TEST: &str = "child_release_offer_runner";
const CHILD_REQ: &str = "RELEASE_META_CHILD_REQ";
const CHILD_ANSWER: &str = "RELEASE_META_CHILD_ANSWER";

type Tree = BTreeMap<PathBuf, (u32, Option<Vec<u8>>)>;

struct RestoreMode {
    path: PathBuf,
    mode: u32,
}

impl Drop for RestoreMode {
    fn drop(&mut self) {
        let _ = std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(self.mode));
    }
}

#[derive(Debug, PartialEq, Eq)]
enum ChildOutcome {
    Installed {
        version: String,
        changes: Vec<String>,
        notice: String,
    },
    Waiting {
        version: String,
        changes: Vec<String>,
        notice: String,
    },
    LegacyOk,
}

fn run_child_request(req_path: &Path, answer_path: &Path) {
    let raw = std::fs::read_to_string(req_path).unwrap();
    let req: Value = serde_json::from_str(&raw).unwrap();
    let kind = req["kind"].as_str().unwrap();
    let version = req["version"].as_str().unwrap();
    let answer = match kind {
        "offer_verified" => {
            let path = PathBuf::from(req["path"].as_str().unwrap());
            match offer_verified(version, &path) {
                Ok(()) => json!({ "status": "legacy_ok" }),
                Err(error) => json!({ "status": "err", "message": error.to_string() }),
            }
        }
        "offer_release_path" => {
            let path = PathBuf::from(req["path"].as_str().unwrap());
            let changes = json_strings(&req["changes"]);
            let release = VerifiedRelease::from_path(version, path, changes);
            encode_offer_result(offer_release(&release))
        }
        "offer_release_bytes" => {
            let bytes = req["bytes"].as_str().unwrap().as_bytes().to_vec();
            let changes = json_strings(&req["changes"]);
            let release = VerifiedRelease::from_bytes(version, bytes, changes);
            encode_offer_result(offer_release(&release))
        }
        other => panic!("unknown child request kind: {other}"),
    };
    std::fs::write(answer_path, answer.to_string()).unwrap();
}

fn encode_offer_result(result: std::io::Result<OfferOutcome>) -> Value {
    match result {
        Ok(OfferOutcome::Installed {
            version,
            changes,
            notice,
        }) => json!({
            "status": "installed",
            "version": version,
            "changes": changes,
            "notice": notice,
        }),
        Ok(OfferOutcome::Waiting {
            version,
            changes,
            notice,
        }) => json!({
            "status": "waiting",
            "version": version,
            "changes": changes,
            "notice": notice,
        }),
        Err(error) => json!({
            "status": "err",
            "message": error.to_string(),
        }),
    }
}

fn parse_child_answer(raw: &str) -> Result<ChildOutcome, String> {
    let value: Value = serde_json::from_str(raw).unwrap();
    match value["status"].as_str().unwrap() {
        "installed" => Ok(ChildOutcome::Installed {
            version: value["version"].as_str().unwrap().to_string(),
            changes: json_strings(&value["changes"]),
            notice: value["notice"].as_str().unwrap().to_string(),
        }),
        "waiting" => Ok(ChildOutcome::Waiting {
            version: value["version"].as_str().unwrap().to_string(),
            changes: json_strings(&value["changes"]),
            notice: value["notice"].as_str().unwrap().to_string(),
        }),
        "legacy_ok" => Ok(ChildOutcome::LegacyOk),
        "err" => Err(value["message"].as_str().unwrap().to_string()),
        other => panic!("unexpected child answer status: {other}"),
    }
}

fn json_strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry.as_str().unwrap().to_string())
        .collect()
}

struct Home {
    dir: tempfile::TempDir,
    releases: tempfile::TempDir,
}

impl Home {
    fn new() -> Home {
        Home {
            dir: tempfile::tempdir().unwrap(),
            releases: tempfile::tempdir().unwrap(),
        }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn engine(&self) -> PathBuf {
        self.path().join(".oneiron")
    }

    fn mode_file(&self) -> PathBuf {
        self.engine().join("update-mode.json")
    }

    fn bin(&self) -> PathBuf {
        self.engine().join("bin")
    }

    fn command(&self) -> PathBuf {
        self.bin().join("oneiron")
    }

    fn waiting_dir(&self) -> PathBuf {
        self.engine().join("update-waiting")
    }

    fn waiting_command(&self) -> PathBuf {
        self.waiting_dir().join("oneiron")
    }

    fn waiting_version(&self) -> PathBuf {
        self.waiting_dir().join("version.json")
    }

    fn run_log(&self) -> PathBuf {
        self.releases.path().join("runs.log")
    }

    fn release_script(&self, marker: &str) -> String {
        format!(
            "#!/bin/sh\necho {marker} >> '{}'\necho marker-{marker}\n",
            self.run_log().display()
        )
    }

    fn release(&self, marker: &str) -> PathBuf {
        let path = self.releases.path().join(format!("release-{marker}"));
        std::fs::write(&path, self.release_script(marker)).unwrap();
        chmod(&path, 0o755);
        path
    }

    fn runs(&self) -> Vec<String> {
        match std::fs::read_to_string(self.run_log()) {
            Ok(text) => text.lines().map(str::to_string).collect(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => panic!("cannot read run log: {error}"),
        }
    }

    fn installed(&self) -> String {
        let output = Command::new(self.command())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "installed command failed: {}",
            stderr(&output)
        );
        stdout(&output).trim().to_string()
    }

    fn invoke_child(&self, req: Value) -> Result<ChildOutcome, String> {
        let req_path = self.releases.path().join("child-req.json");
        let answer_path = self.releases.path().join("child-answer.json");
        let _ = std::fs::remove_file(&answer_path);
        std::fs::write(&req_path, req.to_string()).unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args([CHILD_TEST, "--exact", "--test-threads=1"])
            .env("HOME", self.path())
            .env(CHILD_REQ, &req_path)
            .env(CHILD_ANSWER, &answer_path)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let summary = stdout(&output);
        assert!(output.status.success(), "child failed: {output:?}");
        assert!(summary.contains("1 passed"), "child ran no test: {summary}");
        let raw = std::fs::read_to_string(&answer_path).expect("child wrote no answer");
        parse_child_answer(&raw)
    }

    fn offer_release_path(
        &self,
        version: &str,
        executable: &Path,
        changes: &[&str],
    ) -> Result<ChildOutcome, String> {
        self.invoke_child(json!({
            "kind": "offer_release_path",
            "version": version,
            "path": executable.to_string_lossy(),
            "changes": changes,
        }))
    }

    fn offer_release_bytes(
        &self,
        version: &str,
        bytes: &str,
        changes: &[&str],
    ) -> Result<ChildOutcome, String> {
        self.invoke_child(json!({
            "kind": "offer_release_bytes",
            "version": version,
            "bytes": bytes,
            "changes": changes,
        }))
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(NODE)
            .args(["host", "update"])
            .args(args)
            .env("HOME", self.path())
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let output = self.run(args);
        assert!(
            output.status.success(),
            "{args:?} failed: {}",
            stderr(&output)
        );
        stdout(&output)
    }

    fn refused(&self, args: &[&str]) -> String {
        let output = self.run(args);
        assert!(
            !output.status.success(),
            "{args:?} succeeded: {}",
            stdout(&output)
        );
        let message = stderr(&output);
        assert!(!message.trim().is_empty(), "{args:?} printed no error");
        message
    }

    fn assert_status_with_changes(
        &self,
        mode: &str,
        waiting_version: Option<&str>,
        waiting_changes: Option<&[&str]>,
    ) {
        let text = self.ok(&["--status"]);
        assert!(text.contains(mode), "{text}");
        match waiting_version {
            Some(version) => {
                let line = format!("waiting update: {version}");
                assert!(text.lines().any(|found| found == line), "{text}");
            }
            None => {
                assert!(!text.contains("waiting update"), "{text}");
                assert!(!text.contains("waiting changes"), "{text}");
            }
        }
        if let Some(changes) = waiting_changes {
            if !changes.is_empty() {
                assert!(text.contains("waiting changes:"), "{text}");
            }
            for change in changes {
                let line = format!("- {change}");
                assert!(text.lines().any(|found| found == line), "{text}");
            }
        }

        let want_version = waiting_version.map_or(Value::Null, Value::from);
        let want_changes = match waiting_changes {
            Some(changes) => json!(changes),
            None => Value::Null,
        };
        for args in [["--status", "--json"], ["--json", "--status"]] {
            let value: Value = serde_json::from_str(&self.ok(&args)).unwrap();
            assert_eq!(value["mode"], mode, "{args:?}");
            assert_eq!(value["installed_version"], VERSION, "{args:?}");
            assert_eq!(
                value["path"],
                self.mode_file().display().to_string(),
                "{args:?}"
            );
            assert_eq!(
                value.get("waiting_version"),
                Some(&want_version),
                "{args:?}"
            );
            assert_eq!(
                value.get("waiting_changes"),
                Some(&want_changes),
                "{args:?}"
            );
        }
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap()
}

fn inode_of(path: &Path) -> u64 {
    std::fs::symlink_metadata(path).unwrap().ino()
}

fn mode_of(path: &Path) -> u32 {
    std::fs::symlink_metadata(path)
        .unwrap()
        .permissions()
        .mode()
        & 0o777
}

fn chmod(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

fn names(folder: &Path) -> Vec<String> {
    let mut entries: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    entries.sort();
    entries
}

fn tree(root: &Path) -> Tree {
    let mut found = Tree::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            let meta = std::fs::symlink_metadata(&path).unwrap();
            let bytes = if meta.is_dir() {
                folders.push(path.clone());
                None
            } else {
                Some(read(&path))
            };
            found.insert(path, (meta.permissions().mode() & 0o7777, bytes));
        }
    }
    found
}

#[test]
fn child_release_offer_runner() {
    match (std::env::var_os(CHILD_REQ), std::env::var_os(CHILD_ANSWER)) {
        (Some(req), Some(answer)) => run_child_request(Path::new(&req), Path::new(&answer)),
        _ => {
            let home = Home::new();
            let a = home.release("A");
            let outcome = home
                .offer_release_path("0.1.0-a", &a, &["initial release"])
                .unwrap();
            assert!(matches!(outcome, ChildOutcome::Installed { .. }));
            assert_eq!(home.installed(), "marker-A");
        }
    }
}

#[test]
fn failed_replacement_staging_preserves_waiting_b_bytes_changes_and_installed_a() {
    let home = Home::new();
    let (a, b, c) = (home.release("A"), home.release("B"), home.release("C"));
    let b_changes = ["B-only change 1", "B-only change 2"];
    let c_changes = ["C-only change 1", "C-only change 2"];

    home.offer_release_path("3.0.0-a", &a, &["A baseline"])
        .unwrap();
    home.ok(&["--mode", "on-press"]);
    home.offer_release_path("3.0.0-b", &b, &b_changes).unwrap();

    let a_bytes = read(&home.command());
    let a_inode = inode_of(&home.command());
    let b_bytes = read(&home.waiting_command());
    let b_inode = inode_of(&home.waiting_command());
    let b_meta_bytes = read(&home.waiting_version());
    let b_meta_inode = inode_of(&home.waiting_version());
    let waiting_entries = names(&home.waiting_dir());

    let assert_b_and_a_intact = || {
        assert_eq!(read(&home.command()), a_bytes);
        assert_eq!(inode_of(&home.command()), a_inode);
        assert_eq!(home.installed(), "marker-A");
        assert_eq!(read(&home.waiting_command()), b_bytes);
        assert_eq!(inode_of(&home.waiting_command()), b_inode);
        assert_eq!(read(&home.waiting_version()), b_meta_bytes);
        assert_eq!(inode_of(&home.waiting_version()), b_meta_inode);
        assert_eq!(names(&home.waiting_dir()), waiting_entries);
        let status = home.ok(&["--status"]);
        assert!(!status.contains("3.0.0-c"), "{status}");
        assert!(!status.contains("C-only"), "{status}");
        home.assert_status_with_changes("on-press", Some("3.0.0-b"), Some(&b_changes));
    };

    // 1. Missing source path.
    let missing = home.releases.path().join("release-missing");
    assert!(
        home.offer_release_path("3.0.0-c", &missing, &c_changes)
            .is_err()
    );
    assert_b_and_a_intact();

    // 2. Unreadable source path.
    let unreadable = home.release("C-unreadable");
    chmod(&unreadable, 0o000);
    let _restore_unreadable = RestoreMode {
        path: unreadable.clone(),
        mode: 0o600,
    };
    assert!(std::fs::read(&unreadable).is_err());
    assert!(
        home.offer_release_path("3.0.0-c", &unreadable, &c_changes)
            .is_err()
    );
    assert_b_and_a_intact();

    // 3. Directory source path (EISDIR).
    let source_dir = home.releases.path().join("release-dir");
    std::fs::create_dir_all(&source_dir).unwrap();
    assert!(
        home.offer_release_path("3.0.0-c", &source_dir, &c_changes)
            .is_err()
    );
    assert_b_and_a_intact();

    // 4. Read-only `update-waiting` directory prevents exclusive staging.
    chmod(&home.waiting_dir(), 0o500);
    let _restore_waiting = RestoreMode {
        path: home.waiting_dir(),
        mode: 0o700,
    };
    assert!(home.offer_release_path("3.0.0-c", &c, &c_changes).is_err());
    chmod(&home.waiting_dir(), 0o700);
    assert_b_and_a_intact();

    // Subsequent `--now` installs B cleanly with B's exact bytes and changes.
    let pressed = home.ok(&["--now"]);
    assert!(
        pressed.contains("installed waiting update: 3.0.0-b"),
        "{pressed}"
    );
    for change in b_changes {
        assert!(pressed.contains(change), "{pressed}");
    }
    assert_eq!(home.installed(), "marker-B");
    home.assert_status_with_changes("on-press", None, None);
    assert!(
        !home.runs().iter().any(|marker| marker.starts_with('C')),
        "failed replacement candidate ran: {:?}",
        home.runs()
    );
}
