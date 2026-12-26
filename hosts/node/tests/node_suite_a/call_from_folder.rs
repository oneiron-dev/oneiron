//! `host_door_client::keys::call_from_folder` reads the caller's key folder before it reaches a door.

use host_door_client::keys::{OWN_KEY_FILE, OwnKey, RECOVERY_KIT_HEAD, call_from_folder};
use std::fs::{self, Permissions};
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;

/// A key folder that lacks a file, holds a damaged or an unreadable one or another key's name, and a recovery kit in its
/// place, are refused before the door hears anything; the error quotes nothing of them and nothing is repaired.
#[test]
fn bad_folders_fail_before_rpc_without_repair_or_leak() {
    let dir = tempfile::tempdir().unwrap();
    let door = dir.path().join("door");
    let listener = UnixListener::bind(&door).unwrap();
    listener.set_nonblocking(true).unwrap();
    let other = dir.path().join("other");
    OwnKey::make(&other).unwrap();
    let others = fs::read(other.join(OWN_KEY_FILE)).unwrap();
    const SECRET: &str = "SECRET_MACHINE_KEY_SENTINEL_1111";
    let quoted = format!("\"{SECRET}\"\n");
    let not_utf8 = [b"\xff\xfe", SECRET.as_bytes()].concat();
    let cases: [(&str, Option<&[u8]>); 10] = [
        (OWN_KEY_FILE, None),
        ("machine.key", None),
        ("keystore.sealed", None),
        (OWN_KEY_FILE, Some(quoted.as_bytes())),
        (OWN_KEY_FILE, Some(SECRET.as_bytes())),
        (OWN_KEY_FILE, Some(&not_utf8)),
        (OWN_KEY_FILE, Some(&others)),
        ("machine.key", Some(b"SECRET")),
        ("machine.key", Some(SECRET.as_bytes())),
        ("keystore.sealed", Some(SECRET.as_bytes())),
    ];
    let unreadable = [OWN_KEY_FILE, "machine.key", "keystore.sealed"].map(|file| (file, None));
    for (nth, (file, bytes)) in cases.into_iter().chain(unreadable).enumerate() {
        let folder = dir.path().join(nth.to_string());
        OwnKey::make(&folder).unwrap();
        let file = folder.join(file);
        match bytes {
            Some(bytes) => fs::write(&file, bytes).unwrap(),
            None if nth < 3 => fs::remove_file(&file).unwrap(),
            None => fs::set_permissions(&file, Permissions::from_mode(0)).unwrap(),
        }
        let held = || {
            fs::read_dir(&folder)
                .unwrap()
                .map(|entry| fs::read(entry.unwrap().path()).ok())
                .collect::<Vec<_>>()
        };
        let before = held();
        let error = call_from_folder(&door, &folder, "{}").unwrap_err();
        assert_eq!(
            (error.kind(), held()),
            (ErrorKind::InvalidInput, before),
            "{nth}: {error}"
        );
        assert!(!error.to_string().contains("SECRET"), "{error}");
    }
    let (missing, kit) = (dir.path().join("missing"), dir.path().join("kit"));
    fs::write(&kit, format!("{RECOVERY_KIT_HEAD}\n{}\n", "5e".repeat(32))).unwrap();
    for folder in [&missing, &kit] {
        let error = call_from_folder(&door, folder, "{}").unwrap_err();
        assert!(
            error.kind() == ErrorKind::InvalidInput && !error.to_string().contains("5e5e"),
            "{error}"
        );
    }
    assert!(!missing.exists());
    assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
}
