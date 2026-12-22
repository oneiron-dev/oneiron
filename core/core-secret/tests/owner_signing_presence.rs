use core_base::fingerprint::Purpose;
use core_secret::OwnerActClass::Ordinary;
use core_secret::OwnerConfirmError::Presence;
use core_secret::SignatureUse::FrequentAct;
use core_secret::{ConfirmedOwnerSignature, KeyHandle, Keystore, OwnerActClass, OwnerConfirmError};
use leaf_keystore::PresenceConfirmation::Prompted;
use leaf_keystore::PresenceError::{TooManyTries, WrongPin};
use leaf_keystore::{
    DEVICE_PIN_WAIT_SECS, DEVICE_PIN_WRONG_TRIES, ManualPresenceClock, MemoryKeystore,
    PresenceGate, PresenceWindow, ScriptedPresence,
};
use std::sync::Arc;

const PURPOSE: Purpose = Purpose::new("test.owner_act");
const MESSAGE: &[u8] = b"owner act";
const PIN: &[u8] = b"482957";

fn owner() -> (Keystore, KeyHandle) {
    let device =
        MemoryKeystore::with_counted_auth_bound(DEVICE_PIN_WRONG_TRIES, DEVICE_PIN_WAIT_SECS);
    let mut keys = Keystore::in_memory();
    let handle = keys
        .bind_new_owner_key_to_local_unlock(&device, PIN)
        .unwrap();
    keys.reopen_local_unlock_owner_key(&device, &handle, PIN)
        .unwrap();
    (keys, handle)
}

fn with_pin(
    keys: &Keystore,
    gate: &PresenceGate,
    handle: &KeyHandle,
    act: OwnerActClass,
    secret: &[u8],
) -> Result<ConfirmedOwnerSignature, OwnerConfirmError> {
    keys.confirm_with_local_secret_and_sign_owner_act(
        gate,
        handle,
        act,
        "Confirm act",
        secret,
        FrequentAct,
        PURPOSE,
        MESSAGE,
    )
}

#[test]
fn wrong_pins_end_the_window_and_lockout_blocks_even_the_right_pin() {
    let (keys, handle) = owner();
    let device = Arc::new(ScriptedPresence::with_device_pin(Some(PIN)));
    let clock = ManualPresenceClock::new(0, 0);
    let gate = PresenceGate::new(device, PresenceWindow::new(clock.clone()));
    let sign = |secret: &[u8]| with_pin(&keys, &gate, &handle, Ordinary, secret);
    sign(PIN).unwrap();
    assert!(gate.window_is_open());
    for _ in 1..DEVICE_PIN_WRONG_TRIES {
        assert_eq!(sign(b"wrong"), Err(Presence(WrongPin)));
        assert!(!gate.window_is_open());
    }
    let locked = Err(Presence(TooManyTries {
        wait_secs: DEVICE_PIN_WAIT_SECS,
    }));
    assert_eq!(sign(b"wrong"), locked);
    assert_eq!(sign(PIN), locked);
    clock.advance(DEVICE_PIN_WAIT_SECS * 1000);
    assert_eq!(sign(PIN).unwrap().confirmation, Prompted);
}
