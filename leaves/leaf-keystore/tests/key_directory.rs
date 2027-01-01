//! Slot files and sealed values share the same vault and writer boundaries.
#![cfg(any(unix, windows))]

use std::fs;
use std::path::{Path, PathBuf};

#[cfg(unix)]
use leaf_keystore::LocalFileKeystore as Store;
#[cfg(windows)]
use leaf_keystore::WindowsDpapiKeystore as Store;
use leaf_keystore::{DeviceKeystore, KeystoreError, KeystoreSlot, SealedBytesName, SlotKind};

const SLOT: KeystoreSlot = KeystoreSlot {
    vault_id: [7; 32],
    install: [3; 16],
    kind: SlotKind::MachineEncryption,
};

fn refused(path: &Path, vault: &Path) {
    assert_eq!(
        Store::open(path, &[vault]).unwrap_err(),
        KeystoreError::Unavailable("the key directory is inside a vault directory"),
        "keys {path:?} in {vault:?}"
    );
}

#[test]
fn a_key_directory_refused_inside_a_vault_is_never_made() {
    let root = tempfile::tempdir().unwrap();
    let base = root.path();
    let vault = base.join("vault");
    fs::create_dir(&vault).unwrap();
    let later = base.join("later-vault");
    for dir in [
        "vault",
        "vault/keys",
        "vault/a/keys",
        "vault/a/b/keys",
        "x/../vault/keys",
    ] {
        refused(&base.join(dir), &vault);
    }
    refused(&later.join("keys"), &later);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&vault, base.join("alias")).unwrap();
        refused(&base.join("alias/keys"), &vault);
        // On Unix an intermediate component can be created even if followed by `..`.
        refused(&vault.join("a/../../keys"), &vault);
        assert!(!base.join("keys").exists());
        Store::open(&vault.join("../keys"), &[&vault]).unwrap();
    }
    assert_eq!(fs::read_dir(&vault).unwrap().count(), 0);
    assert!(!base.join("x").exists() && !later.exists());
    Store::open(&base.join("keys"), &[&vault, &later]).unwrap();
    assert!(base.join("keys").is_dir());
}

#[cfg(unix)]
#[test]
fn a_vault_alias_can_dangle_or_reach_the_parent_of_its_future_target() {
    let root = tempfile::tempdir().unwrap();
    let base = root.path().canonicalize().unwrap();
    let link = base.join("vault-link");
    std::os::unix::fs::symlink(base.join("x/y"), &link).unwrap();
    refused(&base.join("x/y/keys"), &link);
    assert!(!base.join("x").exists());

    fs::create_dir(base.join("store")).unwrap();
    let keys = base.join("store/keys");
    std::os::unix::fs::symlink(&keys, base.join("alias")).unwrap();
    refused(&keys, &base.join("alias/.."));
    assert!(!keys.exists());
}

#[cfg(windows)]
#[test]
fn a_key_directory_under_a_vault_named_in_another_case_is_never_made() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("probe")).unwrap();
    if root.path().join("PROBE").exists() {
        let vault = root.path().join("vault");
        refused(&root.path().join("VAULT/keys"), &vault);
        assert!(!vault.exists());
    }
}

fn open() -> (tempfile::TempDir, PathBuf, Store) {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("keys");
    let keys = Store::open(&dir, &[]).unwrap();
    (root, dir, keys)
}

fn slot_copy(dir: &Path, pid: u32) -> PathBuf {
    let stem = SLOT.name();
    let copy = dir.join(format!(".{stem}.{pid}.1.tmp"));
    #[cfg(unix)]
    fs::hard_link(dir.join(format!("{stem}.key")), &copy).unwrap();
    #[cfg(windows)]
    fs::copy(dir.join(format!("{stem}.dpapi")), &copy).unwrap();
    copy
}

#[test]
fn replacement_and_deletion_remove_only_their_own_stale_copies() {
    let (_root, dir, keys) = open();
    let home = keys.sealed_bytes().unwrap();
    let name = SealedBytesName::DevicePinKey;
    home.put_sealed(&name, b"sealed").unwrap();
    let stem = format!("{}.sealed", name.name());
    let sealed = dir.join(format!(".{stem}.1.1.tmp"));
    fs::copy(dir.join(stem), &sealed).unwrap();

    keys.create(&SLOT, &[1; 32]).unwrap();
    // Both a reused PID and a PID above the system limit.
    let stale = [slot_copy(&dir, 1), slot_copy(&dir, u32::MAX)];
    assert_eq!(keys.replace(&SLOT, &[2; 32]), Ok(true));
    assert_eq!(*keys.get(&SLOT).unwrap().unwrap(), [2; 32]);
    assert!(stale.iter().all(|path| !path.exists()));
    let copy = slot_copy(&dir, 1);
    #[cfg(windows)]
    let own = slot_copy(&dir, std::process::id());
    keys.delete(&SLOT).unwrap();
    assert!(!copy.exists() && sealed.exists());
    #[cfg(windows)]
    assert!(!own.exists());
    home.delete_sealed(&name).unwrap();
    assert!(!sealed.exists());
}

#[cfg(windows)]
#[test]
fn delete_reports_a_copy_a_reader_holds_open() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 0x1;
    let (_root, dir, keys) = open();
    keys.create(&SLOT, &[1; 32]).unwrap();
    let copy = slot_copy(&dir, 1);
    let reader = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&copy)
        .unwrap();
    assert!(matches!(
        keys.delete(&SLOT),
        Err(KeystoreError::Platform("io", _))
    ));
    assert!(copy.exists());
    drop(reader);
    keys.delete(&SLOT).unwrap();
    assert!(!copy.exists());
}

#[test]
fn open_sweeps_only_complete_temp_names_after_the_last_writer_releases_its_hold() {
    let (_root, dir, _keys) = open();
    let lock = dir.join("temp-writers.lock");
    let hold = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&lock)
        .unwrap();
    hold.lock_shared().unwrap();
    let stale = [
        (41, ".0707.0303.machine-encryption.41.17.tmp"),
        (9, ".device-pin-key.sealed.9.1.tmp"),
        (u32::MAX, ".slot.4294967295.1.tmp"),
        (u32::MAX, ".other.sealed.4294967295.1.tmp"),
        (1, ".slot.1.1.tmp"),
    ];
    let unrelated = [
        "CACHEDIR.TAG",
        "0707.machine-encryption.key",
        ".stem.41.17",
        "stem.41.17.tmp",
        "..41.17.tmp",
        ".a..b.41.17.tmp",
        ".stem.4x.17.tmp",
        ".stem.41..tmp",
        ".stem.41.tmp",
        ".stem.99999999999.17.tmp",
        "slot.key",
    ];
    for file in stale.into_iter().map(|(_, name)| name).chain(unrelated) {
        fs::write(dir.join(file), [2; 32]).unwrap();
    }
    Store::open(&dir, &[]).unwrap();
    assert!(stale.iter().all(|(_, file)| dir.join(file).exists()));
    drop(hold);
    Store::open(&dir, &[]).unwrap();
    for (pid, file) in stale {
        // Unix open leaves our own PID to another process or a slot-specific sweep.
        assert_eq!(
            dir.join(file).exists(),
            cfg!(unix) && pid == std::process::id(),
            "{file}"
        );
    }
    assert!(lock.is_file());
    for file in unrelated {
        assert_eq!(fs::read(dir.join(file)).unwrap(), [2; 32], "{file}");
    }
}

#[cfg(unix)]
#[test]
fn slot_creation_is_private_and_exclusive() {
    use std::os::unix::fs::PermissionsExt;
    let (_root, dir, keys) = open();
    let path = dir.join(format!("{}.key", SLOT.name()));
    assert_eq!(keys.get(&SLOT), Ok(None));
    keys.create(&SLOT, &[1; 32]).unwrap();
    assert_eq!(
        keys.create(&SLOT, &[2; 32]),
        Err(KeystoreError::AlreadyExists)
    );
    assert_eq!(*keys.get(&SLOT).unwrap().unwrap(), [1; 32]);
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(&dir), mode(&path)), (0o700, 0o600));
    assert!(dir.join("CACHEDIR.TAG").is_file());
    assert!(!fs::read_dir(&dir).unwrap().any(|f| {
        f.unwrap()
            .path()
            .extension()
            .is_some_and(|ext| ext == "tmp")
    }));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(matches!(keys.get(&SLOT), Err(KeystoreError::Corrupt(_))));
    keys.delete(&SLOT).unwrap();
    keys.delete(&SLOT).unwrap();
    assert_eq!(keys.get(&SLOT), Ok(None));
}

#[cfg(unix)]
#[test]
fn erase_removes_the_value_and_reports_stale_copies_it_cannot_remove() {
    let (_root, dir, keys) = open();
    let name = SealedBytesName::DevicePinKey;
    let home = keys.sealed_bytes().unwrap();
    keys.create(&SLOT, &[1; 32]).unwrap();
    home.put_sealed(&name, b"sealed").unwrap();
    for stem in [SLOT.name(), format!("{}.sealed", name.name())] {
        let stuck = dir.join(format!(".{stem}.4294967295.1.tmp"));
        fs::create_dir(&stuck).unwrap();
        fs::write(stuck.join("inner"), [1; 32]).unwrap();
    }
    assert!(matches!(
        keys.delete(&SLOT),
        Err(KeystoreError::Platform("io", _))
    ));
    assert_eq!(keys.get(&SLOT), Ok(None));
    assert!(matches!(
        home.delete_sealed(&name),
        Err(KeystoreError::Platform("io", _))
    ));
    assert_eq!(home.get_sealed(&name), Ok(None));
}

// macOS ACL entries can expose a file even when its mode is 0600.
#[cfg(target_vendor = "apple")]
#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "macOS sets access control entries with chmod +a"
)]
fn an_access_control_list_on_the_directory_or_a_file_is_refused() {
    let grant = |path: &Path, rule: &str| {
        let status = std::process::Command::new("/bin/chmod")
            .args(["+a", rule])
            .arg(path)
            .status()
            .unwrap();
        assert!(status.success(), "chmod +a {rule:?}");
    };
    let (_root, dir, keys) = open();
    let other = KeystoreSlot {
        vault_id: [8; 32],
        ..SLOT
    };
    keys.create(&SLOT, &[1; 32]).unwrap();
    grant(
        &dir.join(format!("{}.key", SLOT.name())),
        "everyone allow read",
    );
    assert_eq!(
        keys.get(&SLOT).unwrap_err(),
        KeystoreError::Corrupt("the slot file is open to others through an access control list")
    );
    grant(&dir, "everyone allow list,search,file_inherit");
    assert_eq!(
        Store::open(&dir, &[]).unwrap_err(),
        KeystoreError::Corrupt(
            "the key directory is open to others through an access control list"
        )
    );
    assert!(
        keys.create(&other, &[2; 32]).is_err(),
        "granted by inheritance"
    );
    assert_eq!(keys.get(&other).unwrap(), None);
}
