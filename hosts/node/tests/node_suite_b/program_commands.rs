//! Commands of the host program, run as a person runs them: what they hide, and what they refuse to write over.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

// Guards against a confined program reading a folder named to be hidden from it.
#[test]
fn confine_hides_each_folder_named_with_hide() {
    let dir = tempfile::tempdir().unwrap();
    let hidden = dir.path().join("hidden");
    fs::create_dir(&hidden).unwrap();
    let bin = dir.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let record = dir.path().join("args");
    let bwrap = bin.join("bwrap");
    fs::write(
        &bwrap,
        format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > {}\n", record.display()),
    )
    .unwrap();
    fs::set_permissions(&bwrap, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var_os("PATH")
            .unwrap_or_default()
            .to_string_lossy()
    );
    let out = Command::new(env!("CARGO_BIN_EXE_host-node"))
        .args([
            "confine",
            "--hide",
            hidden.to_str().unwrap(),
            "--",
            "a-program",
        ])
        .env("PATH", path)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let said = fs::read_to_string(&record).unwrap();
    let real = fs::canonicalize(&hidden).unwrap();
    let lines: Vec<&str> = said.lines().collect();
    assert!(
        lines
            .windows(2)
            .any(|pair| pair[0] == "--tmpfs" && pair[1] == real.to_str().unwrap()),
        "a tmpfs over the hidden folder is passed to bwrap: {said}"
    );
}

// Guards against a second `make` writing over the folder that holds a vault, or printing a kit for a vault it did not make.
#[test]
fn make_refuses_a_folder_that_already_holds_something() {
    let dir = tempfile::tempdir().unwrap();
    let (data, keys, kit) = (
        dir.path().join("data"),
        dir.path().join("keys"),
        dir.path().join("kit"),
    );
    fs::create_dir(&data).unwrap();
    fs::write(data.join("journal"), b"the only copy").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_host-node"))
        .arg("make")
        .args([&data, &keys])
        .args(["--first-person", "Ann", "--recovery-kit"])
        .arg(&kit)
        .env("HOME", dir.path())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        !out.status.success() && said.contains("host.not_empty"),
        "{said}"
    );
    assert_eq!(
        fs::read_dir(&data).unwrap().count(),
        1,
        "nothing was written beside it"
    );
    assert!(
        !kit.exists() && !keys.exists(),
        "no kit and no key was made"
    );
}
