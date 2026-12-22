//! A release that replaces the installed command must answer its first run, or the command it
//! replaced is put back. Each offer is made in a child of this test program with a disposable
//! HOME, and `host update` runs in fresh `host-node` processes. The releases are scripts that
//! log each run, so the log shows how often the updater ran one.

use host_node::update::{OfferOutcome, VerifiedRelease, offer_release};
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const NODE: &str = env!("CARGO_BIN_EXE_host-node");

/// The test a child of this program runs to make one offer, and what it is handed.
const CHILD_TEST: &str = "an_update_is_offered_in_a_child_with_its_own_home";
const CHILD_VERSION: &str = "UPDATE_FIRST_RUN_VERSION";
const CHILD_EXECUTABLE: &str = "UPDATE_FIRST_RUN_EXECUTABLE";
const CHILD_ANSWER: &str = "UPDATE_FIRST_RUN_ANSWER";
const REFUSED: &str = "refused: ";

const RESTORED: &str = "the previous engine was restored";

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

    /// A home whose installed command is A, which has not run.
    fn with_a() -> Home {
        let home = Home::new();
        let a = home.release("A", "echo marker-A");
        home.offer("1.0.0-a", &a).unwrap();
        assert!(home.runs().is_empty(), "a first install ran the release");
        home
    }

    fn engine(&self) -> PathBuf {
        self.dir.path().join(".oneiron")
    }

    fn bin(&self) -> PathBuf {
        self.engine().join("bin")
    }

    fn command(&self) -> PathBuf {
        self.bin().join("oneiron")
    }

    fn waiting_command(&self) -> PathBuf {
        self.engine().join("update-waiting/oneiron")
    }

    /// Beside `bin`: the replaced command, while the new one has not answered.
    fn kept_command(&self) -> PathBuf {
        self.engine().join(".oneiron.previous")
    }

    /// A path beside the releases, for what a release writes down.
    fn note(&self, name: &str) -> PathBuf {
        self.releases.path().join(name)
    }

    /// Release `marker`: a script that logs `marker`, then does `then`.
    fn release(&self, marker: &str, then: &str) -> PathBuf {
        let path = self.note(&format!("release-{marker}"));
        let log = self.note("runs.log");
        let script = format!("#!/bin/sh\necho {marker} >> '{}'\n{then}\n", log.display());
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// The markers of the releases run so far, in order.
    fn runs(&self) -> Vec<String> {
        match fs::read_to_string(self.note("runs.log")) {
            Ok(text) => text.lines().map(str::to_string).collect(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => panic!("the run log cannot be read: {error}"),
        }
    }

    /// `offer_release` in a child of this program with this HOME: its notice, or its error.
    fn offer(&self, version: &str, executable: &Path) -> Result<String, String> {
        let answer = self.note("answer");
        let _ = fs::remove_file(&answer);
        let output = Command::new(std::env::current_exe().unwrap())
            .args([CHILD_TEST, "--exact", "--test-threads=1"])
            .env("HOME", self.dir.path())
            .env(CHILD_VERSION, version)
            .env(CHILD_EXECUTABLE, executable)
            .env(CHILD_ANSWER, &answer)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(output.status.success(), "the child failed: {output:?}");
        let answer = fs::read_to_string(&answer).expect("the child wrote no answer");
        match answer.strip_prefix(REFUSED) {
            Some(message) => Err(message.to_string()),
            None => Ok(answer),
        }
    }

    fn update(&self, args: &[&str]) -> Output {
        Command::new(NODE)
            .args(["host", "update"])
            .args(args)
            .env("HOME", self.dir.path())
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let output = self.update(args);
        assert!(output.status.success(), "{args:?} failed: {output:?}");
        text(&output.stdout)
    }

    /// The marker that the installed command prints when it is run.
    fn installed(&self) -> String {
        let output = Command::new(self.command())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(output.status.success(), "the command failed: {output:?}");
        text(&output.stdout).trim().to_string()
    }

    /// The installed command as it stands: which file it is, and its bytes.
    fn standing(&self) -> (u64, u32, Vec<u8>) {
        let meta = fs::symlink_metadata(self.command()).unwrap();
        (meta.ino(), meta.mode(), fs::read(self.command()).unwrap())
    }

    /// No kept command is left, and nothing but the command is in `bin`: no staged file.
    fn assert_only_the_command(&self) {
        assert!(!self.kept_command().exists(), "a kept command is left");
        let names: Vec<_> = fs::read_dir(self.bin())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["oneiron"]);
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).to_string()
}

/// In a child that [`Home::offer`] started, the offer itself. Run as `cargo test` runs it, it
/// starts such a child on a fresh home.
#[test]
fn an_update_is_offered_in_a_child_with_its_own_home() {
    let Some(version) = std::env::var_os(CHILD_VERSION) else {
        let home = Home::with_a();
        assert_eq!(home.installed(), "marker-A");
        return;
    };
    let executable = std::env::var_os(CHILD_EXECUTABLE).expect("the child names no release");
    let answer = std::env::var_os(CHILD_ANSWER).expect("the child names no answer file");
    let version = version.into_string().expect("the version is not UTF-8");
    let release = VerifiedRelease::from_path(version, executable, [] as [&str; 0]);
    let line = match offer_release(&release) {
        Ok(OfferOutcome::Installed { notice, .. } | OfferOutcome::Waiting { notice, .. }) => notice,
        Err(error) => format!("{REFUSED}{error}"),
    };
    fs::write(answer, line).unwrap();
}

#[test]
fn an_update_that_fails_its_first_run_is_rolled_back() {
    // It exits with a failure, or a signal ends it.
    for (then, why) in [("exit 3", "exit status: 3"), ("kill -9 $$", "signal: 9")] {
        let home = Home::with_a();
        let before = home.standing();
        let b = home.release("B", then);

        let notice = home.offer("1.0.0-b", &b).unwrap_err();
        assert!(notice.contains("1.0.0-b"), "{notice}");
        assert!(notice.contains(why), "{notice}");
        assert!(notice.contains(RESTORED), "{notice}");
        assert!(!notice.contains("installed"), "{notice}");

        assert_eq!(home.runs(), ["B"], "B has one first run");
        assert_eq!(home.standing(), before, "the command is not A's own file");
        home.assert_only_the_command();
        assert_eq!(home.installed(), "marker-A");
    }
}

#[test]
fn an_update_that_hangs_at_its_first_run_is_killed_and_rolled_back() {
    let home = Home::with_a();
    let before = home.standing();
    let pid = home.note("pid");
    let hang = format!("echo $$ > '{}'\nexec sleep 600", pid.display());
    let b = home.release("B", &hang);

    let notice = home.offer("2.0.0-b", &b).unwrap_err();
    assert!(notice.contains("2.0.0-b"), "{notice}");
    assert!(notice.contains("was killed"), "{notice}");
    assert!(notice.contains(RESTORED), "{notice}");

    let pid = fs::read_to_string(pid).expect("B did not run");
    let found = Command::new("kill")
        .args(["-0", pid.trim()])
        .output()
        .unwrap();
    assert!(!found.status.success(), "the hung B still runs");
    assert_eq!(home.standing(), before, "the command is not A's own file");
    home.assert_only_the_command();
    assert_eq!(home.installed(), "marker-A");
}

#[test]
fn a_waiting_update_that_fails_its_first_run_is_rolled_back_and_still_waits() {
    let home = Home::with_a();
    let before = home.standing();
    home.ok(&["--mode", "on-press"]);
    let b = home.release("B", "exit 4");
    home.offer("3.0.0-b", &b).unwrap();
    assert!(home.runs().is_empty(), "a waiting release ran");

    let pressed = home.update(&["--now"]);
    assert_eq!(pressed.status.code(), Some(1), "{pressed:?}");
    assert!(pressed.stdout.is_empty(), "{pressed:?}");
    let notice = text(&pressed.stderr);
    assert!(notice.contains("3.0.0-b"), "{notice}");
    assert!(notice.contains("exit status: 4"), "{notice}");
    assert!(notice.contains(RESTORED), "{notice}");

    assert_eq!(home.standing(), before, "the command is not A's own file");
    home.assert_only_the_command();
    assert_eq!(home.installed(), "marker-A");
    assert!(home.ok(&["--status"]).contains("waiting update: 3.0.0-b"));

    // A mended release takes its place, and the next press installs it.
    let c = home.release("C", "echo marker-C");
    home.offer("3.0.0-c", &c).unwrap();
    assert!(home.ok(&["--now"]).contains("3.0.0-c"));
    assert_eq!(home.installed(), "marker-C");
    assert!(!home.waiting_command().exists(), "C still waits");
}

#[test]
fn a_healthy_update_answers_once_and_retires_the_kept_command() {
    let home = Home::with_a();
    let a = home.standing().2;
    // During its first run, B copies what is kept beside `bin`.
    let kept = home.note("kept");
    let look = format!(
        "[ -e '{0}' ] || cp '{1}' '{0}'\necho marker-B",
        kept.display(),
        home.kept_command().display()
    );
    let b = home.release("B", &look);

    let notice = home.offer("4.0.0-b", &b).unwrap();
    assert!(notice.contains("installed update: 4.0.0-b"), "{notice}");
    assert_eq!(home.runs(), ["B"], "B has one first run");
    assert_eq!(
        fs::read(kept).unwrap(),
        a,
        "A was not kept for B's first run"
    );
    assert_eq!(home.standing().2, fs::read(&b).unwrap());
    home.assert_only_the_command();
    assert_eq!(home.installed(), "marker-B");
}

#[test]
fn an_update_after_an_interrupted_one_puts_back_the_last_command_that_answered() {
    let home = Home::with_a();
    let before = home.standing();
    // An update was stopped during B's first run: B is the command and A is still kept.
    let b = home.release("B", "exit 6");
    fs::rename(home.command(), home.kept_command()).unwrap();
    fs::copy(&b, home.command()).unwrap();

    let c = home.release("C", "exit 6");
    let notice = home.offer("6.0.0-c", &c).unwrap_err();
    assert!(notice.contains(RESTORED), "{notice}");
    assert_eq!(home.runs(), ["C"], "C has one first run, and B has none");
    assert_eq!(home.standing(), before, "the command is not A's own file");
    home.assert_only_the_command();
    assert_eq!(home.installed(), "marker-A");
}

#[test]
fn a_pinned_or_waiting_update_is_never_run() {
    let home = Home::with_a();
    let before = home.standing();
    home.ok(&["--mode", "on-press"]);
    let b = home.release("B", "exit 5");
    home.offer("5.0.0-b", &b).unwrap();
    home.ok(&["--pin"]);

    let c = home.release("C", "exit 5");
    let refused = home.offer("5.0.0-c", &c).unwrap_err();
    assert!(refused.contains("pinned"), "{refused}");
    assert!(!home.update(&["--now"]).status.success());

    assert!(home.runs().is_empty(), "a refused or waiting release ran");
    assert_eq!(home.standing(), before, "the pinned command was touched");
    home.assert_only_the_command();
    assert_eq!(
        fs::read(home.waiting_command()).unwrap(),
        fs::read(b).unwrap()
    );
}
