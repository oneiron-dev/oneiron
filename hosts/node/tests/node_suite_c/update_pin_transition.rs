//! Pin and unpin through fresh CLI processes. A refusal must leave the whole installation untouched.
#[path = "../support/lock.rs"]
mod lock;

use crate::update::{Home, VERSION, chmod, refusal, text, told};
use proofs_host::program::wait_for;
use proptest::prelude::*;
use ring::digest::{SHA256, digest};
use serde_json::json;
use std::fs::{self, File};
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, Output, Stdio};
use std::time::Duration;

const OTHER: &str = "9.9.9";

impl Home {
    fn with_a() -> Self {
        let home = Self::new();
        home.prepare("A", "echo marker-A");
        told(home.offered("A").output().unwrap());
        home
    }

    fn pinned(before: &str, then: &str) -> Self {
        let home = Self::with_a();
        home.prepare("B", then);
        home.ok(&["--mode", "on-press"]);
        told(home.offered("B").output().unwrap());
        home.ok(&["--mode", before]);
        home.ok(&["--pin"]);
        home.assert_status("pinned", Some("B"));
        home
    }

    // Keep each SHA-256 record beside the original release for re-offer.
    fn prepare(&self, marker: &str, then: &str) {
        let script = fs::read(self.release(marker, then)).unwrap();
        let record = json!({
            "version":version(marker),"changes":[format!("{marker} is new")],
            "sha256":core_base::hex::encode(digest(&SHA256,&script).as_ref())
        });
        fs::write(self.beside(&format!("{marker}.json")), record.to_string()).unwrap();
    }

    fn offered(&self, marker: &str) -> Command {
        let mut command = self.update(&["--offer"]);
        command
            .arg(self.beside(marker))
            .arg("--record")
            .arg(self.beside(&format!("{marker}.json")));
        command
    }

    // A directory mtime catches files staged and removed even when rollback restored every byte.
    fn tree(&self) -> impl Eq + std::fmt::Debug + use<> {
        self.all()
            .into_iter()
            .map(|(path, snapshot)| {
                let modified = path.symlink_metadata().unwrap().modified().unwrap();
                (path, snapshot, modified)
            })
            .collect::<Vec<_>>()
    }

    fn rejects(&self, mut command: Command, held: &str) -> String {
        let kept = self.tree();
        let reason = refusal(command.output().unwrap());
        assert_names_the_pin(&reason, held);
        assert_eq!(self.tree(), kept, "{command:?}");
        reason
    }

    fn unpinned_without_an_install(&self) -> String {
        let output = self.update(&["--unpin"]).output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert_eq!(output.stdout, b"update mode unpinned to automatic\n");
        text(&output.stderr)
    }

    fn marker(&self) -> String {
        let output = Command::new(self.at("bin/oneiron"))
            .stdin(Stdio::null())
            .output()
            .unwrap();
        told(output).trim().into()
    }

    fn assert_status(&self, mode: &str, waiting: Option<&str>) {
        let changes = waiting.map(|name| [format!("{name} is new")]);
        assert_eq!(self.status(), json!([mode, waiting.map(version), changes]));
    }

    fn lock(&self) -> File {
        let installation = File::open(self.at("")).unwrap();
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
}

fn version(marker: &str) -> String {
    format!("1.0.0-{marker}")
}

fn until_it_waits(child: &mut Child, lock: &File) {
    let contended = lock::waiter(lock, Duration::from_secs(1));
    wait_for("a command to wait for the lock", || {
        let ended = child.try_wait().unwrap();
        assert!(ended.is_none(), "it did not wait for the lock: {ended:?}");
        contended()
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
        home.prepare("B", "echo marker-B");
        if let Some(mode) = stored {
            home.ok(&["--mode", mode]);
        }
        home.ok(&["--pin"]);

        // The offer and the press are refused by the pin's name. A stays, and nothing of B is kept.
        home.rejects(home.offered("B"), VERSION);
        home.rejects(home.update(&["--now"]), VERSION);
        home.assert_status("pinned", None);
        assert_eq!(home.marker(), "marker-A");

        // The pin ends. The host still holds B: offered again, it goes by the mode that is back.
        let log = home.ok(&["--unpin"]);
        assert_eq!(log, format!("update mode unpinned to {before}\n"));
        assert_eq!(home.marker(), "marker-A");
        told(home.offered("B").output().unwrap());
        assert_eq!(home.marker(), installed);
        home.assert_status(before, waiting);
    }
}

#[test]
fn pins_hold_until_unpin_restores_the_prior_mode() {
    for before in ["automatic", "on-press"] {
        let home = Home::pinned(before, "echo marker-B");
        for mode in ["automatic", "on-press"] {
            let why = home.rejects(home.update(&["--mode", mode]), VERSION);
            assert!(why.contains("`host update --unpin`"), "{why}");
            home.rejects(home.update(&["--now"]), VERSION);
        }
        assert!(home.runs().is_empty());
        assert_eq!(home.marker(), "marker-A");
        let log = home.ok(&["--unpin"]);
        if before == "automatic" {
            assert_eq!(
                log,
                "update mode unpinned to automatic\ninstalled waiting update: 1.0.0-B\nchanges:\n- B is new\n"
            );
            assert_eq!(home.runs(), "A B ");
        } else {
            assert_eq!(
                log,
                "update mode unpinned to on-press\nwaiting update: 1.0.0-B\nwaiting changes:\n- B is new\n"
            );
            home.assert_status("on-press", Some("B"));
            assert_eq!(home.runs(), "A ");
            assert_eq!(home.marker(), "marker-A");
            assert!(
                home.ok(&["--now"])
                    .contains("installed waiting update: 1.0.0-B")
            );
        }
        home.assert_status(before, None);
        assert_eq!(home.marker(), "marker-B");
    }
}

#[test]
fn a_pin_that_holds_another_version_than_the_installed_one_refuses_with_that_cause() {
    let home = Home::pinned("automatic", "echo marker-B");
    home.prepare("C", "echo marker-C");
    let stored = fs::read_to_string(home.at("update-mode.json")).unwrap();
    fs::write(home.at("update-mode.json"), stored.replace(VERSION, OTHER)).unwrap();

    let cause = format!("version {VERSION} is installed");
    for command in [
        home.update(&["--now"]),
        home.update(&["--pin"]),
        home.update(&["--mode", "automatic"]),
        home.offered("C"),
    ] {
        let refused = home.rejects(command, OTHER);
        assert!(refused.contains(&cause), "{refused}");
    }

    // `--unpin` ends that pin too, but puts nothing in place of a version that it did not hold.
    let refused = home.unpinned_without_an_install();
    for named in ["1.0.0-B", OTHER, &cause] {
        assert!(refused.contains(named), "{refused}");
    }
    home.assert_status("automatic", Some("B"));
    assert!(home.runs().is_empty(), "a refused release ran");
    assert_eq!(home.marker(), "marker-A");
    home.ok(&["--now"]);
    assert_eq!(home.marker(), "marker-B");
}

#[test]
fn a_release_that_fails_its_first_run_at_unpin_is_rolled_back_and_waits_on() {
    let home = Home::pinned("automatic", "exit 3");
    let refused = home.unpinned_without_an_install();
    assert!(
        refused.contains("update 1.0.0-B was rolled back"),
        "{refused}"
    );
    home.assert_status("automatic", Some("B"));
    assert_eq!(home.marker(), "marker-A");
}

#[test]
fn a_mode_file_that_cannot_be_read_is_kept_and_a_damaged_one_ends_no_pin() {
    let home = Home::pinned("automatic", "echo marker-B");
    let mode = home.at("update-mode.json");
    chmod(&mode, 0o000);
    assert!(
        fs::read(home.at("update-mode.json")).is_err(),
        "the file is readable"
    );
    let before = home.tree();
    let refused = home.refused(&["--mode", "automatic"]);
    assert_eq!(home.tree(), before);
    assert!(refused.contains("cannot read"), "{refused}");
    chmod(&mode, 0o600);
    home.assert_status("pinned", Some("B"));

    // The repair of damaged bytes stays as it was: B is left waiting.
    fs::write(home.at("update-mode.json"), b"{ damaged").unwrap();
    let told = home.ok(&["--unpin"]);
    assert_eq!(told, "update mode unpinned to automatic\n");
    home.assert_status("automatic", Some("B"));
    assert_eq!(home.marker(), "marker-A");
}

#[test]
fn unpin_waits_for_installation_lock_before_installing_waiting() {
    let home = Home::pinned("automatic", "echo marker-B");
    let (kept, lock) = (home.tree(), home.lock());
    let unpin = home.held_up(&["--unpin"], &lock);
    assert_eq!(home.tree(), kept, "it went on without the lock");

    drop(lock);
    let output = finish(unpin);
    assert!(output.status.success(), "{output:?}");
    let told = text(&output.stdout);
    assert!(told.contains("installed waiting update: 1.0.0-B"), "{told}");
    home.assert_status("automatic", None);
    assert_eq!(home.runs(), "B ", "B has one first run");
    assert_eq!(home.marker(), "marker-B");
}

/// The lock is free between the end of a pin and the install of what waited through it. `--unpin`
/// then goes by the mode it finds, and that may be a new pin.
#[test]
fn a_pin_set_before_unpin_installs_what_waited_keeps_it_waiting() {
    let home = Home::pinned("automatic", "echo marker-B");
    let pinned = fs::read(home.at("update-mode.json")).unwrap();
    // Nothing more goes into this stdout: `--unpin` stands at its first notice, the pin ended.
    let (unread, mut full) = UnixStream::pair().unwrap();
    full.set_nonblocking(true).unwrap();
    io::copy(&mut io::repeat(0), &mut full).unwrap_err();
    full.set_nonblocking(false).unwrap();
    let mut command = home.update(&["--unpin"]);
    command.stdout(OwnedFd::from(full)).stderr(Stdio::piped());
    let mut unpin = command.spawn().unwrap();
    wait_for("the end of the pin", || {
        (fs::read(home.at("update-mode.json")).unwrap() != pinned).then_some(())
    });

    let lock = home.lock();
    drop(unread);
    until_it_waits(&mut unpin, &lock);
    fs::write(home.at("update-mode.json"), pinned).unwrap();
    let kept = home.tree();
    drop(lock);
    let output = finish(unpin);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_names_the_pin(&text(&output.stderr), VERSION);
    assert_eq!(home.tree(), kept, "B was installed through the new pin");
}

#[test]
fn now_rechecks_pin_under_installation_lock_and_pin_waits_for_lock() {
    let home = Home::pinned("on-press", "echo marker-B");
    let pinned = fs::read(home.at("update-mode.json")).unwrap();
    // Both were asked before there was a pin, and wait while it is set: here by the test, which has
    // the lock. The press installs nothing then, and the `--mode` does not end the pin.
    for asked in [&["--now"][..], &["--mode", "automatic"]] {
        home.ok(&["--unpin"]);
        let lock = home.lock();
        let late = home.held_up(asked, &lock);
        fs::write(home.at("update-mode.json"), &pinned).unwrap();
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
    assert_eq!(home.marker(), "marker-A");
}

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

    fn command(self, home: &Home) -> Command {
        match self {
            Ask::Mode(mode) => home.update(&["--mode", mode]),
            Ask::Pin => home.update(&["--pin"]),
            Ask::Unpin => home.update(&["--unpin"]),
            Ask::Now => home.update(&["--now"]),
            Ask::Offer(marker) => home.offered(marker),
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
        home.prepare("B", "echo marker-B");
        home.prepare("C", "echo marker-C");
        let mut law = Law {
            mode: "automatic",
            pinned: false,
            installed: "A",
            waiting: None,
            runs: Vec::new(),
        };
        for ask in asks {
            let kept = home.tree();
            let output=ask.command(&home).output().unwrap();
            if law.takes(ask) {
                prop_assert!(output.status.success(), "{:?}: {:?}", ask, output);
            } else {
                prop_assert_eq!(output.status.code(), Some(1), "{:?}: {:?}", ask, output);
                assert_names_the_pin(&text(&output.stderr), VERSION);
                prop_assert_eq!(home.tree(), kept, "{:?} changed the home", ask);
            }
            home.assert_status(if law.pinned { "pinned" } else { law.mode }, law.waiting);
            let installed = fs::read(home.at("bin/oneiron")).unwrap();
            prop_assert_eq!(installed, fs::read(home.beside(law.installed)).unwrap());
            let runs=home.runs();
            prop_assert_eq!(runs.split_whitespace().collect::<Vec<_>>(), &law.runs[..]);
        }
    }
}
