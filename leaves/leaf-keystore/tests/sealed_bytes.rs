//! Namespace, size and replacement contracts for stores of caller-sealed bytes.

use leaf_keystore::{
    DeviceKeystore,
    KeystoreError::{Corrupt, Unsupported},
    KeystoreLocality, KeystoreSlot, MemoryKeystore, SEALED_BYTES_MAX,
    SealedBytesName::{self, DevicePinForgotten, DevicePinKey, Slot},
    SealedBytesStore, SlotKind,
};
use zeroize::Zeroizing;

fn owner_slot(vault: u8) -> KeystoreSlot {
    KeystoreSlot {
        vault_id: [vault; 32],
        install: [3; 16],
        kind: SlotKind::OwnerSigning,
    }
}

fn check_bounds(home: &dyn SealedBytesStore, after_refusal: impl Fn()) {
    for value in [vec![], vec![0x5a; SEALED_BYTES_MAX + 1]] {
        assert!(matches!(
            home.put_sealed(&DevicePinKey, &value),
            Err(Unsupported(_))
        ));
        after_refusal();
    }
}

fn named_values() -> [SealedBytesName; 4] {
    [
        DevicePinKey,
        DevicePinForgotten,
        Slot(owner_slot(7)),
        Slot(owner_slot(8)),
    ]
}

fn check_names(home: &dyn SealedBytesStore) {
    let names = named_values();
    let mut saved = [None; 4];
    let check = |values: &[Option<&[u8]>; 4]| {
        for (name, expected) in names.iter().zip(values) {
            assert_eq!(
                home.get_sealed(name).unwrap().as_deref(),
                *expected,
                "{name:?}"
            );
        }
    };
    check(&saved);
    check_bounds(home, || check(&saved));
    let longest = [0xa5; SEALED_BYTES_MAX];
    let writes: &[(usize, &[u8])] = &[
        (0, b"device pin key, sealed"),
        (1, b"forgotten"),
        (2, b"first owner seed, sealed"),
        (2, b"resealed"),
        (3, &longest),
    ];
    for &(index, bytes) in writes {
        home.put_sealed(&names[index], bytes).unwrap();
        saved[index] = Some(bytes);
        check(&saved);
    }
    check_bounds(home, || check(&saved));
    for index in [2, 2, 0, 1, 2, 3] {
        home.delete_sealed(&names[index]).unwrap();
        saved[index] = None;
        check(&saved);
    }
}

fn check_slot(keys: &dyn DeviceKeystore) {
    let home = keys.sealed_bytes().unwrap();
    let slot = owner_slot(7);
    let name = Slot(slot);
    keys.create(&slot, &[1; 32]).unwrap();
    assert_eq!(home.get_sealed(&name), Ok(None));
    home.put_sealed(&name, b"owner seed, sealed").unwrap();
    assert_eq!(keys.get(&slot).unwrap().as_deref(), Some(&[1; 32]));
    keys.delete(&slot).unwrap();
    assert_eq!(keys.get(&slot).unwrap(), None);
    assert_eq!(
        home.get_sealed(&name),
        Ok(Some(b"owner seed, sealed".to_vec()))
    );

    // Removing either an existing or absent sealed value preserves the slot.
    keys.create(&slot, &[2; 32]).unwrap();
    for _ in 0..2 {
        home.delete_sealed(&name).unwrap();
        assert_eq!(keys.get(&slot).unwrap().as_deref(), Some(&[2; 32]));
    }
    keys.delete(&slot).unwrap();
}

#[test]
fn process_memory_keeps_names_and_slot_secrets_separate() {
    let keys = MemoryKeystore::new();
    check_names(keys.sealed_bytes().unwrap());
    check_slot(&keys);
}

#[test]
fn the_memory_tier_counts_wrong_auth_values_as_a_chip_does() {
    use leaf_keystore::{
        AUTH_VALUE_MAX,
        AuthBoundError::{Keystore, LockedOut, WrongAuth},
    };

    let keys = MemoryKeystore::with_counted_auth_bound(3, 600);
    let store = keys.auth_bound_secret().unwrap();
    let auth = [0xa5; 32];
    let other = [0x3c; 32];
    let secret = [0x5a; 32];
    let replacement = [0x77; 32];
    let open = |value: &[u8]| {
        store
            .open_auth_bound(value)
            .map(|held| held.map(|bytes| *bytes))
    };

    assert_eq!(store.holds_auth_bound(), Ok(false));
    assert_eq!(open(&auth), Ok(None));
    for (correct, wrong) in [(&auth, &other), (&other, &auth)] {
        store.put_auth_bound(correct, &secret).unwrap();
        assert_eq!(store.holds_auth_bound(), Ok(true));
        assert_eq!(open(correct), Ok(Some(secret)));
        assert_eq!(open(wrong), Err(WrongAuth));
        assert_eq!(open(correct), Ok(Some(secret)));
    }
    store.put_auth_bound(&auth, &replacement).unwrap();
    assert_eq!(open(&auth), Ok(Some(replacement)));
    for _ in 0..2 {
        store.delete_auth_bound().unwrap();
        assert_eq!(store.holds_auth_bound(), Ok(false));
        assert_eq!(open(&auth), Ok(None));
    }

    keys.forget_wrong_auth_tries();
    store.put_auth_bound(&auth, &secret).unwrap();
    let over = [0x11; AUTH_VALUE_MAX + 1];
    for invalid in [&[][..], &over, &[0; 32], &[0]] {
        assert!(matches!(
            store.put_auth_bound(invalid, &replacement),
            Err(Unsupported(_))
        ));
        assert!(matches!(open(invalid), Err(Keystore(Unsupported(_)))));
        assert_eq!(open(&auth), Ok(Some(secret)));
    }
    store.put_auth_bound(&[9], &secret).unwrap();
    assert_eq!(open(&[9]), Ok(Some(secret)));
    store.delete_auth_bound().unwrap();

    store.put_auth_bound(&auth, &secret).unwrap();
    for _ in 0..3 {
        assert_eq!(open(&other), Err(WrongAuth));
    }
    assert_eq!(open(&auth), Err(LockedOut { wait_secs: 600 }));
    assert_eq!(store.holds_auth_bound(), Ok(true));
    keys.forget_wrong_auth_tries();
    assert_eq!(open(&auth), Ok(Some(secret)));
}

struct SlotsOnly;

impl DeviceKeystore for SlotsOnly {
    fn get(&self, _slot: &KeystoreSlot) -> leaf_keystore::Result<Option<Zeroizing<[u8; 32]>>> {
        Ok(None)
    }

    fn create(&self, _slot: &KeystoreSlot, _secret: &[u8; 32]) -> leaf_keystore::Result<()> {
        Ok(())
    }

    fn delete(&self, _slot: &KeystoreSlot) -> leaf_keystore::Result<()> {
        Ok(())
    }

    fn locality(&self) -> KeystoreLocality {
        KeystoreLocality::ProcessOnly
    }
}

#[test]
fn a_keystore_that_names_no_home_for_sealed_bytes_has_none() {
    assert!(SlotsOnly.sealed_bytes().is_none());
}

#[cfg(any(unix, windows))]
mod files {
    use super::*;
    #[cfg(unix)]
    use leaf_keystore::LocalFileKeystore as Store;
    #[cfg(windows)]
    use leaf_keystore::WindowsDpapiKeystore as Store;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn files(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn sealed_file(dir: &Path, name: SealedBytesName) -> PathBuf {
        dir.join(format!("{}.sealed", name.name()))
    }

    #[test]
    fn a_sealed_file_has_its_own_name_and_leaves_no_temporary_copy() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("keys");
        let keys = Store::open(&dir, &[]).unwrap();
        let home = keys.sealed_bytes().unwrap();
        check_names(home);
        check_slot(&keys);
        #[cfg(unix)]
        let metadata = ["CACHEDIR.TAG", "temp-writers.lock"];
        #[cfg(windows)]
        let metadata = ["temp-writers.lock"];
        assert_eq!(files(&dir), metadata);
        let slot = owner_slot(7);
        keys.create(&slot, &[1; 32]).unwrap();
        home.put_sealed(&Slot(slot), b"owner seed, sealed").unwrap();
        keys.delete(&slot).unwrap();
        let mut expected = vec![format!("{}.sealed", slot.name())];
        expected.extend(metadata.map(String::from));
        assert_eq!(files(&dir), expected);
        home.delete_sealed(&Slot(slot)).unwrap();
    }

    #[test]
    fn a_malformed_or_overexposed_file_is_refused_and_can_be_replaced() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("keys");
        let keys = Store::open(&dir, &[]).unwrap();
        let home = keys.sealed_bytes().unwrap();
        let path = sealed_file(&dir, DevicePinKey);
        home.put_sealed(&DevicePinKey, b"sealed").unwrap();
        let refused = || assert!(matches!(home.get_sealed(&DevicePinKey), Err(Corrupt(_))));

        #[cfg(unix)]
        let cap = {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
            refused();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
            assert_eq!(home.get_sealed(&DevicePinKey), Ok(Some(b"sealed".to_vec())));
            SEALED_BYTES_MAX
        };

        #[cfg(windows)]
        let cap = {
            home.put_sealed(&DevicePinKey, b"device pin key, resealed")
                .unwrap();
            assert_eq!(files(&dir), ["device-pin-key.sealed", "temp-writers.lock"]);
            let bytes = fs::read(&path).unwrap();
            assert!(
                !bytes
                    .windows(b"resealed".len())
                    .any(|part| part == b"resealed")
            );
            let other = Slot(owner_slot(7));
            home.put_sealed(&other, b"another value, sealed").unwrap();
            fs::copy(sealed_file(&dir, other), &path).unwrap();
            refused();
            fs::write(&path, b"not sealed by DPAPI").unwrap();
            refused();
            2 * SEALED_BYTES_MAX
        };
        for bytes in [vec![0x5a; cap + 1], vec![]] {
            fs::write(&path, bytes).unwrap();
            refused();
        }
        home.put_sealed(&DevicePinKey, b"sealed again").unwrap();
        assert_eq!(
            home.get_sealed(&DevicePinKey),
            Ok(Some(b"sealed again".to_vec()))
        );
        #[cfg(windows)]
        assert_eq!(
            home.get_sealed(&Slot(owner_slot(7))),
            Ok(Some(b"another value, sealed".to_vec()))
        );
    }

    #[test]
    #[cfg(windows)]
    fn dpapi_refuses_a_file_written_for_the_other_namespace() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("keys");
        let keys = Store::open(&dir, &[]).unwrap();
        let slot = owner_slot(7);
        let name = Slot(slot);
        let home = keys.sealed_bytes().unwrap();
        let seed = format!("{}.dpapi", slot.name());
        let sealed = format!("{}.sealed", slot.name());
        keys.create(&slot, &[1; 32]).unwrap();
        home.put_sealed(&name, b"owner seed, sealed").unwrap();
        assert_eq!(
            files(&dir),
            [seed.as_str(), sealed.as_str(), "temp-writers.lock"]
        );
        fs::copy(dir.join(&seed), dir.join(&sealed)).unwrap();
        assert!(matches!(home.get_sealed(&name), Err(Corrupt(_))));
        home.put_sealed(&name, b"owner seed, sealed").unwrap();
        fs::copy(dir.join(&sealed), dir.join(&seed)).unwrap();
        assert!(matches!(keys.get(&slot), Err(Corrupt(_))));
        keys.delete(&slot).unwrap();
        assert_eq!(keys.get(&slot).unwrap(), None);
        assert_eq!(
            home.get_sealed(&name),
            Ok(Some(b"owner seed, sealed".to_vec()))
        );
    }
}

#[cfg(target_vendor = "apple")]
mod apple_tier {
    use super::*;
    use leaf_keystore::{AppleKeychain, SecureEnclaveKeychain};

    fn test_service(case: &str) -> String {
        format!("oneiron-keystore-test.{case}.{}", std::process::id())
    }

    struct RemovedAtEnd<'a>(&'a dyn DeviceKeystore);

    impl Drop for RemovedAtEnd<'_> {
        fn drop(&mut self) {
            if let Some(home) = self.0.sealed_bytes() {
                for name in named_values() {
                    let _ = home.delete_sealed(&name);
                }
            }
            let _ = self.0.delete(&owner_slot(7));
        }
    }

    #[test]
    fn both_apple_tiers_name_a_home_that_refuses_a_value_out_of_bounds_before_the_keychain() {
        let service = test_service("bounds");
        let platform = AppleKeychain::new(&service).unwrap();
        let hardware = SecureEnclaveKeychain::new(&service).unwrap();
        for keys in [&platform as &dyn DeviceKeystore, &hardware] {
            check_bounds(keys.sealed_bytes().unwrap(), || {});
        }
    }

    #[test]
    #[ignore = "needs a signed build with a keychain access group"]
    fn the_platform_tier_keeps_each_sealed_value_in_a_keychain_item_of_its_own() {
        let keys = AppleKeychain::new(&test_service("platform-home")).unwrap();
        let _removed = RemovedAtEnd(&keys);
        check_names(keys.sealed_bytes().unwrap());
    }

    #[test]
    #[ignore = "needs a signed build with a keychain access group"]
    fn a_slot_and_the_sealed_value_under_its_name_do_not_read_each_other() {
        let keys = AppleKeychain::new(&test_service("slot-and-value")).unwrap();
        let _removed = RemovedAtEnd(&keys);
        check_slot(&keys);
    }

    #[test]
    #[ignore = "needs a signed build with a keychain access group"]
    fn the_hardware_tier_keeps_its_sealed_values_apart_from_the_platform_tier_s() {
        let service = test_service("hardware-home");
        let hardware = SecureEnclaveKeychain::new(&service).unwrap();
        let platform = AppleKeychain::new(&service).unwrap();
        let _removed_hardware = RemovedAtEnd(&hardware);
        let _removed_platform = RemovedAtEnd(&platform);
        let hardware = hardware.sealed_bytes().unwrap();
        let platform = platform.sealed_bytes().unwrap();
        check_names(hardware);
        let value = b"kept on the hardware tier";
        hardware.put_sealed(&DevicePinKey, value).unwrap();
        assert_eq!(platform.get_sealed(&DevicePinKey), Ok(None));
        platform
            .put_sealed(&DevicePinKey, b"kept on the platform tier")
            .unwrap();
        assert_eq!(hardware.get_sealed(&DevicePinKey), Ok(Some(value.to_vec())));
        platform.delete_sealed(&DevicePinKey).unwrap();
        assert_eq!(hardware.get_sealed(&DevicePinKey), Ok(Some(value.to_vec())));
    }
}
