//! The base host on a vault in a temporary folder, through the real Gate, by `open`, `call`, `tick` and `receive`.

use core_gate::tick::TickBudget;
use core_secret::{KeyHandle, Keystore};
use host_node::{Host, Opening};
use proofs_host::{Machine, output_of, owner_call};
use std::process::Command;

#[path = "door/backup.rs"]
mod backup;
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
    proofs_host::program::program_is(env!("CARGO_BIN_EXE_host-node"));
    backup::round_trip(false);
}

#[test]
fn sealed_image_fix_hold_oneiron_binary_live_backup_and_copied_keys_restore() {
    proofs_host::program::program_is(env!("CARGO_BIN_EXE_host-node"));
    backup::round_trip(true);
}
