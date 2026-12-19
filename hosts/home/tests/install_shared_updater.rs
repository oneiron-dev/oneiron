//! Both setup entry points leave one installed command in charge of updates, standing alone.
//!
//! The real linked `oneiron` (A) sets up the engine home `$HOME/.oneiron` with
//! `<staged-oneiron> host init --to <engine>` and no `--from`: first from a CLI staging root,
//! then again from a distinct bundle root (`Contents/MacOS/oneiron`), each root removed right
//! after its setup. Each scenario runs in a fresh child of this test program with a private
//! temporary HOME and no standard input: the trusted `offer_verified` runs in that process and
//! the installed `host update` runs as a fresh process. The candidate B is a script that prints
//! its marker: what is installed is judged by its bytes and by what the installed command runs.

use host_node::update::offer_verified;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::io::Read;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Mutex, PoisonError};

const A: &str = env!("CARGO_BIN_EXE_oneiron");
const B: &[u8] = b"#!/bin/sh\necho release-B\n";
const B_VERSION: &str = "1.0.0-b";
/// The engine home in the private HOME: `host init --to` names it.
const ENGINE: &str = ".oneiron";
/// The one installed command, in the engine home.
const INSTALLED: &str = "bin/oneiron";
/// The update that waits for `host update --now`, in the engine home.
const WAITING: &str = "update-waiting/oneiron";
/// The stored update mode setting, in the engine home.
const SETTING: &str = "update-mode.json";
/// A second command of the bundle's own beside the installed one: it must never appear.
const BUNDLE_COPY: &str = "bin/bundle/oneiron";
/// The CLI staging root in the private HOME; it holds `oneiron`.
const CLI_ROOT: &str = "cli";
/// The bundle root in the private HOME, and where it holds its `oneiron`.
const BUNDLE_ROOT: &str = "Oneiron.app";
const BUNDLE_EXECUTABLE: &str = "Contents/MacOS/oneiron";
/// The private HOME's own temporary folder: nothing a process writes for this user is left
/// outside the HOME that is searched for a second copy.
const TMP: &str = "tmp";

fn command(home: &Path, program: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.env_clear()
        .env("HOME", home)
        .env("TMPDIR", home.join(TMP))
        .current_dir(home)
        .stdin(Stdio::null());
    cmd
}

fn success(cmd: &mut Command) -> String {
    let out = cmd.output().unwrap();
    assert!(out.status.success(), "{cmd:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap()
}

// Give offer_verified its own process-wide HOME without changing the test runner's environment.
fn with_cli_install(test: &str, exercise: impl FnOnce(&Install)) {
    const CHILD_HOME: &str = "ONEIRON_SHARED_UPDATER_TEST_HOME";
    if let Some(root) = env::var_os(CHILD_HOME) {
        assert_eq!(env::var_os("HOME").as_ref(), Some(&root));
        let home = PathBuf::from(root);
        assert_eq!(env::temp_dir(), home.join(TMP));
        let installed = Install::from_cli(&home);
        installed.assert_a("automatic", None);
        exercise(&installed);
        return;
    }

    // Keep only one installation and its large staging copy on disk at a time.
    static STAGING: Mutex<()> = Mutex::new(());
    let _guard = STAGING.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    fs::set_permissions(home, fs::Permissions::from_mode(0o700)).unwrap();
    fs::create_dir(home.join(TMP)).unwrap();
    let summary = success(
        command(home, &env::current_exe().unwrap())
            .args(["--exact", test])
            .env(CHILD_HOME, home),
    );
    // Exit 0 alone is not enough: the harness must say the test ran to its end and passed.
    assert!(
        summary.contains(&format!("test {test} ... ok")),
        "{summary}"
    );
    assert!(
        home.join(ENGINE).join(INSTALLED).is_file(),
        "{test} did not install"
    );
}

fn release_b(dir: &Path) -> PathBuf {
    let path = dir.join("release-B");
    fs::write(&path, B).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    path
}

/// Setup from one staging origin: A, copied to `staged` under `root`, runs
/// `<staged-oneiron> host init --to <engine>` with no `--from`, so it installs itself; then
/// `root` is discarded.
fn init(home: &Path, root: &Path, staged: &Path) {
    assert!(staged.starts_with(root));
    let engine = home.join(ENGINE);
    fs::create_dir_all(staged.parent().unwrap()).unwrap();
    fs::copy(A, staged).unwrap();
    let mut cmd = command(home, staged);
    cmd.args(["host", "init", "--to"]).arg(&engine);
    let printed = success(&mut cmd);
    assert_eq!(printed, format!("{}\n", engine.join(INSTALLED).display()));
    fs::remove_dir_all(root).unwrap();
}

// Check all of HOME, not just bin: a private copy could have another name or directory.
fn executables(dir: &Path) -> BTreeSet<PathBuf> {
    let mut found = BTreeSet::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let meta = path.symlink_metadata().unwrap();
        if meta.is_dir() {
            found.extend(executables(&path));
        } else if meta.mode() & 0o111 != 0 {
            assert!(meta.is_file(), "unexpected link or special file: {path:?}");
            found.insert(path);
        }
    }
    found
}

// A second copy need not be executable: no other file under `dir` holds the bytes of A or B.
fn assert_no_other_copy(dir: &Path, expected: &BTreeSet<PathBuf>) {
    let linked = fs::metadata(A).unwrap().len();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let meta = path.symlink_metadata().unwrap();
        if meta.is_dir() {
            assert_no_other_copy(&path, expected);
        } else if meta.is_file() && !expected.contains(&path) {
            let copy_of_a = meta.len() == linked && same_as_linked(&path);
            let copy_of_b = meta.len() == B.len() as u64 && fs::read(&path).unwrap() == B;
            assert!(
                !copy_of_a && !copy_of_b,
                "a second copy of a release: {path:?}"
            );
        }
    }
}

/// Each entry under a folder: its type and permission bits, its inode, a file's length and, for
/// a small file, its bytes. Equal trees: nothing was added, removed, replaced or rewritten.
type Tree = BTreeMap<PathBuf, (u32, u64, u64, Option<Vec<u8>>)>;

fn tree(dir: &Path) -> Tree {
    let mut found = Tree::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let meta = path.symlink_metadata().unwrap();
        if meta.is_dir() {
            found.extend(tree(&path));
        }
        let length = if meta.is_file() { meta.len() } else { 0 };
        // The installed A is too large to hold: `assert_linked_bytes` compares it.
        let bytes = (meta.is_file() && length <= 1 << 20).then(|| fs::read(&path).unwrap());
        found.insert(path, (meta.mode(), meta.ino(), length, bytes));
    }
    found
}

// A debug build of the linked host can be hundreds of MiB. Compare every byte in bounded space.
fn same_as_linked(path: &Path) -> bool {
    let mut linked = fs::File::open(A).unwrap();
    let mut other = fs::File::open(path).unwrap();
    if other.metadata().unwrap().len() != linked.metadata().unwrap().len() {
        return false;
    }
    let mut expected = [0; 64 * 1024];
    let mut actual = [0; 64 * 1024];
    loop {
        let n = linked.read(&mut expected).unwrap();
        if n == 0 {
            return true;
        }
        other.read_exact(&mut actual[..n]).unwrap();
        if actual[..n] != expected[..n] {
            return false;
        }
    }
}

fn assert_linked_bytes(path: &Path) {
    let length = fs::metadata(A).unwrap().len();
    assert_eq!(fs::metadata(path).unwrap().len(), length);
    assert!(same_as_linked(path), "A changed at {path:?}");
}

struct Install<'a> {
    home: &'a Path,
    engine: PathBuf,
    bin: PathBuf,
    cli_staged: PathBuf,
    original_inode: u64,
}

impl<'a> Install<'a> {
    fn from_cli(home: &'a Path) -> Self {
        let root = home.join(CLI_ROOT);
        let cli_staged = root.join("oneiron");
        init(home, &root, &cli_staged);
        let engine = home.join(ENGINE);
        let bin = engine.join(INSTALLED);
        let original_inode = bin.symlink_metadata().unwrap().ino();
        Self {
            home,
            engine,
            bin,
            cli_staged,
            original_inode,
        }
    }

    fn bundle_staged(&self) -> PathBuf {
        self.home.join(BUNDLE_ROOT).join(BUNDLE_EXECUTABLE)
    }

    /// `oneiron host update` by the installed command.
    fn update(&self, args: &[&str]) -> Command {
        let mut cmd = command(self.home, &self.bin);
        cmd.args(["host", "update"]).args(args);
        cmd
    }

    /// `oneiron host update` by the linked A, for when the installed command is B.
    fn linked_update(&self, args: &[&str]) -> Command {
        let mut cmd = command(self.home, Path::new(A));
        cmd.args(["host", "update"]).args(args);
        cmd
    }

    fn tree(&self) -> Tree {
        tree(&self.engine)
    }

    /// The stored update mode setting; `None` while none is stored (automatic).
    fn setting(&self) -> Option<Vec<u8>> {
        let path = self.engine.join(SETTING);
        path.try_exists().unwrap().then(|| fs::read(&path).unwrap())
    }

    /// Repeats setup from a distinct bundle root into the same engine home once its command is
    /// installed: nothing there changes (no second executable, the update mode setting kept),
    /// and the bundle is discarded.
    fn reinit_from_bundle(&self) {
        let bundle_staged = self.bundle_staged();
        assert!(self.cli_staged.parent() != bundle_staged.parent());
        assert!(self.bin.is_file());
        let (setting, engine) = (self.setting(), self.tree());
        init(self.home, &self.home.join(BUNDLE_ROOT), &bundle_staged);
        assert_eq!(self.setting(), setting);
        assert_eq!(self.tree(), engine);
        assert!(!self.engine.join(BUNDLE_COPY).try_exists().unwrap());
    }

    /// Every staged `oneiron` that set up this engine home is gone: the installed command
    /// stands on its own.
    fn assert_staging_removed(&self) {
        for staged in [self.cli_staged.clone(), self.bundle_staged()] {
            assert!(!staged.try_exists().unwrap(), "{staged:?} is still staged");
        }
    }

    /// The trusted in-process `offer_verified` of B, made only once staging is gone.
    fn offer_b(&self) -> std::io::Result<()> {
        self.assert_staging_removed();
        let source = tempfile::tempdir().unwrap();
        let result = offer_verified(B_VERSION, &release_b(source.path()));
        source.close().unwrap();
        result
    }

    /// The installed `oneiron host update --now`, run only once staging is gone.
    fn press(&self) -> Output {
        self.assert_staging_removed();
        self.update(&["--now"]).output().unwrap()
    }

    /// The executables in all of HOME are `expected`, no other file holds A or B, and no
    /// bundle copy sits beside the installed command.
    fn assert_one_updater(&self, expected: &BTreeSet<PathBuf>) {
        assert!(!self.engine.join(BUNDLE_COPY).try_exists().unwrap());
        assert_eq!(executables(self.home), *expected);
        assert_no_other_copy(self.home, expected);
    }

    /// Run with no arguments, the installed command answers exactly as the linked A does.
    fn assert_runs_a(&self) {
        let ran = command(self.home, &self.bin).output().unwrap();
        assert_eq!(ran, command(self.home, Path::new(A)).output().unwrap());
        assert_ne!(ran.stdout, b"release-B\n");
    }

    /// `oneiron host update --status --json` of the installed command.
    fn assert_status(&self, mode: &str, waiting: Option<&str>) {
        let text = success(&mut self.update(&["--status", "--json"]));
        let status: Value = serde_json::from_str(&text).unwrap();
        let version = env!("CARGO_PKG_VERSION");
        assert_eq!(status["installed_version"], version);
        assert_eq!(status["mode"], mode);
        let pinned = (mode == "pinned").then_some(version);
        assert_eq!(status.get("pinned_version"), Some(&json!(pinned)));
        assert_eq!(status.get("waiting_version"), Some(&json!(waiting)));
    }

    /// A is untouched at the one installed path (the same file, mode, bytes and behaviour), the
    /// installed command reports `mode` and `waiting`, and HOME holds no other executable but B
    /// while B waits.
    fn assert_a(&self, mode: &str, waiting: Option<&str>) {
        let meta = self.bin.symlink_metadata().unwrap();
        assert_eq!(meta.ino(), self.original_inode);
        assert_eq!(meta.mode() & 0o7777, 0o755);
        assert_linked_bytes(&self.bin);
        self.assert_runs_a();
        self.assert_status(mode, waiting);
        let mut expected = BTreeSet::from([self.bin.clone()]);
        if waiting.is_some() {
            let queued = self.engine.join(WAITING);
            assert_eq!(fs::read(&queued).unwrap(), B);
            expected.insert(queued);
        }
        self.assert_one_updater(&expected);
    }

    fn assert_offer_refused(&self, waiting: Option<&str>) {
        let engine = self.tree();
        let error = self.offer_b().unwrap_err();
        assert!(error.to_string().contains("pinned"), "{error}");
        assert_eq!(self.tree(), engine);
        self.assert_a("pinned", waiting);
    }

    fn assert_press_refused(&self, waiting: Option<&str>) {
        let engine = self.tree();
        let out = self.press();
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("pinned"),
            "{out:?}"
        );
        assert_eq!(self.tree(), engine);
        self.assert_a("pinned", waiting);
    }

    fn assert_pressed(&self) {
        let out = self.press();
        assert!(out.status.success(), "{out:?}");
        self.assert_b();
    }

    /// B replaced A at the one installed path: B's bytes, the mode kept, B runs, nothing waits,
    /// and it is the only executable in HOME.
    fn assert_b(&self) {
        assert!(!self.engine.join(WAITING).try_exists().unwrap());
        let meta = self.bin.symlink_metadata().unwrap();
        assert_eq!(meta.len(), B.len() as u64);
        assert_eq!(meta.mode() & 0o7777, 0o755);
        assert_eq!(fs::read(&self.bin).unwrap(), B);
        assert_eq!(success(&mut command(self.home, &self.bin)), "release-B\n");
        self.assert_one_updater(&BTreeSet::from([self.bin.clone()]));
    }
}

#[test]
fn cli_alone_updates_automatically() {
    with_cli_install("cli_alone_updates_automatically", |installed| {
        installed.offer_b().unwrap();
        installed.assert_b();
        // B only prints its marker, so the linked A sets on-press. Setup repeated from the
        // bundle afterwards keeps B and that setting, and adds no second command.
        success(&mut installed.linked_update(&["--mode", "on-press"]));
        installed.reinit_from_bundle();
        installed.assert_b();
    });
}

#[test]
fn bundle_reinit_keeps_on_press() {
    with_cli_install("bundle_reinit_keeps_on_press", |installed| {
        success(&mut installed.update(&["--mode", "on-press"]));
        installed.reinit_from_bundle();
        installed.assert_a("on-press", None);
        installed.offer_b().unwrap();
        installed.assert_a("on-press", Some(B_VERSION));
        installed.assert_pressed();
    });
}

#[test]
fn pin_survives_bundle_reinit_offer_and_press() {
    with_cli_install("pin_survives_bundle_reinit_offer_and_press", |installed| {
        success(&mut installed.update(&["--pin"]));
        installed.reinit_from_bundle();
        installed.assert_a("pinned", None);
        installed.assert_offer_refused(None);
        installed.assert_press_refused(None);
        // Unpinning restores the mode from before the pin and replaces nothing by itself.
        success(&mut installed.update(&["--unpin"]));
        installed.assert_a("automatic", None);
    });
}

#[test]
fn pin_blocks_an_already_waiting_update() {
    with_cli_install("pin_blocks_an_already_waiting_update", |installed| {
        success(&mut installed.update(&["--mode", "on-press"]));
        installed.offer_b().unwrap();
        installed.assert_a("on-press", Some(B_VERSION));
        success(&mut installed.update(&["--pin"]));
        installed.reinit_from_bundle();
        installed.assert_a("pinned", Some(B_VERSION));
        installed.assert_offer_refused(Some(B_VERSION));
        installed.assert_press_refused(Some(B_VERSION));
        // Unpinned, the update waits on-press again, and the press installs it.
        success(&mut installed.update(&["--unpin"]));
        installed.assert_a("on-press", Some(B_VERSION));
        installed.assert_pressed();
    });
}
