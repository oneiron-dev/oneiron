use core_base::fingerprint::{Id, Purpose};
use core_secret::{KeyHandle, Keystore, LocalUnlockError, PublicKey, verify};
use leaf_keystore::{
    AuthBoundSecretStore, DeviceKeystore, KeystoreLocality, KeystoreSlot, MemoryKeystore,
    SealedBytesName, SealedBytesStore,
};
use zeroize::Zeroizing;

const SIGN: Purpose = Purpose::new("test.local_owner");
const PIN: &[u8] = b"018312";
const PHRASE: &[u8] = b"the last ferry across the lake";

fn locked(keys: &Keystore, handle: &KeyHandle) {
    assert!(keys.public(handle).is_none());
    assert!(keys.sign(handle, SIGN, b"message").is_none());
}

fn signs(keys: &Keystore, handle: &KeyHandle, public: PublicKey) {
    assert_eq!(KeyHandle(public.id()), *handle);
    assert_eq!(keys.public(handle), Some(public));
    let signature = keys.sign(handle, SIGN, b"message").unwrap();
    assert!(verify(&public, SIGN, b"message", &signature));
}

#[test]
fn a_second_device_has_its_own_choice_and_cannot_replace_the_first_key() {
    let a = MemoryKeystore::with_counted_auth_bound(3, 60);
    let b = MemoryKeystore::with_counted_auth_bound(3, 60);
    let mut keys = Keystore::in_memory();
    let first = keys.bind_new_owner_key_to_local_unlock(&a, PIN).unwrap();
    let second = keys.bind_new_owner_key_to_local_unlock(&b, PHRASE).unwrap();
    assert_ne!(first, second);
    assert!(keys.bind_new_owner_key_to_local_unlock(&a, PHRASE).is_err());
    assert_eq!(
        keys.reopen_local_unlock_owner_key(&b, &first, PHRASE),
        Err(LocalUnlockError::MissingKey)
    );
    assert_eq!(
        keys.reopen_local_unlock_owner_key(&a, &first, PHRASE),
        Err(LocalUnlockError::WrongSecret)
    );
    locked(&keys, &first);
    let owner_a = keys.reopen_local_unlock_owner_key(&a, &first, PIN).unwrap();
    let owner_b = keys
        .reopen_local_unlock_owner_key(&b, &second, PHRASE)
        .unwrap();
    signs(&keys, &first, owner_a);
    keys.lock_local_unlock_owner_key(&first);
    signs(&keys, &second, owner_b);
}

// The other unsupported combination: a counter but no sealed-bytes store.
struct AuthOnly(MemoryKeystore);

impl DeviceKeystore for AuthOnly {
    fn get(&self, _: &KeystoreSlot) -> leaf_keystore::Result<Option<Zeroizing<[u8; 32]>>> {
        panic!("must not read ordinary slots")
    }

    fn create(&self, _: &KeystoreSlot, _: &[u8; 32]) -> leaf_keystore::Result<()> {
        panic!("must not create ordinary slots")
    }

    fn delete(&self, _: &KeystoreSlot) -> leaf_keystore::Result<()> {
        panic!("must not delete ordinary slots")
    }

    fn locality(&self) -> KeystoreLocality {
        self.0.locality()
    }

    fn auth_bound_secret(&self) -> Option<&dyn AuthBoundSecretStore> {
        self.0.auth_bound_secret()
    }
}

#[test]
fn empty_secret_or_either_missing_capability_writes_nothing() {
    let mut keys = Keystore::in_memory();
    let handle = KeyHandle(Id::of(SIGN, &[b"not bound"]));
    let device = MemoryKeystore::with_counted_auth_bound(3, 60);
    assert_eq!(
        keys.bind_new_owner_key_to_local_unlock(&device, b""),
        Err(LocalUnlockError::EmptySecret)
    );
    assert_eq!(
        keys.reopen_local_unlock_owner_key(&device, &handle, b""),
        Err(LocalUnlockError::EmptySecret)
    );
    assert_eq!(
        keys.reopen_local_unlock_owner_key(&device, &handle, PIN),
        Err(LocalUnlockError::MissingKey)
    );
    let auth_only = AuthOnly(device);
    let plain = MemoryKeystore::new();
    for unsupported in [&plain as &dyn DeviceKeystore, &auth_only] {
        assert_eq!(
            keys.bind_new_owner_key_to_local_unlock(unsupported, PIN),
            Err(LocalUnlockError::Unsupported)
        );
        assert_eq!(
            keys.reopen_local_unlock_owner_key(unsupported, &handle, PIN),
            Err(LocalUnlockError::Unsupported)
        );
    }
    assert!(!auth_only.0.holds_auth_bound().unwrap());
    assert!(
        plain
            .get_sealed(&SealedBytesName::DevicePinKey)
            .unwrap()
            .is_none()
    );
    locked(&keys, &handle);
}
