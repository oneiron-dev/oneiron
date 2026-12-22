//! The program started by its launchd job serves a vault that is there, and makes none: whatever is missing or in use,
//! it ends with a refusal and leaves the folders as they were.
use proofs_host::program::{Home, program, said, wait_for};
use proofs_host::{Machine, output_of};
use std::collections::BTreeMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The command of the job that `oneiron host init launchd render --unit` writes for these folders.
fn job(machine: &Machine) -> Command {
    let mut render = Command::new(program());
    render
        .args([
            "host",
            "init",
            "launchd",
            "render",
            "--unit",
            "--label",
            "dev.oneiron.engine.vault",
            "--executable",
        ])
        .arg(program());
    for (flag, folder) in [
        ("--data", machine.data()),
        ("--keys", machine.keys()),
        ("--seats", machine.folder().join("seats & friends")),
    ] {
        render.arg(flag).arg(folder);
    }
    let list = said(output_of(&mut render));
    let read = "import json, plistlib, sys; print(json.dumps(plistlib.loads(sys.argv[1].encode())['ProgramArguments']))";
    let args: Vec<String> = serde_json::from_str(&said(output_of(
        Command::new("python3").args(["-I", "-c", read, &list]),
    )))
    .unwrap();
    let mut job = Command::new(&args[0]);
    job.args(&args[1..])
        .current_dir(machine.folder())
        .env("HOME", machine.folder());
    job
}

/// Every file and folder: a rewrite with the same bytes shows too.
fn standing(folder: &Path) -> BTreeMap<PathBuf, (u64, i64, i64)> {
    let mut found = BTreeMap::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let about = path.symlink_metadata().unwrap();
        if about.is_dir() {
            found.extend(standing(&path));
        }
        found.insert(path, (about.ino(), about.ctime(), about.ctime_nsec()));
    }
    found
}

fn refused(machine: &Machine) {
    let before = standing(machine.folder());
    let ended = output_of(&mut job(machine));
    assert_eq!(ended.status.code(), Some(1), "{ended:?}");
    assert!(!String::from_utf8_lossy(&ended.stdout).contains("recovery kit"));
    assert!(
        before == standing(machine.folder()),
        "a refusal writes nothing"
    );
}

#[test]
fn missing_empty_and_incomplete_folders_stay_that_way() {
    let empty = Machine::new();
    refused(&empty);
    std::fs::create_dir(empty.data()).unwrap();
    std::fs::create_dir(empty.keys()).unwrap();
    refused(&empty);

    let mut home = Home::with(&[]);
    home.stop();
    // Another writer holds the vault.
    let writer = home.machine.closed_store();
    refused(&home.machine);
    drop(writer);
    for part in [
        "keys",
        "keys/machine.key",
        "keys/keystore.sealed",
        "vault",
        "vault/secret.file_key_name",
    ] {
        let (part, aside) = (home.file(part), home.file("aside"));
        std::fs::rename(&part, &aside).unwrap();
        refused(&home.machine);
        std::fs::rename(aside, part).unwrap();
    }
    let mut serving = job(&home.machine).spawn().unwrap();
    wait_for("the door", || {
        home.run(["status"]).status.success().then_some(())
    });
    said(home.run(["stop"]));
    assert!(serving.wait().unwrap().success());
}
