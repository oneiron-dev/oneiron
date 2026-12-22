//! The idle installation's updates. `offer_verified` runs in a child of this test program that
//! has a disposable HOME of its own (HOME is the whole process's: a child sets it safely) and
//! runs one test to its end, and `host update` runs in fresh `host-node` processes with no
//! standard input. The releases A, B and C are scripts that print their marker and log each
//! run: what is installed is judged by what the installed command runs, and a release the
//! updater ran would show in the log.

use host_node::update::offer_verified;
use serde_json::Value;
use std::collections::BTreeMap;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const NODE: &str = env!("CARGO_BIN_EXE_host-node");
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The test a child of this program runs to make one offer: see [`Offer`].
const CHILD_TEST: &str = "an_offer_runs_in_a_child_with_its_own_home";
const CHILD_VERSION: &str = "UPDATE_IDLE_OFFER_VERSION";
const CHILD_EXECUTABLE: &str = "UPDATE_IDLE_OFFER_EXECUTABLE";
const CHILD_ANSWER: &str = "UPDATE_IDLE_OFFER_ANSWER";
/// The answer of an offer that was taken; a refused one answers this prefix and its message.
const OFFERED: &str = "offered";
const REFUSED: &str = "refused: ";

/// Each folder and file under a root: its permission bits and, for a file, its bytes.
type Tree = BTreeMap<PathBuf, (u32, Option<Vec<u8>>)>;

/// The offer a child of this program was started to make, with the HOME it was given: its
/// release, and the file its answer goes to.
struct Offer {
    version: String,
    executable: PathBuf,
    answer: PathBuf,
}

impl Offer {
    /// The offer this process was started to make, when it is such a child.
    fn asked() -> Option<Offer> {
        let version = std::env::var_os(CHILD_VERSION)?;
        let executable = std::env::var_os(CHILD_EXECUTABLE).expect("the child names no release");
        let answer = std::env::var_os(CHILD_ANSWER).expect("the child names no answer file");
        Some(Offer {
            version: version.into_string().expect("the version is not UTF-8"),
            executable: executable.into(),
            answer: answer.into(),
        })
    }

    /// The real `offer_verified`, in this process; what came of it goes to the answer file.
    fn make(&self) {
        let answer = match offer_verified(&self.version, &self.executable) {
            Ok(()) => OFFERED.to_string(),
            Err(error) => format!("{REFUSED}{error}"),
        };
        std::fs::write(&self.answer, answer).unwrap();
    }
}

/// A disposable HOME and, beside it, the releases offered to it and the log of their runs.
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

    /// Release `marker`: a script that logs `marker` and prints `marker-<marker>`.
    fn release(&self, marker: &str) -> PathBuf {
        let path = self.releases.path().join(format!("release-{marker}"));
        let log = self.run_log();
        let script = format!(
            "#!/bin/sh\necho {marker} >> '{}'\necho marker-{marker}\n",
            log.display()
        );
        std::fs::write(&path, script).unwrap();
        chmod(&path, 0o755);
        path
    }

    fn run_log(&self) -> PathBuf {
        self.releases.path().join("runs.log")
    }

    /// The markers of the releases run so far, in order.
    fn runs(&self) -> Vec<String> {
        match std::fs::read_to_string(self.run_log()) {
            Ok(text) => text.lines().map(str::to_string).collect(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => panic!("the run log cannot be read: {error}"),
        }
    }

    /// Runs the installed command `$HOME/.oneiron/bin/oneiron`; the marker it prints.
    fn installed(&self) -> String {
        let output = Command::new(self.command())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "the installed command failed: {}",
            stderr(&output)
        );
        stdout(&output).trim().to_string()
    }

    /// `offer_verified(version, executable)` in a child of this program with this HOME, which
    /// runs [`CHILD_TEST`] alone to its end: done, or the message of its refusal.
    fn offer(&self, version: &str, executable: &Path) -> Result<(), String> {
        let answer = self.releases.path().join("offer-answer");
        let _ = std::fs::remove_file(&answer);
        let output = Command::new(std::env::current_exe().unwrap())
            .args([CHILD_TEST, "--exact", "--test-threads=1"])
            .env("HOME", self.path())
            .env(CHILD_VERSION, version)
            .env(CHILD_EXECUTABLE, executable)
            .env(CHILD_ANSWER, &answer)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let summary = stdout(&output);
        assert!(output.status.success(), "the child failed: {output:?}");
        assert!(
            summary.contains("1 passed"),
            "the child ran no offer: {summary}"
        );
        let answer = std::fs::read_to_string(&answer).expect("the child wrote no answer");
        match answer.strip_prefix(REFUSED) {
            Some(message) => Err(message.to_string()),
            None if answer == OFFERED => Ok(()),
            None => panic!("the child answered {answer:?}"),
        }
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

    /// The standard output of `host update <args>`, which succeeds.
    fn ok(&self, args: &[&str]) -> String {
        let output = self.run(args);
        assert!(
            output.status.success(),
            "{args:?} failed: {}",
            stderr(&output)
        );
        stdout(&output)
    }

    /// The error message of `host update <args>`, which fails.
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

    /// `--status` and both orders of `--status --json` report `mode` and the waiting version,
    /// beside the fields they had before.
    fn assert_status(&self, mode: &str, waiting: Option<&str>) {
        let text = self.ok(&["--status"]);
        assert!(text.contains(mode), "{text}");
        match waiting {
            Some(version) => {
                let line = format!("waiting update: {version}");
                assert!(text.lines().any(|found| found == line), "{text}");
            }
            None => assert!(!text.contains("waiting update"), "{text}"),
        }
        let want = waiting.map_or(Value::Null, Value::from);
        for args in [["--status", "--json"], ["--json", "--status"]] {
            let value: Value = serde_json::from_str(&self.ok(&args)).unwrap();
            assert_eq!(value["mode"], mode, "{args:?}");
            assert_eq!(value["installed_version"], VERSION, "{args:?}");
            assert!(value.get("pinned_version").is_some(), "{args:?}");
            let path = self.mode_file().display().to_string();
            assert_eq!(value["path"], path, "{args:?}");
            assert_eq!(value.get("waiting_version"), Some(&want), "{args:?}");
        }
    }

    /// Files and folders that are no business of the updater, each with bits of its own: in
    /// HOME, in the engine home and beside the installed command.
    fn plant_sentinels(&self) -> Tree {
        let places = [self.path().to_path_buf(), self.engine(), self.bin()];
        let file_bits = [0o640, 0o604, 0o751];
        for (n, (place, bits)) in places.iter().zip(file_bits).enumerate() {
            let folder = place.join(format!("unrelated-{n}"));
            std::fs::create_dir_all(&folder).unwrap();
            chmod(&folder, 0o750);
            let file = place.join(format!("unrelated-{n}.txt"));
            std::fs::write(&file, format!("unrelated {n}")).unwrap();
            chmod(&file, bits);
        }
        self.sentinels()
    }

    fn sentinels(&self) -> Tree {
        tree(self.path())
            .into_iter()
            .filter(|(path, _)| path.to_string_lossy().contains("unrelated"))
            .collect()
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

fn mode_of(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn chmod(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// The file at `path` as it stands: inode, length, bits and modification time.
fn identity(path: &Path) -> (u64, u64, u32, i64, i64) {
    let meta = std::fs::metadata(path).unwrap();
    let bits = meta.permissions().mode();
    (
        meta.ino(),
        meta.len(),
        bits,
        meta.mtime(),
        meta.mtime_nsec(),
    )
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    names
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

/// In a child that [`Home::offer`] started, the offer itself, made in this process with the
/// child's own HOME. Run as `cargo test` runs it, it starts such a child on a fresh home.
#[test]
fn an_offer_runs_in_a_child_with_its_own_home() {
    match Offer::asked() {
        Some(offer) => offer.make(),
        None => {
            let home = Home::new();
            let a = home.release("A");
            home.offer("0.1.0-a", &a).unwrap();
            assert_eq!(home.installed(), "marker-A");
            assert!(!home.mode_file().exists(), "the offer wrote the mode file");
        }
    }
}

#[test]
fn a_pin_refuses_the_offer_and_the_press() {
    let home = Home::new();
    let (a, b, c) = (home.release("A"), home.release("B"), home.release("C"));
    home.offer("5.0.0-a", &a).unwrap();
    home.ok(&["--mode", "on-press"]);
    home.offer("5.0.0-b", &b).unwrap();
    home.ok(&["--pin"]);
    home.plant_sentinels();
    let kept = tree(home.path());

    let refused = home.offer("5.0.0-c", &c).unwrap_err();
    assert!(refused.contains(VERSION), "{refused}");
    let refused = home.refused(&["--now"]);
    assert!(refused.contains(VERSION), "{refused}");
    assert_eq!(tree(home.path()), kept, "a refusal changed the home");
    home.assert_status("pinned", Some("5.0.0-b"));
    assert_eq!(home.installed(), "marker-A");

    // Unpinned, the mode is on-press again and the press installs what waited through the pin.
    home.ok(&["--unpin"]);
    home.assert_status("on-press", Some("5.0.0-b"));
    assert!(home.ok(&["--now"]).contains("5.0.0-b"));
    assert_eq!(home.installed(), "marker-B");
    assert_eq!(home.runs(), ["A", "B", "B"]);
}
