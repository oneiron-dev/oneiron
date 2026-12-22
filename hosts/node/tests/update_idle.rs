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
fn an_absent_mode_installs_the_command_then_replaces_it() {
    let home = Home::new();
    let (a, b) = (home.release("A"), home.release("B"));
    let driver = std::env::current_exe().unwrap();
    let untouched = [identity(&driver), identity(&a), identity(&b)];
    assert!(!home.engine().exists());

    // The first offer in an empty home makes the folders and installs A.
    home.offer("1.0.0-a", &a).unwrap();
    assert!(home.runs().is_empty(), "the offer ran a release");
    assert_eq!(home.installed(), "marker-A");
    assert_eq!(mode_of(&home.engine()), 0o700);
    assert!(!home.mode_file().exists(), "the offer wrote the mode file");
    assert!(
        !home.waiting_dir().exists(),
        "an installed update was kept waiting"
    );
    home.assert_status("automatic", None);

    // B replaces A: the same installed path runs B.
    let sentinels = home.plant_sentinels();
    home.offer("1.0.0-b", &b).unwrap();
    assert_eq!(home.installed(), "marker-B");
    assert!(!home.mode_file().exists(), "the offer wrote the mode file");
    assert_eq!(home.runs(), ["A", "B", "B"]);

    // Staging that fails, from a missing or an unreadable release, leaves B usable.
    let listed = names(&home.bin());
    let missing = home.releases.path().join("release-missing");
    assert!(home.offer("1.0.0-x", &missing).is_err());
    let unreadable = home.release("X");
    chmod(&unreadable, 0o000);
    assert!(
        std::fs::read(&unreadable).is_err(),
        "the release is readable"
    );
    assert!(home.offer("1.0.0-x", &unreadable).is_err());
    assert_eq!(home.installed(), "marker-B");
    assert_eq!(names(&home.bin()), listed, "a failed staging left a file");
    home.assert_status("automatic", None);

    assert_eq!(home.runs(), ["A", "B", "B", "B"]);
    assert_eq!(home.sentinels(), sentinels);
    let after = [identity(&driver), identity(&a), identity(&b)];
    assert_eq!(
        after, untouched,
        "the driver or a release offered was changed"
    );
}

#[test]
fn an_automatic_mode_installs_and_leaves_no_stale_waiting_update() {
    let home = Home::new();
    let (a, b, c) = (home.release("A"), home.release("B"), home.release("C"));
    home.ok(&["--mode", "automatic"]);
    let automatic = read(&home.mode_file());

    // Only `--mode automatic` has run: the command is installed all the same.
    home.offer("2.0.0-a", &a).unwrap();
    assert_eq!(home.installed(), "marker-A");
    assert_eq!(read(&home.mode_file()), automatic);
    let sentinels = home.plant_sentinels();

    // B, kept waiting while the mode was on-press, is stale once C installs under automatic.
    home.ok(&["--mode", "on-press"]);
    home.offer("2.0.0-b", &b).unwrap();
    home.ok(&["--mode", "automatic"]);
    home.assert_status("automatic", Some("2.0.0-b"));
    let automatic = read(&home.mode_file());
    home.offer("2.0.0-c", &c).unwrap();
    assert_eq!(home.installed(), "marker-C");
    assert!(!home.waiting_command().exists(), "B still waits");
    home.assert_status("automatic", None);
    assert!(home.ok(&["--now"]).contains("no waiting update"));
    assert_eq!(home.installed(), "marker-C");

    assert_eq!(home.runs(), ["A", "C", "C", "C"]);
    assert_eq!(read(&home.mode_file()), automatic);
    assert_eq!(home.sentinels(), sentinels);
}

#[test]
fn on_press_keeps_the_update_waiting_until_now() {
    let home = Home::new();
    let (a, b) = (home.release("A"), home.release("B"));
    home.offer("3.0.0-a", &a).unwrap();
    home.ok(&["--mode", "on-press"]);
    let on_press = read(&home.mode_file());
    let sentinels = home.plant_sentinels();

    // Before the press: A stays, and B waits, user-only and not run.
    home.offer("3.0.0-b", &b).unwrap();
    assert!(home.runs().is_empty(), "a release ran");
    assert_eq!(home.installed(), "marker-A");
    assert_eq!(read(&home.waiting_command()), read(&b));
    assert_eq!(mode_of(&home.waiting_dir()), 0o700);
    let bits = mode_of(&home.waiting_command());
    assert_eq!(
        bits & 0o077,
        0,
        "the waiting copy is not user-only: {bits:o}"
    );
    home.assert_status("on-press", Some("3.0.0-b"));
    assert_eq!(read(&home.mode_file()), on_press);

    // The press, in a later process: B is installed, nothing waits, the mode stays.
    let text = home.ok(&["--now"]);
    assert!(text.contains("3.0.0-b"), "{text}");
    assert_eq!(home.installed(), "marker-B");
    assert!(!home.waiting_command().exists(), "B still waits");
    home.assert_status("on-press", None);
    assert_eq!(read(&home.mode_file()), on_press);

    // With nothing waiting, `--now` is the old success.
    assert!(home.ok(&["--now"]).contains("no waiting update"));
    assert_eq!(home.installed(), "marker-B");

    assert_eq!(home.runs(), ["A", "B", "B", "B"]);
    assert_eq!(home.sentinels(), sentinels);
}

#[test]
fn a_newer_offer_replaces_the_pending_one() {
    let home = Home::new();
    let (b, c) = (home.release("B"), home.release("C"));
    home.ok(&["--mode", "on-press"]);
    home.offer("4.0.0-b", &b).unwrap();
    assert!(!home.command().exists(), "an on-press offer installed");
    home.offer("4.0.0-c", &c).unwrap();
    home.assert_status("on-press", Some("4.0.0-c"));
    assert_eq!(read(&home.waiting_command()), read(&c));

    let text = home.ok(&["--now"]);
    assert!(text.contains("4.0.0-c"), "{text}");
    assert_eq!(home.installed(), "marker-C");
    assert!(!home.waiting_command().exists(), "C still waits");
    home.assert_status("on-press", None);
    assert_eq!(home.runs(), ["C"], "the superseded release ran");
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

#[test]
fn a_pin_from_an_absent_mode_refuses_a_first_offer() {
    let home = Home::new();
    let a = home.release("A");
    home.ok(&["--pin"]);
    let kept = tree(home.path());

    let refused = home.offer("5.1.0-a", &a).unwrap_err();
    assert!(refused.contains(VERSION), "{refused}");
    assert_eq!(tree(home.path()), kept, "a refusal changed the home");
    assert!(!home.command().exists());
    assert!(home.runs().is_empty(), "a release ran");
}

#[test]
fn a_damaged_mode_file_refuses_the_offer_and_the_press() {
    let damages: [&[u8]; 3] = [
        b"{ damaged update mode",
        b"{\"mode\":\"pinned\"}",
        b"{\"mode\":\"sometimes\"}",
    ];
    for damage in damages {
        let home = Home::new();
        let (a, b, c) = (home.release("A"), home.release("B"), home.release("C"));
        home.offer("6.0.0-a", &a).unwrap();
        home.ok(&["--mode", "on-press"]);
        home.offer("6.0.0-b", &b).unwrap();
        std::fs::write(home.mode_file(), damage).unwrap();
        home.plant_sentinels();
        let kept = tree(home.path());

        let refused = home.offer("6.0.0-c", &c).unwrap_err();
        assert!(refused.contains("cannot parse"), "{refused}");
        home.refused(&["--now"]);
        assert_eq!(tree(home.path()), kept, "a refusal changed the home");
        assert_eq!(home.installed(), "marker-A");

        // The repair rule stays: `--unpin` makes it automatic, and C installs with B cleared.
        home.ok(&["--unpin"]);
        home.offer("6.0.0-c", &c).unwrap();
        assert_eq!(home.installed(), "marker-C");
        assert!(!home.waiting_command().exists(), "B still waits");
        assert_eq!(home.runs(), ["A", "C", "C"]);
    }
}

#[test]
fn an_unreadable_mode_file_refuses_the_offer_and_the_press() {
    let home = Home::new();
    let (a, b, c) = (home.release("A"), home.release("B"), home.release("C"));
    home.offer("7.0.0-a", &a).unwrap();
    home.ok(&["--mode", "on-press"]);
    home.offer("7.0.0-b", &b).unwrap();
    home.plant_sentinels();
    let kept = tree(home.path());
    let inode = std::fs::metadata(home.mode_file()).unwrap().ino();
    chmod(&home.mode_file(), 0o000);
    assert!(
        std::fs::read(home.mode_file()).is_err(),
        "the mode file is readable"
    );

    let refused = home.offer("7.0.0-c", &c).unwrap_err();
    assert!(refused.contains("cannot read"), "{refused}");
    home.refused(&["--now"]);
    assert_eq!(std::fs::metadata(home.mode_file()).unwrap().ino(), inode);
    assert_eq!(mode_of(&home.mode_file()), 0o000);
    chmod(&home.mode_file(), 0o600);
    assert_eq!(tree(home.path()), kept, "a refusal changed the home");
    assert_eq!(home.installed(), "marker-A");
    home.assert_status("on-press", Some("7.0.0-b"));

    // A waiting version that cannot be read is not "no update waiting" either.
    let label = home.waiting_dir().join("version.json");
    chmod(&label, 0o000);
    home.refused(&["--now"]);
    home.refused(&["--status"]);
    chmod(&label, 0o600);
    assert_eq!(tree(home.path()), kept, "a refusal changed the home");
    assert_eq!(home.runs(), ["A"]);
}
