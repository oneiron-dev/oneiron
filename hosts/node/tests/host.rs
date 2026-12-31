//! The base host on a vault in a temporary folder, through the real Gate, by `open`, `call`, `tick` and `receive`.

use core_gate::tick::TickBudget;
use core_secret::{KeyHandle, Keystore};
use host_node::{Host, Opening};
use proofs_host::{Machine, output_of, owner_call};
use std::process::Command;

mod carriage;
/// The supervisor where it starts children; elsewhere, its refusal.
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod child;
#[cfg(not(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    target_os = "macos"
)))]
mod child_elsewhere;
mod door;
#[cfg(feature = "iroh")]
mod iroh;
mod outside;
mod runner;

/// The recovery kit of a new vault is written where the Owner said, once, and its key is not in the keystore: the kit's
/// seed alone gives it again. A file that is there is not written over.
#[test]
fn the_recovery_kit_goes_where_the_owner_said_and_its_keys_are_not_in_the_keystore() {
    let (m, elsewhere) = (Machine::new(), tempfile::tempdir().unwrap());
    let with_kit = |m: &Machine, at: &str| {
        Host::open(Opening {
            recovery_kit: vec![elsewhere.path().join(at)],
            ..m.opening()
        })
    };
    let mut host = with_kit(&m, "kit").unwrap();
    let root = host.gate().first_recovery_root().unwrap();
    let kit = std::fs::read_to_string(elsewhere.path().join("kit")).unwrap();
    assert_eq!(
        host.take_recovery_kit().map(|kit| kit.to_string()),
        Some(kit.clone())
    );
    assert!(host.take_recovery_kit().is_none());
    host.close();
    let (head, seed) = kit.trim().split_once('\n').unwrap();
    assert_eq!(head, host_node::RECOVERY_KIT_HEAD);
    let mut keystore = Keystore::open(&m.keys()).unwrap();
    assert!(!keystore.holds(&KeyHandle(root.id())));
    let seed = core_base::hex::decode(seed).unwrap();
    assert_eq!(keystore.hold_kit(&seed).0, KeyHandle(root.id()));
    drop(keystore);

    let mut host = with_kit(&m, "again").unwrap();
    assert!(host.take_recovery_kit().is_none() && !elsewhere.path().join("again").exists());
    let other = Machine::new();
    assert_eq!(
        with_kit(&other, "kit").err().unwrap().word,
        host_node::RECOVERY_KIT_NOT_WRITTEN
    );
    assert_eq!(
        std::fs::read_to_string(elsewhere.path().join("kit")).unwrap(),
        kit
    );
    assert!(std::fs::read_dir(other.data()).map_or(true, |mut entries| entries.next().is_none()));
}

/// One writer on one folder: a second process is refused whichever keystore it brings, and opens it after the close. The
/// vault answers the same after it, and a tick with nothing due changes nothing.
#[test]
fn a_second_process_cannot_open_the_same_folder_as_a_writer() {
    let m = Machine::new();
    let mut host = m.open();
    let made = host.gate().open_report().unwrap();
    assert!(made.vault.is_some() && made.rooted);
    let who = |host: &mut Host, name: &str| owner_call(host, name, "people.read", &()).0;
    let before = who(&mut host, "before");
    let copied = m.folder().join("keys copied");
    std::fs::create_dir(&copied).unwrap();
    for file in std::fs::read_dir(m.keys()).unwrap().flatten() {
        std::fs::copy(file.path(), copied.join(file.file_name())).unwrap();
    }
    let program = |keys: &std::path::Path, turns: &str| {
        let mut second = Command::new(env!("CARGO_BIN_EXE_host-node"));
        let output = output_of(second.arg(m.data()).arg(keys).arg(turns));
        let said = [output.stdout, output.stderr].concat();
        (output.status.code(), String::from_utf8(said).unwrap())
    };
    for (keys, word) in [
        (
            m.folder().join("keys of its own"),
            "secret.file_key_unknown",
        ),
        (m.keys(), "secret.keystore_locked"),
        (copied, "store.writer_locked"),
    ] {
        let (code, said) = program(&keys, "0");
        assert!(code == Some(1) && said.contains(word), "{said}");
    }
    assert_eq!(who(&mut host, "beside"), before);
    host.close();
    let (code, said) = program(&m.keys(), "2");
    assert!(
        code == Some(0) && said.contains("closed at commit "),
        "{said}"
    );

    let mut again = m.open();
    assert_eq!(again.gate().open_report().unwrap().vault, made.vault);
    assert_eq!(who(&mut again, "after"), before);
    let quiet = (0..4).any(|_| {
        m.later(100);
        let seq = again.gate().seq();
        let report = again.tick(TickBudget::default());
        again.gate().seq() == seq
            && report.receipts.is_empty()
            && report.drained == 0
            && !report.more
    });
    assert!(quiet);
}

#[test]
fn sealed_image_cli_oneiron_binary_backup_and_restore_end_to_end() {
    use proofs_host::program::{Home, said};
    use serde_json::{Value, json};

    let (mut home, made) = Home::of_a_making(&[]);
    assert!(made.contains("made vault ") && home.status["rooted"] == true);
    home.stop();
    let (data, keys, image) = (
        home.machine.data(),
        home.machine.keys(),
        home.file("backup"),
    );
    let command = |verb: &str| -> Value {
        let mut cmd = home.program();
        let output = output_of(cmd.args(["host", verb]).arg(&data).arg(&keys).arg(&image));
        serde_json::from_str(&said(output)).unwrap()
    };
    let backup = command("backup");
    assert_eq!(backup["form"], "Backup");
    assert_eq!(backup["image"], json!(image));
    assert_eq!(backup["bytes"], std::fs::metadata(&image).unwrap().len());
    assert!(backup["seq"].as_u64().unwrap() > 0);
    std::fs::rename(&data, home.file("original")).unwrap();
    std::fs::create_dir(&data).unwrap();
    let restored = command("restore");
    assert_eq!(restored["mode"], "empty");
    for id in [
        &backup["storage"],
        &backup["content"],
        &restored["storage"],
        &restored["brought_back"],
    ] {
        assert!(core_base::hex::decode::<33>(id.as_str().unwrap()).is_some());
    }
    for count in ["seq", "taken", "acts_added"] {
        assert!(restored[count].as_u64().unwrap() > 0);
    }
    assert_eq!(restored["kept_live"], 0);
    home.open();
    let status = home.ask("status", json!({}));
    assert_eq!(status["result"]["rooted"], true);
    assert_eq!(status["result"]["vault"], home.status["vault"]);
    home.stop();
}

#[test]
fn sealed_image_fix_hold_oneiron_binary_live_backup_and_copied_keys_restore() {
    use proofs_host::program::{Home, said};
    use serde_json::{Value, json};

    let (mut home, made) = Home::of_a_making(&[]);
    assert!(made.contains("made vault ") && home.status["rooted"] == true);
    let (data, keys, image) = (
        home.machine.data(),
        home.machine.keys(),
        home.file("live-backup"),
    );
    let copied_keys = home.file("copied-keys");
    std::fs::create_dir(&copied_keys).unwrap();
    for entry in std::fs::read_dir(&keys).unwrap().flatten() {
        if entry.file_type().unwrap().is_file() {
            std::fs::copy(entry.path(), copied_keys.join(entry.file_name())).unwrap();
        }
    }

    let backup: Value = {
        let mut cmd = home.program();
        let output = output_of(
            cmd.args(["host", "backup"])
                .arg(&data)
                .arg(&keys)
                .arg(&image),
        );
        serde_json::from_str(&said(output)).unwrap()
    };
    assert_eq!(backup["form"], "Backup");
    assert_eq!(backup["image"], json!(image));
    assert_eq!(backup["bytes"], std::fs::metadata(&image).unwrap().len());
    assert!(backup["seq"].as_u64().unwrap() > 0);
    for entry in std::fs::read_dir(&keys).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        assert!(
            !(name.starts_with("backup-") && name.ends_with(".key-name")),
            "unexpected backup side file in keys: {name}"
        );
    }

    let live_status = home.ask("status", json!({}));
    assert_eq!(live_status["result"]["vault"], home.status["vault"]);

    home.stop();
    std::fs::rename(&data, home.file("original-data")).unwrap();
    std::fs::create_dir(&data).unwrap();
    std::fs::rename(&keys, home.file("original-keys")).unwrap();

    let restored: Value = {
        let mut cmd = home.program();
        let output = output_of(
            cmd.args(["host", "restore"])
                .arg(&data)
                .arg(&copied_keys)
                .arg(&image),
        );
        serde_json::from_str(&said(output)).unwrap()
    };
    assert_eq!(restored["mode"], "empty");
    for count in ["seq", "taken", "acts_added"] {
        assert!(restored[count].as_u64().unwrap() > 0);
    }
    assert_eq!(restored["kept_live"], 0);

    std::fs::rename(&copied_keys, &keys).unwrap();
    home.open();
    let status = home.ask("status", json!({}));
    assert_eq!(status["result"]["rooted"], true);
    assert_eq!(status["result"]["vault"], home.status["vault"]);
    home.stop();
}
