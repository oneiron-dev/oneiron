//! Standalone checks for `host update` in a fresh temporary engine home.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};

const NODE: &str = env!("CARGO_BIN_EXE_host-node");
const VERSION: &str = env!("CARGO_PKG_VERSION");

struct Home {
    dir: tempfile::TempDir,
}

impl Home {
    fn new() -> Home {
        Home {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn file(&self) -> PathBuf {
        self.dir.path().join(".oneiron").join("update-mode.json")
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(NODE)
            .args(["host", "update"])
            .args(args)
            .env("HOME", self.dir.path())
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> Output {
        let output = self.run(args);
        assert!(
            output.status.success(),
            "{args:?} failed: {}",
            stderr(&output)
        );
        output
    }

    fn json_status(&self) -> serde_json::Value {
        let output = self.ok(&["--status", "--json"]);
        serde_json::from_slice(&output.stdout).unwrap()
    }

    fn assert_file_mode(&self) {
        let mode = std::fs::metadata(self.file()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    fn assert_dir_mode(&self) {
        let dir = self.dir.path().join(".oneiron");
        let mode = std::fs::metadata(dir).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

fn assert_json_mode(home: &Home, want: &str) -> serde_json::Value {
    let value = home.json_status();
    assert_eq!(value["mode"], want);
    assert_eq!(value["installed_version"], VERSION);
    assert_eq!(value["path"], home.file().display().to_string());
    value
}

fn write_corrupt(home: &Home, bytes: &[u8]) -> Vec<u8> {
    std::fs::write(home.file(), bytes).unwrap();
    bytes.to_vec()
}

#[test]
fn update_mode_is_kept_in_engine_home() {
    let home = Home::new();

    let output = home.ok(&["--status"]);
    assert!(stdout(&output).contains("automatic"));
    assert!(!home.file().exists());
    let value = assert_json_mode(&home, "automatic");
    assert_eq!(value["pinned_version"], serde_json::Value::Null);
    assert!(!home.file().exists());
    let output = home.ok(&["--now"]);
    assert!(stdout(&output).contains("no waiting update"));
    assert!(!home.file().exists());

    let output = home.run(&["--mode", "bogus"]);
    assert!(!output.status.success());
    assert!(!stderr(&output).trim().is_empty());
    assert!(!home.file().exists());

    home.ok(&["--mode", "on-press"]);
    home.assert_file_mode();
    home.assert_dir_mode();
    let output = home.ok(&["--status"]);
    assert!(stdout(&output).contains("on-press"));
    let value = assert_json_mode(&home, "on-press");
    assert_eq!(value["pinned_version"], serde_json::Value::Null);
    home.assert_file_mode();

    let before_now = std::fs::read(home.file()).unwrap();
    home.ok(&["--now"]);
    assert_eq!(std::fs::read(home.file()).unwrap(), before_now);

    let output = home.ok(&["--pin"]);
    assert!(stdout(&output).contains(VERSION));
    home.ok(&["--pin"]);
    let output = home.ok(&["--status"]);
    assert!(stdout(&output).contains("pinned"));
    assert!(stdout(&output).contains(VERSION));
    let value = assert_json_mode(&home, "pinned");
    assert_eq!(value["pinned_version"], VERSION);
    assert_eq!(value["installed_version"], value["pinned_version"]);
    home.assert_file_mode();

    let pinned_bytes = std::fs::read(home.file()).unwrap();
    let output = home.run(&["--now"]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("pinned"));
    assert_eq!(std::fs::read(home.file()).unwrap(), pinned_bytes);

    home.ok(&["--unpin"]);
    assert_json_mode(&home, "on-press");
    home.assert_file_mode();

    home.ok(&["--mode", "automatic"]);
    home.ok(&["--pin"]);
    assert_json_mode(&home, "pinned");
    home.ok(&["--unpin"]);
    assert_json_mode(&home, "automatic");
    home.assert_file_mode();

    let corrupt = write_corrupt(&home, b"{ damaged update mode");
    let cases: Vec<Vec<&str>> = vec![
        vec!["--status"],
        vec!["--status", "--json"],
        vec!["--pin"],
        vec!["--now"],
    ];
    for args in cases {
        let output = home.run(&args);
        assert!(!output.status.success(), "{args:?} succeeded");
        assert!(!stderr(&output).trim().is_empty(), "{args:?}");
        assert_eq!(std::fs::read(home.file()).unwrap(), corrupt);
    }

    home.ok(&["--mode", "on-press"]);
    assert_json_mode(&home, "on-press");
    home.assert_file_mode();

    write_corrupt(&home, b"{\"mode\":\"pinned\"}");
    home.ok(&["--unpin"]);
    assert_json_mode(&home, "automatic");
    home.assert_file_mode();
}

#[test]
fn update_mode_needs_a_home() {
    let output = Command::new(NODE)
        .args(["host", "update", "--status"])
        .env_remove("HOME")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(stderr(&output).contains("HOME"));
}
