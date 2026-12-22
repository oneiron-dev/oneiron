//! Offline checks for a retryable `--now` and a linked engine home for `--mode`.

use host_node::update::offer_verified;
use serde_json::Value;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::Path;
use std::process::{Command, Output};

fn update(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_host-node"))
        .args(["host", "update"])
        .args(args)
        .env("HOME", home)
        .output()
        .unwrap()
}

fn ok(home: &Path, args: &[&str]) -> Vec<u8> {
    let output = update(home, args);
    assert!(output.status.success(), "{args:?}: {output:?}");
    output.stdout
}

fn refused(home: &Path, args: &[&str]) {
    let output = update(home, args);
    assert!(!output.status.success(), "{args:?}: {output:?}");
    assert!(!output.stderr.is_empty(), "{args:?} gave no error");
}

fn status(home: &Path) -> Value {
    serde_json::from_slice(&ok(home, &["--status", "--json"])).unwrap()
}

fn snapshot(path: &Path) -> (Vec<u8>, u64, u32, i64, i64) {
    let meta = fs::symlink_metadata(path).unwrap();
    (
        fs::read(path).unwrap(),
        meta.ino(),
        meta.mode(),
        meta.mtime(),
        meta.mtime_nsec(),
    )
}

// Only the child sets HOME, so other tests can run in parallel.
fn offer_in_child(home: &Path, bytes: &[u8]) {
    let source = home.join("release-b");
    fs::write(&source, bytes).unwrap();
    fs::set_permissions(&source, fs::Permissions::from_mode(0o755)).unwrap();
    ok(home, &["--mode", "on-press"]);
    let offer = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "on_press_offer_waits_in_its_own_home"])
        .env("HOME", home)
        .env("UPDATE_RETRY_SOURCE", &source)
        .output()
        .unwrap();
    assert!(offer.status.success(), "{offer:?}");
    fs::remove_file(source).unwrap();
}

#[test]
fn on_press_offer_waits_in_its_own_home() {
    let temp = tempfile::tempdir().unwrap();
    let source = std::env::var_os("UPDATE_RETRY_SOURCE");
    let home = match source.as_deref().map(Path::new) {
        Some(path) => {
            let home = path.parent().unwrap();
            assert_eq!(std::env::var_os("HOME").as_deref(), Some(home.as_os_str()));
            offer_verified("1.0.0-b", path).unwrap();
            home
        }
        None => {
            offer_in_child(temp.path(), b"#!/bin/sh\nexit 0\n");
            temp.path()
        }
    };
    assert_eq!(status(home)["waiting_version"], "1.0.0-b");
    assert!(!home.join(".oneiron/bin/oneiron").try_exists().unwrap());
}

fn refuse_invalid_home(home: &Path) {
    refused(home, &["--mode", "on-press"]);
    refused(home, &["--status"]);
}

#[test]
fn mode_and_status_refuse_dangling_links_and_files() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let engine = home.join(".oneiron");
    let target = home.join("target");
    symlink(&target, &engine).unwrap();
    refuse_invalid_home(home);
    assert!(!target.try_exists().unwrap());

    fs::write(&target, b"keep").unwrap();
    refuse_invalid_home(home);
    assert_eq!(fs::read_link(&engine).unwrap(), target);
    assert_eq!(fs::read(target).unwrap(), b"keep");

    fs::remove_file(&engine).unwrap();
    fs::write(&engine, b"keep").unwrap();
    refuse_invalid_home(home);
    assert_eq!(fs::read(engine).unwrap(), b"keep");
}
