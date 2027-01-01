use core_base::fingerprint::Purpose;
use core_secret::OwnerActClass::{Identity, Ordinary};
use core_secret::OwnerConfirmError::{MissingKey, Presence};
use core_secret::SignatureUse::FrequentAct;
use core_secret::{
    ConfirmedOwnerSignature, KeyHandle, Keystore, LocalConfirmMethod, LocalConfirmStatus,
    OwnerActClass, OwnerConfirmError, verify,
};
use leaf_keystore::PresenceConfirmation::{Prompted, WithinWindow};
use leaf_keystore::PresenceError::{NoPrompt, PinRequired, ScreenLocked, TooManyTries, WrongPin};
use leaf_keystore::{
    DEVICE_PIN_WAIT_SECS, DEVICE_PIN_WRONG_TRIES, ManualPresenceClock, MemoryKeystore,
    PresenceCapability, PresenceGate, PresenceWindow, ScriptedPresence,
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

#[test]
fn confirmation_precedes_key_lookup() {
    let (mut keys, handle) = owner();
    keys.lock_local_unlock_owner_key(&handle);
    let device = Arc::new(ScriptedPresence::new([Ok(())]));
    let gate = PresenceGate::new(device.clone(), PresenceWindow::system());
    let sign = || {
        keys.confirm_and_sign_owner_act(
            &gate,
            &handle,
            Ordinary,
            "Approve",
            FrequentAct,
            PURPOSE,
            MESSAGE,
        )
    };
    device.set_screen_locked(true);
    assert_eq!(sign(), Err(Presence(ScreenLocked)));
    device.set_screen_locked(false);
    assert!(matches!(
        with_pin(&keys, &gate, &handle, Ordinary, PIN),
        Err(Presence(NoPrompt(_)))
    ));
    assert_eq!(sign(), Err(MissingKey));
    assert_eq!(device.prompts(), 1);

    let pin = Arc::new(ScriptedPresence::with_device_pin(Some(PIN)));
    let gate = PresenceGate::new(pin, PresenceWindow::system());
    assert_eq!(
        with_pin(&keys, &gate, &handle, Ordinary, PIN),
        Err(MissingKey)
    );
}

#[test]
fn an_identity_act_requires_a_fresh_pin_even_after_a_correct_pin() {
    let (keys, handle) = owner();
    let device = Arc::new(ScriptedPresence::with_device_pin(Some(PIN)));
    let gate = PresenceGate::new(device.clone(), PresenceWindow::system());
    assert_eq!(
        gate.capability(),
        PresenceCapability::DevicePin { set: true }
    );
    let sign = |act| {
        keys.confirm_and_sign_owner_act(
            &gate,
            &handle,
            act,
            "Confirm act",
            FrequentAct,
            PURPOSE,
            MESSAGE,
        )
    };
    assert_eq!(sign(Ordinary), Err(Presence(PinRequired)));
    let first = with_pin(&keys, &gate, &handle, Ordinary, PIN).unwrap();
    assert_eq!(first.confirmation, Prompted);
    let public = keys.public(&handle).unwrap();
    assert!(verify(&public, PURPOSE, MESSAGE, &first.signature));
    assert_eq!(sign(Ordinary).unwrap().confirmation, WithinWindow);
    assert_eq!(sign(Identity), Err(Presence(PinRequired)));
    let switch = with_pin(&keys, &gate, &handle, Identity, PIN).unwrap();
    assert_eq!(switch.confirmation, Prompted);
    assert!(verify(&public, PURPOSE, MESSAGE, &switch.signature));
    assert_eq!(device.secrets_checked(), 2);
    assert_eq!(sign(Identity), Err(Presence(PinRequired)));
}

#[test]
fn window_opens_on_confirm_and_expires_after_fifteen_minutes() {
    use LocalConfirmMethod::{LocalFallback, OsPrompt};
    for (method, device) in [
        (OsPrompt, ScriptedPresence::new([Ok(()), Ok(())])),
        (
            LocalFallback { set: true },
            ScriptedPresence::with_device_pin(Some(PIN)),
        ),
    ] {
        let clock = ManualPresenceClock::new(1_000_000, 5_000);
        let gate = Arc::new(PresenceGate::new(
            Arc::new(device),
            PresenceWindow::new(clock.clone()),
        ));
        let keys = Keystore::in_memory().with_presence_gate(gate);
        let check = |window_open| {
            assert_eq!(
                keys.local_confirm_status(),
                LocalConfirmStatus {
                    method,
                    window_open,
                    window_secs: 900
                },
            )
        };
        let confirm = || {
            let gate = keys.presence_gate();
            if method == OsPrompt {
                assert_eq!(gate.confirm("approve owner act"), Ok(Prompted));
            } else {
                assert_eq!(gate.confirm_with_secret(PIN), Ok(()));
            }
            check(true);
        };
        check(false);
        confirm();
        clock.advance(899_999);
        check(true);
        clock.advance(1);
        check(false);
        confirm();
        keys.presence_gate().end_window();
        check(false);
    }
}
