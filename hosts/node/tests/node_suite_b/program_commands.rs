//! Commands of the host program, run as a person runs them: what they hide, and what they refuse to write over.

use proofs_host::program::{said, script};
use std::fs;
use std::process::Command;

// Guards against a confined program reading a folder named to be hidden from it.
#[test]
fn confine_hides_each_folder_named_with_hide() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let hidden = ["hidden", "also hidden"].map(|name| {
        let path = root.join(name);
        fs::create_dir(&path).unwrap();
        path.canonicalize().unwrap()
    });
    script(root, "bwrap", "#!/bin/sh\nprintf '%s\\n' \"$@\"\n");
    let mut command = Command::new(env!("CARGO_BIN_EXE_host-node"));
    command.env("PATH", root).arg("confine");
    for path in &hidden {
        command.arg("--hide").arg(path);
    }
    let args = said(command.args(["--", "a-program"]).output().unwrap());
    let lines: Vec<_> = args.lines().collect();
    for path in hidden {
        assert!(
            lines
                .windows(2)
                .any(|pair| pair == ["--tmpfs", path.to_str().unwrap()]),
            "{args}"
        );
    }
}

// Guards against a second `make` writing over the folder that holds a vault, or printing a kit for a vault it did not make.
#[test]
fn make_refuses_a_folder_that_already_holds_something() {
    let dir = tempfile::tempdir().unwrap();
    let [data, keys, kit] = ["data", "keys", "kit"].map(|p| dir.path().join(p));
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
    assert_eq!(fs::read(data.join("journal")).unwrap(), b"the only copy");
    assert_eq!(fs::read_dir(&data).unwrap().count(), 1);
    assert!(!kit.exists() && !keys.exists());
}
