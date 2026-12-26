//! A pin from `--pin` to `--unpin`: the installed version stays whatever else is asked, and what
//! waited through the pin then goes by the mode from before it. Every command is a fresh
//! `host-node` process with a disposable HOME and no standard input. The releases are scripts that
//! log each run and print their marker: what is installed is judged by what the installed command
//! prints, and a release that the updater ran shows in the log.

use proofs_host::program::wait_for;
use proptest::prelude::*;
use ring::digest::{SHA256, digest};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fmt::Debug;
use std::fs::{self, File};
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const NODE: &str = env!("CARGO_BIN_EXE_host-node");
/// The installed version: the one that `--pin` holds.
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// A version that is not the installed one.
const OTHER: &str = "9.9.9";

/// Each folder and file under a root: its bits, inode and modification time and, for a file that
/// can be read, its bytes. A file staged there and removed again shows in its folder's time.
type Tree = BTreeMap<PathBuf, (u32, u64, i64, i64, Option<Vec<u8>>)>;

/// A disposable HOME and, beside it, the releases that the host holds and the log of their runs.
struct Home {
    dir: tempfile::TempDir,
    files: tempfile::TempDir,
}

impl Home {
    /// A home in which an automatic offer installed A. No release has run.
    fn with_a() -> Home {
        let home = Home {
            dir: tempfile::tempdir().unwrap(),
            files: tempfile::tempdir().unwrap(),
        };
        home.release("A", "echo marker-A");
        home.ok(&home.offer("A"));
        home
    }

    /// Release B, which does `then` when it runs, has waited since before a pin that holds now.
    /// `before` is the mode from before the pin.
    fn pinned_with_b_waiting(before: &str, then: &str) -> Home {
        let home = Home::with_a();
        home.release("B", then);
        home.ok(&["--mode", "on-press"]);
        home.ok(&home.offer("B"));
        home.ok(&["--mode", before]);
        home.ok(&["--pin"]);
        home.assert_status("pinned", Some("B"));
        home
    }

    fn mode_file(&self) -> PathBuf {
        self.dir.path().join(".oneiron/update-mode.json")
    }

    fn command(&self) -> PathBuf {
        self.dir.path().join(".oneiron/bin/oneiron")
    }

    fn file(&self, name: &str) -> PathBuf {
        self.files.path().join(name)
    }

    /// The host gets release `marker` with its record: a script that logs `marker`, then does
    /// `then`.
    fn release(&self, marker: &str, then: &str) {
        let log = self.file("runs.log");
        let script = format!("#!/bin/sh\necho {marker} >> '{}'\n{then}\n", log.display());
        let record = json!({
            "version": version(marker),
            "changes": [format!("{marker} is new")],
            "sha256": core_base::hex::encode(digest(&SHA256, script.as_bytes()).as_ref()),
        });
        fs::write(self.file(marker), script).unwrap();
        fs::write(self.file(&format!("{marker}.json")), record.to_string()).unwrap();
    }

    /// The words with which the host offers release `marker`, which it holds.
    fn offer(&self, marker: &str) -> [String; 4] {
        let path = |name: &str| self.file(name).to_str().unwrap().to_string();
        let record = path(&format!("{marker}.json"));
        ["--offer".into(), path(marker), "--record".into(), record]
    }

    fn update<S: AsRef<OsStr>>(&self, args: &[S]) -> Command {
        let mut command = Command::new(NODE);
        command
            .args(["host", "update"])
            .args(args)
            .env("HOME", self.dir.path())
            .stdin(Stdio::null());
        command
    }

    fn run<S: AsRef<OsStr>>(&self, args: &[S]) -> Output {
        self.update(args).output().unwrap()
    }

    /// Locks the installation, as a command does that installs or that changes the mode.
    fn lock(&self) -> File {
        let installation = File::open(self.dir.path().join(".oneiron")).unwrap();
        installation.lock().unwrap();
        installation
    }

    /// A command that was started while the test has the lock, and that waits for it by now.
    fn held_up(&self, args: &[&str], lock: &File) -> Child {
        let mut command = self.update(args);
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        until_it_waits(&mut child, lock);
        child
    }

    /// What a command that succeeds prints.
    fn ok<S: AsRef<OsStr> + Debug>(&self, args: &[S]) -> String {
        let output = self.run(args);
        assert!(output.status.success(), "{args:?}: {output:?}");
        text(&output.stdout)
    }

    /// The error of a command that is refused, which leaves everything in HOME as it was.
    fn refused<S: AsRef<OsStr> + Debug>(&self, args: &[S]) -> String {
        let kept = self.tree();
        let output = self.run(args);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
        assert_eq!(self.tree(), kept, "{args:?} changed the home");
        text(&output.stderr)
    }

    /// The error of an `--unpin` that ended the pin and brought back `automatic`, and then did not
    /// install what waited.
    fn unpinned_without_an_install(&self) -> String {
        let output = self.run(&["--unpin"]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let told = text(&output.stdout);
        assert_eq!(told, "update mode unpinned to automatic\n");
        text(&output.stderr)
    }

    fn status(&self) -> Value {
        serde_json::from_str(&self.ok(&["--status", "--json"])).unwrap()
    }

    fn assert_status(&self, mode: &str, waiting: Option<&str>) {
        let status = self.status();
        assert_eq!(status["mode"], mode, "{status}");
        let waiting = json!(waiting.map(version));
        assert_eq!(status["waiting_version"], waiting, "{status}");
    }

    /// The marker that the installed command prints.
    fn installed(&self) -> String {
        let output = Command::new(self.command())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        text(&output.stdout).trim().to_string()
    }

    /// The markers of the releases run so far, in order.
    fn runs(&self) -> Vec<String> {
        match fs::read_to_string(self.file("runs.log")) {
            Ok(text) => text.lines().map(str::to_string).collect(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => panic!("the run log cannot be read: {error}"),
        }
    }

    fn tree(&self) -> Tree {
        let mut found = Tree::new();
        let mut folders = vec![self.dir.path().to_path_buf()];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(&folder).unwrap() {
                let path = entry.unwrap().path();
                let meta = fs::symlink_metadata(&path).unwrap();
                if meta.is_dir() {
                    folders.push(path.clone());
                }
                let (time, nanos) = (meta.mtime(), meta.mtime_nsec());
                let bytes = fs::read(&path).ok();
                found.insert(path, (meta.mode(), meta.ino(), time, nanos, bytes));
            }
        }
        found
    }
}

fn version(marker: &str) -> String {
    format!("1.0.0-{marker}")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// Waits until `child` waits for `lock`: the kernel lists who does. Where it does not (macOS), a
/// second is long enough to get there.
fn until_it_waits(child: &mut Child, lock: &File) {
    let inode = format!(":{} ", lock.metadata().unwrap().ino());
    let listed = |line: &str| line.contains("-> FLOCK") && line.contains(&inode);
    let start = Instant::now();
    wait_for("a command to wait for the lock", || {
        let ended = child.try_wait().unwrap();
        assert!(ended.is_none(), "it did not wait for the lock: {ended:?}");
        let waits = match fs::read_to_string("/proc/locks") {
            Ok(locks) => locks.lines().any(listed),
            Err(_) => start.elapsed() > Duration::from_secs(1),
        };
        waits.then_some(())
    });
}

fn finish(mut child: Child) -> Output {
    wait_for("a command to end", || child.try_wait().unwrap());
    child.wait_with_output().unwrap()
}

fn assert_names_the_pin(refused: &str, held: &str) {
    let pin = format!("pinned to version {held}");
    assert!(refused.contains(&pin), "{refused}");
}

#[test]
fn a_release_offered_during_a_pin_is_taken_when_it_is_offered_again_after_unpin() {
    let cases = [
        (None, "automatic", "marker-B", None),
        (Some("on-press"), "on-press", "marker-A", Some("B")),
    ];
    for (stored, before, installed, waiting) in cases {
        let home = Home::with_a();
        home.release("B", "echo marker-B");
        if let Some(mode) = stored {
            home.ok(&["--mode", mode]);
        }
        home.ok(&["--pin"]);

        // The offer and the press are refused by the pin's name. A stays, and nothing of B is kept.
        assert_names_the_pin(&home.refused(&home.offer("B")), VERSION);
        assert_names_the_pin(&home.refused(&["--now"]), VERSION);
        home.assert_status("pinned", None);
        assert_eq!(home.installed(), "marker-A");

        // The pin ends. The host still holds B: offered again, it goes by the mode that is back.
        let told = home.ok(&["--unpin"]);
        assert_eq!(told, format!("update mode unpinned to {before}\n"));
        assert_eq!(home.installed(), "marker-A");
        home.ok(&home.offer("B"));
        assert_eq!(home.installed(), installed);
        home.assert_status(before, waiting);
    }
}

#[test]
fn unpin_to_automatic_installs_the_release_that_waited_through_the_pin() {
    let home = Home::pinned_with_b_waiting("automatic", "echo marker-B");
    assert_names_the_pin(&home.refused(&["--now"]), VERSION);
    assert!(home.runs().is_empty(), "a release ran during the pin");

    let told = home.ok(&["--unpin"]);
    assert_eq!(
        told,
        "update mode unpinned to automatic\n\
         installed waiting update: 1.0.0-B\nchanges:\n- B is new\n"
    );
    home.assert_status("automatic", None);
    assert_eq!(home.runs(), ["B"], "B has one first run");
    assert_eq!(home.installed(), "marker-B");
}

#[test]
fn unpin_to_on_press_keeps_the_release_waiting_until_now() {
    let home = Home::pinned_with_b_waiting("on-press", "echo marker-B");
    let told = home.ok(&["--unpin"]);
    assert_eq!(
        told,
        "update mode unpinned to on-press\n\
         waiting update: 1.0.0-B\nwaiting changes:\n- B is new\n"
    );
    home.assert_status("on-press", Some("B"));
    assert!(home.runs().is_empty(), "a waiting release ran");
    assert_eq!(home.installed(), "marker-A");

    let told = home.ok(&["--now"]);
    assert!(told.contains("installed waiting update: 1.0.0-B"), "{told}");
    assert_eq!(home.installed(), "marker-B");
}

#[test]
fn no_mode_ends_a_pin_and_unpin_brings_back_the_one_from_before_it() {
    for before in ["automatic", "on-press"] {
        let home = Home::pinned_with_b_waiting(before, "echo marker-B");
        for mode in ["automatic", "on-press"] {
            let refused = home.refused(&["--mode", mode]);
            assert_names_the_pin(&refused, VERSION);
            assert!(refused.contains("`host update --unpin`"), "{refused}");
            assert_names_the_pin(&home.refused(&["--now"]), VERSION);
        }
        assert_eq!(home.installed(), "marker-A");
        home.ok(&["--unpin"]);
        assert_eq!(home.status()["mode"], before);
    }
}

#[test]
fn a_pin_that_holds_another_version_than_the_installed_one_refuses_with_that_cause() {
    let home = Home::pinned_with_b_waiting("automatic", "echo marker-B");
    home.release("C", "echo marker-C");
    let stored = fs::read_to_string(home.mode_file()).unwrap();
    fs::write(home.mode_file(), stored.replace(VERSION, OTHER)).unwrap();

    let cause = format!("version {VERSION} is installed");
    let refusals = [
        home.refused(&["--now"]),
        home.refused(&["--pin"]),
        home.refused(&["--mode", "automatic"]),
        home.refused(&home.offer("C")),
    ];
    for refused in refusals {
        assert_names_the_pin(&refused, OTHER);
        assert!(refused.contains(&cause), "{refused}");
    }

    // `--unpin` ends that pin too, but puts nothing in place of a version that it did not hold.
    let refused = home.unpinned_without_an_install();
    for named in ["1.0.0-B", OTHER, &cause] {
        assert!(refused.contains(named), "{refused}");
    }
    home.assert_status("automatic", Some("B"));
    assert!(home.runs().is_empty(), "a refused release ran");
    assert_eq!(home.installed(), "marker-A");
    home.ok(&["--now"]);
    assert_eq!(home.installed(), "marker-B");
}

#[test]
fn a_release_that_fails_its_first_run_at_unpin_is_rolled_back_and_waits_on() {
    let home = Home::pinned_with_b_waiting("automatic", "exit 3");
    let refused = home.unpinned_without_an_install();
    assert!(
        refused.contains("update 1.0.0-B was rolled back"),
        "{refused}"
    );
    home.assert_status("automatic", Some("B"));
    assert_eq!(home.installed(), "marker-A");
}

#[test]
fn a_mode_file_that_cannot_be_read_is_kept_and_a_damaged_one_ends_no_pin() {
    let home = Home::pinned_with_b_waiting("automatic", "echo marker-B");
    let chmod = |bits| {
        fs::set_permissions(home.mode_file(), fs::Permissions::from_mode(bits)).unwrap();
    };
    chmod(0o000);
    assert!(fs::read(home.mode_file()).is_err(), "the file is readable");
    let refused = home.refused(&["--mode", "automatic"]);
    assert!(refused.contains("cannot read"), "{refused}");
    chmod(0o600);
    home.assert_status("pinned", Some("B"));

    // The repair of damaged bytes stays as it was: B is left waiting.
    fs::write(home.mode_file(), b"{ damaged").unwrap();
    let told = home.ok(&["--unpin"]);
    assert_eq!(told, "update mode unpinned to automatic\n");
    home.assert_status("automatic", Some("B"));
    assert_eq!(home.installed(), "marker-A");
}

#[test]
fn unpin_waits_for_installation_lock_before_installing_waiting() {
    let home = Home::pinned_with_b_waiting("automatic", "echo marker-B");
    let (kept, lock) = (home.tree(), home.lock());
    let unpin = home.held_up(&["--unpin"], &lock);
    assert_eq!(home.tree(), kept, "it went on without the lock");

    drop(lock);
    let output = finish(unpin);
    assert!(output.status.success(), "{output:?}");
    let told = text(&output.stdout);
    assert!(told.contains("installed waiting update: 1.0.0-B"), "{told}");
    home.assert_status("automatic", None);
    assert_eq!(home.runs(), ["B"], "B has one first run");
    assert_eq!(home.installed(), "marker-B");
}

/// The lock is free between the end of a pin and the install of what waited through it. `--unpin`
/// then goes by the mode it finds, and that may be a new pin.
#[test]
fn a_pin_set_before_unpin_installs_what_waited_keeps_it_waiting() {
    let home = Home::pinned_with_b_waiting("automatic", "echo marker-B");
    let pinned = fs::read(home.mode_file()).unwrap();
    // Nothing more goes into this stdout: `--unpin` stands at its first notice, the pin ended.
    let (unread, mut full) = UnixStream::pair().unwrap();
    full.set_nonblocking(true).unwrap();
    io::copy(&mut io::repeat(0), &mut full).unwrap_err();
    full.set_nonblocking(false).unwrap();
    let mut command = home.update(&["--unpin"]);
    command.stdout(OwnedFd::from(full)).stderr(Stdio::piped());
    let mut unpin = command.spawn().unwrap();
    wait_for("the end of the pin", || {
        (fs::read(home.mode_file()).unwrap() != pinned).then_some(())
    });

    let lock = home.lock();
    drop(unread);
    until_it_waits(&mut unpin, &lock);
    fs::write(home.mode_file(), pinned).unwrap();
    let kept = home.tree();
    drop(lock);
    let output = finish(unpin);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_names_the_pin(&text(&output.stderr), VERSION);
    assert_eq!(home.tree(), kept, "B was installed through the new pin");
}

#[test]
fn now_rechecks_pin_under_installation_lock_and_pin_waits_for_lock() {
    let home = Home::pinned_with_b_waiting("on-press", "echo marker-B");
    let pinned = fs::read(home.mode_file()).unwrap();
    // Both were asked before there was a pin, and wait while it is set: here by the test, which has
    // the lock. The press installs nothing then, and the `--mode` does not end the pin.
    for asked in [&["--now"][..], &["--mode", "automatic"]] {
        home.ok(&["--unpin"]);
        let lock = home.lock();
        let late = home.held_up(asked, &lock);
        fs::write(home.mode_file(), &pinned).unwrap();
        let kept = home.tree();
        drop(lock);
        let output = finish(late);
        assert_eq!(output.status.code(), Some(1), "{asked:?}: {output:?}");
        assert_names_the_pin(&text(&output.stderr), VERSION);
        assert_eq!(home.tree(), kept, "{asked:?} got past the pin");
    }

    home.ok(&["--unpin"]);
    let (kept, lock) = (home.tree(), home.lock());
    let pin = home.held_up(&["--pin"], &lock);
    assert_eq!(home.tree(), kept, "it went on without the lock");
    drop(lock);
    let output = finish(pin);
    assert!(output.status.success(), "{output:?}");
    home.assert_status("pinned", Some("B"));
    assert_eq!(home.installed(), "marker-A");
}

/// What a user or the host can ask of `host update`.
#[derive(Clone, Copy, Debug)]
enum Ask {
    Mode(&'static str),
    Pin,
    Unpin,
    Now,
    Offer(&'static str),
}

impl Ask {
    fn any() -> impl Strategy<Value = Ask> {
        prop_oneof![
            prop::sample::select(vec!["automatic", "on-press"]).prop_map(Ask::Mode),
            Just(Ask::Pin),
            Just(Ask::Unpin),
            Just(Ask::Now),
            prop::sample::select(vec!["B", "C"]).prop_map(Ask::Offer),
        ]
    }

    fn words(self, home: &Home) -> Vec<String> {
        match self {
            Ask::Mode(mode) => vec!["--mode".into(), mode.into()],
            Ask::Pin => vec!["--pin".into()],
            Ask::Unpin => vec!["--unpin".into()],
            Ask::Now => vec!["--now".into()],
            Ask::Offer(marker) => home.offer(marker).into(),
        }
    }
}

/// The law: what each command should leave. `mode` is the one that `--unpin` brings back.
struct Law {
    mode: &'static str,
    pinned: bool,
    installed: &'static str,
    waiting: Option<&'static str>,
    runs: Vec<&'static str>,
}

impl Law {
    /// Does what `ask` should do, and says whether it should be taken.
    fn takes(&mut self, ask: Ask) -> bool {
        match ask {
            Ask::Pin => self.pinned = true,
            Ask::Unpin => {
                let ended = std::mem::take(&mut self.pinned);
                if ended && self.mode == "automatic" {
                    self.press();
                }
            }
            _ if self.pinned => return false,
            Ask::Mode(mode) => self.mode = mode,
            Ask::Now => self.press(),
            Ask::Offer(marker) => {
                self.waiting = Some(marker);
                if self.mode == "automatic" {
                    self.press();
                }
            }
        }
        true
    }

    /// Installs what waits, which has one first run.
    fn press(&mut self) {
        if let Some(marker) = self.waiting.take() {
            self.installed = marker;
            self.runs.push(marker);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 32,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// Whatever is asked in whatever order, what a pin holds stays until `--unpin`.
    #[test]
    fn no_order_of_commands_gets_past_a_pin(asks in prop::collection::vec(Ask::any(), 1..12)) {
        let home = Home::with_a();
        home.release("B", "echo marker-B");
        home.release("C", "echo marker-C");
        let mut law = Law {
            mode: "automatic",
            pinned: false,
            installed: "A",
            waiting: None,
            runs: Vec::new(),
        };
        for ask in asks {
            let kept = home.tree();
            let output = home.run(&ask.words(&home));
            if law.takes(ask) {
                prop_assert!(output.status.success(), "{:?}: {:?}", ask, output);
            } else {
                prop_assert_eq!(output.status.code(), Some(1), "{:?}: {:?}", ask, output);
                assert_names_the_pin(&text(&output.stderr), VERSION);
                prop_assert_eq!(home.tree(), kept, "{:?} changed the home", ask);
            }
            home.assert_status(if law.pinned { "pinned" } else { law.mode }, law.waiting);
            let installed = fs::read(home.command()).unwrap();
            prop_assert_eq!(installed, fs::read(home.file(law.installed)).unwrap());
            prop_assert_eq!(&home.runs(), &law.runs);
        }
    }
}
