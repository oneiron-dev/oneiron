//! Safety invariants for idle update staging and waiting-update retirement:
//! 1. Automatic installation never commits `C` while a stale waiting `B` remains selectable.
//! 2. Waiting-update cleanup and staging never traverse symlinks at `update-waiting` or `bin`.
//! 3. Staging creates exclusive files and never unlinks pre-existing paths it did not create.

use host_node::update::offer_verified;
use serde_json::Value;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const NODE: &str = env!("CARGO_BIN_EXE_host-node");
const VERSION: &str = env!("CARGO_PKG_VERSION");

const CHILD_TEST: &str = "child_offer_runner";
const CHILD_KIND: &str = "UPDATE_SAFETY_CHILD_KIND";
const CHILD_VERSION: &str = "UPDATE_SAFETY_VERSION";
const CHILD_EXECUTABLE: &str = "UPDATE_SAFETY_EXECUTABLE";
const CHILD_ANSWER: &str = "UPDATE_SAFETY_ANSWER";

const OFFERED: &str = "offered";
const REFUSED: &str = "refused: ";
const FIXTURE_BYTES: &[u8] = b"unrelated-staged-fixture-bytes\n";

struct RestoreMode {
    path: PathBuf,
    mode: u32,
}

impl Drop for RestoreMode {
    fn drop(&mut self) {
        let _ = std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(self.mode));
    }
}

struct ChildCall {
    kind: String,
    version: String,
    executable: PathBuf,
    answer: PathBuf,
}

impl ChildCall {
    fn asked() -> Option<ChildCall> {
        let kind = std::env::var_os(CHILD_KIND)?;
        let version = std::env::var_os(CHILD_VERSION).expect("missing child version");
        let executable = std::env::var_os(CHILD_EXECUTABLE).expect("missing child executable");
        let answer = std::env::var_os(CHILD_ANSWER).expect("missing child answer");
        Some(ChildCall {
            kind: kind.into_string().expect("child kind is not UTF-8"),
            version: version.into_string().expect("version is not UTF-8"),
            executable: executable.into(),
            answer: answer.into(),
        })
    }

    fn run(&self) {
        let home = PathBuf::from(std::env::var_os("HOME").expect("missing child HOME"));
        let engine = home.join(".oneiron");
        let pid = std::process::id();
        let line = match self.kind.as_str() {
            "offer" => format_outcome(offer_verified(&self.version, &self.executable)),
            "staged-self" => run_staged_self(&engine, pid, &self.version, &self.executable),
            "staged-unrelated" => {
                run_staged_unrelated(&engine, pid, &self.version, &self.executable)
            }
            "staged-waiting" => run_staged_waiting(&engine, pid, &self.version, &self.executable),
            other => panic!("unknown child kind: {other}"),
        };
        std::fs::write(&self.answer, line).unwrap();
    }
}

fn format_outcome(result: std::io::Result<()>) -> String {
    match result {
        Ok(()) => OFFERED.to_string(),
        Err(error) => format!("{REFUSED}{error}"),
    }
}

fn run_staged_self(engine: &Path, pid: u32, version: &str, source: &Path) -> String {
    let bin = engine.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    chmod(engine, 0o700);
    chmod(&bin, 0o700);
    let staged = bin.join(format!(".oneiron.staged-{pid}"));
    let bytes = std::fs::read(source).unwrap();
    std::fs::write(&staged, &bytes).unwrap();
    chmod(&staged, 0o755);
    let ino_before = inode_of(&staged);
    let outcome = format_outcome(offer_verified(version, &staged));
    format!("{pid}\n{ino_before}\n{outcome}")
}

fn run_staged_unrelated(engine: &Path, pid: u32, version: &str, executable: &Path) -> String {
    let bin = engine.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    chmod(engine, 0o700);
    chmod(&bin, 0o700);
    let staged = bin.join(format!(".oneiron.staged-{pid}"));
    std::fs::write(&staged, FIXTURE_BYTES).unwrap();
    chmod(&staged, 0o640);
    let ino_before = inode_of(&staged);
    let outcome = format_outcome(offer_verified(version, executable));
    format!("{pid}\n{ino_before}\n{outcome}")
}

fn run_staged_waiting(engine: &Path, pid: u32, version: &str, executable: &Path) -> String {
    let waiting = engine.join("update-waiting");
    std::fs::create_dir_all(&waiting).unwrap();
    chmod(engine, 0o700);
    chmod(&waiting, 0o700);
    let cmd_staged = waiting.join(format!(".oneiron.staged-{pid}"));
    let ver_staged = waiting.join(format!(".version.json.staged-{pid}"));
    std::fs::write(&cmd_staged, FIXTURE_BYTES).unwrap();
    std::fs::write(&ver_staged, FIXTURE_BYTES).unwrap();
    let ino_cmd = inode_of(&cmd_staged);
    let ino_ver = inode_of(&ver_staged);
    let outcome = format_outcome(offer_verified(version, executable));
    format!("{pid}\n{ino_cmd}\n{ino_ver}\n{outcome}")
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

    fn release(&self, marker: &str) -> PathBuf {
        let path = self.releases.path().join(format!("release-{marker}"));
        let log = self.run_log();
        let script = format!(
            "#!/bin/sh\necho {marker} >> {}\necho marker-{marker}\n",
            log.display()
        );
        std::fs::write(&path, script).unwrap();
        chmod(&path, 0o755);
        path
    }

    fn run_log(&self) -> PathBuf {
        self.releases.path().join("runs.log")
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

    fn run_child(&self, kind: &str, version: &str, executable: &Path) -> String {
        let answer = self.releases.path().join("child-answer");
        let _ = std::fs::remove_file(&answer);
        let output = Command::new(std::env::current_exe().unwrap())
            .args([CHILD_TEST, "--exact", "--test-threads=1"])
            .env("HOME", self.path())
            .env(CHILD_KIND, kind)
            .env(CHILD_VERSION, version)
            .env(CHILD_EXECUTABLE, executable)
            .env(CHILD_ANSWER, &answer)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let summary = stdout(&output);
        assert!(output.status.success(), "child failed: {output:?}");
        assert!(summary.contains("1 passed"), "child ran no test: {summary}");
        std::fs::read_to_string(&answer).expect("child wrote no answer")
    }

    fn offer(&self, version: &str, executable: &Path) -> Result<(), String> {
        parse_outcome(&self.run_child("offer", version, executable))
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
            assert_eq!(
                value["path"],
                self.mode_file().display().to_string(),
                "{args:?}"
            );
            assert_eq!(value.get("waiting_version"), Some(&want), "{args:?}");
        }
    }
}

fn parse_outcome(raw: &str) -> Result<(), String> {
    match raw.strip_prefix(REFUSED) {
        Some(message) => Err(message.to_string()),
        None if raw == OFFERED => Ok(()),
        None => panic!("unexpected child answer: {raw:?}"),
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

#[test]
fn child_offer_runner() {
    match ChildCall::asked() {
        Some(call) => call.run(),
        None => {
            let home = Home::new();
            let a = home.release("A");
            home.offer("0.1.0-a", &a).unwrap();
            assert_eq!(home.installed(), "marker-A");
        }
    }
}

#[test]
fn staging_and_waiting_writes_refuse_symlink_directories() {
    let bin_home = Home::new();
    let c = bin_home.release("C");
    std::fs::create_dir_all(bin_home.engine()).unwrap();
    chmod(&bin_home.engine(), 0o700);
    let bin_target = bin_home.path().join("bin-target");
    std::fs::create_dir_all(&bin_target).unwrap();
    chmod(&bin_target, 0o755);
    let target_cmd = bin_target.join("oneiron");
    std::fs::write(&target_cmd, b"keep-bin-target\n").unwrap();
    let target_ino = inode_of(&target_cmd);
    symlink(&bin_target, bin_home.bin()).unwrap();

    let err = bin_home.offer("2.2.0-c", &c).unwrap_err();
    assert!(!err.trim().is_empty());
    assert_eq!(read(&target_cmd), b"keep-bin-target\n");
    assert_eq!(inode_of(&target_cmd), target_ino);
    assert_eq!(names(&bin_target), vec!["oneiron"]);
    assert_eq!(mode_of(&bin_target), 0o755);

    let wait_home = Home::new();
    let b = wait_home.release("B");
    wait_home.ok(&["--mode", "on-press"]);
    let wait_target = wait_home.path().join("waiting-target");
    std::fs::create_dir_all(&wait_target).unwrap();
    chmod(&wait_target, 0o755);
    let wait_cmd = wait_target.join("oneiron");
    let wait_ver = wait_target.join("version.json");
    std::fs::write(&wait_cmd, b"keep-waiting-cmd\n").unwrap();
    std::fs::write(&wait_ver, b"{\"version\":\"0.0.1\"}\n").unwrap();
    let wait_cmd_ino = inode_of(&wait_cmd);
    let wait_ver_ino = inode_of(&wait_ver);
    symlink(&wait_target, wait_home.waiting_dir()).unwrap();

    let err = wait_home.offer("2.2.0-b", &b).unwrap_err();
    assert!(!err.trim().is_empty());
    assert_eq!(read(&wait_cmd), b"keep-waiting-cmd\n");
    assert_eq!(inode_of(&wait_cmd), wait_cmd_ino);
    assert_eq!(read(&wait_ver), b"{\"version\":\"0.0.1\"}\n");
    assert_eq!(inode_of(&wait_ver), wait_ver_ino);
    assert_eq!(names(&wait_target), vec!["oneiron", "version.json"]);
    assert_eq!(mode_of(&wait_target), 0o755);
}
