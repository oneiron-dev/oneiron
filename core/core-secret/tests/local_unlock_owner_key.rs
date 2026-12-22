use core_base::fingerprint::Purpose;
use core_secret::{KeyHandle, Keystore, LocalUnlockError, PublicKey, verify};
use leaf_keystore::MemoryKeystore;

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
