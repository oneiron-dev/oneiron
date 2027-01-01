//! A person's engine home under `<program> host update`: releases that log each run, offered from files with their
//! record, and what the home then holds.
#![allow(dead_code)]

use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, Permissions};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn chmod(path: &Path, mode: u32) {
    fs::set_permissions(path, Permissions::from_mode(mode)).unwrap();
}

pub fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// What a run that succeeds prints; it has nothing to say on its standard error.
pub fn told(output: Output) -> String {
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{output:?}"
    );
    text(&output.stdout)
}

/// The error of a run that is refused: exit 1, and nothing on the standard output.
pub fn refusal(output: Output) -> String {
    assert_eq!(
        (output.status.code(), output.stdout.len()),
        (Some(1), 0),
        "{output:?}"
    );
    text(&output.stderr)
}

pub struct Home {
    dir: tempfile::TempDir,
    pub home: PathBuf,
}

impl Home {
    pub fn new() -> Home {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        fs::create_dir(&home).unwrap();
        Home { dir, home }
    }

    pub fn at(&self, name: &str) -> PathBuf {
        self.home.join(".oneiron").join(name)
    }

    pub fn beside(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    pub fn update(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_host-node"));
        command
            .args(["host", "update"])
            .args(args)
            .env("HOME", &self.home)
            .stdin(Stdio::null());
        command
    }

    pub fn ok(&self, args: &[&str]) -> String {
        told(self.update(args).output().unwrap())
    }

    pub fn refused(&self, args: &[&str]) -> String {
        refusal(self.update(args).output().unwrap())
    }

    pub fn status(&self) -> Value {
        let status: Value = serde_json::from_str(&self.ok(&["--status", "--json"])).unwrap();
        json!([
            status["mode"],
            status["waiting_version"],
            status["waiting_changes"]
        ])
    }

    /// Release `name`: a program that logs its name and then does `then`.
    pub fn release(&self, name: &str, then: &str) -> PathBuf {
        let (path, log) = (self.beside(name), self.beside("runs"));
        fs::write(
            &path,
            format!("#!/bin/sh\necho {name} >> '{}'\n{then}\n", log.display()),
        )
        .unwrap();
        chmod(&path, 0o755);
        path
    }

    pub fn runs(&self) -> String {
        match fs::read_to_string(self.beside("runs")) {
            Ok(text) => text.replace('\n', " "),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => panic!("the run log cannot be read: {error}"),
        }
    }

    pub fn offer_with(&self, path: &Path, record: &str) -> Command {
        let file = self.beside("record.json");
        fs::write(&file, record).unwrap();
        self.update(&[
            "--offer",
            path.to_str().unwrap(),
            "--record",
            file.to_str().unwrap(),
        ])
    }

    /// The offer of release `name`, as its version and one change, with the program's true hash.
    pub fn offer(&self, name: &str, then: &str) -> Command {
        let path = self.release(name, then);
        let hash = core_base::hex::encode(&core_base::fingerprint::file_hash(
            &fs::read(&path).unwrap(),
        ));
        let record = json!({"version": name, "changes": [format!("{name} is new")], "executable_hash": hash});
        self.offer_with(&path, &record.to_string())
    }

    /// A home with `a` installed and `b` waiting for the press.
    pub fn with_b_waiting() -> Home {
        let home = Home::new();
        told(home.offer("a", "").output().unwrap());
        home.ok(&["--mode", "on-press"]);
        told(home.offer("b", "").output().unwrap());
        home
    }

    /// The release that is installed, by the name in its program.
    pub fn installed(&self) -> String {
        let program = fs::read_to_string(self.at("bin/oneiron")).unwrap();
        program.split(' ').nth(1).unwrap().to_owned()
    }

    /// Every file and folder of the home: which one it is, its mode, and a file's bytes.
    pub fn all(&self) -> BTreeMap<PathBuf, (u64, u32, Vec<u8>)> {
        let (mut found, mut folders) = (BTreeMap::new(), vec![self.home.clone()]);
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(&folder).unwrap() {
                let entry = entry.unwrap();
                let path = entry.path();
                let meta = entry.metadata().unwrap();
                if meta.is_dir() {
                    folders.push(path.clone());
                }
                // Mode 000 is intentional in the unreadable update-mode test.
                let bytes = if meta.is_file() && meta.mode() & 0o400 != 0 {
                    fs::read(&path).unwrap()
                } else if meta.is_symlink() {
                    fs::read_link(&path)
                        .unwrap()
                        .into_os_string()
                        .into_encoded_bytes()
                } else {
                    Vec::new()
                };
                found.insert(path, (meta.ino(), meta.mode(), bytes));
            }
        }
        found
    }
}

#[test]
#[should_panic(expected = "the run log cannot be read")]
fn a_corrupt_log_is_not_evidence_that_no_release_ran() {
    let home = Home::new();
    fs::write(home.beside("runs"), [0xff]).unwrap();
    home.runs();
}
