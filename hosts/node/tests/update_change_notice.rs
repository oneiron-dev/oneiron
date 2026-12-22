//! The change notice of `host update`: what it tells of an installed release is what the command
//! at the installed path says of itself. Each release here is a script that prints its own version
//! and changes out of its own file, so a notice is judged by running what was installed. Every step
//! is a fresh process with a disposable HOME and no standard input.

use core_base::{fingerprint::file_hash, hex};
use host_node::update::{OfferOutcome, VerifiedRelease, offer_release};
use proptest::prelude::*;
use proptest::{collection::vec, sample::select};
use serde_json::json;
use std::io::Read;
use std::net::Shutdown;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const NODE: &str = env!("CARGO_BIN_EXE_host-node");
/// Where the first command of an installation comes from: the CLI's folder or the app's bundle.
const ORIGINS: [&str; 2] = ["cli/oneiron", "Oneiron.app/Contents/MacOS/oneiron"];
const NOTHING_WAITS: &str = "no waiting update is present\n";

#[derive(Clone, Debug)]
struct Release {
    version: String,
    changes: Vec<String>,
    /// Whether its program ends with success, as the first run of a replacement must.
    starts: bool,
}

impl Release {
    fn new(version: &str, changes: &[&str]) -> Release {
        Release {
            version: version.to_string(),
            changes: changes.iter().map(|change| change.to_string()).collect(),
            starts: true,
        }
    }

    /// What its program prints: its version and, below, each change as a notice lists it.
    fn says(&self) -> String {
        let mut text = format!("{}\n", self.version);
        for change in &self.changes {
            text.push_str(&format!("- {change}\n"));
        }
        text
    }

    /// Its program: a script that prints its own file from the fourth line on.
    fn program(&self) -> String {
        let exit = if self.starts { 0 } else { 3 };
        let says = self.says();
        format!("#!/bin/sh\ntail -n +4 \"$0\"\nexit {exit}\n{says}")
    }

    fn record(&self) -> String {
        json!({
            "version": self.version,
            "changes": self.changes,
            "executable_hash": hex::encode(&file_hash(self.program().as_bytes())),
        })
        .to_string()
    }
}

fn a() -> Release {
    Release::new("1.0.0-a", &["A's own change"])
}

fn b() -> Release {
    Release::new("1.1.0-b", &["B's first change", "B's second change"])
}

fn c() -> Release {
    Release::new("1.2.0-c", &["C's only change"])
}

/// The notice that begins with `outcome`, of a release that `says` this of itself.
fn notice(outcome: &str, heading: &str, says: &str) -> String {
    let (version, changes) = says.split_once('\n').unwrap();
    let heading = if changes.is_empty() { "" } else { heading };
    format!("{outcome}: {version}\n{heading}{changes}")
}

fn installed_notice(says: &str) -> String {
    notice("installed update", "changes:\n", says)
}

fn pressed_notice(says: &str) -> String {
    notice("installed waiting update", "changes:\n", says)
}

fn waiting_notice(says: &str) -> String {
    notice("waiting update", "waiting changes:\n", says)
}

/// A disposable HOME and, beside it, the files offered to it.
struct Home {
    dir: tempfile::TempDir,
    files: tempfile::TempDir,
}

impl Home {
    /// A home whose first command, `release`, was set up from `origin`.
    fn set_up(origin: &str, release: &Release) -> Home {
        let home = Home {
            dir: tempfile::tempdir().unwrap(),
            files: tempfile::tempdir().unwrap(),
        };
        let staged = home.file(origin, &release.program());
        let engine = home.engine();
        let words = ["init", "--to", word(&engine), "--from", word(&staged)];
        told(home.host(&words));
        assert_eq!(home.installed(), release.says());
        home
    }

    fn engine(&self) -> PathBuf {
        self.dir.path().join(".oneiron")
    }

    fn file(&self, name: &str, text: &str) -> PathBuf {
        let path = self.files.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    /// `host-node host <words>`, not yet run.
    fn host(&self, words: &[&str]) -> Command {
        let mut command = Command::new(NODE);
        command
            .arg("host")
            .args(words)
            .env("HOME", self.dir.path())
            .stdin(Stdio::null());
        command
    }

    fn mode(&self, mode: &str) -> Command {
        self.host(&["update", "--mode", mode])
    }

    fn offer(&self, release: &Release) -> Command {
        let program = self.file("program", &release.program());
        let record = self.file("record.json", &release.record());
        self.host(&[
            "update",
            "--offer",
            word(&program),
            "--record",
            word(&record),
        ])
    }

    fn press(&self) -> Command {
        self.host(&["update", "--now"])
    }

    /// What the command at the installed path says of itself.
    fn installed(&self) -> String {
        told(Command::new(self.engine().join("bin/oneiron")))
    }
}

fn word(path: &Path) -> &str {
    path.to_str().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// What a run that succeeds prints; it has nothing to say on its standard error.
fn told(mut command: Command) -> String {
    let output = command.output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    text(&output.stdout)
}

/// An output that takes nothing: every write to it fails, whoever else still holds its other end.
fn takes_nothing() -> OwnedFd {
    let (end, _) = UnixStream::pair().unwrap();
    end.shutdown(Shutdown::Write).unwrap();
    end.into()
}

fn unheard(mut command: Command) -> Output {
    command.stdout(takes_nothing()).output().unwrap()
}

#[test]
fn a_notice_that_cannot_be_written_changes_neither_the_placement_nor_the_exit_code() {
    let home = Home::set_up(ORIGINS[0], &a());
    let output = unheard(home.offer(&b()));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(home.installed(), b().says());
    let error = text(&output.stderr);
    assert!(error.ends_with(&installed_notice(&b().says())), "{error}");

    told(home.mode("on-press"));
    let output = unheard(home.offer(&c()));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(home.installed(), b().says());
    let error = text(&output.stderr);
    assert!(error.ends_with(&waiting_notice(&c().says())), "{error}");
    assert!(!error.contains("installed"), "{error}");

    // A status that nobody can read is no status.
    let output = unheard(home.host(&["update", "--status"]));
    assert_eq!(output.status.code(), Some(1), "{output:?}");

    let output = unheard(home.press());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(home.installed(), c().says());
    assert_eq!(told(home.press()), NOTHING_WAITS);

    // With no output at all, the exit code still tells an installed release from a restored one.
    told(home.mode("automatic"));
    for (starts, code, installed) in [(false, 1, c()), (true, 0, b())] {
        let mut offer = home.offer(&Release { starts, ..b() });
        offer.stdout(takes_nothing()).stderr(takes_nothing());
        assert_eq!(offer.status().unwrap().code(), Some(code));
        assert_eq!(home.installed(), installed.says());
    }
}

/// `offer_release` hands its host the very notice that `--offer` prints, whether the release came
/// as a file or as bytes. HOME is the whole process's, so a child of this program makes the offer.
#[test]
fn a_host_that_offers_a_release_itself_is_handed_the_same_notice() {
    const TEST: &str = "a_host_that_offers_a_release_itself_is_handed_the_same_notice";
    const PROGRAM: &str = "UPDATE_CHANGE_NOTICE_PROGRAM";
    const AS_BYTES: &str = "UPDATE_CHANGE_NOTICE_AS_BYTES";
    if let Some(program) = std::env::var_os(PROGRAM).map(PathBuf::from) {
        let Release {
            version, changes, ..
        } = b();
        let release = if std::env::var_os(AS_BYTES).is_some() {
            VerifiedRelease::from_bytes(version, std::fs::read(&program).unwrap(), changes)
        } else {
            VerifiedRelease::from_path(version, &program, changes)
        };
        let OfferOutcome::Installed { notice, .. } = offer_release(&release).unwrap() else {
            panic!("the release was not installed");
        };
        std::fs::write(program.with_file_name("notice"), notice).unwrap();
        return;
    }
    for as_bytes in [None, Some(AS_BYTES)] {
        let home = Home::set_up(ORIGINS[0], &a());
        let program = home.file("program", &b().program());
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args([TEST, "--exact", "--test-threads=1"])
            .env("HOME", home.dir.path())
            .env(PROGRAM, &program)
            .envs(as_bytes.map(|name| (name, "1")))
            .stdin(Stdio::null());
        let summary = told(child);
        assert!(summary.contains("1 passed"), "{summary}");
        let notice = std::fs::read_to_string(program.with_file_name("notice")).unwrap();
        assert_eq!(format!("{notice}\n"), installed_notice(&home.installed()));
    }
}

#[derive(Clone, Debug)]
enum Step {
    Mode(&'static str),
    Offer(Release),
    Press,
}

/// What an installation holds after the steps so far.
struct Held {
    installed: Release,
    waiting: Option<Release>,
    on_press: bool,
}

impl Held {
    /// What `step` prints when it succeeds; `None` when the release it placed was rolled back.
    fn after(&mut self, step: Step) -> Option<String> {
        match step {
            Step::Mode(mode) => {
                self.on_press = mode == "on-press";
                Some(format!("update mode set to {mode}\n"))
            }
            Step::Offer(release) if self.on_press => {
                let notice = waiting_notice(&release.says());
                self.waiting = Some(release);
                Some(notice)
            }
            Step::Offer(release) => {
                self.waiting = None;
                self.place(release, installed_notice)
            }
            Step::Press => {
                let Some(release) = self.waiting.take() else {
                    return Some(NOTHING_WAITS.to_string());
                };
                self.waiting = Some(release.clone()).filter(|release| !release.starts);
                self.place(release, pressed_notice)
            }
        }
    }

    fn place(&mut self, release: Release, notice: fn(&str) -> String) -> Option<String> {
        if !release.starts {
            return None;
        }
        self.installed = release;
        Some(notice(&self.installed.says()))
    }
}

/// Any release. Three in four start, and a change is any one line of text.
fn release() -> impl Strategy<Value = Release> {
    let version = "[0-9a-z][0-9a-z.+-]{0,11}";
    (version, vec("\\PC{0,30}", 0..4), 0..4).prop_map(|(version, changes, start)| Release {
        version,
        changes,
        starts: start > 0,
    })
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        1 => select(vec!["automatic", "on-press"]).prop_map(Step::Mode),
        3 => release().prop_map(Step::Offer),
        2 => Just(Step::Press),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]
}
