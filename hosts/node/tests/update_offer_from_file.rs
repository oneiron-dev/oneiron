//! `host update --offer <program file> --record <release record>`, each run a fresh `host-node`
//! process with a disposable HOME and no standard input. The programs A, B and C are scripts that
//! print their marker and log each run: what is installed is judged by what the installed command
//! runs, and a program that an offer ran would show in the log.

use ring::digest::{SHA256, digest};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const NODE: &str = env!("CARGO_BIN_EXE_host-node");
const MISMATCH: &str = "host.update_hash_mismatch: ";
const B_CHANGES: &[&str] = &["B's first change", "B's second change"];

/// Each folder and file under a root: its bits, inode and modification time and, for a file, its
/// bytes. A file staged there and removed again shows in its folder's modification time.
type Tree = BTreeMap<PathBuf, (u32, u64, i64, i64, Option<Vec<u8>>)>;

/// A disposable HOME and, beside it, the programs and records offered to it and the run log.
struct Home {
    dir: tempfile::TempDir,
    files: tempfile::TempDir,
}

impl Home {
    fn new() -> Home {
        Home {
            dir: tempfile::tempdir().unwrap(),
            files: tempfile::tempdir().unwrap(),
        }
    }

    /// A home with A installed and B waiting, both offered from files, in on-press mode.
    fn with_a_installed_and_b_waiting() -> Home {
        let home = Home::new();
        home.offer_matching("A", "1.0.0-a", &[]);
        home.ok(&["--mode", "on-press"]);
        home.offer_matching("B", "1.0.0-b", B_CHANGES);
        home
    }

    fn engine(&self) -> PathBuf {
        self.dir.path().join(".oneiron")
    }

    fn command(&self) -> PathBuf {
        self.engine().join("bin/oneiron")
    }

    fn file(&self, name: &str) -> PathBuf {
        self.files.path().join(name)
    }

    /// Program `marker`: a script that logs `marker` and prints `marker-<marker>`.
    fn program(&self, marker: &str) -> PathBuf {
        let path = self.file(&format!("program-{marker}"));
        let log = self.file("runs.log");
        let script = format!(
            "#!/bin/sh\necho {marker} >> '{}'\necho marker-{marker}\n",
            log.display()
        );
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn record(&self, text: &str) -> PathBuf {
        let path = self.file("release-record.json");
        std::fs::write(&path, text).unwrap();
        path
    }

    /// The markers of the programs run so far, in order.
    fn runs(&self) -> Vec<String> {
        match std::fs::read_to_string(self.file("runs.log")) {
            Ok(text) => text.lines().map(str::to_string).collect(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => panic!("the run log cannot be read: {error}"),
        }
    }

    /// The marker the installed command prints.
    fn installed(&self) -> String {
        let output = Command::new(self.command())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        accepted(&output).trim().to_string()
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(NODE)
            .args(["host", "update"])
            .args(args)
            .env("HOME", self.dir.path())
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        accepted(&self.run(args))
    }

    fn offer(&self, program: &Path, record: &Path) -> Output {
        self.run(&["--offer", word(program), "--record", word(record)])
    }

    /// Offers program `marker` with a record that names its true hashes; what the offer printed.
    fn offer_matching(&self, marker: &str, version: &str, changes: &[&str]) -> String {
        let program = self.program(marker);
        let record = self.record(&matching(&program, version, changes).to_string());
        accepted(&self.offer(&program, &record))
    }

    /// `--status --json` reports `mode` and the version and changes of what waits, or neither.
    fn assert_status(&self, mode: &str, waiting: Option<(&str, &[&str])>) {
        let value: Value = serde_json::from_str(&self.ok(&["--status", "--json"])).unwrap();
        let (version, changes) = match waiting {
            Some((version, changes)) => (json!(version), json!(changes)),
            None => (Value::Null, Value::Null),
        };
        assert_eq!(value["mode"], mode, "{value}");
        assert_eq!(value.get("waiting_version"), Some(&version), "{value}");
        assert_eq!(value.get("waiting_changes"), Some(&changes), "{value}");
    }

    fn tree(&self) -> Tree {
        let mut found = Tree::new();
        let mut folders = vec![self.dir.path().to_path_buf()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder).unwrap() {
                let path = entry.unwrap().path();
                let meta = std::fs::symlink_metadata(&path).unwrap();
                let bytes = if meta.is_dir() {
                    folders.push(path.clone());
                    None
                } else {
                    Some(std::fs::read(&path).unwrap())
                };
                let place = (
                    meta.mode(),
                    meta.ino(),
                    meta.mtime(),
                    meta.mtime_nsec(),
                    bytes,
                );
                found.insert(path, place);
            }
        }
        found
    }
}

/// The standard output of a run that succeeds.
fn accepted(output: &Output) -> String {
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "failed: {error}");
    String::from_utf8(output.stdout.clone()).unwrap()
}

/// The error of a run that is refused: exit 1, a message, and nothing on the standard output.
fn refusal(output: &Output) -> String {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let error = String::from_utf8(output.stderr.clone()).unwrap();
    assert!(!error.trim().is_empty(), "no error was printed");
    error
}

fn word(path: &Path) -> &str {
    path.to_str().unwrap()
}

fn blake3(path: &Path) -> String {
    let bytes = std::fs::read(path).unwrap();
    core_base::hex::encode(&core_base::fingerprint::file_hash(&bytes))
}

fn sha256(path: &Path) -> String {
    let bytes = std::fs::read(path).unwrap();
    core_base::hex::encode(digest(&SHA256, &bytes).as_ref())
}

/// A record that names both true hashes of `program`.
fn matching(program: &Path, version: &str, changes: &[&str]) -> Value {
    json!({
        "version": version,
        "changes": changes,
        "executable_hash": blake3(program),
        "sha256": sha256(program),
    })
}

/// Records for `program` that are wrong about it: each names, in one field or the other, the hash
/// of `other`.
fn mismatching(program: &Path, other: &Path) -> [Value; 4] {
    let version = "2.0.0-c";
    [
        json!({ "version": version, "executable_hash": blake3(other) }),
        json!({ "version": version, "sha256": sha256(other) }),
        json!({ "version": version, "executable_hash": blake3(program), "sha256": sha256(other) }),
        json!({ "version": version, "executable_hash": blake3(other), "sha256": sha256(program) }),
    ]
}

#[test]
fn on_press_an_update_offered_from_a_file_waits_until_now_installs_it() {
    let home = Home::new();
    let (a, b) = (home.program("A"), home.program("B"));

    // With no mode chosen the offer installs. One hash in the record is enough: here SHA-256.
    let record = home.record(&json!({ "version": "1.0.0-a", "sha256": sha256(&a) }).to_string());
    assert_eq!(
        accepted(&home.offer(&a, &record)),
        "installed update: 1.0.0-a\n"
    );

    // B waits with its version and its changes. The flags may come in the other order, and here
    // the record names the `FileHasher` hash.
    home.ok(&["--mode", "on-press"]);
    let record = json!({
        "version": "1.0.0-b",
        "changes": B_CHANGES,
        "executable_hash": blake3(&b),
    });
    let record = home.record(&record.to_string());
    let told = home.ok(&["--record", word(&record), "--offer", word(&b)]);
    assert_eq!(
        told,
        "waiting update: 1.0.0-b\nwaiting changes:\n- B's first change\n- B's second change\n"
    );
    assert!(home.runs().is_empty(), "an offer ran a program");
    assert_eq!(home.installed(), "marker-A");
    home.assert_status("on-press", Some(("1.0.0-b", B_CHANGES)));

    let told = home.ok(&["--now"]);
    assert!(told.contains("installed waiting update: 1.0.0-b"), "{told}");
    assert_eq!(home.installed(), "marker-B");
    home.assert_status("on-press", None);
    assert_eq!(home.runs(), ["A", "B", "B"]);
}

#[test]
fn an_update_file_that_does_not_match_its_record_is_refused_and_nothing_waits() {
    for mode in [None, Some("automatic"), Some("on-press")] {
        let home = Home::new();
        if let Some(mode) = mode {
            home.ok(&["--mode", mode]);
        }
        let (a, c) = (home.program("A"), home.program("C"));
        let kept = home.tree();
        for record in mismatching(&c, &a) {
            let refused = refusal(&home.offer(&c, &home.record(&record.to_string())));
            assert!(refused.starts_with(MISMATCH), "{record}: {refused}");
            assert_eq!(home.tree(), kept, "{record} changed the home");
        }
        assert!(!home.command().exists(), "a mismatch was installed");
        home.assert_status(mode.unwrap_or("automatic"), None);
        assert!(home.runs().is_empty(), "an offer ran a program");
    }
}

#[test]
fn a_mismatch_leaves_the_installed_command_and_the_waiting_update_alone() {
    let home = Home::with_a_installed_and_b_waiting();
    let (b, c) = (home.file("program-B"), home.program("C"));
    for mode in ["on-press", "automatic"] {
        home.ok(&["--mode", mode]);
        let kept = home.tree();
        for record in mismatching(&c, &b) {
            let refused = refusal(&home.offer(&c, &home.record(&record.to_string())));
            assert!(refused.starts_with(MISMATCH), "{record}: {refused}");
            assert_eq!(home.tree(), kept, "{record} changed the home");
        }
        home.assert_status(mode, Some(("1.0.0-b", B_CHANGES)));
        assert_eq!(home.installed(), "marker-A");
    }
    assert!(home.ok(&["--now"]).contains("1.0.0-b"));
    assert_eq!(home.installed(), "marker-B");
}

#[test]
fn an_automatic_update_offered_from_a_file_is_installed_at_once() {
    let home = Home::with_a_installed_and_b_waiting();
    home.ok(&["--mode", "automatic"]);
    let told = home.offer_matching("C", "2.0.0-c", &["C is new"]);
    assert_eq!(told, "installed update: 2.0.0-c\nchanges:\n- C is new\n");
    assert_eq!(home.runs(), ["C"], "C has one first run");
    assert_eq!(home.installed(), "marker-C");
    home.assert_status("automatic", None);
}

#[test]
fn a_pinned_update_mode_refuses_a_matching_file_and_changes_nothing() {
    let home = Home::with_a_installed_and_b_waiting();
    home.ok(&["--pin"]);
    let c = home.program("C");
    let record = home.record(&matching(&c, "2.0.0-c", &["C is new"]).to_string());
    let kept = home.tree();

    let refused = refusal(&home.offer(&c, &record));
    assert!(refused.contains("pinned"), "{refused}");
    assert_eq!(home.tree(), kept, "a refusal changed the home");
    home.assert_status("pinned", Some(("1.0.0-b", B_CHANGES)));
    assert_eq!(home.installed(), "marker-A");
}

#[test]
fn an_update_record_that_does_not_read_is_refused_and_changes_nothing() {
    let home = Home::new();
    let a = home.program("A");
    let hash = sha256(&a);
    let version = "3.0.0-a";
    let cases = [
        ("{ damaged".to_string(), "invalid JSON"),
        (json!([version, hash]).to_string(), "JSON object"),
        (json!({ "sha256": hash }).to_string(), "version"),
        (
            json!({ "version": "", "sha256": hash }).to_string(),
            "version",
        ),
        (
            json!({ "version": " ", "sha256": hash }).to_string(),
            "version",
        ),
        (
            json!({ "version": 3, "sha256": hash }).to_string(),
            "version",
        ),
        (
            json!({ "version": version, "changes": "one", "sha256": hash }).to_string(),
            "changes",
        ),
        (
            json!({ "version": version, "changes": [1], "sha256": hash }).to_string(),
            "changes",
        ),
        (
            json!({ "version": version }).to_string(),
            "no executable_hash or sha256",
        ),
        (
            json!({ "version": version, "sha256": null }).to_string(),
            "sha256 is not",
        ),
        (
            json!({ "version": version, "sha256": hash[1..] }).to_string(),
            "sha256 is not",
        ),
        (
            json!({ "version": version, "executable_hash": "", "sha256": hash }).to_string(),
            "executable_hash is not",
        ),
    ];
    for (text, why) in cases {
        let refused = refusal(&home.offer(&a, &home.record(&text)));
        assert!(refused.contains(why), "{text}: {refused}");
        assert!(refused.contains("release-record.json"), "{text}: {refused}");
    }
    let refused = refusal(&home.offer(&a, &home.file("no-such-record")));
    assert!(refused.contains("cannot read release record"), "{refused}");
    assert!(!home.engine().exists(), "a refusal made the engine home");
}

/// The record's version and both its hashes are true of C, so only its null `changes` can refuse
/// it.
#[test]
fn an_update_record_with_null_changes_leaves_the_installed_and_the_waiting_release_alone() {
    let home = Home::with_a_installed_and_b_waiting();
    let c = home.program("C");
    let mut record = matching(&c, "2.0.0-c", &[]);
    record["changes"] = Value::Null;
    let record = home.record(&record.to_string());
    for mode in ["on-press", "automatic"] {
        home.ok(&["--mode", mode]);
        let kept = home.tree();
        let refused = refusal(&home.offer(&c, &record));
        let why = "release-record.json: changes is null";
        assert!(
            refused.starts_with("cannot parse release record "),
            "{mode}: {refused}"
        );
        assert!(refused.contains(why), "{mode}: {refused}");
        assert_eq!(home.tree(), kept, "{mode}: a refusal changed the home");
        home.assert_status(mode, Some(("1.0.0-b", B_CHANGES)));
        assert_eq!(home.installed(), "marker-A");
    }
    assert!(home.ok(&["--now"]).contains("1.0.0-b"));
    assert_eq!(home.installed(), "marker-B");
}

/// Each record here is true of the bytes that reading the program's path would give, so only what
/// the path is can refuse it.
#[test]
fn an_update_program_that_is_no_regular_file_is_refused() {
    let home = Home::new();
    let a = home.program("A");
    let (link, missing) = (home.file("link-to-A"), home.file("no-such-program"));
    symlink(&a, &link).unwrap();
    let device = Path::new("/dev/null");
    let true_of_a = matching(&a, "4.0.0", &[]);
    let cases: [(&Path, Value, &str); 4] = [
        (&link, true_of_a.clone(), "symlink"),
        (device, matching(device, "4.0.0", &[]), "not a regular file"),
        (home.files.path(), true_of_a.clone(), "not a regular file"),
        (&missing, true_of_a, "no such file"),
    ];
    for (program, record, why) in cases {
        let refused = refusal(&home.offer(program, &home.record(&record.to_string())));
        assert!(refused.contains(why), "{program:?}: {refused}");
    }
    assert!(!home.engine().exists(), "a refusal made the engine home");
}

#[test]
fn the_usage_of_host_update_names_the_offer_from_a_file() {
    let home = Home::new();
    let line = "host update --offer <program file> --record <release record>";
    let cases: [&[&str]; 6] = [
        &["--offer"],
        &["--offer", "program"],
        &["--record", "record"],
        &["--offer", "program", "--record"],
        &["--offer", "program", "--offer", "program"],
        &["--offer", "program", "--record", "record", "--now"],
    ];
    for args in cases {
        let output = home.run(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(line), "{args:?}: {error}");
    }
    let output = Command::new(NODE).stdin(Stdio::null()).output().unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains(line), "{error}");
    assert!(
        !home.engine().exists(),
        "a usage error made the engine home"
    );
}
