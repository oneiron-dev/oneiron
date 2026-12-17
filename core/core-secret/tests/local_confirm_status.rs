//! Integration tests for read-only local device confirmation capability and
//! 15-minute presence window inspection on [`core_secret::Keystore`].

use std::sync::Arc;

use core_secret::{
    Keystore, LOCAL_CONFIRM_WINDOW_MINUTES, LOCAL_CONFIRM_WINDOW_SECS, LocalConfirmMethod,
    LocalConfirmStatus, keystore, read_local_confirm_status,
};
use leaf_keystore::{
    ManualPresenceClock, NoPromptPresence, PRESENCE_WINDOW_SECS, PresenceCapability,
    PresenceConfirmation, PresenceError, PresenceGate, PresenceWindow, ScriptedPresence,
};

const WINDOW_MS: u64 = PRESENCE_WINDOW_SECS * 1000;
const WALL_START_MS: u64 = 1_000_000;
const MONOTONIC_START_MS: u64 = 5_000;
const NO_PROMPT_REASON: &str = "no local unlock prompt on this device";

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
fn all_four_capability_states_are_distinguished_with_fifteen_minute_window() {
    assert_eq!(LOCAL_CONFIRM_WINDOW_SECS, PRESENCE_WINDOW_SECS);
    assert_eq!(LOCAL_CONFIRM_WINDOW_SECS, 900);
    assert_eq!(LOCAL_CONFIRM_WINDOW_MINUTES, 15);
    assert_eq!(
        keystore::LOCAL_CONFIRM_WINDOW_SECS,
        LOCAL_CONFIRM_WINDOW_SECS
    );
    assert_eq!(
        keystore::LOCAL_CONFIRM_WINDOW_MINUTES,
        LOCAL_CONFIRM_WINDOW_MINUTES
    );

    let clk = clock();
    let (os_gate, _) = prompt_gate(vec![], &clk);
    let (pin_set_gate, _) = pin_gate(Some(b"123456"), &clk);
    let (pin_unset_gate, _) = pin_gate(None, &clk);
    let unavailable_gate = Arc::new(PresenceGate::new(
        Arc::new(NoPromptPresence::new(NO_PROMPT_REASON)),
        PresenceWindow::new(clk),
    ));

    let cases = [
        (
            os_gate,
            PresenceCapability::DevicePrompt,
            LocalConfirmMethod::OsPrompt,
        ),
        (
            pin_set_gate,
            PresenceCapability::DevicePin { set: true },
            LocalConfirmMethod::LocalFallback { set: true },
        ),
        (
            pin_unset_gate,
            PresenceCapability::DevicePin { set: false },
            LocalConfirmMethod::LocalFallback { set: false },
        ),
        (
            unavailable_gate,
            PresenceCapability::NoPrompt(NO_PROMPT_REASON),
            LocalConfirmMethod::Unavailable {
                reason: NO_PROMPT_REASON,
            },
        ),
    ];

    let mut observed = Vec::new();
    for (gate, expected_cap, expected_method) in cases {
        let expected_status = LocalConfirmStatus {
            method: expected_method,
            window_open: false,
            window_secs: PRESENCE_WINDOW_SECS,
        };
        assert_eq!(gate.capability(), expected_cap);
        assert_eq!(read_local_confirm_status(&gate), expected_status);
        assert_eq!(keystore::read_local_confirm_status(&gate), expected_status);

        let ks = Keystore::in_memory().with_presence_gate(gate);
        assert_eq!(ks.presence_gate().capability(), expected_cap);
        assert_eq!(ks.local_confirm_status(), expected_status);
        observed.push(expected_method);
    }

    for (i, left) in observed.iter().enumerate() {
        for right in &observed[i + 1..] {
            assert_ne!(left, right);
        }
    }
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

#[test]
fn reading_status_never_opens_prompts_or_refreshes_window() {
    let clk = clock();
    let (gate, presence) = prompt_gate(vec![Ok(())], &clk);
    let ks = Keystore::in_memory().with_presence_gate(gate);

    // Reading before confirm never opens the window and never prompts.
    for _ in 0..3 {
        assert!(!ks.local_confirm_status().window_open);
        assert!(!read_local_confirm_status(ks.presence_gate()).window_open);
    }
    assert_eq!(presence.prompts(), 0);

    // Open the window with one explicit confirm at t = 0.
    assert_eq!(
        ks.presence_gate().confirm("owner confirmation"),
        Ok(PresenceConfirmation::Prompted)
    );
    assert_eq!(presence.prompts(), 1);
    assert!(ks.local_confirm_status().window_open);

    // Reading partway through (+10 minutes) must NOT refresh or extend expiry.
    let ten_minutes_ms = 10 * 60 * 1000;
    clk.advance(ten_minutes_ms);
    for _ in 0..3 {
        assert!(ks.local_confirm_status().window_open);
        assert!(read_local_confirm_status(ks.presence_gate()).window_open);
    }
    assert_eq!(presence.prompts(), 1);

    // Still open 1 ms before the original +15 minute deadline.
    clk.advance(WINDOW_MS - ten_minutes_ms - 1);
    assert!(ks.local_confirm_status().window_open);
    assert_eq!(presence.prompts(), 1);

    // Expires at the original +15 minute deadline (only 5 min after the +10 min reads).
    clk.advance(1);
    assert!(!ks.local_confirm_status().window_open);
    assert!(!read_local_confirm_status(ks.presence_gate()).window_open);
    assert_eq!(presence.prompts(), 1);

    // Same non-refresh and zero-check guarantee on a local PIN fallback gate.
    let pin_clk = clock();
    let (pin_gate, pin_presence) = pin_gate(Some(b"135790"), &pin_clk);
    let pin_ks = Keystore::in_memory().with_presence_gate(pin_gate);
    assert!(!pin_ks.local_confirm_status().window_open);
    assert_eq!(pin_presence.secrets_checked(), 0);

    assert_eq!(
        pin_ks.presence_gate().confirm_with_secret(b"135790"),
        Ok(())
    );
    assert_eq!(pin_presence.secrets_checked(), 1);
    pin_clk.advance(ten_minutes_ms);
    assert!(pin_ks.local_confirm_status().window_open);
    assert_eq!(pin_presence.secrets_checked(), 1);

    pin_clk.advance(WINDOW_MS - ten_minutes_ms);
    assert!(!pin_ks.local_confirm_status().window_open);
    assert_eq!(pin_presence.secrets_checked(), 1);
}

#[test]
fn local_client_and_remote_host_presence_windows_are_isolated() {
    let local_clock = clock();
    let remote_clock = clock();
    let (local_gate, local_presence) = prompt_gate(vec![Ok(())], &local_clock);
    let (remote_gate, remote_presence) = prompt_gate(vec![Ok(())], &remote_clock);

    let local_client = Keystore::in_memory().with_presence_gate(local_gate);
    let remote_vault_host = Keystore::in_memory().with_presence_gate(remote_gate);

    // Confirming on the remote vault host opens only the remote gate's window.
    assert_eq!(
        remote_vault_host.presence_gate().confirm("remote host act"),
        Ok(PresenceConfirmation::Prompted)
    );
    assert_eq!(remote_presence.prompts(), 1);
    assert!(remote_vault_host.local_confirm_status().window_open);
    assert!(
        !local_client.local_confirm_status().window_open,
        "remote host confirmation must not open the local client's window"
    );
    assert_eq!(local_presence.prompts(), 0);

    // Confirming locally stays open even when the remote host's window closes.
    assert_eq!(
        local_client.presence_gate().confirm("local client act"),
        Ok(PresenceConfirmation::Prompted)
    );
    remote_clock.advance(WINDOW_MS);
    remote_vault_host.presence_gate().end_window();
    assert!(!remote_vault_host.local_confirm_status().window_open);
    assert!(local_client.local_confirm_status().window_open);
}

#[test]
fn default_platform_gate_and_disk_keystores_start_closed_without_persisting_window() {
    let mem = Keystore::in_memory();
    let mem_status = mem.local_confirm_status();
    assert_eq!(mem_status, read_local_confirm_status(mem.presence_gate()));
    assert_eq!(mem_status.window_secs, PRESENCE_WINDOW_SECS);
    assert!(!mem_status.window_open);

    let dir = tempfile::tempdir().expect("tempdir");
    let clk = clock();
    let (gate, _) = prompt_gate(vec![Ok(())], &clk);
    let mut opened = Keystore::open(dir.path()).expect("open keystore");
    let opened_default = opened.local_confirm_status();
    assert_eq!(opened_default.window_secs, PRESENCE_WINDOW_SECS);
    assert!(!opened_default.window_open);

    opened = opened.with_presence_gate(gate);
    assert_eq!(
        opened.presence_gate().confirm("disk keystore confirm"),
        Ok(PresenceConfirmation::Prompted)
    );
    assert!(opened.local_confirm_status().window_open);
    let _handle = opened.try_generate().expect("generate and save key");

    let reader = Keystore::read(dir.path()).expect("read keystore");
    let reader_status = reader.local_confirm_status();
    assert_eq!(reader_status.window_secs, PRESENCE_WINDOW_SECS);
    assert!(
        !reader_status.window_open,
        "presence window is process-local and never persisted to disk"
    );

    drop(opened);
    let reopened = Keystore::open(dir.path()).expect("reopen keystore");
    let reopened_status = reopened.local_confirm_status();
    assert_eq!(reopened_status.window_secs, PRESENCE_WINDOW_SECS);
    assert!(!reopened_status.window_open);
}
