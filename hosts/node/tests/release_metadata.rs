//! Integration tests for `update::offer_release` atomic release identity + change metadata
//! pairing, replacement safety, automatic waiting retirement, and legacy safety invariants.
//!
//! All `offer_release` / `offer_verified` calls run in isolated child processes with disposable
//! `HOME` and closed stdin (`Stdio::null()`), and all CLI checks run fresh `host-node` processes
//! with closed stdin.

use host_node::update::{OfferOutcome, VerifiedRelease, offer_release, offer_verified};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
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

    fn offer_legacy(&self, version: &str, executable: &Path) -> Result<(), String> {
        self.invoke_child(json!({
            "kind": "offer_verified",
            "version": version,
            "path": executable.to_string_lossy(),
        }))
        .map(|_| ())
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
fn on_press_replacement_keeps_c_metadata_and_bytes_atomically_paired_across_fresh_processes() {
    let home = Home::new();
    let (a, b, c) = (home.release("A"), home.release("B"), home.release("C"));
    let a_changes = ["release-A initial baseline"];
    let b_changes = ["release-B policy split", "release-B exclusive staging"];
    let c_changes = ["release-C atomic pairing", "release-C retire waiting"];

    let installed_a = home.offer_release_path("1.0.0-a", &a, &a_changes).unwrap();
    match installed_a {
        ChildOutcome::Installed {
            version,
            changes,
            notice,
        } => {
            assert_eq!(version, "1.0.0-a");
            assert_eq!(changes, a_changes);
            assert!(notice.contains("installed update: 1.0.0-a"), "{notice}");
        }
        other => panic!("expected Installed for A, got {other:?}"),
    }
    assert!(home.runs().is_empty(), "offer executed candidate release");
    assert_eq!(home.installed(), "marker-A");

    home.ok(&["--mode", "on-press"]);

    // Supply B with B's changes while in on-press.
    let waiting_b = home.offer_release_path("1.0.0-b", &b, &b_changes).unwrap();
    match waiting_b {
        ChildOutcome::Waiting {
            version,
            changes,
            notice,
        } => {
            assert_eq!(version, "1.0.0-b");
            assert_eq!(changes, b_changes);
            assert!(!notice.contains("installed"), "{notice}");
            assert!(notice.contains("waiting update: 1.0.0-b"), "{notice}");
        }
        other => panic!("expected Waiting for B, got {other:?}"),
    }
    assert_eq!(read(&home.waiting_command()), read(&b));
    assert_eq!(home.installed(), "marker-A");
    home.assert_status_with_changes("on-press", Some("1.0.0-b"), Some(&b_changes));

    // Replace waiting B with C and C's changes.
    let waiting_c = home.offer_release_path("1.0.0-c", &c, &c_changes).unwrap();
    match waiting_c {
        ChildOutcome::Waiting {
            version,
            changes,
            notice,
        } => {
            assert_eq!(version, "1.0.0-c");
            assert_eq!(changes, c_changes);
            assert!(!notice.contains("installed"), "{notice}");
            assert!(notice.contains("waiting update: 1.0.0-c"), "{notice}");
        }
        other => panic!("expected Waiting for C, got {other:?}"),
    }

    // Reopen through fresh host-node processes with closed stdin: only C and C's exact changes
    // are visible, paired to C's bytes, while A still runs prior to `--now`.
    let status_text = home.ok(&["--status"]);
    assert!(!status_text.contains("1.0.0-b"), "{status_text}");
    assert!(!status_text.contains("release-B"), "{status_text}");
    home.assert_status_with_changes("on-press", Some("1.0.0-c"), Some(&c_changes));
    assert_eq!(read(&home.waiting_command()), read(&c));
    assert_eq!(home.installed(), "marker-A");
    assert_eq!(home.runs(), ["A", "A", "A"], "waiting releases ran early");

    // `--now` installs C cleanly and reports C with C's changes.
    let pressed = home.ok(&["--now"]);
    assert!(
        pressed.contains("installed waiting update: 1.0.0-c"),
        "{pressed}"
    );
    for change in c_changes {
        assert!(pressed.contains(change), "{pressed}");
    }
    assert!(!pressed.contains("1.0.0-b"), "{pressed}");
    assert!(!pressed.contains("release-B"), "{pressed}");

    assert_eq!(home.installed(), "marker-C");
    assert!(!home.waiting_command().exists());
    assert!(!home.waiting_version().exists());
    home.assert_status_with_changes("on-press", None, None);
    assert_eq!(home.runs(), ["A", "A", "A", "C", "C"]);
}

#[test]
fn offer_release_from_bytes_pairs_identity_bytes_and_changes_end_to_end() {
    let home = Home::new();
    let script_a = home.release_script("A");
    let script_b = home.release_script("B");
    let script_c = home.release_script("C");
    let b_changes = ["bytes-B note 1"];
    let c_changes = ["bytes-C note 1", "bytes-C note 2"];

    let outcome_a = home
        .offer_release_bytes("2.0.0-a", &script_a, &["bytes-A initial"])
        .unwrap();
    assert!(matches!(outcome_a, ChildOutcome::Installed { .. }));
    assert_eq!(home.installed(), "marker-A");

    home.ok(&["--mode", "on-press"]);
    let outcome_b = home
        .offer_release_bytes("2.0.0-b", &script_b, &b_changes)
        .unwrap();
    assert!(matches!(outcome_b, ChildOutcome::Waiting { .. }));
    home.assert_status_with_changes("on-press", Some("2.0.0-b"), Some(&b_changes));

    let outcome_c = home
        .offer_release_bytes("2.0.0-c", &script_c, &c_changes)
        .unwrap();
    assert!(matches!(outcome_c, ChildOutcome::Waiting { .. }));
    home.assert_status_with_changes("on-press", Some("2.0.0-c"), Some(&c_changes));
    assert_eq!(read(&home.waiting_command()), script_c.as_bytes());
    assert_eq!(home.installed(), "marker-A");

    let pressed = home.ok(&["--now"]);
    assert!(pressed.contains("2.0.0-c"), "{pressed}");
    for change in c_changes {
        assert!(pressed.contains(change), "{pressed}");
    }
    assert_eq!(home.installed(), "marker-C");
    home.assert_status_with_changes("on-press", None, None);
    assert_eq!(home.runs(), ["A", "A", "C", "C"]);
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

#[test]
fn failed_replacement_refuses_symlink_and_unsafe_waiting_targets_without_tearing() {
    let home = Home::new();
    let (a, b, c) = (home.release("A"), home.release("B"), home.release("C"));
    let b_changes = ["B-safe change"];
    let c_changes = ["C-blocked change"];

    home.offer_release_path("4.0.0-a", &a, &["A baseline"])
        .unwrap();
    home.ok(&["--mode", "on-press"]);
    home.offer_release_path("4.0.0-b", &b, &b_changes).unwrap();

    let a_bytes = read(&home.command());
    let a_inode = inode_of(&home.command());
    let b_bytes = read(&home.waiting_command());
    let b_meta_bytes = read(&home.waiting_version());

    // Case 1: Symlink at `update-waiting` directory.
    let saved_waiting = home.path().join("saved-waiting");
    std::fs::rename(home.waiting_dir(), &saved_waiting).unwrap();
    let external_dir = home.path().join("external-waiting");
    std::fs::create_dir_all(&external_dir).unwrap();
    let ext_cmd = external_dir.join("oneiron");
    let ext_ver = external_dir.join("version.json");
    std::fs::write(&ext_cmd, b"keep-external-cmd\n").unwrap();
    std::fs::write(&ext_ver, b"{\"version\":\"9.9.9\"}\n").unwrap();
    symlink(&external_dir, home.waiting_dir()).unwrap();

    assert!(home.offer_release_path("4.0.0-c", &c, &c_changes).is_err());
    assert_eq!(read(&ext_cmd), b"keep-external-cmd\n");
    assert_eq!(read(&ext_ver), b"{\"version\":\"9.9.9\"}\n");
    assert_eq!(read(&home.command()), a_bytes);
    assert_eq!(inode_of(&home.command()), a_inode);
    assert_eq!(home.installed(), "marker-A");

    std::fs::remove_file(home.waiting_dir()).unwrap();
    std::fs::rename(&saved_waiting, home.waiting_dir()).unwrap();
    home.assert_status_with_changes("on-press", Some("4.0.0-b"), Some(&b_changes));

    // Case 2: Unsafe directory at `update-waiting/version.json` must not unlink B's `oneiron`.
    let b_cmd_inode = inode_of(&home.waiting_command());
    std::fs::remove_file(home.waiting_version()).unwrap();
    std::fs::create_dir(home.waiting_version()).unwrap();
    assert!(home.offer_release_path("4.0.0-c", &c, &c_changes).is_err());
    assert_eq!(read(&home.waiting_command()), b_bytes);
    assert_eq!(inode_of(&home.waiting_command()), b_cmd_inode);
    assert_eq!(home.installed(), "marker-A");
    std::fs::remove_dir(home.waiting_version()).unwrap();
    std::fs::write(home.waiting_version(), &b_meta_bytes).unwrap();
    chmod(&home.waiting_version(), 0o600);

    // Case 3: Symlink at `update-waiting/oneiron` must not overwrite B's `version.json`.
    let b_ver_inode = inode_of(&home.waiting_version());
    std::fs::remove_file(home.waiting_command()).unwrap();
    symlink(&ext_cmd, home.waiting_command()).unwrap();
    assert!(home.offer_release_path("4.0.0-c", &c, &c_changes).is_err());
    assert_eq!(read(&home.waiting_version()), b_meta_bytes);
    assert_eq!(inode_of(&home.waiting_version()), b_ver_inode);
    assert_eq!(read(&ext_cmd), b"keep-external-cmd\n");
    assert_eq!(home.installed(), "marker-A");

    // Case 4: Torn bytes (`C` bytes paired with `B` metadata) are refused by `--status` and `--now`.
    std::fs::remove_file(home.waiting_command()).unwrap();
    std::fs::write(home.waiting_command(), read(&c)).unwrap();
    chmod(&home.waiting_command(), 0o700);
    home.refused(&["--status"]);
    home.refused(&["--status", "--json"]);
    home.refused(&["--now"]);
    assert_eq!(read(&home.command()), a_bytes);
    assert_eq!(inode_of(&home.command()), a_inode);
    assert_eq!(home.installed(), "marker-A");
    assert!(
        !home.runs().iter().any(|marker| marker == "C"),
        "torn C ran unexpectedly: {:?}",
        home.runs()
    );
}

#[test]
fn automatic_offer_release_retires_stale_waiting_metadata_cleanly() {
    let home = Home::new();
    let (a, b, c) = (home.release("A"), home.release("B"), home.release("C"));
    let b_changes = ["stale-B change"];
    let c_changes = ["fresh-C automatic change"];

    home.offer_release_path("5.0.0-a", &a, &["A baseline"])
        .unwrap();
    home.ok(&["--mode", "on-press"]);
    home.offer_release_path("5.0.0-b", &b, &b_changes).unwrap();
    home.ok(&["--mode", "automatic"]);
    home.assert_status_with_changes("automatic", Some("5.0.0-b"), Some(&b_changes));

    let outcome = home.offer_release_path("5.0.0-c", &c, &c_changes).unwrap();
    match outcome {
        ChildOutcome::Installed {
            version,
            changes,
            notice,
        } => {
            assert_eq!(version, "5.0.0-c");
            assert_eq!(changes, c_changes);
            assert!(notice.contains("installed update: 5.0.0-c"), "{notice}");
        }
        other => panic!("expected Installed for automatic C, got {other:?}"),
    }

    assert_eq!(home.installed(), "marker-C");
    assert!(!home.waiting_command().exists());
    assert!(!home.waiting_version().exists());
    home.assert_status_with_changes("automatic", None, None);
    assert!(home.ok(&["--now"]).contains("no waiting update"));
    assert_eq!(home.installed(), "marker-C");
    assert_eq!(home.runs(), ["C", "C", "C"]);
}

#[test]
fn pin_damaged_and_unreadable_mode_refuse_both_offer_release_and_offer_verified_read_only() {
    // 1. Pinned refusal with an older waiting item stays strictly read-only.
    {
        let home = Home::new();
        let (a, b, c) = (home.release("A"), home.release("B"), home.release("C"));
        let b_changes = ["pinned-wait-B change"];
        let c_changes = ["blocked-C change"];

        home.offer_release_path("6.0.0-a", &a, &["A baseline"])
            .unwrap();
        home.ok(&["--mode", "on-press"]);
        home.offer_release_path("6.0.0-b", &b, &b_changes).unwrap();
        home.ok(&["--pin"]);
        let kept = tree(home.path());

        let err_release = home
            .offer_release_path("6.0.0-c", &c, &c_changes)
            .unwrap_err();
        assert!(err_release.contains(VERSION), "{err_release}");
        let err_legacy = home.offer_legacy("6.0.0-c", &c).unwrap_err();
        assert!(err_legacy.contains(VERSION), "{err_legacy}");
        let err_now = home.refused(&["--now"]);
        assert!(err_now.contains(VERSION), "{err_now}");

        assert_eq!(tree(home.path()), kept, "pinned refusal mutated HOME");
        assert_eq!(home.installed(), "marker-A");
        home.assert_status_with_changes("pinned", Some("6.0.0-b"), Some(&b_changes));

        // Unpin preserves `before_pin` (`on-press`) and allows `--now` to install B cleanly.
        home.ok(&["--unpin"]);
        home.assert_status_with_changes("on-press", Some("6.0.0-b"), Some(&b_changes));
        let pressed = home.ok(&["--now"]);
        assert!(pressed.contains("6.0.0-b"), "{pressed}");
        assert!(pressed.contains("pinned-wait-B change"), "{pressed}");
        assert_eq!(home.installed(), "marker-B");
        assert_eq!(home.runs(), ["A", "B", "B"]);
    }

    // 2. Damaged `update-mode.json` refuses both offers read-only; `--unpin` repairs to automatic.
    {
        let home = Home::new();
        let (a, b, c) = (home.release("A"), home.release("B"), home.release("C"));
        let b_changes = ["damaged-wait-B change"];
        let c_changes = ["after-repair-C change"];

        home.offer_release_path("6.1.0-a", &a, &["A baseline"])
            .unwrap();
        home.ok(&["--mode", "on-press"]);
        home.offer_release_path("6.1.0-b", &b, &b_changes).unwrap();
        std::fs::write(home.mode_file(), b"{ damaged mode").unwrap();
        let kept = tree(home.path());

        let err_release = home
            .offer_release_path("6.1.0-c", &c, &c_changes)
            .unwrap_err();
        assert!(err_release.contains("cannot parse"), "{err_release}");
        let err_legacy = home.offer_legacy("6.1.0-c", &c).unwrap_err();
        assert!(err_legacy.contains("cannot parse"), "{err_legacy}");
        home.refused(&["--now"]);
        assert_eq!(tree(home.path()), kept, "damaged refusal mutated HOME");
        assert_eq!(home.installed(), "marker-A");

        home.ok(&["--unpin"]);
        let outcome = home.offer_release_path("6.1.0-c", &c, &c_changes).unwrap();
        assert!(matches!(outcome, ChildOutcome::Installed { .. }));
        assert_eq!(home.installed(), "marker-C");
        assert!(!home.waiting_command().exists());
        assert!(!home.waiting_version().exists());
        assert_eq!(home.runs(), ["A", "C", "C"]);
    }

    // 3. Unreadable `update-mode.json` refuses both offers, `--now`, and `--unpin` read-only.
    {
        let home = Home::new();
        let (a, b, c) = (home.release("A"), home.release("B"), home.release("C"));
        let b_changes = ["unreadable-wait-B change"];
        let c_changes = ["blocked-C change"];

        home.offer_release_path("6.2.0-a", &a, &["A baseline"])
            .unwrap();
        home.ok(&["--mode", "on-press"]);
        home.offer_release_path("6.2.0-b", &b, &b_changes).unwrap();
        let kept = tree(home.path());
        let mode_inode = inode_of(&home.mode_file());
        chmod(&home.mode_file(), 0o000);
        let _restore_mode = RestoreMode {
            path: home.mode_file(),
            mode: 0o600,
        };
        assert!(std::fs::read(home.mode_file()).is_err());

        let err_release = home
            .offer_release_path("6.2.0-c", &c, &c_changes)
            .unwrap_err();
        assert!(err_release.contains("cannot read"), "{err_release}");
        let err_legacy = home.offer_legacy("6.2.0-c", &c).unwrap_err();
        assert!(err_legacy.contains("cannot read"), "{err_legacy}");
        home.refused(&["--now"]);
        home.refused(&["--unpin"]);

        assert_eq!(inode_of(&home.mode_file()), mode_inode);
        assert_eq!(mode_of(&home.mode_file()), 0o000);
        chmod(&home.mode_file(), 0o600);
        assert_eq!(tree(home.path()), kept, "unreadable refusal mutated HOME");
        assert_eq!(home.installed(), "marker-A");
        home.assert_status_with_changes("on-press", Some("6.2.0-b"), Some(&b_changes));
        assert_eq!(home.runs(), ["A"]);
    }
}
