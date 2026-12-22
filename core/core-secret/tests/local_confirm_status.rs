//! Integration tests for read-only local device confirmation capability and
//! 15-minute presence window inspection on [`core_secret::Keystore`].

use std::sync::Arc;

use core_secret::{Keystore, LocalConfirmMethod, LocalConfirmStatus};
use leaf_keystore::{
    ManualPresenceClock, PRESENCE_WINDOW_SECS, PresenceConfirmation, PresenceError, PresenceGate,
    PresenceWindow, ScriptedPresence,
};

const WINDOW_MS: u64 = PRESENCE_WINDOW_SECS * 1000;
const WALL_START_MS: u64 = 1_000_000;
const MONOTONIC_START_MS: u64 = 5_000;

fn clock() -> Arc<ManualPresenceClock> {
    ManualPresenceClock::new(WALL_START_MS, MONOTONIC_START_MS)
}

fn prompt_gate(
    answers: Vec<Result<(), PresenceError>>,
    clock: &Arc<ManualPresenceClock>,
) -> (Arc<PresenceGate>, Arc<ScriptedPresence>) {
    let presence = Arc::new(ScriptedPresence::new(answers));
    let gate = Arc::new(PresenceGate::new(
        presence.clone(),
        PresenceWindow::new(clock.clone()),
    ));
    (gate, presence)
}

fn pin_gate(
    pin: Option<&[u8]>,
    clock: &Arc<ManualPresenceClock>,
) -> (Arc<PresenceGate>, Arc<ScriptedPresence>) {
    let presence = Arc::new(ScriptedPresence::with_device_pin(pin));
    let gate = Arc::new(PresenceGate::new(
        presence.clone(),
        PresenceWindow::new(clock.clone()),
    ));
    (gate, presence)
}

#[test]
fn window_opens_on_confirm_and_expires_after_fifteen_minutes() {
    let clk = clock();
    let (gate, _) = prompt_gate(vec![Ok(())], &clk);
    let ks = Keystore::in_memory().with_presence_gate(gate);

    let before = ks.local_confirm_status();
    assert_eq!(before.method, LocalConfirmMethod::OsPrompt);
    assert!(!before.window_open);
    assert_eq!(before.window_secs, PRESENCE_WINDOW_SECS);

    assert_eq!(
        ks.presence_gate().confirm("approve owner act"),
        Ok(PresenceConfirmation::Prompted)
    );
    let open = ks.local_confirm_status();
    assert_eq!(open.method, LocalConfirmMethod::OsPrompt);
    assert!(open.window_open);
    assert_eq!(open.window_secs, PRESENCE_WINDOW_SECS);

    clk.advance(WINDOW_MS - 1);
    assert!(
        ks.local_confirm_status().window_open,
        "window stays open before 15 minutes elapse"
    );

    clk.advance(1);
    assert!(
        !ks.local_confirm_status().window_open,
        "window closes once 15 minutes elapse"
    );

    // Same lifecycle for local PIN fallback, plus immediate close on screen lock.
    let pin_clk = clock();
    let (pin_gate, _) = pin_gate(Some(b"246810"), &pin_clk);
    let pin_ks = Keystore::in_memory().with_presence_gate(pin_gate);
    assert!(!pin_ks.local_confirm_status().window_open);
    assert_eq!(
        pin_ks.presence_gate().confirm_with_secret(b"246810"),
        Ok(())
    );
    assert_eq!(
        pin_ks.local_confirm_status(),
        LocalConfirmStatus {
            method: LocalConfirmMethod::LocalFallback { set: true },
            window_open: true,
            window_secs: PRESENCE_WINDOW_SECS,
        }
    );
    pin_clk.advance(WINDOW_MS);
    assert!(!pin_ks.local_confirm_status().window_open);

    assert_eq!(
        pin_ks.presence_gate().confirm_with_secret(b"246810"),
        Ok(())
    );
    assert!(pin_ks.local_confirm_status().window_open);
    pin_ks.presence_gate().end_window();
    assert!(!pin_ks.local_confirm_status().window_open);
}
