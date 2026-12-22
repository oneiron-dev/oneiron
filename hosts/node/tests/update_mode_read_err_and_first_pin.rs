//! `host update` on an update mode file that cannot be read, and the first `--pin` from
//! `on-press`, each in a fresh temporary engine home.

use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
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

    fn engine_home(&self) -> PathBuf {
        self.dir.path().join(".oneiron")
    }

    fn file(&self) -> PathBuf {
        self.engine_home().join("update-mode.json")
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

    fn refused(&self, args: &[&str]) {
        let output = self.run(args);
        assert!(
            !output.status.success(),
            "{args:?} succeeded: {}",
            stdout(&output)
        );
        assert!(
            !stderr(&output).trim().is_empty(),
            "{args:?} printed no error"
        );
    }

    fn json_status(&self) -> serde_json::Value {
        let output = self.ok(&["--status", "--json"]);
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

fn mode_of(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn chmod(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// Takes every permission off the update mode file while its folder stays `0700` and writable,
/// then checks that `--unpin` and every other command that reads the file fail with an error,
/// and that the same file (inode, mode and bytes) is still there afterwards.
fn assert_unreadable_file_is_kept(home: &Home) {
    let file = home.file();
    let saved = std::fs::read(&file).unwrap();
    let inode = std::fs::metadata(&file).unwrap().ino();
    chmod(&file, 0o000);
    assert_eq!(mode_of(&home.engine_home()), 0o700);
    assert!(
        std::fs::read(&file).is_err(),
        "the update mode file is still readable"
    );

    home.refused(&["--unpin"]);
    let readers: [&[&str]; 4] = [
        &["--status"],
        &["--status", "--json"],
        &["--pin"],
        &["--now"],
    ];
    for args in readers {
        home.refused(args);
    }

    assert_eq!(
        std::fs::metadata(&file).unwrap().ino(),
        inode,
        "the file was replaced"
    );
    assert_eq!(mode_of(&file), 0o000);
    chmod(&file, 0o600);
    assert_eq!(std::fs::read(&file).unwrap(), saved);
}

#[test]
fn unpin_keeps_an_unreadable_on_press_file() {
    let home = Home::new();
    home.ok(&["--mode", "on-press"]);

    assert_unreadable_file_is_kept(&home);

    let value = home.json_status();
    assert_eq!(value["mode"], "on-press");
    assert_eq!(value["pinned_version"], serde_json::Value::Null);
}
